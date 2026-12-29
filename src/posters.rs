use std::collections::{HashMap, HashSet};

use eframe::egui::TextureHandle;

use crate::load_queue::LoadQueue;

/// How many poster downloads may run at the same time (whole app).
pub const MAX_OPEN_POSTERS: usize = 6;
/// How many poster textures stay in memory at once.
pub const MAX_POSTERS: usize = 400;

/// Decides which posters are downloaded and which stay in memory.
///
/// Once per frame, cards call `want` while drawing; after drawing, `end_frame` returns the downloads to start;
/// when a download ends, the app calls `arrived` or `failed`. No network and no threads here.
pub struct PosterShelf {
    textures: HashMap<String, TextureHandle>,
    queue: LoadQueue<String>,
    /// Downloads really running, including those of an old connection still finishing.
    in_flight: usize,
    max_posters: usize,
    max_open: usize,
    /// (id, url) asked for in the frame being drawn.
    visible: Vec<(String, String)>,
    near: Vec<(String, String)>,
    /// (id, url) of the last finished frame: visible ones first.
    wanted: Vec<(String, String)>,
    last_used: HashMap<String, u64>,
    frame: u64,
}

impl PosterShelf {
    /// A shelf with `MAX_POSTERS` textures and `MAX_OPEN_POSTERS` simultaneous downloads.
    pub fn new() -> Self {
        Self::with_limits(MAX_POSTERS, MAX_OPEN_POSTERS)
    }

    pub fn with_limits(max_posters: usize, max_open: usize) -> Self {
        Self {
            textures: HashMap::new(),
            queue: LoadQueue::new(max_open),
            in_flight: 0,
            max_posters,
            max_open,
            visible: Vec::new(),
            near: Vec::new(),
            wanted: Vec::new(),
            last_used: HashMap::new(),
            frame: 0,
        }
    }

    pub fn get(&self, id: &str) -> Option<&TextureHandle> {
        self.textures.get(id)
    }

    pub fn len(&self) -> usize {
        self.textures.len()
    }

    pub fn is_empty(&self) -> bool {
        self.textures.is_empty()
    }

    /// Records a card's poster for this frame. No url: nothing to load.
    pub fn want(&mut self, id: &str, url: Option<&str>, visible: bool) {
        let Some(url) = url else { return };
        let entry = (id.to_string(), url.to_string());
        if visible {
            self.visible.push(entry);
        } else {
            self.near.push(entry);
        }
    }

    /// Finishes the frame and returns the `(id, url)` downloads to start now.
    ///
    /// The waiting list is rebuilt every frame: a card that scrolled away loses its turn, and visible posters
    /// always go first.
    pub fn end_frame(&mut self, can_load: bool) -> Vec<(String, String)> {
        self.frame += 1;
        let frame = self.frame;
        self.wanted.clear();
        let mut seen: HashSet<String> = HashSet::new();
        for (id, url) in &self.visible {
            if seen.insert(id.clone()) {
                self.wanted.push((id.clone(), url.clone()));
            }
        }
        for (id, url) in &self.near {
            if self.wanted.len() >= self.max_posters {
                break;
            }
            if seen.insert(id.clone()) {
                self.wanted.push((id.clone(), url.clone()));
            }
        }
        for (id, _) in &self.wanted {
            if self.textures.contains_key(id) {
                self.last_used.insert(id.clone(), frame);
            }
        }
        self.evict();
        self.queue.keep_waiting(|_| false);
        let mut out = Vec::new();
        if can_load {
            for (id, _) in &self.wanted {
                self.queue.request(id.clone());
            }
            while self.in_flight < self.max_open {
                let Some(id) = self.queue.next() else {
                    break;
                };
                self.in_flight += 1;
                let url = self
                    .wanted
                    .iter()
                    .find(|(want_id, _)| *want_id == id)
                    .map(|(_, url)| url.clone())
                    .unwrap_or_default();
                out.push((id, url));
            }
        }
        self.visible.clear();
        self.near.clear();
        out
    }

    /// `(id, url)` of the last finished frame, visible ones first.
    pub fn wanted(&self) -> &[(String, String)] {
        &self.wanted
    }

    pub fn arrived(&mut self, id: String, texture: TextureHandle) {
        self.in_flight = self.in_flight.saturating_sub(1);
        self.queue.finish(&id);
        self.last_used.insert(id.clone(), self.frame);
        self.textures.insert(id, texture);
        self.evict();
    }

    pub fn failed(&mut self, id: &str) {
        self.in_flight = self.in_flight.saturating_sub(1);
        self.queue.finish(&id.to_string());
    }

    /// One download of the old connection ended: frees a slot without touching the queue.
    pub fn ended_for_old_connection(&mut self) {
        self.in_flight = self.in_flight.saturating_sub(1);
    }

    pub fn in_flight(&self) -> usize {
        self.in_flight
    }

    /// New connection: drops everything from the old one. `in_flight` stays because the old threads are still
    /// downloading, and the cap is for the whole app.
    pub fn clear(&mut self) {
        self.textures.clear();
        self.queue.clear();
        self.wanted.clear();
        self.visible.clear();
        self.near.clear();
        self.last_used.clear();
    }

    /// Removes the least recently used textures not in `wanted` while over `max_posters`.
    fn evict(&mut self) {
        if self.textures.len() <= self.max_posters {
            return;
        }
        let wanted: HashSet<String> = self.wanted.iter().map(|(id, _)| id.clone()).collect();
        while self.textures.len() > self.max_posters {
            let victim = self
                .textures
                .keys()
                .filter(|id| !wanted.contains(*id))
                .min_by(|a, b| {
                    let la = self.last_used.get(*a).copied().unwrap_or(0);
                    let lb = self.last_used.get(*b).copied().unwrap_or(0);
                    la.cmp(&lb).then_with(|| a.cmp(b))
                })
                .cloned();
            let Some(id) = victim else { break };
            self.textures.remove(&id);
            self.last_used.remove(&id);
            self.queue.forget(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;

    fn tex() -> TextureHandle {
        egui::Context::default().load_texture(
            "t",
            egui::ColorImage::new([1, 1], egui::Color32::WHITE),
            egui::TextureOptions::LINEAR,
        )
    }

    fn ids(jobs: &[(String, String)]) -> Vec<String> {
        jobs.iter().map(|(id, _)| id.clone()).collect()
    }

    #[test]
    fn a_twenty_wanted_respects_open_cap() {
        let mut s = PosterShelf::new();
        for i in 0..20 {
            s.want(&format!("id{i}"), Some("u"), false);
        }
        assert_eq!(s.end_frame(true).len(), 6);
        for i in 0..20 {
            s.want(&format!("id{i}"), Some("u"), false);
        }
        assert_eq!(s.end_frame(true).len(), 0);
        s.arrived("id0".to_string(), tex());
        s.failed("id1");
        for i in 0..20 {
            s.want(&format!("id{i}"), Some("u"), false);
        }
        let jobs = s.end_frame(true);
        assert_eq!(ids(&jobs), vec!["id6".to_string(), "id7".to_string()]);
        assert_eq!(s.in_flight(), 6);
    }

    #[test]
    fn b_visible_before_near_and_dedup() {
        let mut s = PosterShelf::new();
        s.want("near1", Some("un"), false);
        s.want("vis1", Some("uv"), true);
        s.want("vis1", Some("uv"), true);
        s.want("near1", Some("un"), false);
        s.want("vis2", Some("uv"), true);
        let jobs = s.end_frame(true);
        assert_eq!(
            s.wanted(),
            &[
                ("vis1".to_string(), "uv".to_string()),
                ("vis2".to_string(), "uv".to_string()),
                ("near1".to_string(), "un".to_string()),
            ]
        );
        assert_eq!(
            ids(&jobs),
            vec!["vis1".to_string(), "vis2".to_string(), "near1".to_string()]
        );
    }

    #[test]
    fn c_unwanted_waiting_drops_and_returns_when_wanted_again() {
        let mut s = PosterShelf::with_limits(10, 1);
        s.want("a", Some("u"), true);
        s.want("b", Some("u"), true);
        assert_eq!(ids(&s.end_frame(true)), vec!["a".to_string()]);
        s.arrived("a".to_string(), tex());
        s.want("a", Some("u"), true);
        assert_eq!(s.end_frame(true).len(), 0);
        s.want("b", Some("u"), true);
        assert_eq!(ids(&s.end_frame(true)), vec!["b".to_string()]);
    }

    #[test]
    fn d_failed_not_asked_until_clear() {
        let mut s = PosterShelf::new();
        s.want("a", Some("u"), true);
        assert_eq!(ids(&s.end_frame(true)), vec!["a".to_string()]);
        s.failed("a");
        for _ in 0..2 {
            s.want("a", Some("u"), true);
            assert_eq!(s.end_frame(true).len(), 0);
        }
        s.clear();
        s.want("a", Some("u"), true);
        assert_eq!(ids(&s.end_frame(true)), vec!["a".to_string()]);
    }

    #[test]
    fn e_cap_evicts_least_recently_wanted_keeps_wanted() {
        let mut s = PosterShelf::with_limits(3, 6);
        for id in ["a", "b", "c"] {
            s.want(id, Some("u"), true);
        }
        for id in ids(&s.end_frame(true)) {
            s.arrived(id, tex());
        }
        assert_eq!(s.len(), 3);

        // Tie on last_used (all frame 1): lowest id goes first.
        s.want("d", Some("u"), true);
        assert_eq!(ids(&s.end_frame(true)), vec!["d".to_string()]);
        s.arrived("d".to_string(), tex());
        assert_eq!(s.len(), 3);
        assert!(s.get("a").is_none());
        for id in ["b", "c", "d"] {
            assert!(s.get(id).is_some(), "{id} should stay");
        }

        // b and c tie again at frame 1; b is evicted.
        s.want("e", Some("u"), true);
        assert_eq!(ids(&s.end_frame(true)), vec!["e".to_string()]);
        s.arrived("e".to_string(), tex());
        assert_eq!(s.len(), 3);
        assert!(s.get("b").is_none());
        for id in ["c", "d", "e"] {
            assert!(s.get(id).is_some(), "{id} should stay");
        }

        // c is wanted even though d was used later; d is evicted and c stays.
        s.want("c", Some("u"), true);
        s.want("f", Some("u"), true);
        assert_eq!(ids(&s.end_frame(true)), vec!["f".to_string()]);
        s.arrived("f".to_string(), tex());
        assert_eq!(s.len(), 3);
        assert!(s.get("d").is_none());
        for id in ["c", "e", "f"] {
            assert!(s.get(id).is_some(), "{id} should stay");
        }
    }

    #[test]
    fn f_evicted_wanted_again_is_returned() {
        let mut s = PosterShelf::with_limits(1, 2);
        s.want("a", Some("u"), true);
        assert_eq!(ids(&s.end_frame(true)), vec!["a".to_string()]);
        s.arrived("a".to_string(), tex());

        s.want("b", Some("u"), true);
        assert_eq!(ids(&s.end_frame(true)), vec!["b".to_string()]);
        s.arrived("b".to_string(), tex());
        assert_eq!(s.len(), 1);
        assert!(s.get("a").is_none());

        s.want("a", Some("u"), true);
        assert_eq!(ids(&s.end_frame(true)), vec!["a".to_string()]);
    }

    #[test]
    fn g_visible_over_cap_all_stay_and_no_near() {
        let mut s = PosterShelf::with_limits(2, 6);
        for id in ["v1", "v2", "v3", "v4"] {
            s.want(id, Some("u"), true);
        }
        s.want("n1", Some("u"), false);
        let jobs = s.end_frame(true);
        assert_eq!(ids(&jobs), vec!["v1", "v2", "v3", "v4"]);
        assert_eq!(s.wanted().len(), 4);
        assert!(s.wanted().iter().all(|(id, _)| id != "n1"));
        for id in ids(&jobs) {
            s.arrived(id, tex());
        }
        assert_eq!(s.len(), 4);
        for _ in 0..3 {
            for id in ["v1", "v2", "v3", "v4"] {
                s.want(id, Some("u"), true);
            }
            s.want("n1", Some("u"), false);
            assert_eq!(s.end_frame(true).len(), 0);
            assert_eq!(s.len(), 4);
            for id in ["v1", "v2", "v3", "v4"] {
                assert!(s.get(id).is_some(), "{id} should stay");
            }
        }
    }

    #[test]
    fn h_near_over_cap_settles() {
        let mut s = PosterShelf::with_limits(2, 6);
        let all = ["n1", "n2", "n3", "n4", "n5"];
        for id in all {
            s.want(id, Some("u"), false);
        }
        let jobs = s.end_frame(true);
        assert_eq!(s.wanted().len(), 2);
        assert_eq!(ids(&jobs), vec!["n1", "n2"]);
        for id in ids(&jobs) {
            s.arrived(id, tex());
        }
        for _ in 0..3 {
            for id in all {
                s.want(id, Some("u"), false);
            }
            assert_eq!(s.end_frame(true).len(), 0);
            assert_eq!(s.wanted().len(), 2);
            assert_eq!(s.len(), 2);
        }
    }

    #[test]
    fn i_clear_keeps_in_flight_until_old_connections_end() {
        let mut s = PosterShelf::new();
        for i in 0..6 {
            s.want(&format!("id{i}"), Some("u"), true);
        }
        assert_eq!(s.end_frame(true).len(), 6);
        assert_eq!(s.in_flight(), 6);
        s.clear();
        assert_eq!(s.in_flight(), 6);
        assert!(s.is_empty());

        for step in 0..6 {
            assert_eq!(s.in_flight(), 6);
            s.ended_for_old_connection();
            assert_eq!(s.in_flight(), 5);
            for i in 0..6 {
                s.want(&format!("id{i}"), Some("u"), true);
            }
            let jobs = s.end_frame(true);
            assert_eq!(jobs.len(), 1);
            assert_eq!(jobs[0].0, format!("id{step}"));
            assert_eq!(s.in_flight(), 6);
        }
    }

    #[test]
    fn j_cannot_load_defers_to_next_frame() {
        let mut s = PosterShelf::new();
        s.want("a", Some("u"), true);
        s.want("b", Some("u"), true);
        assert_eq!(s.end_frame(false).len(), 0);
        assert_eq!(s.wanted().len(), 2);
        s.want("a", Some("u"), true);
        s.want("b", Some("u"), true);
        assert_eq!(ids(&s.end_frame(true)), vec!["a".to_string(), "b".to_string()]);
    }
}
