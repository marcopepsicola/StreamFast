use std::collections::{HashMap, HashSet};

use eframe::egui::TextureHandle;

use crate::load_queue::LoadQueue;

/// How many image downloads may run at the same time (whole app).
pub const MAX_OPEN_IMAGES: usize = 10; // was 6
/// How many bytes of image textures stay in memory at once.
pub const MAX_IMAGE_BYTES: usize = 200 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ImageKind {
    Poster,
    Backdrop,
    Logo,
    Landscape,
    Episode,
}

impl ImageKind {
    /// Largest texture kept for this kind.
    pub fn max_size(self) -> (u32, u32) {
        match self {
            // The smallest poster is drawn 212 points wide and egui's linear filter reads only
            // 4 pixels, so about twice that stays sharp: 460 is about 2.2 times the smallest
            // poster and 1.4 times the 320-point poster on a 2560-wide screen.
            ImageKind::Poster => (460, 690), // was (400, 600)
            ImageKind::Backdrop => (1920, 1080),
            ImageKind::Logo => (800, 400),
            ImageKind::Landscape | ImageKind::Episode => (640, 640),
        }
    }

    fn estimate_bytes(self) -> usize {
        let (w, h) = match self {
            ImageKind::Poster => (300, 450),
            ImageKind::Backdrop => (1280, 720),
            ImageKind::Logo => (500, 200),
            ImageKind::Landscape | ImageKind::Episode => (560, 315),
        };
        (w as usize) * (h as usize) * 4
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ImageKey {
    pub kind: ImageKind,
    pub id: String,
}

impl ImageKey {
    pub fn new(kind: ImageKind, id: impl Into<String>) -> Self {
        Self {
            kind,
            id: id.into(),
        }
    }

    pub fn texture_name(&self) -> String {
        let prefix = match self.kind {
            ImageKind::Poster => "poster",
            ImageKind::Backdrop => "bd",
            ImageKind::Logo => "logo",
            ImageKind::Landscape => "land",
            ImageKind::Episode => "ep",
        };
        format!("{prefix}_{}", self.id)
    }
}

/// Banner and open sheet; in view; ahead vertically inside the view's width; outside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Priority {
    Featured,
    Visible,
    Near,
    Side,
}

/// One download to start: the key and the addresses to try in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageJob {
    pub key: ImageKey,
    pub urls: Vec<String>,
    pub priority: Priority,
}

struct FrameWant {
    key: ImageKey,
    urls: Vec<String>,
    priority: Priority,
    from_tmdb: bool,
}

/// Decides which pictures are downloaded and which stay in memory, for every picture kind.
///
/// Once per frame, whoever draws a picture calls `want` while drawing; after drawing, `end_frame`
/// returns the downloads to start; when a download ends, the app calls `arrived` or `failed`.
/// No network and no threads here.
pub struct ImageShelf {
    textures: HashMap<ImageKey, TextureHandle>,
    /// Sum of the bytes of the textures in memory.
    bytes: usize,
    /// Real texture size per key once known (0 for a failed picture), kept after eviction:
    /// with the estimate alone, a near picture larger than it would be evicted and downloaded
    /// again for ever.
    known_bytes: HashMap<ImageKey, usize>,
    queue: LoadQueue<ImageKey>,
    /// Downloads really running, including those of an old connection still finishing.
    in_flight: usize,
    max_bytes: usize,
    max_open: usize,
    /// `want` calls of the frame being drawn.
    pending: Vec<FrameWant>,
    pending_index: HashMap<ImageKey, usize>,
    /// Keys and addresses of the last finished frame, in download order.
    wanted: Vec<ImageJob>,
    last_used: HashMap<ImageKey, u64>,
    frame: u64,
    /// A picture in view of this frame is missing and TMDB could have given it.
    gap_now: bool,
    /// `gap_now` of the last finished frame.
    gap_finished: bool,
    /// Known TMDB result per key: an address, or `None` when TMDB has nothing.
    tmdb: HashMap<ImageKey, Option<String>>,
    /// Keys whose download with the instance addresses failed.
    instance_failed: HashSet<ImageKey>,
    /// Pictures of the frame being drawn that need a TMDB search.
    missing: Vec<ImageKey>,
    /// Whether a TMDB search is possible now.
    search_ready: bool,
    /// Downloads started from a TMDB address.
    download_from_tmdb: HashSet<ImageKey>,
    /// Open downloads that were started as Near or Side (reserved places for Visible/Featured).
    open_near: HashSet<ImageKey>,
}

impl ImageShelf {
    /// A shelf with `MAX_IMAGE_BYTES` and `MAX_OPEN_IMAGES` simultaneous downloads.
    pub fn new() -> Self {
        Self::with_limits(MAX_IMAGE_BYTES, MAX_OPEN_IMAGES)
    }

    pub fn with_limits(max_bytes: usize, max_open: usize) -> Self {
        Self {
            textures: HashMap::new(),
            bytes: 0,
            known_bytes: HashMap::new(),
            queue: LoadQueue::new(max_open),
            in_flight: 0,
            max_bytes,
            max_open,
            pending: Vec::new(),
            pending_index: HashMap::new(),
            wanted: Vec::new(),
            last_used: HashMap::new(),
            frame: 0,
            gap_now: false,
            gap_finished: false,
            tmdb: HashMap::new(),
            instance_failed: HashSet::new(),
            missing: Vec::new(),
            search_ready: false,
            download_from_tmdb: HashSet::new(),
            open_near: HashSet::new(),
        }
    }

    pub fn get(&self, kind: ImageKind, id: &str) -> Option<&TextureHandle> {
        self.textures.get(&ImageKey::new(kind, id))
    }

    pub fn count(&self, kind: ImageKind) -> usize {
        self.textures.keys().filter(|key| key.kind == kind).count()
    }

    pub fn len(&self) -> usize {
        self.textures.len()
    }

    pub fn is_empty(&self) -> bool {
        self.textures.is_empty()
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Records a picture drawn in this frame. Whoever draws a picture must `want` it in the same
    /// frame; a loaded picture counts even without addresses and is never dropped.
    /// No addresses and no loaded texture: nothing to load.
    pub fn want(&mut self, kind: ImageKind, id: &str, urls: &[String], priority: Priority) {
        let key = ImageKey::new(kind, id);
        let (urls, from_tmdb) = match self.tmdb.get(&key) {
            Some(Some(address)) if urls.is_empty() || self.instance_failed.contains(&key) => {
                (vec![address.clone()], true)
            }
            _ => (urls.to_vec(), false),
        };
        if urls.is_empty() && !self.textures.contains_key(&key) {
            return;
        }
        if let Some(&idx) = self.pending_index.get(&key) {
            let entry = &mut self.pending[idx];
            if priority < entry.priority {
                entry.priority = priority;
                if !urls.is_empty() {
                    entry.urls = urls;
                    entry.from_tmdb = from_tmdb;
                }
            } else if priority == entry.priority && entry.urls.is_empty() && !urls.is_empty() {
                entry.urls = urls;
                entry.from_tmdb = from_tmdb;
            }
        } else {
            let idx = self.pending.len();
            self.pending.push(FrameWant {
                key: key.clone(),
                urls,
                priority,
                from_tmdb,
            });
            self.pending_index.insert(key, idx);
        }
    }

    /// Finishes the frame and returns the downloads to start now.
    ///
    /// The waiting list is rebuilt every frame: a picture no longer wanted loses its turn.
    /// Featured and Visible come first, in call order, and are never cut; Near and Side follow
    /// in call order while the sum of the sizes taken stays within `max_bytes`. Near and Side
    /// together may hold at most `max_open - 3` open downloads, leaving places for pictures that
    /// come into view.
    pub fn end_frame(&mut self, can_load: bool) -> Vec<ImageJob> {
        self.frame += 1;
        self.gap_finished = self.gap_now;
        self.gap_now = false;
        let frame = self.frame;
        let mut pending = std::mem::take(&mut self.pending);
        self.pending_index.clear();
        pending.sort_by_key(|entry| entry.priority);
        let mut chosen = Vec::with_capacity(pending.len());
        let mut used = 0usize;
        for entry in pending {
            let size = self.size_of(&entry.key);
            if matches!(entry.priority, Priority::Near | Priority::Side)
                && used.saturating_add(size) > self.max_bytes
            {
                break;
            }
            used = used.saturating_add(size);
            chosen.push(entry);
        }
        // A TMDB answer may have arrived after `want` captured the addresses of this frame.
        for entry in &mut chosen {
            if let Some(Some(address)) = self.tmdb.get(&entry.key) {
                if entry.urls.is_empty() || self.instance_failed.contains(&entry.key) {
                    if entry.urls.len() != 1 || entry.urls[0] != *address {
                        entry.urls = vec![address.clone()];
                        entry.from_tmdb = true;
                    }
                }
            }
        }
        let mut from_tmdb = HashMap::new();
        let mut priorities = HashMap::new();
        for entry in &chosen {
            from_tmdb.insert(entry.key.clone(), entry.from_tmdb);
            priorities.insert(entry.key.clone(), entry.priority);
        }
        self.wanted = chosen
            .into_iter()
            .map(|entry| ImageJob {
                key: entry.key,
                urls: entry.urls,
                priority: entry.priority,
            })
            .collect();
        for job in &self.wanted {
            if self.textures.contains_key(&job.key) {
                self.last_used.insert(job.key.clone(), frame);
            }
        }
        self.evict();
        self.queue.keep_waiting(|_| false);
        let mut out = Vec::new();
        if can_load {
            let near_cap = self.max_open.saturating_sub(3);
            let mut near_slots = near_cap.saturating_sub(self.open_near.len());
            for job in &self.wanted {
                if job.urls.is_empty() || self.textures.contains_key(&job.key) {
                    continue;
                }
                let priority = priorities
                    .get(&job.key)
                    .copied()
                    .unwrap_or(Priority::Near);
                let reserved = matches!(priority, Priority::Near | Priority::Side);
                if reserved && near_slots == 0 {
                    continue;
                }
                if self.queue.request(job.key.clone()) && reserved {
                    near_slots -= 1;
                }
            }
            while self.in_flight < self.max_open {
                let Some(key) = self.queue.next() else {
                    break;
                };
                let urls = self
                    .wanted
                    .iter()
                    .find(|job| job.key == key)
                    .map(|job| job.urls.clone())
                    .unwrap_or_default();
                if urls.is_empty() {
                    self.queue.finish(&key);
                    continue;
                }
                let priority = priorities
                    .get(&key)
                    .copied()
                    .unwrap_or(Priority::Near);
                self.in_flight += 1;
                if matches!(
                    priorities.get(&key).copied(),
                    Some(Priority::Near | Priority::Side)
                ) {
                    self.open_near.insert(key.clone());
                }
                if from_tmdb.get(&key).copied().unwrap_or(false) {
                    self.download_from_tmdb.insert(key.clone());
                } else {
                    self.download_from_tmdb.remove(&key);
                }
                out.push(ImageJob {
                    key,
                    urls,
                    priority,
                });
            }
        }
        out
    }

    /// Keys and addresses of the last finished frame.
    pub fn wanted(&self) -> &[ImageJob] {
        &self.wanted
    }

    pub fn arrived(&mut self, key: ImageKey, texture: TextureHandle) {
        self.in_flight = self.in_flight.saturating_sub(1);
        self.download_from_tmdb.remove(&key);
        self.open_near.remove(&key);
        self.queue.finish(&key);
        let size = texture.byte_size();
        let old_size = self.known_bytes.insert(key.clone(), size);
        if self.textures.contains_key(&key) {
            if let Some(old) = old_size {
                self.bytes = self.bytes.saturating_sub(old);
            }
        }
        self.last_used.insert(key.clone(), self.frame);
        self.textures.insert(key, texture);
        self.bytes = self.bytes.saturating_add(size);
        self.evict();
    }

    pub fn failed(&mut self, key: &ImageKey) {
        self.in_flight = self.in_flight.saturating_sub(1);
        self.open_near.remove(key);
        self.queue.finish(key);
        self.known_bytes.insert(key.clone(), 0);
        if !self.download_from_tmdb.remove(key) {
            self.instance_failed.insert(key.clone());
        }
    }

    /// Makes every key whose download failed loadable again.
    pub fn retry_failed(&mut self) {
        let failed: Vec<ImageKey> = self
            .known_bytes
            .iter()
            .filter(|(key, bytes)| **bytes == 0 && !self.textures.contains_key(*key))
            .map(|(key, _)| key.clone())
            .collect();
        for key in failed {
            self.retry_key(&key);
        }
    }

    /// Makes one failed key loadable again.
    pub fn retry_key(&mut self, key: &ImageKey) {
        if self.known_bytes.get(key) == Some(&0) {
            self.known_bytes.remove(key);
            self.instance_failed.remove(key);
            self.queue.forget(key);
        }
    }

    /// True when the download of this key ended without a picture since the last `clear()`.
    pub fn has_failed(&self, kind: ImageKind, id: &str) -> bool {
        let key = ImageKey::new(kind, id);
        self.known_bytes.get(&key) == Some(&0) && !self.textures.contains_key(&key)
    }

    /// True when the picture is not in memory and the instance has no address for it or its
    /// download failed.
    pub fn instance_cannot_give(&self, kind: ImageKind, id: &str, urls: &[String]) -> bool {
        let key = ImageKey::new(kind, id);
        !self.textures.contains_key(&key)
            && (urls.is_empty() || self.instance_failed.contains(&key))
    }

    /// True when this picture is not in memory and cannot be loaded: the instance cannot give it
    /// and TMDB has nothing, failed, or a search is not possible.
    pub fn cannot_come(&self, kind: ImageKind, id: &str, urls: &[String]) -> bool {
        if !self.instance_cannot_give(kind, id, urls) {
            return false;
        }
        let key = ImageKey::new(kind, id);
        match self.tmdb.get(&key) {
            Some(Some(_)) => self.has_failed(kind, id),
            Some(None) => true,
            None => !self.search_ready,
        }
    }

    /// Records a picture in view of this frame that the instance cannot give.
    pub fn note_missing(&mut self, kind: ImageKind, id: &str, urls: &[String]) {
        if !self.instance_cannot_give(kind, id, urls) {
            return;
        }
        if self.cannot_come(kind, id, urls) {
            self.gap_now = true;
        }
        let key = ImageKey::new(kind, id);
        if !self.tmdb.contains_key(&key) && !self.missing.contains(&key) {
            self.missing.push(key);
        }
    }

    /// Pictures noted as missing since the last call.
    pub fn take_missing(&mut self) -> Vec<ImageKey> {
        std::mem::take(&mut self.missing)
    }

    /// Stores the TMDB result for a key; an address makes the key loadable again after a failed
    /// instance download.
    pub fn set_tmdb(&mut self, key: ImageKey, address: Option<String>) {
        if address.is_some() {
            if self.known_bytes.get(&key) == Some(&0) {
                self.known_bytes.remove(&key);
            }
            self.queue.forget(&key);
        }
        self.tmdb.insert(key, address);
    }

    /// Whether a TMDB search is possible now.
    pub fn set_search_ready(&mut self, ready: bool) {
        self.search_ready = ready;
    }

    /// True when the last finished frame recorded a gap.
    pub fn had_gap(&self) -> bool {
        self.gap_finished
    }

    /// One download of the old connection ended: frees a slot without touching the queue.
    pub fn ended_for_old_connection(&mut self) {
        self.in_flight = self.in_flight.saturating_sub(1);
    }

    pub fn in_flight(&self) -> usize {
        self.in_flight
    }

    /// New connection: drops everything from the old one. `in_flight` stays because the old threads
    /// are still downloading, and the cap is for the whole app.
    pub fn clear(&mut self) {
        self.textures.clear();
        self.bytes = 0;
        self.known_bytes.clear();
        self.queue.clear();
        self.wanted.clear();
        self.pending.clear();
        self.pending_index.clear();
        self.last_used.clear();
        self.gap_now = false;
        self.gap_finished = false;
        self.tmdb.clear();
        self.instance_failed.clear();
        self.missing.clear();
        self.download_from_tmdb.clear();
        self.open_near.clear();
    }

    fn size_of(&self, key: &ImageKey) -> usize {
        self.known_bytes
            .get(key)
            .copied()
            .unwrap_or_else(|| key.kind.estimate_bytes())
    }

    /// Drops the least recently wanted textures not in `wanted` while the total bytes are over
    /// `max_bytes`; candidates are sorted once, by last use then key.
    fn evict(&mut self) {
        if self.bytes <= self.max_bytes {
            return;
        }
        let wanted: HashSet<ImageKey> = self.wanted.iter().map(|job| job.key.clone()).collect();
        let mut candidates: Vec<ImageKey> = self
            .textures
            .keys()
            .filter(|key| !wanted.contains(*key))
            .cloned()
            .collect();
        candidates.sort_by(|a, b| {
            let la = self.last_used.get(a).copied().unwrap_or(0);
            let lb = self.last_used.get(b).copied().unwrap_or(0);
            la.cmp(&lb).then_with(|| a.cmp(b))
        });
        for key in candidates {
            if self.bytes <= self.max_bytes {
                break;
            }
            if self.textures.remove(&key).is_some() {
                let size = self.known_bytes.get(&key).copied().unwrap_or(0);
                self.bytes = self.bytes.saturating_sub(size);
            }
            self.last_used.remove(&key);
            self.queue.forget(&key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;

    const POSTER_EST: usize = 300 * 450 * 4;

    fn tex() -> TextureHandle {
        egui::Context::default().load_texture(
            "t",
            egui::ColorImage::new([1, 1], egui::Color32::WHITE),
            egui::TextureOptions::LINEAR,
        )
    }

    fn tex_sized(w: usize, h: usize) -> TextureHandle {
        egui::Context::default().load_texture(
            "t",
            egui::ColorImage::new([w, h], egui::Color32::WHITE),
            egui::TextureOptions::LINEAR,
        )
    }

    fn key(id: &str) -> ImageKey {
        ImageKey::new(ImageKind::Poster, id)
    }

    fn url_list(u: &str) -> Vec<String> {
        vec![u.to_string()]
    }

    fn want(s: &mut ImageShelf, id: &str, url: &str, priority: Priority) {
        s.want(ImageKind::Poster, id, &url_list(url), priority);
    }

    fn job_ids(jobs: &[ImageJob]) -> Vec<String> {
        jobs.iter().map(|job| job.key.id.clone()).collect()
    }

    #[test]
    fn g_cannot_come_note_gap_and_had_gap() {
        let mut s = ImageShelf::new();
        let urls = url_list("u");
        assert!(s.cannot_come(ImageKind::Landscape, "a", &[]));
        assert!(!s.cannot_come(ImageKind::Landscape, "a", &urls));
        s.want(ImageKind::Landscape, "a", &urls, Priority::Visible);
        assert_eq!(s.end_frame(true).len(), 1);
        assert!(!s.cannot_come(ImageKind::Landscape, "a", &urls));
        s.failed(&ImageKey::new(ImageKind::Landscape, "a"));
        assert!(s.cannot_come(ImageKind::Landscape, "a", &urls));
        assert!(s.cannot_come(ImageKind::Landscape, "a", &[]));
        s.arrived(ImageKey::new(ImageKind::Landscape, "b"), tex());
        assert!(!s.cannot_come(ImageKind::Landscape, "b", &[]));

        let mut s = ImageShelf::new();
        assert!(!s.had_gap());
        s.note_missing(ImageKind::Landscape, "m", &[]);
        assert!(!s.had_gap());
        let _ = s.end_frame(false);
        assert!(s.had_gap());
        let _ = s.end_frame(false);
        assert!(!s.had_gap());
        s.note_missing(ImageKind::Landscape, "m", &[]);
        let _ = s.end_frame(false);
        assert!(s.had_gap());
        s.clear();
        assert!(!s.had_gap());
        s.note_missing(ImageKind::Landscape, "m", &[]);
        s.clear();
        let _ = s.end_frame(false);
        assert!(!s.had_gap());
    }

    #[test]
    fn a_twenty_wanted_respects_open_cap() {
        let mut s = ImageShelf::new();
        for i in 0..20 {
            want(&mut s, &format!("id{i}"), "u", Priority::Near);
        }
        assert_eq!(s.end_frame(true).len(), 7);
        for i in 0..20 {
            want(&mut s, &format!("id{i}"), "u", Priority::Near);
        }
        assert_eq!(s.end_frame(true).len(), 0);
        s.arrived(key("id0"), tex());
        s.failed(&key("id1"));
        for i in 0..20 {
            want(&mut s, &format!("id{i}"), "u", Priority::Near);
        }
        let jobs = s.end_frame(true);
        assert_eq!(job_ids(&jobs), vec!["id7".to_string(), "id8".to_string()]);
        assert_eq!(s.in_flight(), 7);
    }

    #[test]
    fn b_visible_before_near_and_dedup() {
        let mut s = ImageShelf::new();
        want(&mut s, "near1", "un", Priority::Near);
        want(&mut s, "vis1", "uv", Priority::Visible);
        want(&mut s, "vis1", "uv", Priority::Visible);
        want(&mut s, "near1", "un", Priority::Near);
        want(&mut s, "vis2", "uv", Priority::Visible);
        let jobs = s.end_frame(true);
        let wanted: Vec<(ImageKey, Vec<String>)> = s
            .wanted()
            .iter()
            .map(|job| (job.key.clone(), job.urls.clone()))
            .collect();
        assert_eq!(
            wanted,
            vec![
                (key("vis1"), url_list("uv")),
                (key("vis2"), url_list("uv")),
                (key("near1"), url_list("un")),
            ]
        );
        assert_eq!(
            job_ids(&jobs),
            vec!["vis1".to_string(), "vis2".to_string(), "near1".to_string()]
        );
    }

    #[test]
    fn c_unwanted_waiting_drops_and_returns_when_wanted_again() {
        let mut s = ImageShelf::with_limits(10 * POSTER_EST, 1);
        want(&mut s, "a", "u", Priority::Visible);
        want(&mut s, "b", "u", Priority::Visible);
        assert_eq!(job_ids(&s.end_frame(true)), vec!["a".to_string()]);
        s.arrived(key("a"), tex());
        want(&mut s, "a", "u", Priority::Visible);
        assert_eq!(s.end_frame(true).len(), 0);
        want(&mut s, "b", "u", Priority::Visible);
        assert_eq!(job_ids(&s.end_frame(true)), vec!["b".to_string()]);
    }

    #[test]
    fn d_failed_not_asked_until_clear() {
        let mut s = ImageShelf::new();
        want(&mut s, "a", "u", Priority::Visible);
        assert_eq!(job_ids(&s.end_frame(true)), vec!["a".to_string()]);
        s.failed(&key("a"));
        for _ in 0..2 {
            want(&mut s, "a", "u", Priority::Visible);
            assert_eq!(s.end_frame(true).len(), 0);
        }
        s.clear();
        want(&mut s, "a", "u", Priority::Visible);
        assert_eq!(job_ids(&s.end_frame(true)), vec!["a".to_string()]);
    }

    #[test]
    fn e_cap_evicts_least_recently_wanted_keeps_wanted() {
        let mut s = ImageShelf::with_limits(3 * POSTER_EST, 6);
        for id in ["a", "b", "c"] {
            want(&mut s, id, "u", Priority::Visible);
        }
        for job in s.end_frame(true) {
            s.arrived(job.key, tex_sized(300, 450));
        }
        assert_eq!(s.len(), 3);

        // Tie on last_used (all frame 1): lowest key goes first.
        want(&mut s, "d", "u", Priority::Visible);
        assert_eq!(job_ids(&s.end_frame(true)), vec!["d".to_string()]);
        s.arrived(key("d"), tex_sized(300, 450));
        assert_eq!(s.len(), 3);
        assert!(s.get(ImageKind::Poster, "a").is_none());
        for id in ["b", "c", "d"] {
            assert!(s.get(ImageKind::Poster, id).is_some(), "{id} should stay");
        }

        // b and c tie again at frame 1; b is evicted.
        want(&mut s, "e", "u", Priority::Visible);
        assert_eq!(job_ids(&s.end_frame(true)), vec!["e".to_string()]);
        s.arrived(key("e"), tex_sized(300, 450));
        assert_eq!(s.len(), 3);
        assert!(s.get(ImageKind::Poster, "b").is_none());
        for id in ["c", "d", "e"] {
            assert!(s.get(ImageKind::Poster, id).is_some(), "{id} should stay");
        }

        // c is wanted even though d was used later; d is evicted and c stays.
        want(&mut s, "c", "u", Priority::Visible);
        want(&mut s, "f", "u", Priority::Visible);
        assert_eq!(job_ids(&s.end_frame(true)), vec!["f".to_string()]);
        s.arrived(key("f"), tex_sized(300, 450));
        assert_eq!(s.len(), 3);
        assert!(s.get(ImageKind::Poster, "d").is_none());
        for id in ["c", "e", "f"] {
            assert!(s.get(ImageKind::Poster, id).is_some(), "{id} should stay");
        }
    }

    #[test]
    fn f_evicted_wanted_again_is_returned() {
        let mut s = ImageShelf::with_limits(POSTER_EST, 2);
        want(&mut s, "a", "u", Priority::Visible);
        assert_eq!(job_ids(&s.end_frame(true)), vec!["a".to_string()]);
        s.arrived(key("a"), tex_sized(300, 450));

        want(&mut s, "b", "u", Priority::Visible);
        assert_eq!(job_ids(&s.end_frame(true)), vec!["b".to_string()]);
        s.arrived(key("b"), tex_sized(300, 450));
        assert_eq!(s.len(), 1);
        assert!(s.get(ImageKind::Poster, "a").is_none());

        want(&mut s, "a", "u", Priority::Visible);
        assert_eq!(job_ids(&s.end_frame(true)), vec!["a".to_string()]);
    }

    #[test]
    fn g_visible_over_cap_all_stay_and_no_near() {
        let mut s = ImageShelf::with_limits(2 * POSTER_EST, 6);
        for id in ["v1", "v2", "v3", "v4"] {
            want(&mut s, id, "u", Priority::Visible);
        }
        want(&mut s, "n1", "u", Priority::Near);
        let jobs = s.end_frame(true);
        assert_eq!(job_ids(&jobs), vec!["v1", "v2", "v3", "v4"]);
        assert_eq!(s.wanted().len(), 4);
        assert!(s.wanted().iter().all(|job| job.key.id != "n1"));
        for job in jobs {
            s.arrived(job.key, tex_sized(300, 450));
        }
        assert_eq!(s.len(), 4);
        for _ in 0..3 {
            for id in ["v1", "v2", "v3", "v4"] {
                want(&mut s, id, "u", Priority::Visible);
            }
            want(&mut s, "n1", "u", Priority::Near);
            assert_eq!(s.end_frame(true).len(), 0);
            assert_eq!(s.len(), 4);
            for id in ["v1", "v2", "v3", "v4"] {
                assert!(
                    s.get(ImageKind::Poster, id).is_some(),
                    "{id} should stay"
                );
            }
        }
    }

    #[test]
    fn h_near_over_cap_settles() {
        let mut s = ImageShelf::with_limits(2 * POSTER_EST, 6);
        let all = ["n1", "n2", "n3", "n4", "n5"];
        for id in all {
            want(&mut s, id, "u", Priority::Near);
        }
        let jobs = s.end_frame(true);
        assert_eq!(s.wanted().len(), 2);
        assert_eq!(job_ids(&jobs), vec!["n1", "n2"]);
        for job in jobs {
            s.arrived(job.key, tex_sized(300, 450));
        }
        for _ in 0..3 {
            for id in all {
                want(&mut s, id, "u", Priority::Near);
            }
            assert_eq!(s.end_frame(true).len(), 0);
            assert_eq!(s.wanted().len(), 2);
            assert_eq!(s.len(), 2);
        }
    }

    #[test]
    fn i_clear_keeps_in_flight_until_old_connections_end() {
        let mut s = ImageShelf::new();
        for i in 0..10 {
            want(&mut s, &format!("id{i}"), "u", Priority::Visible);
        }
        assert_eq!(s.end_frame(true).len(), 10);
        assert_eq!(s.in_flight(), 10);
        s.clear();
        assert_eq!(s.in_flight(), 10);
        assert!(s.is_empty());

        for step in 0..10 {
            assert_eq!(s.in_flight(), 10);
            s.ended_for_old_connection();
            assert_eq!(s.in_flight(), 9);
            for i in 0..10 {
                want(&mut s, &format!("id{i}"), "u", Priority::Visible);
            }
            let jobs = s.end_frame(true);
            assert_eq!(jobs.len(), 1);
            assert_eq!(jobs[0].key.id, format!("id{step}"));
            assert_eq!(s.in_flight(), 10);
        }
    }

    #[test]
    fn j_cannot_load_defers_to_next_frame() {
        let mut s = ImageShelf::new();
        want(&mut s, "a", "u", Priority::Visible);
        want(&mut s, "b", "u", Priority::Visible);
        assert_eq!(s.end_frame(false).len(), 0);
        assert_eq!(s.wanted().len(), 2);
        want(&mut s, "a", "u", Priority::Visible);
        want(&mut s, "b", "u", Priority::Visible);
        assert_eq!(
            job_ids(&s.end_frame(true)),
            vec!["a".to_string(), "b".to_string()]
        );
    }

    #[test]
    fn k_same_id_across_kinds_are_separate_entries() {
        let mut s = ImageShelf::new();
        s.want(ImageKind::Poster, "x", &url_list("p"), Priority::Visible);
        s.want(ImageKind::Backdrop, "x", &url_list("b"), Priority::Visible);
        s.want(ImageKind::Logo, "x", &url_list("l"), Priority::Visible);
        let jobs = s.end_frame(true);
        assert_eq!(
            jobs.iter().map(|job| job.key.kind).collect::<Vec<_>>(),
            vec![ImageKind::Poster, ImageKind::Backdrop, ImageKind::Logo]
        );
        s.arrived(ImageKey::new(ImageKind::Poster, "x"), tex_sized(300, 450));
        assert!(s.get(ImageKind::Poster, "x").is_some());
        assert!(s.get(ImageKind::Backdrop, "x").is_none());
        assert!(s.get(ImageKind::Logo, "x").is_none());
        assert_eq!(s.count(ImageKind::Poster), 1);
        assert_eq!(s.count(ImageKind::Backdrop), 0);
        assert_eq!(s.len(), 1);
        assert_eq!(
            ImageKey::new(ImageKind::Poster, "7").texture_name(),
            "poster_7"
        );
        assert_eq!(
            ImageKey::new(ImageKind::Backdrop, "7").texture_name(),
            "bd_7"
        );
        assert_eq!(ImageKey::new(ImageKind::Logo, "7").texture_name(), "logo_7");
        assert_eq!(
            ImageKey::new(ImageKind::Landscape, "7").texture_name(),
            "land_7"
        );
        assert_eq!(
            ImageKey::new(ImageKind::Episode, "7").texture_name(),
            "ep_7"
        );
    }

    #[test]
    fn l_order_featured_visible_near_and_best_priority() {
        let mut s = ImageShelf::new();
        want(&mut s, "near1", "un", Priority::Near);
        want(&mut s, "vis1", "uv", Priority::Visible);
        want(&mut s, "feat1", "uf", Priority::Featured);
        want(&mut s, "nf", "unf", Priority::Near);
        want(&mut s, "nf", "uf2", Priority::Featured);
        let jobs = s.end_frame(true);
        assert_eq!(
            job_ids(&jobs),
            vec![
                "feat1".to_string(),
                "nf".to_string(),
                "vis1".to_string(),
                "near1".to_string()
            ]
        );

        // A key called Near then Featured counts as Featured and is never cut by the budget.
        let mut s = ImageShelf::with_limits(1, 6);
        want(&mut s, "nf", "u", Priority::Near);
        want(&mut s, "nf", "u", Priority::Featured);
        want(&mut s, "n2", "u", Priority::Near);
        let jobs = s.end_frame(true);
        assert_eq!(job_ids(&jobs), vec!["nf".to_string()]);
    }

    #[test]
    fn m_waiting_picture_no_longer_wanted_never_starts() {
        let mut s = ImageShelf::with_limits(MAX_IMAGE_BYTES, 1);
        want(&mut s, "a", "ua", Priority::Visible);
        want(&mut s, "b", "ub", Priority::Visible);
        assert_eq!(job_ids(&s.end_frame(true)), vec!["a".to_string()]);

        // "b" waits for a place but is not wanted in this frame: it loses its turn.
        want(&mut s, "a", "ua", Priority::Visible);
        assert!(s.end_frame(true).is_empty());

        s.arrived(key("a"), tex());
        want(&mut s, "c", "uc", Priority::Visible);
        let jobs = s.end_frame(true);
        assert_eq!(job_ids(&jobs), vec!["c".to_string()]);
        assert!(jobs.iter().all(|job| job.key.id != "b"));
    }

    #[test]
    fn n_large_backdrop_evicts_several_posters_bytes_within_limit() {
        let poster_bytes = 300 * 450 * 4;
        let limit = 8 * poster_bytes;
        let mut s = ImageShelf::with_limits(limit, 6);
        for id in ["p0", "p1", "p2", "p3"] {
            want(&mut s, id, "u", Priority::Visible);
        }
        let jobs = s.end_frame(true);
        assert_eq!(jobs.len(), 4);
        for job in jobs {
            s.arrived(job.key, tex_sized(300, 450));
        }
        assert_eq!(s.bytes(), 4 * poster_bytes);

        let backdrop = ImageKey::new(ImageKind::Backdrop, "bd0");
        s.want(
            ImageKind::Backdrop,
            "bd0",
            &url_list("b"),
            Priority::Featured,
        );
        let jobs = s.end_frame(true);
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].key, backdrop);
        s.arrived(backdrop, tex_sized(1280, 720));

        assert_eq!(s.bytes(), poster_bytes + 1280 * 720 * 4);
        assert!(s.bytes() <= limit);
        assert_eq!(s.len(), 2);
        assert!(s.get(ImageKind::Backdrop, "bd0").is_some());
        assert!(
            s.get(ImageKind::Poster, "p3").is_some(),
            "most recently wanted poster should stay"
        );
        for id in ["p0", "p1", "p2"] {
            assert!(
                s.get(ImageKind::Poster, id).is_none(),
                "{id} should be evicted"
            );
        }
    }

    #[test]
    fn o_visible_picture_never_dropped_over_limit() {
        let mut s = ImageShelf::with_limits(1, 6);
        for id in ["v1", "v2", "v3"] {
            want(&mut s, id, "u", Priority::Visible);
        }
        let jobs = s.end_frame(true);
        assert_eq!(job_ids(&jobs), vec!["v1", "v2", "v3"]);
        for job in jobs {
            let id = job.key.id.clone();
            s.arrived(job.key, tex_sized(300, 450));
            assert!(
                s.get(ImageKind::Poster, &id).is_some(),
                "{id} dropped over the limit"
            );
        }
        assert_eq!(s.len(), 3);
        assert_eq!(s.bytes(), 3 * 300 * 450 * 4);
    }

    #[test]
    fn p_near_twice_estimate_settles() {
        let limit = 3 * POSTER_EST;
        let mut s = ImageShelf::with_limits(limit, 6);
        let ids: Vec<String> = (0..5).map(|i| format!("n{i}")).collect();
        let mut consecutive_empty = 0;
        let mut settled = false;
        for _ in 0..30 {
            for id in &ids {
                want(&mut s, id, "u", Priority::Near);
            }
            let jobs = s.end_frame(true);
            if jobs.is_empty() {
                consecutive_empty += 1;
                if consecutive_empty == 5 {
                    settled = true;
                    break;
                }
            } else {
                consecutive_empty = 0;
                for job in jobs {
                    // 450x600x4 = 1_080_000 bytes, twice the poster estimate.
                    s.arrived(job.key, tex_sized(450, 600));
                }
            }
        }
        assert!(settled, "near pictures did not settle");
        assert!(s.bytes() <= limit);
        assert!(s.wanted().len() < ids.len());
    }

    #[test]
    fn q_replacing_texture_counts_bytes_once() {
        let mut s = ImageShelf::new();
        s.arrived(key("a"), tex_sized(300, 450));
        assert_eq!(s.bytes(), 300 * 450 * 4);
        s.arrived(key("a"), tex_sized(300, 450));
        assert_eq!(s.bytes(), 300 * 450 * 4);
        s.arrived(key("a"), tex_sized(100, 100));
        assert_eq!(s.bytes(), 100 * 100 * 4);
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn r_loaded_texture_without_addresses_is_kept_and_gives_no_job() {
        let mut s = ImageShelf::new();
        let k = key("a");
        want(&mut s, "a", "u", Priority::Visible);
        assert_eq!(job_ids(&s.end_frame(true)), vec!["a".to_string()]);
        s.arrived(k.clone(), tex_sized(300, 450));

        s.want(ImageKind::Poster, "a", &[], Priority::Near);
        assert!(s.end_frame(true).is_empty());
        assert_eq!(s.wanted().len(), 1);
        assert_eq!(s.wanted()[0].key, k);
        assert!(s.get(ImageKind::Poster, "a").is_some());

        for _ in 0..3 {
            s.want(ImageKind::Poster, "a", &[], Priority::Visible);
            assert!(s.end_frame(true).is_empty());
            assert!(s.get(ImageKind::Poster, "a").is_some());
        }

        // Without addresses and without a texture there is nothing to want.
        let mut s = ImageShelf::new();
        s.want(ImageKind::Poster, "missing", &[], Priority::Visible);
        assert!(s.end_frame(true).is_empty());
        assert!(s.wanted().is_empty());
    }

    #[test]
    fn s_clear_empties_bytes() {
        let mut s = ImageShelf::new();
        s.arrived(key("a"), tex_sized(300, 450));
        assert!(s.bytes() > 0);
        s.clear();
        assert_eq!(s.bytes(), 0);
        assert_eq!(s.len(), 0);
        assert!(s.is_empty());
        assert_eq!(s.count(ImageKind::Poster), 0);
    }

    #[test]
    fn has_failed_is_true_only_for_failed_downloads_since_clear() {
        let mut s = ImageShelf::new();
        let logo = ImageKey::new(ImageKind::Logo, "title");
        assert!(!s.has_failed(ImageKind::Logo, "title"));
        s.want(ImageKind::Logo, "title", &url_list("u"), Priority::Visible);
        assert_eq!(s.end_frame(true).len(), 1);
        s.failed(&logo);
        assert!(s.has_failed(ImageKind::Logo, "title"));
        assert!(!s.has_failed(ImageKind::Poster, "title"));
        assert!(!s.has_failed(ImageKind::Logo, "other"));
        s.clear();
        assert!(!s.has_failed(ImageKind::Logo, "title"));
    }

    #[test]
    fn t_tmdb_only_when_instance_cannot_give_and_not_while_open() {
        let mut s = ImageShelf::new();
        let lk = ImageKey::new(ImageKind::Logo, "t");
        let urls = url_list("inst");
        assert!(s.instance_cannot_give(ImageKind::Logo, "t", &[]));
        assert!(!s.instance_cannot_give(ImageKind::Logo, "t", &urls));
        assert!(!s.cannot_come(ImageKind::Logo, "t", &urls));
        assert!(s.cannot_come(ImageKind::Logo, "t", &[]));

        // An open instance download is never missing.
        s.want(ImageKind::Logo, "t", &urls, Priority::Visible);
        let jobs = s.end_frame(true);
        assert_eq!(job_ids(&jobs), vec!["t".to_string()]);
        s.note_missing(ImageKind::Logo, "t", &urls);
        assert!(s.take_missing().is_empty());
        assert!(!s.cannot_come(ImageKind::Logo, "t", &urls));

        // Failed instance download marks the key and asks for missing once.
        s.failed(&lk);
        assert!(s.instance_cannot_give(ImageKind::Logo, "t", &urls));
        assert!(s.has_failed(ImageKind::Logo, "t"));
        s.note_missing(ImageKind::Logo, "t", &urls);
        s.note_missing(ImageKind::Logo, "t", &urls);
        assert_eq!(s.take_missing(), vec![lk.clone()]);
        assert!(s.take_missing().is_empty());
        let _ = s.end_frame(true);
        assert!(s.had_gap(), "gap with search impossible");
    }

    #[test]
    fn u_tmdb_address_substitutes_address_and_answers_missing() {
        let mut s = ImageShelf::new();
        let lk = ImageKey::new(ImageKind::Logo, "t");
        let urls = url_list("inst");
        s.want(ImageKind::Logo, "t", &urls, Priority::Visible);
        assert_eq!(job_ids(&s.end_frame(true)), vec!["t".to_string()]);
        s.failed(&lk);
        let _ = s.end_frame(true);

        // No TMDB result yet: with search possible, cannot_come waits instead of giving up.
        s.set_search_ready(true);
        assert!(!s.cannot_come(ImageKind::Logo, "t", &urls));
        assert!(!s.cannot_come(ImageKind::Logo, "t", &[]));
        s.note_missing(ImageKind::Logo, "t", &urls);
        let _ = s.end_frame(true);
        assert!(!s.had_gap(), "no gap while TMDB is being asked");
        assert_eq!(s.take_missing(), vec![lk.clone()]);
        // Noted again while the search is open: one entry, no gap.
        s.note_missing(ImageKind::Logo, "t", &urls);
        s.note_missing(ImageKind::Logo, "t", &urls);
        assert_eq!(s.take_missing(), vec![lk.clone()]);

        // TMDB address: substitutes the address even though the instance failed once.
        s.set_tmdb(lk.clone(), Some("tmdb".to_string()));
        assert!(!s.has_failed(ImageKind::Logo, "t"));
        assert!(!s.cannot_come(ImageKind::Logo, "t", &urls));
        s.note_missing(ImageKind::Logo, "t", &urls);
        assert!(s.take_missing().is_empty(), "a key with a TMDB result is not asked again");
        s.want(ImageKind::Logo, "t", &urls, Priority::Visible);
        let jobs = s.end_frame(true);
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].urls, url_list("tmdb"));

        // Failure of the TMDB address is final until clear().
        s.failed(&lk);
        assert!(s.cannot_come(ImageKind::Logo, "t", &urls));
        s.want(ImageKind::Logo, "t", &urls, Priority::Visible);
        assert!(s.end_frame(true).is_empty(), "failed TMDB address retried");
        s.note_missing(ImageKind::Logo, "t", &urls);
        assert!(s.take_missing().is_empty());
        let _ = s.end_frame(true);
        assert!(s.had_gap());

        // TMDB with nothing: cannot_come at once.
        let mut s2 = ImageShelf::new();
        s2.set_search_ready(true);
        let k2 = ImageKey::new(ImageKind::Landscape, "x");
        assert!(!s2.cannot_come(ImageKind::Landscape, "x", &[]));
        s2.set_tmdb(k2.clone(), None);
        assert!(s2.cannot_come(ImageKind::Landscape, "x", &[]));
        s2.note_missing(ImageKind::Landscape, "x", &[]);
        let _ = s2.end_frame(true);
        assert!(s2.had_gap());
        assert!(s2.take_missing().is_empty());

        // Empty instance addresses: a known TMDB address is wanted directly.
        let mut s3 = ImageShelf::new();
        s3.set_search_ready(true);
        s3.set_tmdb(k2.clone(), Some("taddr".to_string()));
        s3.want(ImageKind::Landscape, "x", &[], Priority::Visible);
        let jobs = s3.end_frame(true);
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].key, k2);
        assert_eq!(jobs[0].urls, url_list("taddr"));
        s3.failed(&k2);
        assert!(s3.cannot_come(ImageKind::Landscape, "x", &[]));
        assert!(
            !s3.instance_failed.contains(&k2),
            "TMDB failure is not an instance failure"
        );
        s3.want(ImageKind::Landscape, "x", &[], Priority::Visible);
        assert!(s3.end_frame(true).is_empty());
    }

    #[test]
    fn v_clear_empties_tmdb_state_but_keeps_search_ready() {
        let mut s = ImageShelf::new();
        let lk = ImageKey::new(ImageKind::Logo, "t");
        let urls = url_list("inst");
        s.want(ImageKind::Logo, "t", &urls, Priority::Visible);
        let _ = s.end_frame(true);
        s.failed(&lk);
        s.set_search_ready(true);
        s.note_missing(ImageKind::Logo, "t", &urls);
        s.set_tmdb(lk.clone(), Some("tmdb".to_string()));
        s.clear();
        assert!(s.missing.is_empty());
        assert!(s.tmdb.is_empty());
        assert!(s.instance_failed.is_empty());
        assert!(s.download_from_tmdb.is_empty());
        // search_ready stays: with search possible and no result yet a missing picture waits.
        s.note_missing(ImageKind::Logo, "t", &[]);
        let _ = s.end_frame(true);
        assert!(!s.had_gap());
        assert_eq!(s.take_missing(), vec![lk.clone()]);
        s.set_search_ready(false);
        assert!(s.cannot_come(ImageKind::Logo, "t", &[]));
        // The previously failed key is loadable again after clear.
        s.want(ImageKind::Logo, "t", &urls, Priority::Visible);
        assert_eq!(job_ids(&s.end_frame(true)), vec!["t".to_string()]);
    }

    #[test]
    fn w_order_featured_visible_near_side() {
        let mut s = ImageShelf::new();
        want(&mut s, "side1", "u", Priority::Side);
        want(&mut s, "near1", "u", Priority::Near);
        want(&mut s, "vis1", "u", Priority::Visible);
        want(&mut s, "feat1", "u", Priority::Featured);
        want(&mut s, "near2", "u", Priority::Near);
        want(&mut s, "side2", "u", Priority::Side);
        let jobs = s.end_frame(true);
        assert_eq!(
            job_ids(&jobs),
            vec![
                "feat1".to_string(),
                "vis1".to_string(),
                "near1".to_string(),
                "near2".to_string(),
                "side1".to_string(),
                "side2".to_string(),
            ]
        );
    }

    #[test]
    fn x_near_and_side_cap_reserves_three_places() {
        let mut s = ImageShelf::with_limits(MAX_IMAGE_BYTES, 10);
        for i in 0..5 {
            want(&mut s, &format!("near{i}"), "u", Priority::Near);
            want(&mut s, &format!("side{i}"), "u", Priority::Side);
        }
        let jobs = s.end_frame(true);
        assert_eq!(
            job_ids(&jobs),
            vec![
                "near0".to_string(),
                "near1".to_string(),
                "near2".to_string(),
                "near3".to_string(),
                "near4".to_string(),
                "side0".to_string(),
                "side1".to_string(),
            ]
        );
        assert_eq!(s.in_flight(), 7);

        // Visible pictures use the three places left free.
        for i in 0..5 {
            want(&mut s, &format!("near{i}"), "u", Priority::Near);
            want(&mut s, &format!("side{i}"), "u", Priority::Side);
        }
        for i in 0..3 {
            want(&mut s, &format!("vis{i}"), "u", Priority::Visible);
        }
        let jobs = s.end_frame(true);
        assert_eq!(
            job_ids(&jobs),
            vec!["vis0".to_string(), "vis1".to_string(), "vis2".to_string()]
        );
        assert_eq!(s.in_flight(), 10);

        // A finished near picture frees one reserved place for the next side picture.
        s.arrived(key("near0"), tex());
        for i in 0..5 {
            want(&mut s, &format!("near{i}"), "u", Priority::Near);
            want(&mut s, &format!("side{i}"), "u", Priority::Side);
        }
        for i in 0..3 {
            want(&mut s, &format!("vis{i}"), "u", Priority::Visible);
        }
        let jobs = s.end_frame(true);
        assert_eq!(job_ids(&jobs), vec!["side2".to_string()]);
        assert_eq!(s.in_flight(), 10);
    }

    #[test]
    fn y_visible_and_featured_start_ten() {
        let mut s = ImageShelf::with_limits(MAX_IMAGE_BYTES, 10);
        for i in 0..10 {
            want(&mut s, &format!("vis{i}"), "u", Priority::Visible);
        }
        let jobs = s.end_frame(true);
        assert_eq!(jobs.len(), 10);
        assert_eq!(s.in_flight(), 10);

        let mut s = ImageShelf::with_limits(MAX_IMAGE_BYTES, 10);
        for i in 0..5 {
            want(&mut s, &format!("vis{i}"), "u", Priority::Visible);
            want(&mut s, &format!("feat{i}"), "u", Priority::Featured);
        }
        let jobs = s.end_frame(true);
        assert_eq!(jobs.len(), 10);
        assert_eq!(s.in_flight(), 10);
    }

    #[test]
    fn z_bytes_budget_covers_side() {
        let mut s = ImageShelf::with_limits(2 * POSTER_EST, 10);
        for i in 0..3 {
            want(&mut s, &format!("side{i}"), "u", Priority::Side);
        }
        let jobs = s.end_frame(true);
        assert_eq!(
            job_ids(&jobs),
            vec!["side0".to_string(), "side1".to_string()]
        );
        assert_eq!(s.wanted().len(), 2);
    }

    #[test]
    fn test_posters_are_kept_at_about_twice_the_drawn_size() {
        let (w, h) = ImageKind::Poster.max_size();
        assert_eq!((w, h), (460, 690));
        let expected_ratio = crate::theme::POSTER_W / crate::theme::POSTER_H;
        assert!((w as f32 / h as f32 - expected_ratio).abs() < 0.001);
        assert!(w >= 390);
        assert!(w as f32 <= 2.2 * crate::theme::POSTER_W);
    }
}
