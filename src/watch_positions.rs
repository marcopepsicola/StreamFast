use std::collections::{BTreeMap, HashMap, HashSet};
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_reports: Vec<f64>,
}

/// Profile id, then title id, to the last saved watch point.
pub type WatchPositions = BTreeMap<String, BTreeMap<String, WatchPoint>>;

const FILE_NAME: &str = "watch_positions.json";
const TMP_NAME: &str = "watch_positions.json.tmp";
const WRITE_RETRIES: usize = 5;
const WRITE_RETRY_DELAY: Duration = Duration::from_millis(50);
const RECENT_REPORTS: usize = 6;
const LOCAL_WINS_TOLERANCE: f64 = 5.0;

struct State {
    points: WatchPositions,
    // Memory only: last points the server gave, per profile.
    server: HashMap<String, HashMap<String, f64>>,
    // Memory only: last positions sent per profile and title, oldest first.
    sent: HashMap<String, HashMap<String, Vec<f64>>>,
    // Live UseGuard counts per profile and title.
    in_use: HashMap<String, HashMap<String, u32>>,
    // Titles with a live SendGuard.
    sending: HashSet<(String, String)>,
    wanted: u64,
    done: u64,
    writing: bool,
}

pub struct UseGuard {
    shared: Arc<Shared>,
    profile: String,
    title: String,
}

pub struct SendGuard {
    shared: Arc<Shared>,
    profile: String,
    title: String,
}

pub enum Claim {
    Send(SendGuard),
    Changed,
    InUse,
}

/// True when this saved point may replace the server's foreground position.
pub fn local_wins(point: &WatchPoint, server: Option<f64>) -> bool {
    match server {
        None => point.server_secs.is_none(),
        Some(v) => {
            point
                .server_secs
                .is_some_and(|s| (v - s).abs() <= LOCAL_WINS_TOLERANCE)
                || point
                    .recent_reports
                    .iter()
                    .any(|&s| (v - s).abs() <= LOCAL_WINS_TOLERANCE)
        }
    }
}

fn is_in_use(state: &State, profile: &str, title: &str) -> bool {
    state
        .in_use
        .get(profile)
        .and_then(|titles| titles.get(title))
        .copied()
        .unwrap_or(0)
        > 0
}

fn sent_for(state: &State, profile: &str, title: &str) -> Vec<f64> {
    state
        .sent
        .get(profile)
        .and_then(|titles| titles.get(title))
        .cloned()
        .unwrap_or_default()
}

impl Drop for UseGuard {
    fn drop(&mut self) {
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut remove_profile = false;
        if let Some(titles) = state.in_use.get_mut(&self.profile) {
            if let Some(count) = titles.get_mut(&self.title) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    titles.remove(&self.title);
                }
            }
            remove_profile = titles.is_empty();
        }
        if remove_profile {
            state.in_use.remove(&self.profile);
        }
    }
}

impl Drop for SendGuard {
    fn drop(&mut self) {
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        state
            .sending
            .remove(&(self.profile.clone(), self.title.clone()));
        self.shared.cond.notify_all();
    }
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
        let mut sent: HashMap<String, HashMap<String, Vec<f64>>> = HashMap::new();
        for (profile, titles) in &points {
            for (title, point) in titles {
                sent.entry(profile.clone())
                    .or_default()
                    .insert(title.clone(), point.recent_reports.clone());
            }
        }
        WatchStore {
            shared: Arc::new(Shared {
                dir,
                state: Mutex::new(State {
                    points,
                    server: HashMap::new(),
                    sent,
                    in_use: HashMap::new(),
                    sending: HashSet::new(),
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
        let recent_reports = sent_for(&state, profile, title);
        let point = WatchPoint {
            position_secs,
            duration_secs: duration,
            server_secs,
            recent_reports,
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
        if let Some(titles) = state.sent.get_mut(profile) {
            titles.remove(title);
            if titles.is_empty() {
                state.sent.remove(profile);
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
        let sent_list = sent_for(&state, profile, title);
        let mut changed = false;
        let mut removed = false;
        let mut drop_profile = false;
        if let Some(titles) = state.points.get_mut(profile) {
            if let Some(entry) = titles.get_mut(title) {
                if (entry.position_secs - position_secs).abs() < 0.001 {
                    titles.remove(title);
                    drop_profile = titles.is_empty();
                    changed = true;
                    removed = true;
                } else {
                    // Title was reopened meanwhile: keep it, remember the server value.
                    let server_changed = entry.server_secs != Some(position_secs);
                    let reports_changed = entry.recent_reports != sent_list;
                    entry.server_secs = Some(position_secs);
                    entry.recent_reports = sent_list;
                    if server_changed || reports_changed {
                        changed = true;
                    }
                }
            }
        }
        if removed {
            if let Some(titles) = state.sent.get_mut(profile) {
                titles.remove(title);
                if titles.is_empty() {
                    state.sent.remove(profile);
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
        let sent_list = sent_for(&state, profile, title);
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
            if entry.recent_reports != sent_list {
                entry.recent_reports = sent_list;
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
        state.sent.clear();
        queue_save(&self.shared, &mut state);
    }

    /// Remembers a position sent to the server; saves nothing by itself.
    pub fn note_sent(&self, profile: &str, title: &str, position_secs: f64) {
        if !position_secs.is_finite() || position_secs < 1.0 {
            return;
        }
        let mut state = self.lock();
        let list = state
            .sent
            .entry(profile.to_string())
            .or_default()
            .entry(title.to_string())
            .or_default();
        list.push(position_secs);
        if list.len() > RECENT_REPORTS {
            let excess = list.len() - RECENT_REPORTS;
            list.drain(..excess);
        }
    }

    /// Marks the title as in use by the player until the guard drops.
    pub fn begin_use(&self, profile: &str, title: &str) -> UseGuard {
        let mut state = self.lock();
        *state
            .in_use
            .entry(profile.to_string())
            .or_default()
            .entry(title.to_string())
            .or_insert(0) += 1;
        UseGuard {
            shared: Arc::clone(&self.shared),
            profile: profile.to_string(),
            title: title.to_string(),
        }
    }

    /// The profile's saved entries whose title is not in use.
    pub fn pending(&self, profile: &str) -> Vec<(String, WatchPoint)> {
        let state = self.lock();
        let mut out = Vec::new();
        if let Some(titles) = state.points.get(profile) {
            for (title, point) in titles {
                if !is_in_use(&state, profile, title) {
                    out.push((title.clone(), point.clone()));
                }
            }
        }
        out
    }

    /// Drops snapshot entries the server says are stale; returns the kept ones.
    pub fn reconcile(
        &self,
        profile: &str,
        snapshot: &[(String, WatchPoint)],
        server: &HashMap<String, f64>,
    ) -> Vec<(String, WatchPoint)> {
        let mut state = self.lock();
        let mut kept = Vec::new();
        let mut changed = false;
        for (title, snap) in snapshot {
            let Some(stored) = state
                .points
                .get(profile)
                .and_then(|titles| titles.get(title))
                .cloned()
            else {
                continue;
            };
            if &stored != snap || is_in_use(&state, profile, title) {
                continue;
            }
            if stored.position_secs < 1.0
                || !local_wins(&stored, server.get(title).copied())
            {
                let mut empty_now = false;
                if let Some(titles) = state.points.get_mut(profile) {
                    titles.remove(title);
                    empty_now = titles.is_empty();
                }
                if empty_now {
                    state.points.remove(profile);
                }
                changed = true;
            } else {
                kept.push((title.clone(), stored));
            }
        }
        if changed {
            queue_save(&self.shared, &mut state);
        }
        kept
    }

    /// Claims the title for a send; waits while another SendGuard lives.
    pub fn begin_send(&self, profile: &str, title: &str, expected: &WatchPoint) -> Claim {
        let mut state = self.lock();
        let key = (profile.to_string(), title.to_string());
        while state.sending.contains(&key) {
            state = self
                .shared
                .cond
                .wait(state)
                .unwrap_or_else(|e| e.into_inner());
        }
        match state.points.get(profile).and_then(|titles| titles.get(title)) {
            Some(entry) if entry == expected => {}
            _ => return Claim::Changed,
        }
        if is_in_use(&state, profile, title) {
            return Claim::InUse;
        }
        state.sending.insert(key);
        Claim::Send(SendGuard {
            shared: Arc::clone(&self.shared),
            profile: profile.to_string(),
            title: title.to_string(),
        })
    }

    pub fn is_sending(&self, profile: &str, title: &str) -> bool {
        let state = self.lock();
        state
            .sending
            .contains(&(profile.to_string(), title.to_string()))
    }

    /// Waits until no SendGuard holds the title; false on timeout.
    pub fn wait_not_sending(&self, profile: &str, title: &str, timeout: Duration) -> bool {
        let mut state = self.lock();
        let key = (profile.to_string(), title.to_string());
        let deadline = Instant::now() + timeout;
        while state.sending.contains(&key) {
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
            if result.timed_out() && state.sending.contains(&key) {
                return false;
            }
        }
        true
    }

    /// Title to saved position for every entry of that profile.
    pub fn local_points(&self, profile: &str) -> HashMap<String, f64> {
        let state = self.lock();
        state
            .points
            .get(profile)
            .map(|titles| {
                titles
                    .iter()
                    .map(|(title, point)| (title.clone(), point.position_secs))
                    .collect()
            })
            .unwrap_or_default()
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
    use std::sync::mpsc;
    use std::thread;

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
                recent_reports: Vec::new(),
            })
        );
        assert_eq!(
            reopened.get("p2", "t1"),
            Some(WatchPoint {
                position_secs: 10.0,
                duration_secs: 0.0,
                server_secs: None,
                recent_reports: Vec::new(),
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
                    recent_reports: Vec::new(),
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

    fn check_point(server_secs: Option<f64>, recent_reports: Vec<f64>) -> WatchPoint {
        WatchPoint {
            position_secs: 100.0,
            duration_secs: 200.0,
            server_secs,
            recent_reports,
        }
    }

    #[test]
    fn test_local_wins_cases() {
        // Both None: true.
        assert!(local_wins(&check_point(None, Vec::new()), None));
        assert!(local_wins(&check_point(None, vec![50.0]), None));
        // Some in the point, None on the server: false.
        assert!(!local_wins(&check_point(Some(100.0), Vec::new()), None));
        // None in the point, Some on the server: false without a recent match.
        assert!(!local_wins(&check_point(None, Vec::new()), Some(100.0)));
        // Within 5.0 s of server_secs, both ways, boundary included.
        let p = check_point(Some(100.0), Vec::new());
        assert!(local_wins(&p, Some(100.0)));
        assert!(local_wins(&p, Some(105.0)));
        assert!(local_wins(&p, Some(95.0)));
        assert!(!local_wins(&p, Some(105.1)));
        assert!(!local_wins(&p, Some(94.9)));
        // Match only through a recent report.
        let p = check_point(None, vec![50.0]);
        assert!(local_wins(&p, Some(55.0)));
        assert!(local_wins(&p, Some(45.0)));
        assert!(!local_wins(&p, Some(55.1)));
        assert!(!local_wins(&p, Some(44.9)));
        // Recent report wins even when server_secs is far away.
        let p = check_point(Some(100.0), vec![200.0, 300.0]);
        assert!(local_wins(&p, Some(302.0)));
        // No match with server_secs or any recent report.
        assert!(!local_wins(&p, Some(400.0)));
    }

    #[test]
    fn test_recent_reports_file_load_save_cap_and_profiles_separate() {
        let old_dir = temp_dir("old_file_no_recent");
        fs::write(
            old_dir.join("watch_positions.json"),
            r#"{"p1":{"t1":{"position_secs":12.0,"duration_secs":100.0,"server_secs":10.0}}}"#,
        )
        .unwrap();
        let old = WatchStore::open(old_dir.clone());
        assert_eq!(
            old.get("p1", "t1").unwrap().recent_reports,
            Vec::<f64>::new()
        );
        let _ = fs::remove_dir_all(&old_dir);

        let dir = temp_dir("recent_reports");
        let store = WatchStore::open(dir.clone());
        let path = dir.join("watch_positions.json");
        store.note_sent("p1", "t1", 0.5);
        store.note_sent("p1", "t1", f64::NAN);
        store.note_sent("p1", "t1", f64::INFINITY);
        for i in 1..=8 {
            store.note_sent("p1", "t1", i as f64 * 10.0);
        }
        // note_sent alone writes nothing, even after flush.
        assert!(store.flush(Duration::from_secs(5)));
        assert!(!path.exists());
        assert!(store.get("p1", "t1").is_none());

        store.note_sent("p2", "t1", 777.0);
        store.record("p1", "t1", 5.0, 100.0);
        let capped = vec![30.0, 40.0, 50.0, 60.0, 70.0, 80.0];
        assert_eq!(store.get("p1", "t1").unwrap().recent_reports, capped);
        store.record("p2", "t1", 6.0, 100.0);
        assert_eq!(store.get("p2", "t1").unwrap().recent_reports, vec![777.0]);
        store.record("p1", "t1", 7.0, 100.0);
        assert_eq!(store.get("p1", "t1").unwrap().recent_reports, capped);
        assert!(store.flush(Duration::from_secs(5)));
        assert!(path.exists());
        let raw: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(raw["p1"]["t1"]["recent_reports"].as_array().unwrap().len(), 6);

        let reopened = WatchStore::open(dir.clone());
        assert_eq!(reopened.get("p1", "t1").unwrap().recent_reports, capped);
        assert_eq!(reopened.get("p2", "t1").unwrap().recent_reports, vec![777.0]);
        // open() fills the memory map, so a later record keeps the list.
        reopened.record("p1", "t1", 8.0, 100.0);
        assert_eq!(reopened.get("p1", "t1").unwrap().recent_reports, capped);
        assert!(reopened.flush(Duration::from_secs(5)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_pending_and_reconcile_rules() {
        let dir = temp_dir("reconcile");
        let initial = serde_json::json!({
            "p1": {
                "changed": {"position_secs": 20.0, "duration_secs": 100.0, "server_secs": null},
                "drop": {"position_secs": 40.0, "duration_secs": 100.0, "server_secs": 10.0},
                "gone": {"position_secs": 30.0, "duration_secs": 100.0, "server_secs": null},
                "inuse": {"position_secs": 60.0, "duration_secs": 100.0, "server_secs": null},
                "keep": {"position_secs": 50.0, "duration_secs": 100.0, "server_secs": null},
                "small": {"position_secs": 0.5, "duration_secs": 100.0, "server_secs": null}
            },
            "p2": {
                "drop": {"position_secs": 40.0, "duration_secs": 100.0, "server_secs": 10.0},
                "keep": {"position_secs": 70.0, "duration_secs": 100.0, "server_secs": null}
            }
        });
        fs::write(
            dir.join("watch_positions.json"),
            serde_json::to_vec(&initial).unwrap(),
        )
        .unwrap();
        let store = WatchStore::open(dir.clone());
        let snapshot = store.pending("p1");
        assert_eq!(snapshot.len(), 6);
        let use_guard = store.begin_use("p1", "inuse");
        let still_pending: Vec<String> = store
            .pending("p1")
            .into_iter()
            .map(|(title, _)| title)
            .collect();
        assert_eq!(still_pending.len(), 5);
        assert!(!still_pending.iter().any(|t| t == "inuse"));

        store.record("p1", "changed", 25.0, 100.0);
        store.remove("p1", "gone");
        let server = HashMap::from([("drop".to_string(), 200.0)]);
        store.set_server_points("p1", server.clone());
        let kept = store.reconcile("p1", &snapshot, &server);
        assert_eq!(
            kept,
            vec![(
                "keep".to_string(),
                WatchPoint {
                    position_secs: 50.0,
                    duration_secs: 100.0,
                    server_secs: None,
                    recent_reports: Vec::new(),
                }
            )]
        );
        assert!(store.get("p1", "keep").is_some());
        assert!(store.get("p1", "drop").is_none());
        assert!(store.get("p1", "small").is_none());
        assert_eq!(store.get("p1", "changed").unwrap().position_secs, 25.0);
        assert!(store.get("p1", "gone").is_none());
        assert_eq!(store.get("p1", "inuse").unwrap().position_secs, 60.0);
        // Another profile with the same title ids is untouched in memory.
        assert_eq!(store.get("p2", "drop").unwrap().position_secs, 40.0);
        assert_eq!(store.get("p2", "drop").unwrap().server_secs, Some(10.0));
        assert_eq!(store.get("p2", "keep").unwrap().position_secs, 70.0);
        let p1_points = store.local_points("p1");
        assert_eq!(p1_points.len(), 3);
        assert_eq!(p1_points.get("keep"), Some(&50.0));
        assert_eq!(p1_points.get("changed"), Some(&25.0));
        assert_eq!(p1_points.get("inuse"), Some(&60.0));
        let p2_points = store.local_points("p2");
        assert_eq!(p2_points.len(), 2);
        assert_eq!(p2_points.get("drop"), Some(&40.0));
        assert_eq!(p2_points.get("keep"), Some(&70.0));

        assert!(store.flush(Duration::from_secs(5)));
        let saved = read_points(&dir);
        let p1_titles: Vec<&str> = saved["p1"].keys().map(String::as_str).collect();
        assert_eq!(p1_titles, vec!["changed", "inuse", "keep"]);
        assert!(!saved["p1"].contains_key("drop"));
        assert!(!saved["p1"].contains_key("small"));
        let p2_titles: Vec<&str> = saved["p2"].keys().map(String::as_str).collect();
        assert_eq!(p2_titles, vec!["drop", "keep"]);
        assert_eq!(saved["p2"]["drop"].position_secs, 40.0);
        assert_eq!(saved["p2"]["drop"].server_secs, Some(10.0));
        assert_eq!(saved["p2"]["keep"].position_secs, 70.0);

        // reconcile left the server memory map alone for the dropped title.
        store.record("p1", "drop", 41.0, 100.0);
        assert_eq!(store.get("p1", "drop").unwrap().server_secs, Some(200.0));
        assert!(store.flush(Duration::from_secs(5)));
        drop(use_guard);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_two_use_guards_count_one_title() {
        let dir = temp_dir("use_guards");
        let store = WatchStore::open(dir.clone());
        store.record("p1", "t1", 10.0, 100.0);
        let first = store.begin_use("p1", "t1");
        let second = store.begin_use("p1", "t1");
        assert!(store.pending("p1").is_empty());
        drop(first);
        assert!(
            store.pending("p1").is_empty(),
            "one guard left must keep the title in use"
        );
        drop(second);
        assert_eq!(store.pending("p1").len(), 1);
        assert!(store.flush(Duration::from_secs(5)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_begin_send_waits_and_reports_changed_send_and_in_use() {
        let dir = temp_dir("begin_send");
        let store = WatchStore::open(dir.clone());
        store.record("p1", "t1", 50.0, 100.0);
        let expected = store.get("p1", "t1").unwrap();

        // A second caller waits for the first; no confirmation means Send.
        let first = match store.begin_send("p1", "t1", &expected) {
            Claim::Send(guard) => guard,
            _ => panic!("expected Send"),
        };
        assert!(store.is_sending("p1", "t1"));
        let store_second = store.clone();
        let expected_second = expected.clone();
        let (ready_tx, ready_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let waiter = thread::spawn(move || {
            ready_tx.send(()).unwrap();
            let claim = store_second.begin_send("p1", "t1", &expected_second);
            done_tx.send(claim).unwrap();
        });
        ready_rx.recv().unwrap();
        thread::yield_now();
        assert!(done_rx.try_recv().is_err(), "second caller returned early");
        drop(first);
        let claim = done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("second caller returned after the drop");
        let second = match claim {
            Claim::Send(guard) => guard,
            _ => panic!("expected Send when the first did not confirm"),
        };
        assert!(store.is_sending("p1", "t1"));
        drop(second);
        assert!(!store.is_sending("p1", "t1"));
        waiter.join().unwrap();

        // Confirmation removes the entry, so the waiting caller gets Changed.
        let first = match store.begin_send("p1", "t1", &expected) {
            Claim::Send(guard) => guard,
            _ => panic!("expected Send"),
        };
        let store_second = store.clone();
        let expected_second = expected.clone();
        let (ready_tx, ready_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let waiter = thread::spawn(move || {
            ready_tx.send(()).unwrap();
            let claim = store_second.begin_send("p1", "t1", &expected_second);
            done_tx.send(claim).unwrap();
        });
        ready_rx.recv().unwrap();
        thread::yield_now();
        assert!(done_rx.try_recv().is_err(), "second caller returned early");
        store.confirm_stopped("p1", "t1", 50.0);
        drop(first);
        match done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("second caller returned after the drop")
        {
            Claim::Changed => {}
            _ => panic!("expected Changed after confirmation"),
        }
        waiter.join().unwrap();

        // A title in use cannot be claimed for sending.
        store.record("p1", "t2", 30.0, 100.0);
        let expected_t2 = store.get("p1", "t2").unwrap();
        let use_guard = store.begin_use("p1", "t2");
        assert!(matches!(
            store.begin_send("p1", "t2", &expected_t2),
            Claim::InUse
        ));
        drop(use_guard);
        assert!(store.flush(Duration::from_secs(5)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_wait_not_sending_drop_and_timeout() {
        let dir = temp_dir("wait_not_sending");
        let store = WatchStore::open(dir.clone());
        store.record("p1", "t1", 50.0, 100.0);
        let expected = store.get("p1", "t1").unwrap();
        let guard = match store.begin_send("p1", "t1", &expected) {
            Claim::Send(guard) => guard,
            _ => panic!("expected Send"),
        };
        assert!(store.is_sending("p1", "t1"));
        assert!(!store.wait_not_sending(
            "p1",
            "t1",
            Duration::from_millis(50)
        ));
        assert!(store.is_sending("p1", "t1"));

        let store_second = store.clone();
        let (ready_tx, ready_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let waiter = thread::spawn(move || {
            ready_tx.send(()).unwrap();
            let started = Instant::now();
            let ok = store_second.wait_not_sending("p1", "t1", Duration::from_secs(10));
            done_tx.send((ok, started.elapsed())).unwrap();
        });
        ready_rx.recv().unwrap();
        thread::yield_now();
        assert!(done_rx.try_recv().is_err(), "wait returned before the drop");
        drop(guard);
        let (ok, elapsed) = done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("wait returned at the drop");
        assert!(ok);
        assert!(
            elapsed < Duration::from_secs(2),
            "returned by timeout instead of the drop: {elapsed:?}"
        );
        waiter.join().unwrap();
        assert!(store.wait_not_sending(
            "p1",
            "t1",
            Duration::from_millis(10)
        ));
        assert!(store.flush(Duration::from_secs(5)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_flush_returns_true_with_guards_dropped_meanwhile() {
        let dir = temp_dir("flush_guards");
        let store = WatchStore::open(dir.clone());
        for i in 0..20 {
            store.record("p1", "t1", 10.0 + i as f64, 100.0);
            let expected = store.get("p1", "t1").unwrap();
            let send_guard = match store.begin_send("p1", "t1", &expected) {
                Claim::Send(guard) => guard,
                _ => panic!("expected Send at iteration {i}"),
            };
            let use_guard = store.begin_use("p2", "other");
            let dropper = thread::spawn(move || {
                thread::yield_now();
                drop(send_guard);
                drop(use_guard);
            });
            assert!(store.flush(Duration::from_secs(5)), "flush failed at {i}");
            dropper.join().unwrap();
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
