//! Memory of TMDB's dates and people for the poster labels: what must be asked,
//! what is known, and the file on disk. No network, threads or clock: the time
//! always comes in as a parameter.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::cache;
use crate::saved_home::contains_secret;
use crate::tmdb_search::{
    valid_imdb_id, valid_tmdb_id, FactsAnswer, FactsOutcome, FactsQuery, TitleDates,
};

pub const SERIES_FRESH_SECS: u64 = 86_400;
pub const FILM_FRESH_SECS: u64 = 30 * 86_400;
pub const MAX_OPEN_FACTS: usize = 2;
pub const FAILED_RETRY: Duration = Duration::from_secs(10 * 60);
pub const MAX_KEPT: usize = 3000;

const FILE_NAME: &str = "tmdb-labels.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleRef {
    pub series: bool,
    pub tmdb_id: Option<String>,
    pub imdb_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TitleEntry {
    pub at: u64,
    pub dates: TitleDates,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct IdEntry {
    pub at: u64,
    pub tmdb_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LabelFacts {
    #[serde(default)]
    pub(crate) titles: BTreeMap<String, TitleEntry>,
    #[serde(default)]
    pub(crate) ids: BTreeMap<String, IdEntry>,
    /// Open queries; their threads still run after `forget`.
    #[serde(skip)]
    open: HashSet<FactsQuery>,
    /// Queries that failed, with the monotonic time of the failure.
    #[serde(skip)]
    failed: HashMap<FactsQuery, Instant>,
    #[serde(skip)]
    dirty: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Known { until: u64 },
    Nothing,
    Wait,
    Ask(FactsQuery),
}

fn kind_prefix(series: bool) -> &'static str {
    if series {
        "series"
    } else {
        "film"
    }
}

fn title_key(series: bool, tmdb_id: &str) -> String {
    format!("{}:{}", kind_prefix(series), tmdb_id)
}

fn id_key(series: bool, imdb_id: &str) -> String {
    format!("{}:{}", kind_prefix(series), imdb_id)
}

fn parse_kind(key: &str) -> Option<(bool, &str)> {
    let (kind, rest) = key.split_once(':')?;
    let series = match kind {
        "film" => false,
        "series" => true,
        _ => return None,
    };
    Some((series, rest))
}

fn parse_title_key(key: &str) -> Option<bool> {
    let (series, rest) = parse_kind(key)?;
    valid_tmdb_id(rest).then_some(series)
}

fn parse_id_key(key: &str) -> Option<bool> {
    let (series, rest) = parse_kind(key)?;
    valid_imdb_id(rest).then_some(series)
}

fn fresh_secs(series: bool) -> u64 {
    if series {
        SERIES_FRESH_SECS
    } else {
        FILM_FRESH_SECS
    }
}

fn id_fresh_secs(series: bool, tmdb_id: Option<&str>) -> u64 {
    match tmdb_id {
        Some(_) => FILM_FRESH_SECS,
        None => fresh_secs(series),
    }
}

fn is_fresh(at: u64, now_secs: u64, lifetime: u64) -> bool {
    at <= now_secs && now_secs - at < lifetime
}

fn fresh_until(at: u64, lifetime: u64) -> u64 {
    at.saturating_add(lifetime)
}

fn valid_date(date: &str) -> bool {
    date.len() == 10 && crate::tmdb_titles::days_between(date, date).is_some()
}

fn valid_dates(dates: &TitleDates) -> bool {
    dates
        .release_date
        .as_deref()
        .map_or(true, valid_date)
        && dates
            .last_episode_date
            .as_deref()
            .map_or(true, valid_date)
}

impl LabelFacts {
    /// What is known for a title, fresh or not: by TMDB id, or through `ids`
    /// when only the IMDb id is there. A valid TMDB id wins over the IMDb one.
    pub fn dates_for(&self, title: &TitleRef) -> Option<&TitleDates> {
        if let Some(tmdb_id) = title.tmdb_id.as_deref().filter(|id| valid_tmdb_id(id)) {
            return self
                .titles
                .get(&title_key(title.series, tmdb_id))
                .map(|entry| &entry.dates);
        }
        let imdb_id = title.imdb_id.as_deref().filter(|id| valid_imdb_id(id))?;
        let entry = self.ids.get(&id_key(title.series, imdb_id))?;
        let tmdb_id = entry
            .tmdb_id
            .as_deref()
            .filter(|id| valid_tmdb_id(id))?;
        self.titles
            .get(&title_key(title.series, tmdb_id))
            .map(|entry| &entry.dates)
    }

    pub fn next_step(&self, title: &TitleRef, now_secs: u64, now: Instant) -> Step {
        let series = title.series;
        let tmdb = title.tmdb_id.as_deref().filter(|id| valid_tmdb_id(id));
        let imdb = title.imdb_id.as_deref().filter(|id| valid_imdb_id(id));
        if tmdb.is_none() && imdb.is_none() {
            return Step::Nothing;
        }
        let lifetime = fresh_secs(series);
        if let Some(tmdb_id) = tmdb {
            if let Some(entry) = self.titles.get(&title_key(series, tmdb_id)) {
                if is_fresh(entry.at, now_secs, lifetime) {
                    return Step::Known {
                        until: fresh_until(entry.at, lifetime),
                    };
                }
            }
            let query = FactsQuery::Title {
                series,
                tmdb_id: tmdb_id.to_string(),
            };
            return self.wait_or_ask(query, now);
        }
        let imdb_id = imdb.unwrap_or_default();
        if let Some(entry) = self.ids.get(&id_key(series, imdb_id)) {
            let mapped = entry
                .tmdb_id
                .as_deref()
                .filter(|id| valid_tmdb_id(id));
            if let Some(tmdb_id) = mapped {
                if let Some(dates) = self.titles.get(&title_key(series, tmdb_id)) {
                    if is_fresh(dates.at, now_secs, lifetime) {
                        return Step::Known {
                            until: fresh_until(dates.at, lifetime),
                        };
                    }
                }
            }
            let id_lifetime = id_fresh_secs(series, mapped);
            if is_fresh(entry.at, now_secs, id_lifetime) {
                match mapped {
                    None => {
                        return Step::Known {
                            until: fresh_until(entry.at, id_lifetime),
                        };
                    }
                    Some(tmdb_id) => {
                        let query = FactsQuery::Title {
                            series,
                            tmdb_id: tmdb_id.to_string(),
                        };
                        return self.wait_or_ask(query, now);
                    }
                }
            }
        }
        let query = FactsQuery::Find {
            series,
            imdb_id: imdb_id.to_string(),
        };
        self.wait_or_ask(query, now)
    }

    fn wait_or_ask(&self, query: FactsQuery, now: Instant) -> Step {
        if self.open.contains(&query) {
            return Step::Wait;
        }
        if let Some(&at) = self.failed.get(&query) {
            if now.saturating_duration_since(at) < FAILED_RETRY {
                return Step::Wait;
            }
        }
        Step::Ask(query)
    }

    pub fn start(&mut self, query: &FactsQuery) -> bool {
        if self.open.contains(query) || self.open.len() >= MAX_OPEN_FACTS {
            return false;
        }
        self.open.insert(query.clone());
        self.failed.remove(query);
        true
    }

    pub fn finish(
        &mut self,
        query: &FactsQuery,
        outcome: &FactsOutcome,
        now_secs: u64,
        now: Instant,
    ) -> bool {
        self.open.remove(query);
        match outcome {
            FactsOutcome::Failed => {
                self.failed.insert(query.clone(), now);
                false
            }
            FactsOutcome::Limited(_) | FactsOutcome::Rejected => {
                self.failed.remove(query);
                false
            }
            FactsOutcome::Answer(answer) => match (query, answer) {
                (FactsQuery::Find { series, imdb_id }, FactsAnswer::TmdbId(id)) => {
                    if !valid_imdb_id(imdb_id) {
                        self.failed.insert(query.clone(), now);
                        return false;
                    }
                    let tmdb_id = match id {
                        None => None,
                        Some(id) if valid_tmdb_id(id) => Some(id.clone()),
                        Some(_) => {
                            self.failed.insert(query.clone(), now);
                            return false;
                        }
                    };
                    let probe = TitleRef {
                        series: *series,
                        tmdb_id: None,
                        imdb_id: Some(imdb_id.clone()),
                    };
                    let before = self.dates_for(&probe).cloned();
                    self.ids.insert(
                        id_key(*series, imdb_id),
                        IdEntry {
                            at: now_secs,
                            tmdb_id,
                        },
                    );
                    self.dirty = true;
                    self.failed.remove(query);
                    let after = self.dates_for(&probe).cloned();
                    before != after
                }
                (FactsQuery::Title { series, tmdb_id }, FactsAnswer::Dates(dates)) => {
                    if !valid_tmdb_id(tmdb_id) {
                        self.failed.insert(query.clone(), now);
                        return false;
                    }
                    let probe = TitleRef {
                        series: *series,
                        tmdb_id: Some(tmdb_id.clone()),
                        imdb_id: None,
                    };
                    let before = self.dates_for(&probe).cloned();
                    self.titles.insert(
                        title_key(*series, tmdb_id),
                        TitleEntry {
                            at: now_secs,
                            dates: dates.clone(),
                        },
                    );
                    self.dirty = true;
                    self.failed.remove(query);
                    let after = self.dates_for(&probe).cloned();
                    before != after
                }
                _ => {
                    self.failed.insert(query.clone(), now);
                    false
                }
            },
        }
    }

    pub fn drop_open(&mut self, query: &FactsQuery) {
        self.open.remove(query);
    }

    pub fn open_count(&self) -> usize {
        self.open.len()
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Empties everything except the open queries: their threads still run and
    /// the cap of two is for the whole app.
    pub fn forget(&mut self) {
        self.titles.clear();
        self.ids.clear();
        self.failed.clear();
        self.dirty = false;
    }

    pub fn clear_failed(&mut self) {
        self.failed.clear();
    }
}

#[derive(Debug, Default)]
struct Gate {
    epoch: u64,
    last: u64,
}

#[derive(Clone)]
pub struct FactsFile {
    gate: Arc<Mutex<Gate>>,
    path: PathBuf,
}

pub struct Ticket {
    epoch: u64,
    number: u64,
    bytes: Vec<u8>,
}

static TICKET_SEQ: AtomicU64 = AtomicU64::new(0);

fn cap_entries<T>(map: &mut BTreeMap<String, T>, max: usize, at: impl Fn(&T) -> u64) {
    if map.len() <= max {
        return;
    }
    let mut order: Vec<(u64, String)> = map
        .iter()
        .map(|(key, value)| (at(value), key.clone()))
        .collect();
    order.sort();
    let drop_n = map.len() - max;
    for (_, key) in order.into_iter().take(drop_n) {
        map.remove(&key);
    }
}

impl FactsFile {
    pub fn new(dir: &Path) -> Self {
        Self {
            gate: Arc::new(Mutex::new(Gate::default())),
            path: dir.join(FILE_NAME),
        }
    }

    /// A missing file gives the default; a broken one is deleted and gives the
    /// default. Entries no longer fresh, with a malformed key, id or date are
    /// dropped.
    pub fn load(&self, now_secs: u64) -> LabelFacts {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(_) => return LabelFacts::default(),
        };
        let mut facts: LabelFacts = match serde_json::from_slice(&bytes) {
            Ok(facts) => facts,
            Err(_) => {
                let _ = fs::remove_file(&self.path);
                return LabelFacts::default();
            }
        };
        facts.titles.retain(|key, entry| {
            let Some(series) = parse_title_key(key) else {
                return false;
            };
            valid_dates(&entry.dates)
                && is_fresh(entry.at, now_secs, fresh_secs(series))
        });
        facts.ids.retain(|key, entry| {
            let Some(series) = parse_id_key(key) else {
                return false;
            };
            match entry.tmdb_id.as_deref() {
                Some(id) if !valid_tmdb_id(id) => return false,
                Some(_) => is_fresh(entry.at, now_secs, FILM_FRESH_SECS),
                None => is_fresh(entry.at, now_secs, fresh_secs(series)),
            }
        });
        facts.dirty = false;
        facts
    }

    /// A snapshot to write: entries no longer fresh or over `MAX_KEPT` are
    /// dropped, as are names carrying a secret or an address. Clears `dirty`.
    pub fn ticket(&self, facts: &mut LabelFacts, now_secs: u64, secrets: &[String]) -> Ticket {
        let epoch = {
            let gate = self.gate.lock().unwrap_or_else(|p| p.into_inner());
            gate.epoch
        };
        let number = TICKET_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
        let lower_secrets: Vec<String> = secrets.iter().map(|s| s.to_lowercase()).collect();
        let bad = |name: &str| {
            name.contains("://")
                || contains_secret(name, secrets)
                || contains_secret(&name.to_lowercase(), &lower_secrets)
        };
        let mut titles: BTreeMap<String, TitleEntry> = BTreeMap::new();
        for (key, entry) in &facts.titles {
            let Some(series) = parse_title_key(key) else {
                continue;
            };
            if !is_fresh(entry.at, now_secs, fresh_secs(series)) {
                continue;
            }
            if !valid_dates(&entry.dates) {
                continue;
            }
            let mut dates = entry.dates.clone();
            dates.directors.retain(|name| !bad(name));
            dates.cast.retain(|name| !bad(name));
            titles.insert(
                key.clone(),
                TitleEntry {
                    at: entry.at,
                    dates,
                },
            );
        }
        let mut ids: BTreeMap<String, IdEntry> = BTreeMap::new();
        for (key, entry) in &facts.ids {
            let Some(series) = parse_id_key(key) else {
                continue;
            };
            let lifetime = match entry.tmdb_id.as_deref() {
                Some(id) if !valid_tmdb_id(id) => continue,
                Some(_) => FILM_FRESH_SECS,
                None => fresh_secs(series),
            };
            if !is_fresh(entry.at, now_secs, lifetime) {
                continue;
            }
            ids.insert(key.clone(), entry.clone());
        }
        cap_entries(&mut titles, MAX_KEPT, |entry| entry.at);
        cap_entries(&mut ids, MAX_KEPT, |entry| entry.at);
        let snapshot = LabelFacts {
            titles,
            ids,
            ..LabelFacts::default()
        };
        let bytes = serde_json::to_vec(&snapshot).unwrap_or_default();
        facts.dirty = false;
        Ticket {
            epoch,
            number,
            bytes,
        }
    }

    /// Holds the lock for the whole write and does nothing when the ticket's
    /// epoch is old or a later number is already written.
    pub fn write(&self, ticket: Ticket) -> bool {
        let mut gate = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        if ticket.epoch != gate.epoch || gate.last > ticket.number {
            return false;
        }
        let written = cache::write_file_atomic(&self.path, &ticket.bytes);
        if written {
            gate.last = ticket.number;
        }
        written
    }

    /// Holds the lock, raises the epoch and deletes the file. Any ticket made
    /// before this call carries the old epoch and `write` skips it on any
    /// thread, while a write holding the gate finishes first and is deleted
    /// after: no late save can bring back a file deleted meanwhile.
    pub fn clear(&self) {
        let mut gate = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        gate.epoch = gate.epoch.wrapping_add(1);
        let _ = fs::remove_file(&self.path);
    }
}
