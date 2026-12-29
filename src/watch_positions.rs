use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::types::{PlaybackState, PlayerStatus};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WatchPoint {
    pub position_secs: f64,
    pub duration_secs: f64,
    #[serde(default)]
    pub server_secs: Option<f64>,
}

/// Profile id, then title id, to the last saved watch point.
pub type WatchPositions = BTreeMap<String, BTreeMap<String, WatchPoint>>;

const FILE_NAME: &str = "watch_positions.json";
const TMP_NAME: &str = "watch_positions.json.tmp";
const WRITE_RETRIES: usize = 5;
const WRITE_RETRY_DELAY: Duration = Duration::from_millis(50);

struct State {
    points: WatchPositions,
    // Memory only: last points the server gave, per profile.
    server: HashMap<String, HashMap<String, f64>>,
    wanted: u64,
    done: u64,
    writing: bool,
}

struct Shared {
    dir: PathBuf,
    state: Mutex<State>,
    cond: Condvar,
}

#[derive(Clone)]
pub struct WatchStore {
    shared: Arc<Shared>,
}

impl WatchStore {
    /// Missing or broken file = empty store; nothing is written here.
    pub fn open(dir: PathBuf) -> Self {
        let points = fs::read(dir.join(FILE_NAME))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<WatchPositions>(&bytes).ok())
            .unwrap_or_default();
        WatchStore {
            shared: Arc::new(Shared {
                dir,
                state: Mutex::new(State {
                    points,
                    server: HashMap::new(),
                    wanted: 0,
                    done: 0,
                    writing: false,
                }),
                cond: Condvar::new(),
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.shared.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get(&self, profile: &str, title: &str) -> Option<WatchPoint> {
        let state = self.lock();
        state
            .points
            .get(profile)
            .and_then(|titles| titles.get(title))
            .cloned()
    }

    /// Replaces that profile's server map. Writes nothing, never changes `points`.
    pub fn set_server_points(&self, profile: &str, points: HashMap<String, f64>) {
        let mut state = self.lock();
        state.server.insert(profile.to_string(), points);
    }

    pub fn record(&self, profile: &str, title: &str, position_secs: f64, duration_secs: f64) {
        if !position_secs.is_finite() || position_secs < 1.0 {
            return;
        }
        let mut state = self.lock();
        let existing = state
            .points
            .get(profile)
            .and_then(|titles| titles.get(title))
            .cloned();
        let duration = if duration_secs.is_finite() && duration_secs > 0.0 {
            duration_secs
        } else {
            existing.as_ref().map(|p| p.duration_secs).unwrap_or(0.0)
        };
        let server_secs = state
            .server
            .get(profile)
            .and_then(|titles| titles.get(title))
            .copied()
            .or_else(|| existing.and_then(|p| p.server_secs));
        let point = WatchPoint {
            position_secs,
            duration_secs: duration,
            server_secs,
        };
        state
            .points
            .entry(profile.to_string())
            .or_default()
            .insert(title.to_string(), point);
        queue_save(&self.shared, &mut state);
    }

    pub fn remove(&self, profile: &str, title: &str) {
        let mut state = self.lock();
        let mut removed = false;
        if let Some(titles) = state.points.get_mut(profile) {
            removed = titles.remove(title).is_some();
            if titles.is_empty() {
                state.points.remove(profile);
            }
        }
        if let Some(titles) = state.server.get_mut(profile) {
            titles.remove(title);
            if titles.is_empty() {
                state.server.remove(profile);
            }
        }
        if removed {
            queue_save(&self.shared, &mut state);
        }
    }

    /// The server accepted this position at the close.
    pub fn confirm_stopped(&self, profile: &str, title: &str, position_secs: f64) {
        let mut state = self.lock();
        state
            .server
            .entry(profile.to_string())
            .or_default()
            .insert(title.to_string(), position_secs);
        let mut changed = false;
        let mut drop_profile = false;
        if let Some(titles) = state.points.get_mut(profile) {
            if let Some(entry) = titles.get_mut(title) {
                if (entry.position_secs - position_secs).abs() < 0.001 {
                    titles.remove(title);
                    drop_profile = titles.is_empty();
                    changed = true;
                } else if entry.server_secs != Some(position_secs) {
                    // Title was reopened meanwhile: keep it, remember the server value.
                    entry.server_secs = Some(position_secs);
                    changed = true;
                }
            }
        }
        if drop_profile {
            state.points.remove(profile);
        }
        if changed {
            queue_save(&self.shared, &mut state);
        }
    }

    /// The server accepted this progress position.
    pub fn confirm_progress(&self, profile: &str, title: &str, position_secs: f64) {
        let mut state = self.lock();
        state
            .server
            .entry(profile.to_string())
            .or_default()
            .insert(title.to_string(), position_secs);
        let mut changed = false;
        if let Some(entry) = state
            .points
            .get_mut(profile)
            .and_then(|titles| titles.get_mut(title))
        {
            if entry.server_secs != Some(position_secs) {
                entry.server_secs = Some(position_secs);
                changed = true;
            }
        }
        if changed {
            queue_save(&self.shared, &mut state);
        }
    }

    pub fn clear(&self) {
        let mut state = self.lock();
        state.points.clear();
        state.server.clear();
        queue_save(&self.shared, &mut state);
    }

    /// Waits until every save queued before this call is on disk.
    pub fn flush(&self, timeout: Duration) -> bool {
        let mut state = self.lock();
        let target = state.wanted;
        let deadline = Instant::now() + timeout;
        while state.done < target {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return false;
            }
            let (guard, result) = self
                .shared
                .cond
                .wait_timeout(state, remaining)
                .unwrap_or_else(|e| e.into_inner());
            state = guard;
            if result.timed_out() && state.done < target {
                return false;
            }
        }
        true
    }
}

fn queue_save(shared: &Arc<Shared>, state: &mut State) {
    state.wanted += 1;
    if state.writing {
        return;
    }
    state.writing = true;
    let shared_clone = Arc::clone(shared);
    let spawned = std::thread::Builder::new()
        .name("watch-positions-writer".into())
        .spawn(move || writer_loop(shared_clone));
    if spawned.is_err() {
        state.writing = false;
        state.done = state.wanted;
        shared.cond.notify_all();
    }
}

fn writer_loop(shared: Arc<Shared>) {
    let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let snapshot = state.points.clone();
        let target = state.wanted;
        drop(state);
        write_atomic(&shared.dir, &snapshot);
        state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        state.done = target;
        shared.cond.notify_all();
        if state.wanted == state.done {
            state.writing = false;
            return;
        }
    }
}

fn write_atomic(dir: &Path, points: &WatchPositions) {
    let path = dir.join(FILE_NAME);
    let tmp = dir.join(TMP_NAME);
    if points.is_empty() {
        remove_with_retry(&path);
        remove_with_retry(&tmp);
        return;
    }
    let Ok(json) = serde_json::to_vec(points) else {
        return;
    };
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    let Ok(mut file) = File::create(&tmp) else {
        return;
    };
    if file.write_all(&json).is_err() {
        return;
    }
    let _ = file.sync_all();
    drop(file);
    rename_with_retry(&tmp, &path);
}

fn remove_with_retry(path: &Path) {
    for attempt in 0..WRITE_RETRIES {
        match fs::remove_file(path) {
            Ok(()) => return,
            Err(e) if e.kind() == ErrorKind::NotFound => return,
            Err(_) if attempt + 1 < WRITE_RETRIES => std::thread::sleep(WRITE_RETRY_DELAY),
            Err(_) => return,
        }
    }
}

fn rename_with_retry(from: &Path, to: &Path) {
    for attempt in 0..WRITE_RETRIES {
        match fs::rename(from, to) {
            Ok(()) => return,
            Err(_) if attempt + 1 < WRITE_RETRIES => std::thread::sleep(WRITE_RETRY_DELAY),
            Err(_) => return,
        }
    }
}

pub const SAVE_INTERVAL: Duration = Duration::from_secs(5);

/// Ended near the end of a known duration (or with an unknown duration).
/// A broken connection also ends the file early, and there the point must stay,
/// so an early Ended is not a finished watch.
pub fn is_finished(status: &PlayerStatus) -> bool {
    if status.state != PlaybackState::Ended {
        return false;
    }
    if !status.duration_secs.is_finite() || status.duration_secs <= 0.0 {
        return true;
    }
    status.position_secs >= status.duration_secs * 0.9
}

/// Pure per-video logic deciding what watch point to save and when.
pub struct WatchTracker {
    awaited: Option<f64>,
    last_save: Instant,
    last_point: Option<f64>,
    was_paused: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WatchStep {
    Nothing,
    Save(f64),
    Finished,
}

impl WatchTracker {
    pub fn new(now: Instant) -> Self {
        Self {
            awaited: None,
            last_save: now,
            last_point: None,
            was_paused: false,
        }
    }

    pub fn start_seek_sent(&mut self, target: f64) {
        self.awaited = Some(target);
    }

    pub fn user_moved(&mut self, now: Instant) {
        self.awaited = None;
        self.last_save = now;
        self.last_point = None;
    }

    pub fn point(&self, position_secs: f64) -> f64 {
        self.awaited.unwrap_or(position_secs)
    }

    pub fn observe(&mut self, position_secs: f64) {
        if let Some(target) = self.awaited {
            // TRAP: MpvPlayer::seek sets the reported position to the target at once, before
            // the seek is done; then mpv may still report the start of the video for a
            // moment. So "equal to the target" proves nothing, and only a different value
            // near or past it does.
            let lower = target - (target * 0.5).min(10.0);
            if position_secs.is_finite()
                && (position_secs - target).abs() > 0.002
                && position_secs >= lower
            {
                self.awaited = None;
            }
        }
    }

    pub fn step(&mut self, status: &PlayerStatus, now: Instant) -> WatchStep {
        self.observe(status.position_secs);
        let was_paused = self.was_paused;
        self.was_paused = status.state == PlaybackState::Paused;
        if is_finished(status) {
            return WatchStep::Finished;
        }
        match status.state {
            PlaybackState::Playing | PlaybackState::Paused | PlaybackState::Ended => {
                let position = self.point(status.position_secs);
                if !position.is_finite() || position < 1.0 {
                    return WatchStep::Nothing;
                }
                let newly_paused = self.was_paused && !was_paused;
                let save_now = self.last_point != Some(position)
                    && (newly_paused
                        || now.saturating_duration_since(self.last_save) >= SAVE_INTERVAL);
                if save_now {
                    self.last_save = now;
                    self.last_point = Some(position);
                    WatchStep::Save(position)
                } else {
                    WatchStep::Nothing
                }
            }
            _ => WatchStep::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(1);

    fn temp_dir(name: &str) -> PathBuf {
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let d = base.join(format!(
            "sf_watch_{name}_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn status(state: PlaybackState, position_secs: f64, duration_secs: f64) -> PlayerStatus {
        PlayerStatus {
            state,
            position_secs,
            duration_secs,
            ..Default::default()
        }
    }

    fn read_points(dir: &Path) -> WatchPositions {
        let path = dir.join("watch_positions.json");
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn test_record_flush_open_roundtrip_profiles_separate_and_json_keys() {
        let dir = temp_dir("roundtrip");
        let store = WatchStore::open(dir.clone());
        store.record("p1", "t1", 42.5, 3600.0);
        store.record("p2", "t1", 10.0, 0.0);
        assert!(store.flush(Duration::from_secs(5)));

        let reopened = WatchStore::open(dir.clone());
        assert_eq!(
            reopened.get("p1", "t1"),
            Some(WatchPoint {
                position_secs: 42.5,
                duration_secs: 3600.0,
                server_secs: None,
            })
        );
        assert_eq!(
            reopened.get("p2", "t1"),
            Some(WatchPoint {
                position_secs: 10.0,
                duration_secs: 0.0,
                server_secs: None,
            })
        );
        assert!(reopened.get("p1", "other").is_none());

        let bytes = fs::read(dir.join("watch_positions.json")).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let profiles = value.as_object().unwrap();
        assert_eq!(profiles.len(), 2);
        for titles in profiles.values() {
            for point in titles.as_object().unwrap().values() {
                let mut keys: Vec<&String> = point.as_object().unwrap().keys().collect();
                keys.sort();
                assert_eq!(keys, vec!["duration_secs", "position_secs", "server_secs"]);
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_open_missing_empty_truncated_wrong_type_gives_empty_and_recovers() {
        let cases: [(Option<&[u8]>, &str); 4] = [
            (None, "missing"),
            (Some(b""), "empty"),
            (Some(b"{\"p1\": {\"t1\":"), "truncated"),
            (Some(b"[1, 2, 3]"), "wrong_type"),
        ];
        for (content, name) in cases {
            let dir = temp_dir(&format!("bad_{name}"));
            if let Some(bytes) = content {
                fs::write(dir.join("watch_positions.json"), bytes).unwrap();
            }
            let store = WatchStore::open(dir.clone());
            assert!(store.get("p1", "t1").is_none(), "{name}");

            store.record("p1", "t1", 12.5, 100.0);
            assert!(store.flush(Duration::from_secs(5)), "{name}");
            let reopened = WatchStore::open(dir.clone());
            assert_eq!(
                reopened.get("p1", "t1"),
                Some(WatchPoint {
                    position_secs: 12.5,
                    duration_secs: 100.0,
                    server_secs: None,
                }),
                "{name}"
            );
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn test_leftover_tmp_is_ignored_and_replaced_without_tmp() {
        let dir = temp_dir("leftover_tmp");
        let store = WatchStore::open(dir.clone());
        store.record("p1", "t1", 30.0, 100.0);
        assert!(store.flush(Duration::from_secs(5)));
        let tmp = dir.join("watch_positions.json.tmp");
        fs::write(&tmp, b"{\"half\": ").unwrap();

        let reopened = WatchStore::open(dir.clone());
        assert_eq!(reopened.get("p1", "t1").unwrap().position_secs, 30.0);

        reopened.record("p1", "t1", 70.0, 100.0);
        assert!(reopened.flush(Duration::from_secs(5)));
        assert!(!tmp.exists(), "leftover tmp must be gone after the next save");
        assert_eq!(read_points(&dir)["p1"]["t1"].position_secs, 70.0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_many_quick_records_last_wins_and_remove_or_clear_never_comes_back() {
        let dir = temp_dir("many_records");
        let store = WatchStore::open(dir.clone());
        for i in 0..200 {
            store.record("p1", "t1", 1.0 + i as f64, 500.0);
        }
        assert!(store.flush(Duration::from_secs(5)));
        assert_eq!(read_points(&dir)["p1"]["t1"].position_secs, 200.0);

        let path = dir.join("watch_positions.json");
        for round in 0..50 {
            for i in 0..30 {
                store.record("p1", "t1", 2.0 + i as f64, 500.0);
            }
            if round % 2 == 0 {
                store.remove("p1", "t1");
            } else {
                store.clear();
            }
            assert!(store.flush(Duration::from_secs(5)), "round {round}");
            assert!(store.get("p1", "t1").is_none(), "round {round}");
            assert!(!path.exists(), "entry file came back in round {round}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_reader_thread_never_sees_partial_json() {
        let dir = temp_dir("concurrent_read");
        let store = WatchStore::open(dir.clone());
        let stop = Arc::new(AtomicBool::new(false));
        let stop_reader = Arc::clone(&stop);
        let read_dir = dir.clone();
        let reader = std::thread::spawn(move || {
            let mut reads = 0u32;
            loop {
                let done = stop_reader.load(Ordering::Acquire);
                if let Ok(bytes) = fs::read(read_dir.join("watch_positions.json")) {
                    let parsed: WatchPositions =
                        serde_json::from_slice(&bytes).expect("reader saw incomplete JSON");
                    assert!(!parsed.is_empty());
                    reads += 1;
                }
                if done {
                    return reads;
                }
            }
        });
        for i in 0..150 {
            store.record("p1", "t1", 5.0 + i as f64, 1000.0);
            store.record("p2", "t2", 2.0 + i as f64, 1000.0);
            if i % 5 == 0 {
                assert!(store.flush(Duration::from_secs(5)));
            }
        }
        assert!(store.flush(Duration::from_secs(5)));
        stop.store(true, Ordering::Release);
        let reads = reader.join().unwrap();
        assert!(reads > 0, "reader never read the file");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_record_rules_position_duration_and_server_secs() {
        let dir = temp_dir("record_rules");
        let store = WatchStore::open(dir.clone());
        store.record("p1", "t1", 0.5, 100.0);
        store.record("p1", "t1", f64::NAN, 100.0);
        store.record("p1", "t1", f64::INFINITY, 100.0);
        store.record("p1", "t1", f64::NEG_INFINITY, 100.0);
        assert!(store.get("p1", "t1").is_none());

        store.record("p1", "t1", 10.0, 100.0);
        assert_eq!(store.get("p1", "t1").unwrap().duration_secs, 100.0);
        store.record("p1", "t1", 20.0, 0.0);
        assert_eq!(store.get("p1", "t1").unwrap().duration_secs, 100.0);
        store.record("p1", "t1", 20.0, f64::NAN);
        assert_eq!(store.get("p1", "t1").unwrap().duration_secs, 100.0);

        // server_secs: neither server map nor saved entry has one.
        assert_eq!(store.get("p1", "t1").unwrap().server_secs, None);
        // From the server map.
        store.set_server_points("p1", HashMap::from([("t1".to_string(), 42.0)]));
        store.record("p1", "t1", 30.0, 100.0);
        assert_eq!(store.get("p1", "t1").unwrap().server_secs, Some(42.0));
        // set_server_points alone does not change a saved entry.
        store.set_server_points("p1", HashMap::from([("t1".to_string(), 77.0)]));
        assert_eq!(store.get("p1", "t1").unwrap().server_secs, Some(42.0));
        // Replace the profile's server map: saved value kept, server value used for t2.
        store.set_server_points("p1", HashMap::from([("t2".to_string(), 99.0)]));
        store.record("p1", "t1", 40.0, 100.0);
        assert_eq!(store.get("p1", "t1").unwrap().server_secs, Some(42.0));
        store.record("p1", "t2", 5.0, 100.0);
        assert_eq!(store.get("p1", "t2").unwrap().server_secs, Some(99.0));
        // New title, no saved entry, no server value: None.
        store.record("p1", "t3", 6.0, 100.0);
        assert_eq!(store.get("p1", "t3").unwrap().server_secs, None);

        assert!(store.flush(Duration::from_secs(5)));
        let reopened = WatchStore::open(dir.clone());
        assert_eq!(reopened.get("p1", "t1").unwrap().server_secs, Some(42.0));
        assert_eq!(reopened.get("p1", "t2").unwrap().server_secs, Some(99.0));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_confirm_stopped_rules() {
        let dir = temp_dir("confirm_stopped");
        let store = WatchStore::open(dir.clone());

        // Same position (within 0.001): removed, and the server value is remembered.
        store.record("p1", "t1", 50.0, 100.0);
        store.confirm_stopped("p1", "t1", 50.0005);
        assert!(store.get("p1", "t1").is_none());
        assert!(store.flush(Duration::from_secs(5)));
        assert!(!dir.join("watch_positions.json").exists());
        store.record("p1", "t1", 60.0, 100.0);
        assert_eq!(store.get("p1", "t1").unwrap().server_secs, Some(50.0005));

        // Another position: keeps the entry, updates server_secs.
        store.record("p2", "t1", 50.0, 100.0);
        store.confirm_stopped("p2", "t1", 300.0);
        let point = store.get("p2", "t1").unwrap();
        assert_eq!(point.position_secs, 50.0);
        assert_eq!(point.duration_secs, 100.0);
        assert_eq!(point.server_secs, Some(300.0));
        assert!(store.flush(Duration::from_secs(5)));
        let reopened = WatchStore::open(dir.clone());
        assert_eq!(reopened.get("p2", "t1").unwrap().server_secs, Some(300.0));

        // No entry: never creates one.
        store.confirm_stopped("p2", "missing", 10.0);
        assert!(store.get("p2", "missing").is_none());
        assert!(store.flush(Duration::from_secs(5)));
        assert!(!read_points(&dir)["p2"].contains_key("missing"));

        // clear before confirm_stopped: still nothing created, file stays gone.
        store.clear();
        store.confirm_stopped("p2", "t1", 50.0005);
        assert!(store.get("p2", "t1").is_none());
        assert!(store.flush(Duration::from_secs(5)));
        assert!(!dir.join("watch_positions.json").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_confirm_progress_rules() {
        let dir = temp_dir("confirm_progress");
        let store = WatchStore::open(dir.clone());

        // No entry: nothing written, but the server value is carried by a later record.
        store.confirm_progress("p1", "t1", 42.0);
        assert!(store.flush(Duration::from_secs(5)));
        assert!(!dir.join("watch_positions.json").exists());
        store.record("p1", "t1", 30.0, 100.0);
        let point = store.get("p1", "t1").unwrap();
        assert_eq!(point.position_secs, 30.0);
        assert_eq!(point.server_secs, Some(42.0));

        // Existing entry: updates server_secs on disk, leaves position_secs alone.
        assert!(store.flush(Duration::from_secs(5)));
        store.confirm_progress("p1", "t1", 55.0);
        assert!(store.flush(Duration::from_secs(5)));
        let reopened = WatchStore::open(dir.clone());
        let point = reopened.get("p1", "t1").unwrap();
        assert_eq!(point.position_secs, 30.0);
        assert_eq!(point.duration_secs, 100.0);
        assert_eq!(point.server_secs, Some(55.0));
        assert_eq!(read_points(&dir)["p1"]["t1"].server_secs, Some(55.0));

        // Same value again: entry stays as it is.
        reopened.confirm_progress("p1", "t1", 55.0);
        assert!(reopened.flush(Duration::from_secs(5)));
        let point = WatchStore::open(dir.clone()).get("p1", "t1").unwrap();
        assert_eq!(point.position_secs, 30.0);
        assert_eq!(point.server_secs, Some(55.0));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_uncreatable_folder_record_and_flush_return_no_panic() {
        let base = temp_dir("uncreatable");
        let blocker = base.join("blocker");
        fs::write(&blocker, b"file").unwrap();
        let store = WatchStore::open(blocker.join("nested"));
        store.record("p1", "t1", 10.0, 100.0);
        assert!(store.flush(Duration::from_secs(5)));
        assert_eq!(store.get("p1", "t1").unwrap().position_secs, 10.0);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_tracker_save_interval_pause_and_non_playing_states() {
        let t0 = Instant::now();
        let playing = |pos| status(PlaybackState::Playing, pos, 100.0);

        let mut tr = WatchTracker::new(t0);
        assert_eq!(
            tr.step(&playing(10.0), t0 + Duration::from_millis(4900)),
            WatchStep::Nothing
        );
        assert_eq!(
            tr.step(&playing(10.1), t0 + Duration::from_secs(5)),
            WatchStep::Save(10.1)
        );
        assert_eq!(
            tr.step(&playing(12.0), t0 + Duration::from_millis(9900)),
            WatchStep::Nothing
        );
        assert_eq!(
            tr.step(&playing(12.5), t0 + Duration::from_secs(10)),
            WatchStep::Save(12.5)
        );

        // Pause saves at once and only once; paused without moving saves nothing more.
        let mut tr = WatchTracker::new(t0);
        let paused = |pos| status(PlaybackState::Paused, pos, 100.0);
        assert_eq!(
            tr.step(&playing(10.0), t0 + Duration::from_secs(1)),
            WatchStep::Nothing
        );
        assert_eq!(
            tr.step(&paused(10.0), t0 + Duration::from_millis(1100)),
            WatchStep::Save(10.0)
        );
        assert_eq!(
            tr.step(&paused(10.0), t0 + Duration::from_millis(1200)),
            WatchStep::Nothing
        );
        assert_eq!(
            tr.step(&paused(11.0), t0 + Duration::from_millis(1300)),
            WatchStep::Nothing
        );
        assert_eq!(
            tr.step(&paused(10.0), t0 + Duration::from_secs(20)),
            WatchStep::Nothing
        );

        // Loading, Error, Idle: nothing.
        let mut tr = WatchTracker::new(t0);
        assert_eq!(
            tr.step(
                &status(PlaybackState::Loading, 50.0, 100.0),
                t0 + Duration::from_secs(10)
            ),
            WatchStep::Nothing
        );
        assert_eq!(
            tr.step(
                &status(PlaybackState::Error("boom".into()), 50.0, 100.0),
                t0 + Duration::from_secs(10)
            ),
            WatchStep::Nothing
        );
        assert_eq!(
            tr.step(
                &status(PlaybackState::Idle, 50.0, 100.0),
                t0 + Duration::from_secs(10)
            ),
            WatchStep::Nothing
        );

        // A tiny position does not use up the interval.
        let mut tr = WatchTracker::new(t0);
        assert_eq!(
            tr.step(&playing(0.3), t0 + Duration::from_millis(4900)),
            WatchStep::Nothing
        );
        assert_eq!(
            tr.step(&playing(1.0), t0 + Duration::from_secs(5)),
            WatchStep::Save(1.0)
        );
    }

    #[test]
    fn test_tracker_seek_await_and_release_rules() {
        let t0 = Instant::now();
        let playing = |pos| status(PlaybackState::Playing, pos, 2000.0);
        let paused = |pos| status(PlaybackState::Paused, pos, 2000.0);

        let mut tr = WatchTracker::new(t0);
        tr.start_seek_sent(1200.0);
        tr.observe(1200.0);
        tr.observe(0.04);
        tr.observe(0.5);
        tr.observe(1.8);
        assert_eq!(tr.point(0.04), 1200.0);
        assert_eq!(tr.point(0.5), 1200.0);
        assert_eq!(tr.point(1.8), 1200.0);
        // Pause while the seek is awaited still reports the target.
        assert_eq!(
            tr.step(&paused(0.5), t0 + Duration::from_secs(1)),
            WatchStep::Save(1200.0)
        );
        // 1200.04 releases it and the point follows the player again.
        tr.observe(1200.04);
        assert_eq!(tr.point(0.0), 0.0);

        // 1195 releases too.
        tr.start_seek_sent(1200.0);
        tr.observe(1195.0);
        assert_eq!(tr.point(0.0), 0.0);

        // 1300 releases too.
        tr.start_seek_sent(1200.0);
        tr.observe(1300.0);
        assert_eq!(tr.point(0.0), 0.0);

        // Target 4: 0.04 and 1.5 do not release.
        tr.start_seek_sent(4.0);
        tr.observe(0.04);
        tr.observe(1.5);
        assert_eq!(tr.point(0.0), 4.0);

        // user_moved releases at once and restarts the 5 s interval.
        let mut tr = WatchTracker::new(t0);
        tr.start_seek_sent(1200.0);
        tr.user_moved(t0 + Duration::from_secs(3));
        assert_eq!(tr.point(0.0), 0.0);
        assert_eq!(
            tr.step(&playing(10.0), t0 + Duration::from_millis(7900)),
            WatchStep::Nothing
        );
        assert_eq!(
            tr.step(&playing(10.5), t0 + Duration::from_secs(8)),
            WatchStep::Save(10.5)
        );
    }

    #[test]
    fn test_finished_and_ended_rules() {
        let t0 = Instant::now();
        let ended = |pos, dur| status(PlaybackState::Ended, pos, dur);

        let mut tr = WatchTracker::new(t0);
        assert!(is_finished(&ended(1999.0, 2000.0)));
        assert_eq!(
            tr.step(&ended(1999.0, 2000.0), t0 + Duration::from_secs(10)),
            WatchStep::Finished
        );
        assert!(is_finished(&ended(0.0, 0.0)));
        assert!(is_finished(&ended(0.0, f64::NAN)));

        let mut tr = WatchTracker::new(t0);
        assert!(!is_finished(&ended(700.0, 2000.0)));
        assert_eq!(
            tr.step(&ended(700.0, 2000.0), t0 + Duration::from_secs(5)),
            WatchStep::Save(700.0)
        );

        let mut tr = WatchTracker::new(t0);
        tr.start_seek_sent(1200.0);
        assert!(!is_finished(&ended(0.0, 2000.0)));
        assert_eq!(
            tr.step(&ended(0.0, 2000.0), t0 + Duration::from_secs(1)),
            WatchStep::Nothing
        );
    }
}
