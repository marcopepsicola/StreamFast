use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAGIC: &[u8] = b"SFIMG001";
const HEADER_LEN: usize = 24;
const FUTURE_SLACK_SECS: u64 = 24 * 60 * 60;
const TMP_MAX_AGE_SECS: u64 = 60 * 60;

pub const MAX_BYTES: u64 = 300 * 1024 * 1024;
pub const MAX_AGE: Duration = Duration::from_secs(150 * 24 * 60 * 60);

#[derive(Debug)]
pub struct ImageCache {
    dir: PathBuf,
    max_bytes: u64,
    max_age: Duration,
    ticket: AtomicU64,
    save_lock: Mutex<()>,
    tmp_counter: AtomicU64,
    saved_since_trim: AtomicU64,
    trim_running: AtomicBool,
}

fn system_secs(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn parse_header(header: &[u8]) -> Option<(u64, u64)> {
    if header.len() < HEADER_LEN || &header[..8] != MAGIC {
        return None;
    }
    let downloaded = u64::from_le_bytes(header[8..16].try_into().ok()?);
    let payload_len = u64::from_le_bytes(header[16..24].try_into().ok()?);
    Some((downloaded, payload_len))
}

impl ImageCache {
    pub fn new(dir: PathBuf) -> Self {
        Self::with_limits(dir, MAX_BYTES, MAX_AGE)
    }

    pub fn with_limits(dir: PathBuf, max_bytes: u64, max_age: Duration) -> Self {
        Self {
            dir,
            max_bytes,
            max_age,
            ticket: AtomicU64::new(0),
            save_lock: Mutex::new(()),
            tmp_counter: AtomicU64::new(0),
            saved_since_trim: AtomicU64::new(0),
            trim_running: AtomicBool::new(false),
        }
    }

    fn images_dir(&self) -> PathBuf {
        self.dir.join("images")
    }

    fn image_path(&self, url: &str) -> PathBuf {
        self.images_dir()
            .join(format!("{}.img", crate::cache::hash_key(url)))
    }

    fn is_expired(&self, downloaded_secs: u64, now: SystemTime) -> bool {
        let now_secs = system_secs(now);
        if downloaded_secs > now_secs.saturating_add(FUTURE_SLACK_SECS) {
            return true;
        }
        now_secs.saturating_sub(downloaded_secs) > self.max_age.as_secs()
    }

    pub fn ticket(&self) -> u64 {
        self.ticket.load(Ordering::Acquire)
    }

    pub fn load(&self, url: &str) -> Option<Vec<u8>> {
        self.load_at(url, SystemTime::now())
    }

    fn load_at(&self, url: &str, now: SystemTime) -> Option<Vec<u8>> {
        let path = self.image_path(url);
        let Ok(data) = fs::read(&path) else {
            let _ = fs::remove_file(&path);
            return None;
        };
        let Some((downloaded, payload_len)) = parse_header(&data) else {
            let _ = fs::remove_file(&path);
            return None;
        };
        if payload_len.checked_add(HEADER_LEN as u64) != Some(data.len() as u64)
            || self.is_expired(downloaded, now)
        {
            let _ = fs::remove_file(&path);
            return None;
        }
        if let Ok(file) = OpenOptions::new().write(true).open(&path) {
            let _ = file.set_modified(now);
        }
        Some(data[HEADER_LEN..].to_vec())
    }

    pub fn save(self: &Arc<Self>, url: &str, bytes: &[u8], ticket: u64) {
        if !self.save_at(url, bytes, ticket, SystemTime::now()) {
            return;
        }
        let len = bytes.len() as u64;
        let saved = self
            .saved_since_trim
            .fetch_add(len, Ordering::Relaxed)
            .saturating_add(len);
        if saved > self.max_bytes / 10 && !self.trim_running.load(Ordering::Acquire) {
            self.saved_since_trim.store(0, Ordering::Relaxed);
            self.trim_in_background();
        }
    }

    fn save_at(self: &Arc<Self>, url: &str, bytes: &[u8], ticket: u64, now: SystemTime) -> bool {
        let dir = self.images_dir();
        if fs::create_dir_all(&dir).is_err() {
            return false;
        }
        let counter = self.tmp_counter.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!("{}-{}.tmp", std::process::id(), counter));
        let mut data = Vec::with_capacity(HEADER_LEN + bytes.len());
        data.extend_from_slice(MAGIC);
        data.extend_from_slice(&system_secs(now).to_le_bytes());
        data.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        data.extend_from_slice(bytes);
        if fs::write(&tmp, &data).is_err() {
            let _ = fs::remove_file(&tmp);
            return false;
        }
        let guard = self.save_lock.lock().unwrap_or_else(|e| e.into_inner());
        if self.ticket.load(Ordering::Acquire) != ticket {
            drop(guard);
            let _ = fs::remove_file(&tmp);
            return false;
        }
        let ok = fs::rename(&tmp, self.image_path(url)).is_ok();
        drop(guard);
        if !ok {
            let _ = fs::remove_file(&tmp);
        }
        ok
    }

    fn header_valid(&self, path: &Path, file_len: u64, now: SystemTime) -> bool {
        if file_len < HEADER_LEN as u64 {
            return false;
        }
        let Ok(mut file) = File::open(path) else {
            return false;
        };
        let mut header = [0u8; HEADER_LEN];
        if file.read_exact(&mut header).is_err() {
            return false;
        }
        let Some((downloaded, payload_len)) = parse_header(&header) else {
            return false;
        };
        payload_len.checked_add(HEADER_LEN as u64) == Some(file_len)
            && !self.is_expired(downloaded, now)
    }

    pub fn trim(&self) {
        self.trim_at(SystemTime::now());
    }

    fn trim_at(&self, now: SystemTime) {
        let dir = self.images_dir();
        let Ok(entries) = fs::read_dir(&dir) else {
            return;
        };
        let mut kept: Vec<(PathBuf, String, u64, SystemTime)> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".tmp") {
                let modified = meta.modified().unwrap_or(UNIX_EPOCH);
                let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
                if age > Duration::from_secs(TMP_MAX_AGE_SECS) {
                    let _ = fs::remove_file(&path);
                }
                continue;
            }
            if !name.ends_with(".img") {
                continue;
            }
            if !self.header_valid(&path, meta.len(), now) {
                let _ = fs::remove_file(&path);
                continue;
            }
            let modified = meta.modified().unwrap_or(UNIX_EPOCH);
            kept.push((path, name, meta.len(), modified));
        }
        let mut total: u64 = kept.iter().map(|(_, _, size, _)| *size).sum();
        if total <= self.max_bytes {
            return;
        }
        let target = self.max_bytes.saturating_mul(9) / 10;
        kept.sort_by(|a, b| a.3.cmp(&b.3).then_with(|| a.1.cmp(&b.1)));
        for (path, _name, size, _modified) in kept {
            if total <= target {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(size);
            }
        }
    }

    pub fn trim_in_background(self: &Arc<Self>) {
        if self.trim_running.swap(true, Ordering::AcqRel) {
            return;
        }
        let cache = Arc::clone(self);
        thread::spawn(move || {
            loop {
                cache.trim();
                let pending = cache.saved_since_trim.swap(0, Ordering::AcqRel);
                if pending <= cache.max_bytes / 10 {
                    break;
                }
            }
            cache.trim_running.store(false, Ordering::Release);
        });
    }

    fn bump_ticket(&self) {
        let _guard = self.save_lock.lock().unwrap_or_else(|e| e.into_inner());
        self.ticket.fetch_add(1, Ordering::AcqRel);
    }

    fn delete_all_files(&self) {
        let dir = self.images_dir();
        let Ok(entries) = fs::read_dir(&dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry
                .file_type()
                .map(|t| t.is_file())
                .unwrap_or(false)
            {
                let _ = fs::remove_file(path);
            }
        }
    }

    pub fn clear(&self) {
        self.bump_ticket();
        self.delete_all_files();
    }

    pub fn clear_in_background(self: &Arc<Self>) -> JoinHandle<()> {
        self.bump_ticket();
        let cache = Arc::clone(self);
        thread::spawn(move || cache.delete_all_files())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    static SEQ: AtomicU64 = AtomicU64::new(1);

    fn temp_dir(name: &str) -> PathBuf {
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let d = base.join(format!(
            "sf_image_cache_{name}_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn set_mtime(path: &Path, time: SystemTime) {
        let file = OpenOptions::new().write(true).open(path).unwrap();
        file.set_modified(time).unwrap();
    }

    fn images_files(dir: &Path) -> Vec<PathBuf> {
        let Ok(entries) = fs::read_dir(dir.join("images")) else {
            return Vec::new();
        };
        entries.flatten().map(|e| e.path()).collect()
    }

    fn total_size(dir: &Path) -> u64 {
        let Ok(entries) = fs::read_dir(dir.join("images")) else {
            return 0;
        };
        entries
            .flatten()
            .filter_map(|e| e.metadata().ok())
            .filter(|m| m.is_file())
            .map(|m| m.len())
            .sum()
    }

    #[test]
    fn test_save_and_load_roundtrip() {
        let dir = temp_dir("roundtrip");
        let cache = Arc::new(ImageCache::new(dir.clone()));
        assert!(!dir.join("images").exists(), "new must not touch the disk");
        let ticket = cache.ticket();
        let url = "https://example.com/poster.png";
        cache.save(url, b"PNGDATA", ticket);

        let path = cache.image_path(url);
        assert!(path.exists());
        let raw = fs::read(&path).unwrap();
        assert_eq!(&raw[..8], b"SFIMG001");
        assert_eq!(raw.len(), HEADER_LEN + b"PNGDATA".len());

        assert_eq!(cache.load(url).as_deref(), Some(&b"PNGDATA"[..]));
        assert!(cache.load("https://example.com/missing.png").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_cut_headerless_and_wrong_length_files_are_misses_and_deleted() {
        let dir = temp_dir("badfiles");
        let cache = Arc::new(ImageCache::new(dir.clone()));
        let now = UNIX_EPOCH + Duration::from_secs(1_000_000);
        let ticket = cache.ticket();
        let url = "https://example.com/a.png";
        let path = cache.image_path(url);

        cache.save_at(url, b"hello world", ticket, now);
        let data = fs::read(&path).unwrap();
        fs::write(&path, &data[..data.len() - 3]).unwrap();
        assert!(cache.load_at(url, now).is_none());
        assert!(!path.exists(), "cut file must be deleted");

        fs::write(&path, b"PNGDATA").unwrap();
        assert!(cache.load_at(url, now).is_none());
        assert!(!path.exists(), "headerless file must be deleted");

        let mut wrong_short = Vec::new();
        wrong_short.extend_from_slice(b"SFIMG001");
        wrong_short.extend_from_slice(&system_secs(now).to_le_bytes());
        wrong_short.extend_from_slice(&100u64.to_le_bytes());
        wrong_short.extend_from_slice(b"abcde");
        fs::write(&path, &wrong_short).unwrap();
        assert!(cache.load_at(url, now).is_none());
        assert!(!path.exists(), "wrong-length file must be deleted");

        let mut wrong_long = Vec::new();
        wrong_long.extend_from_slice(b"SFIMG001");
        wrong_long.extend_from_slice(&system_secs(now).to_le_bytes());
        wrong_long.extend_from_slice(&3u64.to_le_bytes());
        wrong_long.extend_from_slice(b"abcde");
        fs::write(&path, &wrong_long).unwrap();
        assert!(cache.load_at(url, now).is_none());
        assert!(!path.exists(), "overlong file must be deleted");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_age_limit_just_inside_and_just_outside_even_when_loaded_often() {
        let dir = temp_dir("age");
        let cache = Arc::new(ImageCache::with_limits(
            dir.clone(),
            1_000_000,
            Duration::from_secs(100),
        ));
        let t0 = UNIX_EPOCH + Duration::from_secs(2_000_000_000);
        let ticket = cache.ticket();
        let url = "https://example.com/age.png";
        assert!(cache.save_at(url, b"img", ticket, t0));

        assert!(cache.load_at(url, t0 + Duration::from_secs(50)).is_some());
        assert!(cache.load_at(url, t0 + Duration::from_secs(99)).is_some());
        assert!(cache.load_at(url, t0 + Duration::from_secs(100)).is_some());
        assert!(
            cache
                .load_at(url, t0 + Duration::from_secs(101))
                .is_none(),
            "download time decides expiry, not recent loads"
        );
        assert!(!cache.image_path(url).exists());

        let future = t0 + Duration::from_secs(3 * 24 * 60 * 60);
        assert!(cache.save_at(url, b"img", ticket, future));
        assert!(
            cache.load_at(url, t0).is_none(),
            "download time over a day in the future is a miss"
        );
        assert!(!cache.image_path(url).exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_trim_removes_least_recently_used_first_and_keeps_recently_loaded() {
        let dir = temp_dir("lru");
        let cache = Arc::new(ImageCache::with_limits(
            dir.clone(),
            300,
            Duration::from_secs(10_000),
        ));
        let t0 = UNIX_EPOCH + Duration::from_secs(1_000_000);
        let ticket = cache.ticket();
        let payload = [7u8; 100];
        let url_a = "https://example.com/a";
        let url_b = "https://example.com/b";
        let url_c = "https://example.com/c";
        cache.save_at(url_b, &payload, ticket, t0);
        cache.save_at(url_a, &payload, ticket, t0);
        cache.save_at(url_c, &payload, ticket, t0);
        let path_a = cache.image_path(url_a);
        let path_b = cache.image_path(url_b);
        let path_c = cache.image_path(url_c);
        set_mtime(&path_b, t0);
        set_mtime(&path_a, t0 + Duration::from_secs(1));
        set_mtime(&path_c, t0 + Duration::from_secs(2));

        assert!(cache.load_at(url_b, t0 + Duration::from_secs(3)).is_some());
        cache.trim_at(t0 + Duration::from_secs(3));

        assert!(!path_a.exists(), "least recently used goes first");
        assert!(path_b.exists(), "b was saved first but loaded last");
        assert!(path_c.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_trim_stops_at_ninety_percent_and_drops_bad_or_expired_files() {
        let dir = temp_dir("ninety");
        let cache = Arc::new(ImageCache::with_limits(
            dir.clone(),
            300,
            Duration::from_secs(5000),
        ));
        let t0 = UNIX_EPOCH + Duration::from_secs(100_000);
        let ticket = cache.ticket();
        let payload = [3u8; 100];
        let urls = [
            "https://example.com/0",
            "https://example.com/1",
            "https://example.com/2",
            "https://example.com/3",
        ];
        for url in urls {
            cache.save_at(url, &payload, ticket, t0);
        }
        for (i, url) in urls.iter().enumerate() {
            set_mtime(
                &cache.image_path(url),
                t0 + Duration::from_secs(i as u64),
            );
        }
        let bad = dir.join("images").join("broken.img");
        fs::write(&bad, b"garbage").unwrap();
        let expired_url = "https://example.com/expired";
        let expired_path = cache.image_path(expired_url);
        cache.save_at(expired_url, &payload, ticket, t0 - Duration::from_secs(10_000));
        assert!(expired_path.exists());

        cache.trim_at(t0 + Duration::from_secs(10));

        assert!(!bad.exists(), "bad header must be removed by trim");
        assert!(!expired_path.exists(), "expired file must be removed by trim");
        assert!(!cache.image_path(urls[0]).exists());
        assert!(!cache.image_path(urls[1]).exists());
        assert!(cache.image_path(urls[2]).exists());
        assert!(cache.image_path(urls[3]).exists());
        let remaining = total_size(&dir);
        assert!(remaining <= 270, "trim target is 90% of max: {remaining}");
        assert_eq!(remaining, 248);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_save_past_ten_percent_starts_background_trim() {
        let dir = temp_dir("auto_trim");
        let cache = Arc::new(ImageCache::with_limits(
            dir.clone(),
            1000,
            Duration::from_secs(100_000),
        ));
        let ticket = cache.ticket();
        let payload = [5u8; 120];
        let now = SystemTime::now();
        for i in 0..12 {
            cache.save_at(&format!("https://example.com/pre{i}"), &payload, ticket, now);
        }
        let before = total_size(&dir);
        assert!(before > 1000);

        cache.save("https://example.com/trigger", &payload, ticket);

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut after = total_size(&dir);
        while Instant::now() < deadline && after > 900 {
            thread::sleep(Duration::from_millis(10));
            after = total_size(&dir);
        }
        assert!(after <= 900, "background trim should cut to 90%: {after}");
        assert!(after < before);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_trim_removes_old_tmp_and_keeps_fresh_tmp() {
        let dir = temp_dir("tmp");
        let cache = Arc::new(ImageCache::new(dir.clone()));
        let images = dir.join("images");
        fs::create_dir_all(&images).unwrap();
        let now = UNIX_EPOCH + Duration::from_secs(500_000);
        let old = images.join("old.tmp");
        fs::write(&old, b"x").unwrap();
        set_mtime(&old, now - Duration::from_secs(2 * 3600));
        let fresh = images.join("fresh.tmp");
        fs::write(&fresh, b"x").unwrap();
        set_mtime(&fresh, now - Duration::from_secs(60));

        cache.trim_at(now);

        assert!(!old.exists());
        assert!(fresh.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_clear_empties_folder_and_changes_ticket() {
        let dir = temp_dir("clear");
        let cache = Arc::new(ImageCache::new(dir.clone()));
        let ticket = cache.ticket();
        cache.save("https://example.com/a", b"a", ticket);
        cache.save("https://example.com/b", b"b", ticket);
        assert_eq!(images_files(&dir).len(), 2);

        cache.clear_in_background().join().unwrap();

        assert!(images_files(&dir).is_empty());
        assert_ne!(cache.ticket(), ticket);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_save_with_ticket_before_clear_leaves_nothing() {
        let dir = temp_dir("stale_ticket");
        let cache = Arc::new(ImageCache::new(dir.clone()));
        let old_ticket = cache.ticket();
        cache.clear_in_background().join().unwrap();

        cache.save("https://example.com/late", b"late bytes", old_ticket);

        assert!(images_files(&dir).is_empty());
        cache.save("https://example.com/late", b"late bytes", cache.ticket());
        assert_eq!(images_files(&dir).len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_files_beside_images_are_never_touched() {
        let dir = temp_dir("beside");
        let cache = Arc::new(ImageCache::with_limits(
            dir.clone(),
            100,
            Duration::from_secs(100_000),
        ));
        let beside = dir.join("beside.img");
        fs::write(&beside, b"keep").unwrap();
        let other_dir = dir.join("other");
        fs::create_dir_all(&other_dir).unwrap();
        let other = other_dir.join("keep.img");
        fs::write(&other, b"keep").unwrap();

        let ticket = cache.ticket();
        cache.save_at(
            "https://example.com/a",
            &[1u8; 200],
            ticket,
            SystemTime::now(),
        );
        cache.trim_at(SystemTime::now());
        cache.clear_in_background().join().unwrap();

        assert_eq!(fs::read(&beside).unwrap(), b"keep");
        assert_eq!(fs::read(&other).unwrap(), b"keep");
        let _ = fs::remove_dir_all(&dir);
    }
}
