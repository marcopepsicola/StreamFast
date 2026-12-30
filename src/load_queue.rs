use std::collections::{HashSet, VecDeque};

/// Decides what to load next, never more than `limit` things at a time.
pub struct LoadQueue<T> {
    waiting: VecDeque<T>,
    open: HashSet<T>,
    finished: HashSet<T>,
    limit: usize,
}

impl<T: Clone + Eq + std::hash::Hash> LoadQueue<T> {
    pub fn new(limit: usize) -> Self {
        Self {
            waiting: VecDeque::new(),
            open: HashSet::new(),
            finished: HashSet::new(),
            limit,
        }
    }

    /// Puts `item` at the end of the waiting list. False, and no change, when it is already waiting, open or finished.
    pub fn request(&mut self, item: T) -> bool {
        if self.waiting.contains(&item) || self.open.contains(&item) || self.finished.contains(&item) {
            return false;
        }
        self.waiting.push_back(item);
        true
    }

    /// Takes the first waiting item and opens it, or None when nothing waits or `limit` items are open.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Option<T> {
        if self.open.len() >= self.limit {
            return None;
        }
        let item = self.waiting.pop_front()?;
        self.open.insert(item.clone());
        Some(item)
    }

    /// The answer arrived, good or bad: frees the place. The item stays "finished", so `request` refuses it.
    /// No effect on an item that is not open.
    pub fn finish(&mut self, item: &T) {
        if self.open.remove(item) {
            self.finished.insert(item.clone());
        }
    }

    /// Makes a waiting or finished item requestable again. An open item keeps its place until `finish`: no effect.
    pub fn forget(&mut self, item: &T) {
        if self.open.contains(item) {
            return;
        }
        self.waiting.retain(|waiting| waiting != item);
        self.finished.remove(item);
    }

    /// Drops the waiting items for which `keep` is false: they can be requested again. Open and finished ones stay.
    pub fn keep_waiting(&mut self, mut keep: impl FnMut(&T) -> bool) {
        self.waiting.retain(|item| keep(item));
    }

    /// True while `item` is open.
    pub fn is_open(&self, item: &T) -> bool {
        self.open.contains(item)
    }

    /// True while `item` waits for a free place.
    pub fn is_waiting(&self, item: &T) -> bool {
        self.waiting.contains(item)
    }

    /// Forgets everything, open items included (new connection: the old answers no longer count).
    pub fn clear(&mut self) {
        self.waiting.clear();
        self.open.clear();
        self.finished.clear();
    }

    /// True while something waits or is open.
    pub fn is_busy(&self) -> bool {
        !self.waiting.is_empty() || !self.open.is_empty()
    }

    /// How many items are open now.
    pub fn open_count(&self) -> usize {
        self.open.len()
    }
}

#[cfg(test)]
mod tests {
    use super::LoadQueue;

    #[test]
    fn test_limit_and_finish_frees_one_place() {
        let mut queue = LoadQueue::new(2);
        assert!(queue.request("a"));
        assert!(queue.request("b"));
        assert!(queue.request("c"));

        assert_eq!(queue.next(), Some("a"));
        assert_eq!(queue.next(), Some("b"));
        assert_eq!(queue.next(), None);
        assert_eq!(queue.open_count(), 2);

        queue.finish(&"a");
        assert_eq!(queue.open_count(), 1);
        assert_eq!(queue.next(), Some("c"));
        assert_eq!(queue.open_count(), 2);
        assert_eq!(queue.next(), None);
    }

    #[test]
    fn test_request_order() {
        let mut queue = LoadQueue::new(3);
        assert!(queue.request("a"));
        assert!(queue.request("b"));
        assert!(queue.request("c"));

        assert_eq!(queue.next(), Some("a"));
        assert_eq!(queue.next(), Some("b"));
        assert_eq!(queue.next(), Some("c"));
    }

    #[test]
    fn test_duplicate_refused_for_waiting_open_finished() {
        let mut queue = LoadQueue::new(2);
        assert!(queue.request("waiting"));
        assert!(!queue.request("waiting"));
        assert!(queue.request("other"));

        assert_eq!(queue.next(), Some("waiting"));
        assert!(!queue.request("waiting"));
        queue.finish(&"waiting");
        assert!(!queue.request("waiting"));

        assert_eq!(queue.next(), Some("other"));
        assert_eq!(queue.next(), None);
        assert_eq!(queue.open_count(), 1);
    }

    #[test]
    fn test_finish_non_open_frees_no_place() {
        let mut queue = LoadQueue::new(1);
        assert!(queue.request("a"));
        assert_eq!(queue.next(), Some("a"));
        queue.finish(&"a");

        assert!(queue.request("b"));
        assert!(queue.request("c"));
        assert_eq!(queue.next(), Some("b"));

        queue.finish(&"unknown");
        queue.finish(&"a");
        queue.finish(&"c");
        assert_eq!(queue.open_count(), 1);
        assert_eq!(queue.next(), None);

        queue.finish(&"b");
        assert_eq!(queue.next(), Some("c"));
        assert_eq!(queue.next(), None);
    }

    #[test]
    fn test_forget_makes_waiting_and_finished_requestable_but_not_open() {
        let mut queue = LoadQueue::new(2);

        assert!(queue.request("done"));
        assert_eq!(queue.next(), Some("done"));
        queue.finish(&"done");
        assert!(!queue.request("done"));
        queue.forget(&"done");
        assert!(queue.request("done"));

        assert!(!queue.request("done"));
        queue.forget(&"done");
        assert!(queue.request("done"));

        assert!(queue.request("open"));
        assert_eq!(queue.next(), Some("done"));
        assert_eq!(queue.next(), Some("open"));
        queue.forget(&"open");
        assert!(!queue.request("open"));
        assert_eq!(queue.open_count(), 2);
        assert_eq!(queue.next(), None);
    }

    #[test]
    fn test_keep_waiting_drops_only_waiting_in_order() {
        let mut queue = LoadQueue::new(2);
        assert!(queue.request("a"));
        assert!(queue.request("b"));
        assert!(queue.request("c"));
        assert!(queue.request("d"));
        assert_eq!(queue.next(), Some("a"));
        queue.finish(&"a");
        assert_eq!(queue.next(), Some("b"));
        assert!(queue.request("e"));

        queue.keep_waiting(|item| *item == "c" || *item == "e");
        assert_eq!(queue.open_count(), 1);
        assert!(!queue.request("a"));
        assert!(!queue.request("b"));

        queue.finish(&"b");
        assert_eq!(queue.next(), Some("c"));
        queue.finish(&"c");
        assert_eq!(queue.next(), Some("e"));
        queue.finish(&"e");
        assert_eq!(queue.next(), None);
        assert!(queue.request("d"));
        assert_eq!(queue.next(), Some("d"));
    }

    #[test]
    fn test_clear_empties_and_ignores_late_finish() {
        let mut queue = LoadQueue::new(2);
        assert!(queue.request("finished"));
        assert_eq!(queue.next(), Some("finished"));
        queue.finish(&"finished");
        assert!(queue.request("open_again"));
        assert_eq!(queue.next(), Some("open_again"));
        assert!(queue.request("late_open"));
        assert_eq!(queue.next(), Some("late_open"));
        assert!(queue.request("waiting"));

        queue.clear();
        assert_eq!(queue.open_count(), 0);
        assert!(!queue.is_busy());
        assert_eq!(queue.next(), None);

        queue.finish(&"late_open");
        assert_eq!(queue.open_count(), 0);
        assert!(queue.request("finished"));
        assert!(queue.request("open_again"));
        assert!(queue.request("late_open"));
        assert!(queue.request("waiting"));

        assert_eq!(queue.next(), Some("finished"));
        assert_eq!(queue.next(), Some("open_again"));
        assert_eq!(queue.next(), None);
        queue.finish(&"finished");
        assert_eq!(queue.next(), Some("late_open"));
        assert_eq!(queue.next(), None);
        queue.finish(&"open_again");
        assert_eq!(queue.next(), Some("waiting"));
    }

    #[test]
    fn test_is_busy() {
        let mut queue = LoadQueue::new(2);
        assert!(!queue.is_busy());

        assert!(queue.request("a"));
        assert!(queue.is_busy());
        assert_eq!(queue.next(), Some("a"));
        assert!(queue.is_busy());

        assert!(queue.request("b"));
        queue.finish(&"a");
        assert!(queue.is_busy());
        assert_eq!(queue.next(), Some("b"));
        queue.finish(&"b");
        assert!(!queue.is_busy());
    }
}
