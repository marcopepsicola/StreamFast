//! Pure state for asking stream versions ahead of time and preparing one stream.
//! No network, no egui, no threads: time always comes in as `now`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::aiostreams::PrepareOutcome;

// AIOStreams allows 10 version requests per 15 s per address; the rest is left to the user.
pub const LIST_WINDOW: Duration = Duration::from_secs(15);
pub const MAX_LISTS_IN_WINDOW: usize = 4;
pub const MAX_LISTS_AT_ONCE: usize = 2;

// TorBox: every open adds the item to the library; 60 uncached torrents an hour.
pub const OPEN_SETTLE: Duration = Duration::from_millis(1500);
pub const MAX_OPENS_PER_MINUTE: usize = 4;
pub const MAX_OPENS_PER_HOUR: usize = 20;

// The server keeps the resolved link for 60 min.
pub const PREPARED_FOR: Duration = Duration::from_secs(50 * 60);
pub const PAUSE_AFTER_FAILURE: Duration = Duration::from_secs(60);

const OPEN_MINUTE_WINDOW: Duration = Duration::from_secs(60);
const OPEN_HOUR_WINDOW: Duration = Duration::from_secs(3600);
// Retry gap while a list or open is already running.
const RETRY_SOON: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Now,
    At(Instant),
    No,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub item_id: String,
    pub media_type: String,
}

struct OpenInFlight {
    id: u64,
    url: String,
    started_at: Instant,
    cancel: Arc<AtomicBool>,
}

pub struct StreamPrep {
    wanted: Option<Wanted>,
    since: Option<Instant>,
    list_window: Vec<Instant>,
    lists_in_flight: Vec<String>,
    list_paused_until: Option<Instant>,
    opens_minute: Vec<Instant>,
    opens_hour: Vec<Instant>,
    open_in_flight: Option<OpenInFlight>,
    open_paused_until: Option<Instant>,
    prepared: HashMap<String, Instant>,
    next_open_id: u64,
}

impl Default for StreamPrep {
    fn default() -> Self {
        Self {
            wanted: None,
            since: None,
            list_window: Vec::new(),
            lists_in_flight: Vec::new(),
            list_paused_until: None,
            opens_minute: Vec::new(),
            opens_hour: Vec::new(),
            open_in_flight: None,
            open_paused_until: None,
            prepared: HashMap::new(),
            next_open_id: 0,
        }
    }
}

impl StreamPrep {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn want(&mut self, wanted: Option<Wanted>, now: Instant) {
        if self.wanted == wanted {
            return;
        }
        if let Some(open) = &self.open_in_flight {
            open.cancel.store(true, Ordering::Relaxed);
        }
        self.since = wanted.as_ref().map(|_| now);
        self.wanted = wanted;
    }

    pub fn wanted(&self) -> Option<&Wanted> {
        self.wanted.as_ref()
    }

    pub fn list_gate(&self, item_id: &str, now: Instant) -> Gate {
        if self.lists_in_flight.iter().any(|id| id == item_id) {
            return Gate::No;
        }
        if let Some(until) = self.list_paused_until {
            if now < until {
                return Gate::At(until);
            }
        }
        let in_window: Vec<Instant> = self
            .list_window
            .iter()
            .copied()
            .filter(|t| now.checked_duration_since(*t).map_or(false, |d| d < LIST_WINDOW))
            .collect();
        if in_window.len() >= MAX_LISTS_IN_WINDOW {
            let oldest = in_window.iter().min().copied().unwrap_or(now);
            return Gate::At(oldest + LIST_WINDOW);
        }
        if self.lists_in_flight.len() >= MAX_LISTS_AT_ONCE {
            return Gate::At(now + RETRY_SOON);
        }
        Gate::Now
    }

    pub fn list_in_flight(&self, item_id: &str) -> bool {
        self.lists_in_flight.iter().any(|id| id == item_id)
    }

    pub fn list_started(&mut self, item_id: &str, now: Instant) {
        self.prune_lists(now);
        self.list_window.push(now);
        if !self.lists_in_flight.iter().any(|id| id == item_id) {
            self.lists_in_flight.push(item_id.to_string());
        }
    }

    pub fn note_user_list(&mut self, now: Instant) {
        self.prune_lists(now);
        self.list_window.push(now);
    }

    pub fn list_finished(&mut self, item_id: &str, ok: bool, now: Instant) {
        let Some(pos) = self.lists_in_flight.iter().position(|id| id == item_id) else {
            return;
        };
        self.lists_in_flight.remove(pos);
        if !ok {
            self.list_paused_until = Some(now + PAUSE_AFTER_FAILURE);
        }
        self.prune_lists(now);
    }

    pub fn open_gate(&self, url: &str, now: Instant) -> Gate {
        if self.wanted.is_none() {
            return Gate::No;
        }
        if let Some(at) = self.prepared.get(url) {
            if now.checked_duration_since(*at).map_or(false, |d| d < PREPARED_FOR) {
                return Gate::No;
            }
        }
        if let Some(since) = self.since {
            if now.checked_duration_since(since).map_or(false, |d| d < OPEN_SETTLE) {
                return Gate::At(since + OPEN_SETTLE);
            }
        }
        if let Some(until) = self.open_paused_until {
            if now < until {
                return Gate::At(until);
            }
        }
        let mut retry: Option<Instant> = None;
        let minute: Vec<Instant> = self
            .opens_minute
            .iter()
            .copied()
            .filter(|t| now.checked_duration_since(*t).map_or(false, |d| d < OPEN_MINUTE_WINDOW))
            .collect();
        if minute.len() >= MAX_OPENS_PER_MINUTE {
            let oldest = minute.iter().min().copied().unwrap_or(now);
            let at = oldest + OPEN_MINUTE_WINDOW;
            retry = Some(retry.map_or(at, |r| r.max(at)));
        }
        let hour: Vec<Instant> = self
            .opens_hour
            .iter()
            .copied()
            .filter(|t| now.checked_duration_since(*t).map_or(false, |d| d < OPEN_HOUR_WINDOW))
            .collect();
        if hour.len() >= MAX_OPENS_PER_HOUR {
            let oldest = hour.iter().min().copied().unwrap_or(now);
            let at = oldest + OPEN_HOUR_WINDOW;
            retry = Some(retry.map_or(at, |r| r.max(at)));
        }
        if let Some(at) = retry {
            return Gate::At(at);
        }
        if self.open_in_flight.is_some() {
            return Gate::At(now + RETRY_SOON);
        }
        Gate::Now
    }

    pub fn open_started(&mut self, url: &str, now: Instant) -> (u64, Arc<AtomicBool>) {
        self.prune_opens(now);
        self.prune_prepared(now);
        self.opens_minute.push(now);
        self.opens_hour.push(now);
        self.prepared.insert(url.to_string(), now);
        self.next_open_id += 1;
        let id = self.next_open_id;
        let cancel = Arc::new(AtomicBool::new(false));
        self.open_in_flight = Some(OpenInFlight {
            id,
            url: url.to_string(),
            started_at: now,
            cancel: Arc::clone(&cancel),
        });
        (id, cancel)
    }

    pub fn open_finished(&mut self, id: u64, outcome: PrepareOutcome, now: Instant) {
        let Some(open) = self.open_in_flight.as_ref() else {
            return;
        };
        if open.id != id {
            return;
        }
        let open = self.open_in_flight.take().expect("checked above");
        match outcome {
            PrepareOutcome::Cancelled => {
                if self.prepared.get(&open.url) == Some(&open.started_at) {
                    self.prepared.remove(&open.url);
                }
            }
            PrepareOutcome::Failed => {
                self.open_paused_until = Some(now + PAUSE_AFTER_FAILURE);
            }
            PrepareOutcome::NotOurs => {
                remove_one(&mut self.opens_minute, open.started_at);
                remove_one(&mut self.opens_hour, open.started_at);
            }
            PrepareOutcome::Ready => {}
        }
        self.prune_opens(now);
    }

    /// Other account or profile: forgets target, lists in flight, prepared urls;
    /// keeps the limit counters and the pause.
    pub fn reset(&mut self) {
        if let Some(open) = self.open_in_flight.take() {
            open.cancel.store(true, Ordering::Relaxed);
        }
        self.wanted = None;
        self.since = None;
        self.lists_in_flight.clear();
        self.prepared.clear();
    }

    fn prune_lists(&mut self, now: Instant) {
        self.list_window
            .retain(|t| now.checked_duration_since(*t).map_or(true, |d| d < LIST_WINDOW));
    }

    fn prune_opens(&mut self, now: Instant) {
        self.opens_minute
            .retain(|t| now.checked_duration_since(*t).map_or(true, |d| d < OPEN_MINUTE_WINDOW));
        self.opens_hour
            .retain(|t| now.checked_duration_since(*t).map_or(true, |d| d < OPEN_HOUR_WINDOW));
    }

    fn prune_prepared(&mut self, now: Instant) {
        self.prepared
            .retain(|_, at| now.checked_duration_since(*at).map_or(true, |d| d < PREPARED_FOR));
    }
}

fn remove_one(times: &mut Vec<Instant>, at: Instant) {
    if let Some(pos) = times.iter().position(|t| *t == at) {
        times.remove(pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(id: &str) -> Wanted {
        Wanted {
            item_id: id.to_string(),
            media_type: "movie".to_string(),
        }
    }

    #[test]
    fn test_many_sheets_stay_within_four_automatic_lists_in_15s_and_user_requests_count() {
        let t = Instant::now();
        let mut prep = StreamPrep::new();
        for i in 0..4 {
            let id = format!("item{i}");
            let now = t + Duration::from_secs(i);
            assert_eq!(prep.list_gate(&id, now), Gate::Now, "list {i}");
            prep.list_started(&id, now);
            prep.list_finished(&id, true, now);
        }
        assert_eq!(
            prep.list_gate("item9", t + Duration::from_secs(4)),
            Gate::At(t + LIST_WINDOW)
        );
        assert_eq!(
            prep.list_gate("item9", t + LIST_WINDOW),
            Gate::Now
        );

        let mut prep = StreamPrep::new();
        let t = Instant::now();
        prep.note_user_list(t);
        prep.note_user_list(t + Duration::from_millis(100));
        assert_eq!(prep.list_gate("item0", t + Duration::from_millis(200)), Gate::Now);
        prep.list_started("item0", t + Duration::from_millis(200));
        prep.list_finished("item0", true, t + Duration::from_millis(300));
        assert_eq!(prep.list_gate("item1", t + Duration::from_millis(400)), Gate::Now);
        prep.list_started("item1", t + Duration::from_millis(400));
        prep.list_finished("item1", true, t + Duration::from_millis(500));
        assert_eq!(
            prep.list_gate("item2", t + Duration::from_millis(600)),
            Gate::At(t + LIST_WINDOW),
            "two user requests plus two automatic ones fill the window"
        );
    }

    #[test]
    fn test_list_gate_blocks_same_id_and_third_concurrent_request() {
        let t = Instant::now();
        let mut prep = StreamPrep::new();
        prep.list_started("a", t);
        prep.list_started("b", t);
        assert_eq!(prep.list_gate("a", t + Duration::from_millis(1)), Gate::No);
        assert_eq!(
            prep.list_gate("c", t + Duration::from_millis(1)),
            Gate::At(t + Duration::from_millis(1) + RETRY_SOON)
        );
        prep.list_finished("a", true, t + Duration::from_millis(2));
        assert_eq!(prep.list_gate("c", t + Duration::from_millis(3)), Gate::Now);
    }

    #[test]
    fn test_changing_target_cancels_running_open_and_restarts_settle() {
        let t = Instant::now();
        let mut prep = StreamPrep::new();
        prep.want(Some(target("a")), t);
        assert_eq!(prep.open_gate("u1", t), Gate::At(t + OPEN_SETTLE));
        let base = t + OPEN_SETTLE;
        assert_eq!(prep.open_gate("u1", base), Gate::Now);
        let (id, cancel) = prep.open_started("u1", base);
        assert!(!cancel.load(Ordering::Relaxed));

        prep.want(Some(target("a")), base + Duration::from_millis(100));
        assert!(!cancel.load(Ordering::Relaxed), "same target must not cancel");
        prep.open_finished(id, PrepareOutcome::Cancelled, base + Duration::from_millis(150));
        assert_eq!(
            prep.open_gate("u2", base + Duration::from_millis(200)),
            Gate::Now,
            "same target keeps the original settle time"
        );

        let (id, cancel) = prep.open_started("u1", base + Duration::from_millis(300));
        let changed = base + Duration::from_millis(400);
        prep.want(Some(target("b")), changed);
        assert!(cancel.load(Ordering::Relaxed), "new target cancels the running open");
        assert_eq!(
            prep.open_gate("u2", changed),
            Gate::At(changed + OPEN_SETTLE)
        );
        prep.open_finished(id, PrepareOutcome::Cancelled, changed + Duration::from_millis(50));
        assert_eq!(
            prep.open_gate("u2", changed + OPEN_SETTLE - Duration::from_millis(1)),
            Gate::At(changed + OPEN_SETTLE)
        );
        assert_eq!(prep.open_gate("u1", changed + OPEN_SETTLE), Gate::Now);
        assert_eq!(prep.open_gate("u2", changed + OPEN_SETTLE), Gate::Now);
    }

    #[test]
    fn test_per_minute_and_per_hour_limits_hold() {
        let t = Instant::now();
        let base = t + OPEN_SETTLE;
        let mut prep = StreamPrep::new();
        prep.want(Some(target("a")), t);
        for batch in 0..5 {
            let now = base + OPEN_MINUTE_WINDOW * batch;
            for i in 0..4 {
                let url = format!("url-{batch}-{i}");
                assert_eq!(prep.open_gate(&url, now), Gate::Now, "batch {batch} open {i}");
                let (id, _) = prep.open_started(&url, now);
                prep.open_finished(id, PrepareOutcome::Ready, now);
            }
        }
        let last = base + OPEN_MINUTE_WINDOW * 4;
        assert_eq!(
            prep.open_gate("url-late", last + Duration::from_secs(61)),
            Gate::At(base + OPEN_HOUR_WINDOW)
        );
        assert_eq!(
            prep.open_gate("url-late", base + OPEN_HOUR_WINDOW),
            Gate::Now
        );
    }

    #[test]
    fn test_per_minute_limit_alone() {
        let t = Instant::now();
        let base = t + OPEN_SETTLE;
        let mut prep = StreamPrep::new();
        prep.want(Some(target("a")), t);
        for i in 0..4 {
            let url = format!("url-{i}");
            assert_eq!(prep.open_gate(&url, base), Gate::Now);
            let (id, _) = prep.open_started(&url, base);
            prep.open_finished(id, PrepareOutcome::Ready, base);
        }
        assert_eq!(
            prep.open_gate("url-5", base + Duration::from_secs(1)),
            Gate::At(base + OPEN_MINUTE_WINDOW)
        );
        assert_eq!(
            prep.open_gate("url-5", base + OPEN_MINUTE_WINDOW),
            Gate::Now
        );
    }

    #[test]
    fn test_prepared_url_not_repeated_for_fifty_minutes() {
        let t = Instant::now();
        let base = t + OPEN_SETTLE;
        let mut prep = StreamPrep::new();
        prep.want(Some(target("a")), t);
        assert_eq!(prep.open_gate("u1", base), Gate::Now);
        let (id, _) = prep.open_started("u1", base);
        prep.open_finished(id, PrepareOutcome::Ready, base);
        assert_eq!(
            prep.open_gate("u1", base + Duration::from_secs(49 * 60)),
            Gate::No
        );
        assert_eq!(
            prep.open_gate("u1", base + PREPARED_FOR),
            Gate::Now
        );
    }

    #[test]
    fn test_failure_pauses_and_not_ours_does_not() {
        let t = Instant::now();
        let base = t + OPEN_SETTLE;
        let mut prep = StreamPrep::new();
        prep.want(Some(target("a")), t);
        let (id, _) = prep.open_started("u1", base);
        prep.open_finished(id, PrepareOutcome::Failed, base + Duration::from_secs(1));
        assert_eq!(
            prep.open_gate("u1", base + Duration::from_secs(2)),
            Gate::No,
            "failed url stays remembered"
        );
        assert_eq!(
            prep.open_gate("u2", base + Duration::from_secs(2)),
            Gate::At(base + Duration::from_secs(1) + PAUSE_AFTER_FAILURE)
        );
        assert_eq!(
            prep.open_gate("u2", base + Duration::from_secs(1) + PAUSE_AFTER_FAILURE),
            Gate::Now
        );

        let mut prep = StreamPrep::new();
        let t = Instant::now();
        let base = t + OPEN_SETTLE;
        prep.want(Some(target("a")), t);
        for i in 0..4 {
            let url = format!("n-{i}");
            assert_eq!(prep.open_gate(&url, base), Gate::Now, "NotOurs open {i}");
            let (id, _) = prep.open_started(&url, base);
            prep.open_finished(id, PrepareOutcome::NotOurs, base);
        }
        assert_eq!(prep.open_gate("n-0", base + Duration::from_secs(1)), Gate::No);
        assert_eq!(
            prep.open_gate("n-late", base + Duration::from_secs(1)),
            Gate::Now,
            "NotOurs neither pauses nor consumes the limit"
        );
    }

    #[test]
    fn test_reset_keeps_counters_and_ignores_old_open_end() {
        let t = Instant::now();
        let base = t + OPEN_SETTLE;
        let mut prep = StreamPrep::new();
        prep.want(Some(target("a")), t);
        for i in 0..4 {
            let url = format!("old-{i}");
            let (id, _) = prep.open_started(&url, base);
            prep.open_finished(id, PrepareOutcome::Ready, base);
        }
        prep.reset();
        assert!(prep.wanted().is_none());
        prep.want(Some(target("b")), base + Duration::from_secs(1));
        assert_eq!(
            prep.open_gate("new", base + Duration::from_secs(1) + OPEN_SETTLE),
            Gate::At(base + OPEN_MINUTE_WINDOW),
            "old opens still count after reset"
        );
        assert_eq!(
            prep.open_gate("new", base + OPEN_MINUTE_WINDOW),
            Gate::Now
        );

        let mut prep = StreamPrep::new();
        let t = Instant::now();
        let base = t + OPEN_SETTLE;
        prep.want(Some(target("a")), t);
        let (id, flag) = prep.open_started("old", base);
        prep.open_finished(id, PrepareOutcome::Failed, base + Duration::from_secs(1));
        let (_old_id, old_cancel) = prep.open_started("old-x", base + Duration::from_secs(2));
        prep.reset();
        assert!(old_cancel.load(Ordering::Relaxed), "reset cancels the running open");
        prep.want(Some(target("b")), base + Duration::from_secs(3));
        let start = base + Duration::from_secs(3) + OPEN_SETTLE;
        assert!(!flag.load(Ordering::Relaxed));
        assert_eq!(prep.open_gate("new", start), Gate::At(base + Duration::from_secs(1) + PAUSE_AFTER_FAILURE));
        assert_eq!(
            prep.open_gate("new", base + Duration::from_secs(1) + PAUSE_AFTER_FAILURE),
            Gate::Now,
            "pause is kept across reset"
        );

        let mut prep = StreamPrep::new();
        let t = Instant::now();
        let base = t + OPEN_SETTLE;
        prep.want(Some(target("a")), t);
        let (old_id, old_cancel) = prep.open_started("old", base);
        prep.reset();
        assert!(old_cancel.load(Ordering::Relaxed));
        prep.want(Some(target("b")), base + Duration::from_millis(1));
        let start = base + Duration::from_millis(1) + OPEN_SETTLE;
        assert_eq!(prep.open_gate("new", start), Gate::Now);
        let (new_id, _) = prep.open_started("new", start);
        prep.open_finished(old_id, PrepareOutcome::Failed, start + Duration::from_millis(1));
        assert_eq!(
            prep.open_gate("third", start + Duration::from_millis(2)),
            Gate::At(start + Duration::from_millis(2) + RETRY_SOON),
            "late end of the old open must not disturb the new one"
        );
        prep.open_finished(new_id, PrepareOutcome::Ready, start + Duration::from_millis(3));
        assert_eq!(
            prep.open_gate("third", start + Duration::from_millis(4)),
            Gate::Now,
            "old Failed must not have paused the new account"
        );
    }
}
