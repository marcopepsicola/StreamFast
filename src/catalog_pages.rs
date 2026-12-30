use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// Paging and retry state of every catalog of the current connection.
///
/// Pure logic: the caller passes the clock. Per catalog it keeps how many titles
/// the server sent so far (duplicates included: it is the next `start`), the ids
/// seen, whether the catalog ended, how many failures happened in a row and when
/// it may be asked again.
#[derive(Default)]
pub struct CatalogPages {
    entries: HashMap<String, CatalogEntry>,
}

#[derive(Default)]
struct CatalogEntry {
    sent: usize,
    ids: HashSet<String>,
    first_arrived: bool,
    ended: bool,
    failures: u32,
    retry_at: Option<Instant>,
}

const RETRY_WAITS: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(10),
    Duration::from_secs(30),
];
const RETRY_LATER: Duration = Duration::from_secs(60);

impl CatalogPages {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets everything: a new connection starts from the first pages.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Where the next request starts: 0 until the first page arrived, then how
    /// many titles the server sent so far (duplicates included).
    pub fn next_start(&self, id: &str) -> usize {
        match self.entries.get(id) {
            Some(entry) if entry.first_arrived => entry.sent,
            _ => 0,
        }
    }

    /// Records a successful answer. `start` is 0 for the first page. The catalog
    /// ends when the answer is empty or brings no id new for that catalog.
    pub fn on_success(&mut self, id: &str, start: usize, ids: &[String], _now: Instant) {
        let entry = self.entries.entry(id.to_string()).or_default();
        let mut any_new = false;
        for item_id in ids {
            if entry.ids.insert(item_id.clone()) {
                any_new = true;
            }
        }
        entry.sent += ids.len();
        if start == 0 {
            entry.first_arrived = true;
        }
        entry.failures = 0;
        entry.retry_at = None;
        if ids.is_empty() || !any_new {
            entry.ended = true;
        }
    }

    /// Records a failed answer: the catalog waits 2 s, then 10 s, then 30 s, then 60 s.
    pub fn on_failure(&mut self, id: &str, now: Instant) {
        let entry = self.entries.entry(id.to_string()).or_default();
        entry.failures += 1;
        let wait = if entry.failures <= 3 {
            RETRY_WAITS[(entry.failures - 1) as usize]
        } else {
            RETRY_LATER
        };
        entry.retry_at = Some(now + wait);
    }

    /// True while the catalog failed and its next attempt is still in the future.
    pub fn is_waiting(&self, id: &str, now: Instant) -> bool {
        self.entries
            .get(id)
            .is_some_and(|entry| entry.failures > 0 && entry.retry_at.is_some_and(|at| now < at))
    }

    /// True when the catalog failed and its next attempt is due.
    pub fn retry_due(&self, id: &str, now: Instant) -> bool {
        self.entries
            .get(id)
            .is_some_and(|entry| entry.failures > 0 && entry.retry_at.is_some_and(|at| now >= at))
    }

    /// When a catalog that failed may be asked again (`None` if it did not fail).
    pub fn retry_at(&self, id: &str) -> Option<Instant> {
        self.entries.get(id).and_then(|entry| {
            if entry.failures > 0 {
                entry.retry_at
            } else {
                None
            }
        })
    }

    pub fn first_arrived(&self, id: &str) -> bool {
        self.entries.get(id).is_some_and(|entry| entry.first_arrived)
    }

    pub fn is_ended(&self, id: &str) -> bool {
        self.entries.get(id).is_some_and(|entry| entry.ended)
    }

    /// True while at least one catalog never ended (first page not arrived,
    /// failed, or still has pages).
    pub fn has_pending(&self, ids: &[String]) -> bool {
        ids.iter().any(|id| !self.is_ended(id))
    }

    /// Catalogs of `ids` (given in manifest order) whose first page arrived,
    /// that did not end and are not waiting after a failure: fewest titles
    /// received first, ties in the given order, at most `n`.
    pub fn next_pages(&self, ids: &[String], n: usize, now: Instant) -> Vec<String> {
        let mut candidates: Vec<(usize, usize, &str)> = Vec::new();
        for (order, id) in ids.iter().enumerate() {
            let Some(entry) = self.entries.get(id) else {
                continue;
            };
            if !entry.first_arrived || entry.ended || self.is_waiting(id, now) {
                continue;
            }
            candidates.push((entry.sent, order, id.as_str()));
        }
        candidates.sort_by_key(|(sent, order, _)| (*sent, *order));
        candidates
            .into_iter()
            .take(n)
            .map(|(_, _, id)| id.to_string())
            .collect()
    }

    /// Moves the next attempt of a failed catalog to `at` (tests move it back).
    #[cfg(test)]
    pub fn set_retry_at(&mut self, id: &str, at: Instant) {
        if let Some(entry) = self.entries.get_mut(id) {
            if entry.failures > 0 {
                entry.retry_at = Some(at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::CatalogPages;
    use std::time::{Duration, Instant};

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn test_next_start_is_zero_until_first_page_then_titles_sent_with_duplicates() {
        let mut pages = CatalogPages::new();
        let t0 = Instant::now();
        assert_eq!(pages.next_start("c"), 0);
        pages.on_success("c", 0, &ids(&["a", "b", "a"]), t0);
        assert_eq!(pages.next_start("c"), 3);
        pages.on_success("c", 3, &ids(&["c", "c"]), t0);
        assert_eq!(pages.next_start("c"), 5);
    }

    #[test]
    fn test_empty_answer_ends_the_catalog() {
        let mut pages = CatalogPages::new();
        let t0 = Instant::now();
        pages.on_success("c", 0, &ids(&["a"]), t0);
        assert!(!pages.is_ended("c"));
        pages.on_success("c", 1, &[], t0);
        assert!(pages.is_ended("c"));
    }

    #[test]
    fn test_answer_with_no_new_id_for_that_catalog_ends_it() {
        let mut pages = CatalogPages::new();
        let t0 = Instant::now();
        pages.on_success("c", 0, &ids(&["a", "b"]), t0);
        // The cached ids of another catalog do not count: only this catalog's ids.
        pages.on_success("other", 0, &ids(&["x"]), t0);
        pages.on_success("c", 2, &ids(&["b", "a"]), t0);
        assert!(pages.is_ended("c"));
        assert!(!pages.is_ended("other"));
    }

    #[test]
    fn test_short_page_is_not_the_end() {
        let mut pages = CatalogPages::new();
        let t0 = Instant::now();
        pages.on_success("c", 0, &ids(&["a"]), t0);
        assert!(!pages.is_ended("c"));
    }

    #[test]
    fn test_failure_waits_double_then_ten_then_thirty_then_sixty_seconds() {
        let mut pages = CatalogPages::new();
        let t0 = Instant::now();
        let expected = [2, 10, 30, 60, 60];
        for (i, secs) in expected.into_iter().enumerate() {
            pages.on_failure("c", t0);
            let due = t0 + Duration::from_secs(secs);
            assert!(pages.is_waiting("c", due - Duration::from_millis(1)), "failure {}", i + 1);
            assert!(!pages.retry_due("c", due - Duration::from_millis(1)));
            assert!(pages.retry_due("c", due), "failure {}", i + 1);
            assert!(!pages.is_waiting("c", due));
        }
    }

    #[test]
    fn test_success_resets_the_failure_wait() {
        let mut pages = CatalogPages::new();
        let t0 = Instant::now();
        pages.on_failure("c", t0);
        pages.on_failure("c", t0);
        pages.on_success("c", 0, &ids(&["a"]), t0);
        assert!(pages.retry_at("c").is_none());
        pages.on_failure("c", t0);
        assert!(pages.is_waiting("c", t0 + Duration::from_millis(500)));
        assert!(pages.retry_due("c", t0 + Duration::from_secs(2)));
    }

    #[test]
    fn test_next_pages_needs_first_page_not_ended_and_not_waiting() {
        let mut pages = CatalogPages::new();
        let t0 = Instant::now();
        // never arrived
        assert!(pages.next_pages(&ids(&["none"]), 4, t0).is_empty());
        // ended
        pages.on_success("ended", 0, &ids(&[]), t0);
        // waiting after a failure
        pages.on_success("waiting", 0, &ids(&["a"]), t0);
        pages.on_failure("waiting", t0);
        // failed first page
        pages.on_failure("failed", t0);
        // ready
        pages.on_success("ready", 0, &ids(&["a", "b"]), t0);
        let out = pages.next_pages(&ids(&["ended", "waiting", "failed", "ready"]), 4, t0);
        assert_eq!(out, vec!["ready".to_string()]);
        // a due retry is no longer waiting
        let due = t0 + Duration::from_secs(2);
        let out = pages.next_pages(&ids(&["waiting", "ready"]), 4, due);
        assert_eq!(out, vec!["waiting".to_string(), "ready".to_string()]);
    }

    #[test]
    fn test_next_pages_fewest_titles_first_ties_in_given_order_at_most_n() {
        let mut pages = CatalogPages::new();
        let t0 = Instant::now();
        for (id, title) in [("a", "t1"), ("b", "t2"), ("c", "t3"), ("d", "t4")] {
            pages.on_success(id, 0, &ids(&[title]), t0);
        }
        pages.on_success("a", 1, &ids(&["a1", "a2"]), t0);
        pages.on_success("d", 1, &ids(&["d1"]), t0);
        // sent: a=3, b=1, c=1, d=2
        let order = ids(&["d", "c", "b", "a"]);
        let out = pages.next_pages(&order, 4, t0);
        assert_eq!(out, ids(&["c", "b", "d", "a"]));
        let out = pages.next_pages(&order, 2, t0);
        assert_eq!(out, ids(&["c", "b"]));
    }

    #[test]
    fn test_clear_forgets_every_catalog() {
        let mut pages = CatalogPages::new();
        let t0 = Instant::now();
        pages.on_success("c", 0, &ids(&["a", "b"]), t0);
        pages.on_failure("d", t0);
        pages.clear();
        assert_eq!(pages.next_start("c"), 0);
        assert!(!pages.first_arrived("c"));
        assert!(!pages.is_ended("c"));
        assert!(pages.retry_at("d").is_none());
        assert!(pages.has_pending(&ids(&["c", "d"])));
    }
}
