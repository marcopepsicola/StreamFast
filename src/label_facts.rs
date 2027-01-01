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
    valid_imdb_id, valid_tmdb_id, FactsAnswer, FactsOutcome, FactsQuery, TitleDates, TrendingTitle,
};

pub const SERIES_FRESH_SECS: u64 = 86_400;
pub const FILM_FRESH_SECS: u64 = 30 * 86_400;
pub const TRENDING_FRESH_SECS: u64 = 86_400;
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TrendingEntry {
    pub at: u64,
    pub titles: Vec<TrendingTitle>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LabelFacts {
    #[serde(default)]
    pub(crate) titles: BTreeMap<String, TitleEntry>,
    #[serde(default)]
    pub(crate) ids: BTreeMap<String, IdEntry>,
    #[serde(default)]
    pub(crate) trending_films: Option<TrendingEntry>,
    #[serde(default)]
    pub(crate) trending_series: Option<TrendingEntry>,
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

/// Lifetime of a series or film answer: an ended series is as fresh as a film.
fn title_fresh_secs(series: bool, dates: &TitleDates) -> u64 {
    if series && dates.ended {
        FILM_FRESH_SECS
    } else {
        fresh_secs(series)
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
        && dates
            .season_start
            .as_deref()
            .map_or(true, valid_date)
}

fn normalize_name(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

impl LabelFacts {
    /// The valid TMDB id of a title, or the one known through `ids` when only
    /// the IMDb id is there. A valid TMDB id wins over the IMDb one.
    pub fn tmdb_id_of<'a>(&'a self, title: &'a TitleRef) -> Option<&'a str> {
        if let Some(tmdb_id) = title.tmdb_id.as_deref().filter(|id| valid_tmdb_id(id)) {
            return Some(tmdb_id);
        }
        let imdb_id = title.imdb_id.as_deref().filter(|id| valid_imdb_id(id))?;
        self.ids
            .get(&id_key(title.series, imdb_id))
            .and_then(|entry| entry.tmdb_id.as_deref())
            .filter(|id| valid_tmdb_id(id))
    }

    /// What is known for a title, fresh or not: by TMDB id, or through `ids`
    /// when only the IMDb id is there. A valid TMDB id wins over the IMDb one.
    pub fn dates_for(&self, title: &TitleRef) -> Option<&TitleDates> {
        let tmdb_id = self.tmdb_id_of(title)?;
        self.titles
            .get(&title_key(title.series, tmdb_id))
            .map(|entry| &entry.dates)
    }

    fn trending_entry(&self, series: bool) -> Option<&TrendingEntry> {
        if series {
            self.trending_series.as_ref()
        } else {
            self.trending_films.as_ref()
        }
    }

    /// Whether the title's TMDB id is in the ranking of its kind.
    pub fn is_trending(&self, title: &TitleRef) -> bool {
        let Some(tmdb_id) = self.tmdb_id_of(title) else {
            return false;
        };
        self.trending_entry(title.series).is_some_and(|entry| {
            entry
                .titles
                .iter()
                .any(|ranked| ranked.tmdb_id == tmdb_id)
        })
    }

    /// Whether some ranked title of that kind has this name, ignoring case and
    /// outer or repeated spaces.
    pub fn trending_name(&self, series: bool, name: &str) -> bool {
        let wanted = normalize_name(name);
        if wanted.is_empty() {
            return false;
        }
        let Some(entry) = self.trending_entry(series) else {
            return false;
        };
        entry
            .titles
            .iter()
            .flat_map(|ranked| ranked.names.iter())
            .any(|ranked| normalize_name(ranked) == wanted)
    }

    /// Like `next_step`, for a title of which only the id is needed: once the
    /// IMDb to TMDB mapping is fresh it is `Known` and never asks the title.
    pub fn next_id_step(&self, title: &TitleRef, now_secs: u64, now: Instant) -> Step {
        let series = title.series;
        if title.tmdb_id.as_deref().is_some_and(valid_tmdb_id) {
            return Step::Nothing;
        }
        let Some(imdb_id) = title.imdb_id.as_deref().filter(|id| valid_imdb_id(id)) else {
            return Step::Nothing;
        };
        if let Some(entry) = self.ids.get(&id_key(series, imdb_id)) {
            let mapped = entry
                .tmdb_id
                .as_deref()
                .filter(|id| valid_tmdb_id(id));
            let id_lifetime = id_fresh_secs(series, mapped);
            if is_fresh(entry.at, now_secs, id_lifetime) {
                return Step::Known {
                    until: fresh_until(entry.at, id_lifetime),
                };
            }
        }
        let query = FactsQuery::Find {
            series,
            imdb_id: imdb_id.to_string(),
        };
        self.wait_or_ask(query, now)
    }

    /// The step of the trending ranking of one kind: `Known` while fresh,
    /// otherwise the same wait or ask as the other queries.
    pub fn trending_step(&self, series: bool, now_secs: u64, now: Instant) -> Step {
        if let Some(entry) = self.trending_entry(series) {
            if is_fresh(entry.at, now_secs, TRENDING_FRESH_SECS) {
                return Step::Known {
                    until: fresh_until(entry.at, TRENDING_FRESH_SECS),
                };
            }
        }
        let query = FactsQuery::Trending { series };
        self.wait_or_ask(query, now)
    }

    pub fn next_step(&self, title: &TitleRef, now_secs: u64, now: Instant) -> Step {
        let series = title.series;
        let tmdb = title.tmdb_id.as_deref().filter(|id| valid_tmdb_id(id));
        let imdb = title.imdb_id.as_deref().filter(|id| valid_imdb_id(id));
        if tmdb.is_none() && imdb.is_none() {
            return Step::Nothing;
        }
        if let Some(tmdb_id) = tmdb {
            if let Some(entry) = self.titles.get(&title_key(series, tmdb_id)) {
                let lifetime = title_fresh_secs(series, &entry.dates);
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
                    let lifetime = title_fresh_secs(series, &dates.dates);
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
                    let before_id = self
                        .ids
                        .get(&id_key(*series, imdb_id))
                        .and_then(|entry| entry.tmdb_id.clone());
                    let before = self.dates_for(&probe).cloned();
                    let mapping_changed = before_id != tmdb_id;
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
                    mapping_changed || before != after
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
                (FactsQuery::Trending { series }, FactsAnswer::Trending(titles)) => {
                    let titles: Vec<TrendingTitle> = titles
                        .iter()
                        .filter(|title| valid_tmdb_id(&title.tmdb_id))
                        .cloned()
                        .collect();
                    let before = self
                        .trending_entry(*series)
                        .map(|entry| entry.titles.clone());
                    let changed = before.as_deref() != Some(titles.as_slice());
                    let entry = TrendingEntry {
                        at: now_secs,
                        titles,
                    };
                    if *series {
                        self.trending_series = Some(entry);
                    } else {
                        self.trending_films = Some(entry);
                    }
                    self.dirty = true;
                    self.failed.remove(query);
                    changed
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
        self.trending_films = None;
        self.trending_series = None;
        self.failed.clear();
        self.dirty = false;
    }

    pub fn clear_failed(&mut self) {
        self.failed.clear();
    }

    /// Says there is nothing to save without emptying the memory.
    pub fn mark_saved(&mut self) {
        self.dirty = false;
    }

    /// Keeps the queries still open in `self`: their threads still run and the
    /// cap of two is for the whole app.
    pub fn adopt_open(&mut self, other: &LabelFacts) {
        self.open.extend(other.open.iter().cloned());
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
                && is_fresh(entry.at, now_secs, title_fresh_secs(series, &entry.dates))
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
        let clean_trending = |entry: Option<TrendingEntry>| -> Option<TrendingEntry> {
            let mut entry = entry?;
            if !is_fresh(entry.at, now_secs, TRENDING_FRESH_SECS) {
                return None;
            }
            entry.titles.retain(|title| valid_tmdb_id(&title.tmdb_id));
            Some(entry)
        };
        facts.trending_films = clean_trending(facts.trending_films.take());
        facts.trending_series = clean_trending(facts.trending_series.take());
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
            if !is_fresh(entry.at, now_secs, title_fresh_secs(series, &entry.dates)) {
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
        let clean_trending = |entry: &Option<TrendingEntry>| -> Option<TrendingEntry> {
            let entry = entry.as_ref()?;
            if !is_fresh(entry.at, now_secs, TRENDING_FRESH_SECS) {
                return None;
            }
            let titles = entry
                .titles
                .iter()
                .filter(|title| valid_tmdb_id(&title.tmdb_id))
                .map(|title| TrendingTitle {
                    tmdb_id: title.tmdb_id.clone(),
                    names: title
                        .names
                        .iter()
                        .filter(|name| !bad(name))
                        .cloned()
                        .collect(),
                })
                .collect();
            Some(TrendingEntry {
                at: entry.at,
                titles,
            })
        };
        let trending_films = clean_trending(&facts.trending_films);
        let trending_series = clean_trending(&facts.trending_series);
        let snapshot = LabelFacts {
            titles,
            ids,
            trending_films,
            trending_series,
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    const NOW: u64 = 1_000_000_000;

    static SEQ: AtomicU64 = AtomicU64::new(1);

    fn temp_dir(name: &str) -> PathBuf {
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!(
            "sf_label_facts_{name}_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn title_ref(series: bool, tmdb: Option<&str>, imdb: Option<&str>) -> TitleRef {
        TitleRef {
            series,
            tmdb_id: tmdb.map(str::to_string),
            imdb_id: imdb.map(str::to_string),
        }
    }

    fn title_query(series: bool, tmdb: &str) -> FactsQuery {
        FactsQuery::Title {
            series,
            tmdb_id: tmdb.to_string(),
        }
    }

    fn find_query(series: bool, imdb: &str) -> FactsQuery {
        FactsQuery::Find {
            series,
            imdb_id: imdb.to_string(),
        }
    }

    fn dates(release: &str) -> TitleDates {
        TitleDates {
            release_date: Some(release.to_string()),
            ..TitleDates::default()
        }
    }

    fn store_title(facts: &mut LabelFacts, series: bool, tmdb: &str, at: u64, value: TitleDates) {
        let query = title_query(series, tmdb);
        assert!(facts.start(&query));
        facts.finish(
            &query,
            &FactsOutcome::Answer(FactsAnswer::Dates(value)),
            at,
            Instant::now(),
        );
    }

    fn store_find(facts: &mut LabelFacts, series: bool, imdb: &str, at: u64, id: Option<&str>) {
        let query = find_query(series, imdb);
        assert!(facts.start(&query));
        facts.finish(
            &query,
            &FactsOutcome::Answer(FactsAnswer::TmdbId(id.map(str::to_string))),
            at,
            Instant::now(),
        );
    }

    fn ranked(id: &str, names: &[&str]) -> TrendingTitle {
        TrendingTitle {
            tmdb_id: id.to_string(),
            names: names.iter().map(|name| name.to_string()).collect(),
        }
    }

    fn store_trending(facts: &mut LabelFacts, series: bool, at: u64, titles: Vec<TrendingTitle>) {
        let query = FactsQuery::Trending { series };
        assert!(facts.start(&query));
        facts.finish(
            &query,
            &FactsOutcome::Answer(FactsAnswer::Trending(titles)),
            at,
            Instant::now(),
        );
    }

    #[test]
    fn freshness_of_title_answers_series_and_film() {
        let now = Instant::now();
        let mut facts = LabelFacts::default();
        store_title(&mut facts, true, "10", NOW, dates("2026-01-02"));
        let series = title_ref(true, Some("10"), None);
        let until = NOW + SERIES_FRESH_SECS;
        assert_eq!(
            facts.next_step(&series, until - 1, now),
            Step::Known { until }
        );
        assert_eq!(
            facts.next_step(&series, until, now),
            Step::Ask(title_query(true, "10"))
        );

        store_title(&mut facts, false, "10", NOW, dates("2026-01-03"));
        let film = title_ref(false, Some("10"), None);
        let until = NOW + FILM_FRESH_SECS;
        assert_eq!(
            facts.next_step(&film, until - 1, now),
            Step::Known { until }
        );
        assert_eq!(
            facts.next_step(&film, until, now),
            Step::Ask(title_query(false, "10"))
        );
    }

    #[test]
    fn freshness_of_found_id_is_thirty_days_for_both_kinds() {
        let now = Instant::now();
        let until = NOW + FILM_FRESH_SECS;
        for series in [false, true] {
            let mut facts = LabelFacts::default();
            store_find(&mut facts, series, "tt1", NOW, Some("55"));
            let title = title_ref(series, None, Some("tt1"));
            assert_eq!(
                facts.next_step(&title, until - 1, now),
                Step::Ask(title_query(series, "55"))
            );
            assert_eq!(
                facts.next_step(&title, until, now),
                Step::Ask(find_query(series, "tt1"))
            );
        }
    }

    #[test]
    fn freshness_of_no_id_answer_by_kind_and_future_at() {
        let now = Instant::now();
        for (series, lifetime) in [(false, FILM_FRESH_SECS), (true, SERIES_FRESH_SECS)] {
            let mut facts = LabelFacts::default();
            store_find(&mut facts, series, "tt1", NOW, None);
            let title = title_ref(series, None, Some("tt1"));
            let until = NOW + lifetime;
            assert_eq!(
                facts.next_step(&title, until - 1, now),
                Step::Known { until }
            );
            assert_eq!(
                facts.next_step(&title, until, now),
                Step::Ask(find_query(series, "tt1"))
            );
        }

        // An empty dates answer is still Known, not asked.
        let mut facts = LabelFacts::default();
        store_title(&mut facts, true, "20", NOW, TitleDates::default());
        let until = NOW + SERIES_FRESH_SECS;
        assert_eq!(
            facts.next_step(&title_ref(true, Some("20"), None), until - 1, now),
            Step::Known { until }
        );

        // `at` in the future is not fresh.
        let mut facts = LabelFacts::default();
        store_title(&mut facts, true, "10", NOW + 100, dates("2026-01-02"));
        assert_eq!(
            facts.next_step(&title_ref(true, Some("10"), None), NOW, now),
            Step::Ask(title_query(true, "10"))
        );
        store_find(&mut facts, false, "tt1", NOW + 100, None);
        assert_eq!(
            facts.next_step(&title_ref(false, None, Some("tt1")), NOW, now),
            Step::Ask(find_query(false, "tt1"))
        );
    }

    #[test]
    fn find_first_then_title() {
        let now = Instant::now();
        let mut facts = LabelFacts::default();
        let title = title_ref(true, None, Some("tt9"));
        let find = find_query(true, "tt9");
        assert_eq!(facts.next_step(&title, NOW, now), Step::Ask(find.clone()));
        assert!(facts.start(&find));
        facts.finish(
            &find,
            &FactsOutcome::Answer(FactsAnswer::TmdbId(Some("77".to_string()))),
            NOW,
            now,
        );
        let title_q = title_query(true, "77");
        assert_eq!(facts.next_step(&title, NOW, now), Step::Ask(title_q.clone()));
        assert!(facts.start(&title_q));
        facts.finish(
            &title_q,
            &FactsOutcome::Answer(FactsAnswer::Dates(dates("2026-01-05"))),
            NOW,
            now,
        );
        assert_eq!(
            facts.next_step(&title, NOW, now),
            Step::Known {
                until: NOW + SERIES_FRESH_SECS
            }
        );
        assert_eq!(
            facts.dates_for(&title).and_then(|d| d.release_date.as_deref()),
            Some("2026-01-05")
        );
    }

    #[test]
    fn film_and_series_with_the_same_number_stay_apart() {
        let now = Instant::now();
        let mut facts = LabelFacts::default();
        store_title(&mut facts, false, "42", NOW, dates("2026-02-01"));
        store_title(&mut facts, true, "42", NOW, dates("2026-02-02"));
        store_find(&mut facts, false, "tt5", NOW, Some("42"));
        store_find(&mut facts, true, "tt5", NOW, Some("43"));
        assert_eq!(
            facts
                .dates_for(&title_ref(false, Some("42"), None))
                .and_then(|d| d.release_date.as_deref()),
            Some("2026-02-01")
        );
        assert_eq!(
            facts
                .dates_for(&title_ref(true, Some("42"), None))
                .and_then(|d| d.release_date.as_deref()),
            Some("2026-02-02")
        );
        assert_eq!(
            facts
                .dates_for(&title_ref(false, None, Some("tt5")))
                .and_then(|d| d.release_date.as_deref()),
            Some("2026-02-01")
        );
        assert_eq!(
            facts.dates_for(&title_ref(true, None, Some("tt5"))),
            None
        );
        // After one day the series answer is stale, the film answer is fresh.
        let after = NOW + SERIES_FRESH_SECS;
        assert_eq!(
            facts.next_step(&title_ref(true, Some("42"), None), after, now),
            Step::Ask(title_query(true, "42"))
        );
        assert_eq!(
            facts.next_step(&title_ref(false, Some("42"), None), after, now),
            Step::Known {
                until: NOW + FILM_FRESH_SECS
            }
        );
        // A valid TMDB id wins over the IMDb one.
        assert_eq!(
            facts
                .dates_for(&title_ref(true, Some("42"), Some("tt5")))
                .and_then(|d| d.release_date.as_deref()),
            Some("2026-02-02")
        );
    }

    #[test]
    fn cap_of_open_queries_and_third_waits_for_a_finish() {
        let now = Instant::now();
        let mut facts = LabelFacts::default();
        let q1 = title_query(false, "1");
        let q2 = title_query(false, "2");
        let q3 = title_query(false, "3");
        assert!(facts.start(&q1));
        assert!(!facts.start(&q1));
        assert!(facts.start(&q2));
        assert_eq!(facts.open_count(), 2);
        assert!(!facts.start(&q3));
        facts.finish(&q1, &FactsOutcome::Failed, NOW, now);
        assert_eq!(facts.open_count(), 1);
        assert!(facts.start(&q3));
        assert_eq!(facts.open_count(), 2);
    }

    #[test]
    fn failed_waits_ten_minutes_and_is_not_in_the_file() {
        let now = Instant::now();
        let dir = temp_dir("failed_file");
        let file = FactsFile::new(&dir);
        let mut facts = LabelFacts::default();
        let query = title_query(true, "7");
        assert!(facts.start(&query));
        assert!(!facts.finish(&query, &FactsOutcome::Failed, NOW, now));
        assert!(!facts.is_dirty());
        let title = title_ref(true, Some("7"), None);
        assert_eq!(
            facts.next_step(&title, NOW, now + FAILED_RETRY - Duration::from_secs(1)),
            Step::Wait
        );
        assert_eq!(
            facts.next_step(&title, NOW, now + FAILED_RETRY),
            Step::Ask(query.clone())
        );
        let ticket = file.ticket(&mut facts, NOW, &[]);
        assert!(file.write(ticket));
        let raw = fs::read_to_string(file.path.clone()).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(saved["titles"].as_object().unwrap().len(), 0);
        assert_eq!(saved["ids"].as_object().unwrap().len(), 0);
        assert_eq!(facts.dates_for(&title), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn limited_and_rejected_leave_nothing_and_ask_again_at_once() {
        let now = Instant::now();
        for outcome in [
            FactsOutcome::Limited(Duration::from_secs(30)),
            FactsOutcome::Rejected,
        ] {
            let mut facts = LabelFacts::default();
            let query = title_query(true, "8");
            assert!(facts.start(&query));
            assert!(!facts.finish(&query, &outcome, NOW, now));
            assert!(!facts.is_dirty());
            assert_eq!(
                facts.next_step(&title_ref(true, Some("8"), None), NOW, now),
                Step::Ask(query.clone())
            );
            assert_eq!(facts.open_count(), 0);
            assert_eq!(facts.dates_for(&title_ref(true, Some("8"), None)), None);
        }
    }

    #[test]
    fn forget_empties_facts_but_keeps_open_queries_counted() {
        let mut facts = LabelFacts::default();
        let now = Instant::now();
        store_title(&mut facts, true, "1", NOW, dates("2026-01-02"));
        store_find(&mut facts, true, "tt1", NOW, Some("1"));
        assert!(facts.is_dirty());
        let q1 = title_query(true, "2");
        let q2 = title_query(true, "3");
        let q3 = title_query(true, "4");
        assert!(facts.start(&q1));
        assert!(facts.start(&q2));
        facts.forget();
        assert_eq!(facts.dates_for(&title_ref(true, Some("1"), None)), None);
        assert_eq!(facts.dates_for(&title_ref(true, None, Some("tt1"))), None);
        assert!(!facts.is_dirty());
        assert_eq!(facts.open_count(), 2);
        assert!(!facts.start(&q3));
        facts.finish(&q1, &FactsOutcome::Failed, NOW, now);
        assert!(facts.start(&q3));
    }

    #[test]
    fn wrong_kind_answer_counts_as_failed() {
        let now = Instant::now();
        let mut facts = LabelFacts::default();
        let title_q = title_query(true, "9");
        assert!(facts.start(&title_q));
        assert!(!facts.finish(
            &title_q,
            &FactsOutcome::Answer(FactsAnswer::TmdbId(Some("9".to_string()))),
            NOW,
            now
        ));
        assert!(!facts.is_dirty());
        assert_eq!(facts.dates_for(&title_ref(true, Some("9"), None)), None);
        assert_eq!(
            facts.next_step(&title_ref(true, Some("9"), None), NOW, now),
            Step::Wait
        );
        assert_eq!(
            facts.next_step(
                &title_ref(true, Some("9"), None),
                NOW,
                now + FAILED_RETRY
            ),
            Step::Ask(title_q)
        );

        let find_q = find_query(true, "tt2");
        assert!(facts.start(&find_q));
        assert!(!facts.finish(
            &find_q,
            &FactsOutcome::Answer(FactsAnswer::Dates(dates("2026-01-02"))),
            NOW,
            now
        ));
        assert_eq!(
            facts.next_step(&title_ref(true, None, Some("tt2")), NOW, now + FAILED_RETRY),
            Step::Ask(find_q)
        );
        assert_eq!(facts.dates_for(&title_ref(true, None, Some("tt2"))), None);
    }

    #[test]
    fn file_round_trip_and_expired_entries_dropped_at_load() {
        let dir = temp_dir("round_trip");
        let file = FactsFile::new(&dir);
        let mut facts = LabelFacts::default();
        store_title(&mut facts, true, "11", NOW, dates("2026-01-02"));
        store_title(&mut facts, false, "12", NOW, dates("2026-01-03"));
        store_find(&mut facts, true, "tt1", NOW, Some("11"));
        store_find(&mut facts, true, "tt3", NOW, None);
        store_find(&mut facts, false, "tt2", NOW, None);
        assert!(facts.is_dirty());
        let ticket = file.ticket(&mut facts, NOW, &[]);
        assert!(!facts.is_dirty());
        assert!(file.write(ticket));
        assert_eq!(file.path, dir.join("tmdb-labels.json"));
        let loaded = file.load(NOW + 10);
        assert_eq!(
            loaded
                .dates_for(&title_ref(true, Some("11"), None))
                .and_then(|d| d.release_date.as_deref()),
            Some("2026-01-02")
        );
        assert_eq!(
            loaded
                .dates_for(&title_ref(false, None, Some("tt2")))
                .map(|d| d.release_date.clone()),
            None
        );
        assert!(loaded.ids.contains_key("film:tt2"));
        assert!(loaded.titles.contains_key("film:12"));

        // After one day the series title answer and the series no-id answer are old;
        // the found id is fresh for thirty days for both kinds.
        let loaded = file.load(NOW + SERIES_FRESH_SECS);
        assert!(!loaded.titles.contains_key("series:11"));
        assert!(loaded.titles.contains_key("film:12"));
        assert!(loaded.ids.contains_key("series:tt1"));
        assert!(!loaded.ids.contains_key("series:tt3"));
        assert!(loaded.ids.contains_key("film:tt2"));
        // After thirty days the film entries are old too.
        let loaded = file.load(NOW + FILM_FRESH_SECS);
        assert!(loaded.titles.is_empty());
        assert!(loaded.ids.is_empty());

        // Future `at` is dropped at load too.
        let mut future = LabelFacts::default();
        store_title(&mut future, false, "13", NOW + 500, dates("2026-01-04"));
        let ticket = file.ticket(&mut future, NOW + 500, &[]);
        assert!(file.write(ticket));
        let loaded = file.load(NOW);
        assert!(loaded.titles.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_file_is_deleted_and_gives_default() {
        let dir = temp_dir("broken");
        let file = FactsFile::new(&dir);
        fs::write(&file.path, b"{ not json").unwrap();
        let loaded = file.load(NOW);
        assert!(loaded.titles.is_empty());
        assert!(loaded.ids.is_empty());
        assert!(!file.path.exists());
        fs::write(&file.path, br#"{"titles": "wrong"}"#).unwrap();
        let loaded = file.load(NOW);
        assert!(loaded.titles.is_empty());
        assert!(!file.path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mark_saved_says_nothing_to_save_and_keeps_the_facts() {
        let mut facts = LabelFacts::default();
        store_title(&mut facts, true, "12", NOW, dates("2026-01-02"));
        assert!(facts.is_dirty());
        facts.mark_saved();
        assert!(!facts.is_dirty());
        assert_eq!(
            facts
                .dates_for(&title_ref(true, Some("12"), None))
                .and_then(|d| d.release_date.as_deref()),
            Some("2026-01-02")
        );
        let dir = temp_dir("mark_saved");
        let file = FactsFile::new(&dir);
        let ticket = file.ticket(&mut facts, NOW, &[]);
        assert!(file.write(ticket));
        let loaded = file.load(NOW);
        assert!(loaded.titles.contains_key("series:12"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn adopt_open_keeps_the_open_queries_of_the_replaced_facts() {
        let mut old = LabelFacts::default();
        let q1 = title_query(true, "1");
        let q2 = title_query(true, "2");
        let q3 = title_query(true, "3");
        assert!(old.start(&q1));
        assert!(old.start(&q2));
        let mut fresh = LabelFacts::default();
        fresh.adopt_open(&old);
        assert_eq!(fresh.open_count(), 2);
        assert!(!fresh.start(&q3));
        fresh.drop_open(&q1);
        assert_eq!(fresh.open_count(), 1);
        assert!(fresh.start(&q3));
    }

    #[test]
    fn clear_then_write_of_an_older_ticket_leaves_no_file() {
        let dir = temp_dir("clear_ticket");
        let file = FactsFile::new(&dir);
        let mut facts = LabelFacts::default();
        store_title(&mut facts, false, "21", NOW, dates("2026-01-02"));
        let ticket = file.ticket(&mut facts, NOW, &[]);
        file.clear();
        assert!(!file.path.exists());
        assert!(!file.write(ticket));
        assert!(!file.path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_tickets_in_wrong_order_leave_the_later_one() {
        let dir = temp_dir("order");
        let file = FactsFile::new(&dir);
        let mut facts = LabelFacts::default();
        store_title(&mut facts, false, "31", NOW, dates("2026-01-02"));
        let first = file.ticket(&mut facts, NOW, &[]);
        store_title(&mut facts, false, "31", NOW, dates("2026-01-03"));
        let second = file.ticket(&mut facts, NOW, &[]);
        assert!(file.write(second));
        assert!(!file.write(first));
        let loaded = file.load(NOW);
        assert_eq!(
            loaded
                .dates_for(&title_ref(false, Some("31"), None))
                .and_then(|d| d.release_date.as_deref()),
            Some("2026-01-03")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ticket_keeps_at_most_three_thousand_titles_and_ids_dropping_oldest() {
        let dir = temp_dir("cap");
        let file = FactsFile::new(&dir);
        let mut facts = LabelFacts::default();
        for index in 0..(MAX_KEPT as u64 + 5) {
            let key = format!("film:{}", 1000 + index);
            facts.titles.insert(
                key,
                TitleEntry {
                    at: NOW - 10_000 + index,
                    dates: dates("2026-01-02"),
                },
            );
        }
        for index in 0..(MAX_KEPT as u64 + 2) {
            let key = format!("film:tt{}", 1000 + index);
            facts.ids.insert(
                key,
                IdEntry {
                    at: NOW - 10_000 + index,
                    tmdb_id: Some("7".to_string()),
                },
            );
        }
        let ticket = file.ticket(&mut facts, NOW, &[]);
        assert!(file.write(ticket));
        let loaded = file.load(NOW);
        assert_eq!(loaded.titles.len(), MAX_KEPT);
        assert_eq!(loaded.ids.len(), MAX_KEPT);
        for index in 0..5 {
            assert!(!loaded.titles.contains_key(&format!("film:{}", 1000 + index)));
        }
        assert!(loaded.titles.contains_key(&format!("film:{}", 1000 + 5)));
        assert!(loaded.titles.contains_key(&format!(
            "film:{}",
            1000 + MAX_KEPT as u64 + 4
        )));
        assert!(!loaded.ids.contains_key("film:tt1000"));
        assert!(!loaded.ids.contains_key("film:tt1001"));
        assert!(loaded.ids.contains_key("film:tt1002"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn secrets_and_addresses_in_names_never_reach_the_file() {
        let dir = temp_dir("secrets");
        let file = FactsFile::new(&dir);
        let secret = "s3cr3t-pass";
        let secrets = vec![secret.to_string()];
        let mut facts = LabelFacts::default();
        facts.titles.insert(
            "film:41".to_string(),
            TitleEntry {
                at: NOW,
                dates: TitleDates {
                    release_date: Some("2026-01-02".to_string()),
                    last_episode_date: None,
                    directors: vec![
                        "Good Director".to_string(),
                        format!("Bea {secret}"),
                        format!("Cara {}", secret.to_uppercase()),
                        "Dino https://host.example/x".to_string(),
                    ],
                    cast: vec![
                        "Good Actor".to_string(),
                        format!("Eva {secret}"),
                        "Fay http://host.example/y".to_string(),
                    ],
                    season_start: None,
                    miniseries: false,
                    ended: false,
                },
            },
        );
        let ticket = file.ticket(&mut facts, NOW, &secrets);
        assert!(file.write(ticket));
        let raw = fs::read_to_string(&file.path).unwrap();
        assert!(!raw.to_lowercase().contains(secret));
        assert!(!raw.contains("://"));
        assert!(raw.contains("Good Director"));
        assert!(raw.contains("Good Actor"));
        let loaded = file.load(NOW);
        let saved = loaded.titles.get("film:41").unwrap();
        assert_eq!(saved.dates.directors, vec!["Good Director".to_string()]);
        assert_eq!(saved.dates.cast, vec!["Good Actor".to_string()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn trending_round_trip_expiry_and_kind_separation() {
        let dir = temp_dir("trending_round_trip");
        let file = FactsFile::new(&dir);
        let now = Instant::now();
        let mut facts = LabelFacts::default();
        store_trending(
            &mut facts,
            false,
            NOW,
            vec![ranked("42", &["Film Uno", "Original One"])],
        );
        store_trending(&mut facts, true, NOW, vec![ranked("43", &["Serie Uno"])]);
        assert!(facts.is_dirty());
        assert!(facts.is_trending(&title_ref(false, Some("42"), None)));
        assert!(!facts.is_trending(&title_ref(true, Some("42"), None)));
        assert!(facts.is_trending(&title_ref(true, Some("43"), None)));
        assert!(!facts.is_trending(&title_ref(false, Some("43"), None)));
        assert!(facts.trending_name(false, "  FILM   uno "));
        assert!(!facts.trending_name(true, "Film Uno"));
        assert!(facts.trending_name(true, "serie  UNO"));
        assert!(!facts.trending_name(false, "Sconosciuto"));
        assert!(!facts.trending_name(false, "   "));
        let until = NOW + TRENDING_FRESH_SECS;
        assert_eq!(
            facts.trending_step(false, until - 1, now),
            Step::Known { until }
        );
        assert_eq!(
            facts.trending_step(true, until - 1, now),
            Step::Known { until }
        );
        assert_eq!(
            facts.trending_step(false, until, now),
            Step::Ask(FactsQuery::Trending { series: false })
        );
        let ticket = file.ticket(&mut facts, NOW, &[]);
        assert!(file.write(ticket));
        let loaded = file.load(NOW + 10);
        assert!(loaded.is_trending(&title_ref(false, Some("42"), None)));
        assert!(!loaded.is_trending(&title_ref(true, Some("42"), None)));
        assert!(loaded.is_trending(&title_ref(true, Some("43"), None)));
        assert_eq!(
            loaded.trending_step(false, until - 1, now),
            Step::Known { until }
        );
        // After one day both rankings are gone.
        let stale = file.load(until);
        assert!(!stale.is_trending(&title_ref(false, Some("42"), None)));
        assert!(!stale.is_trending(&title_ref(true, Some("43"), None)));
        assert_eq!(
            stale.trending_step(false, until, now),
            Step::Ask(FactsQuery::Trending { series: false })
        );
        assert_eq!(
            stale.trending_step(true, until, now),
            Step::Ask(FactsQuery::Trending { series: true })
        );
        // forget empties the rankings.
        let mut cleared = file.load(NOW + 10);
        assert!(cleared.is_trending(&title_ref(false, Some("42"), None)));
        cleared.forget();
        assert!(!cleared.is_trending(&title_ref(false, Some("42"), None)));
        assert!(!cleared.is_trending(&title_ref(true, Some("43"), None)));
        assert_eq!(
            cleared.trending_step(false, NOW, now),
            Step::Ask(FactsQuery::Trending { series: false })
        );
        // The ticket drops stale rankings too.
        let mut stale_facts = file.load(NOW + 10);
        let ticket = file.ticket(&mut stale_facts, until, &[]);
        assert!(file.write(ticket));
        let raw = fs::read_to_string(&file.path).unwrap();
        assert!(raw.contains("\"trending_films\":null"));
        assert!(raw.contains("\"trending_series\":null"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn trending_bad_ids_and_secrets_are_dropped() {
        let dir = temp_dir("trending_secrets");
        let file = FactsFile::new(&dir);
        let secret = "s3cr3t-pass";
        let secrets = vec![secret.to_string()];
        let mut facts = LabelFacts::default();
        store_trending(
            &mut facts,
            false,
            NOW,
            vec![
                ranked("y8", &["Bad Id"]),
                ranked(
                    "42",
                    &[
                        "Good Film",
                        &format!("Bea {secret}"),
                        "Dino https://host.example/x",
                    ],
                ),
            ],
        );
        let ticket = file.ticket(&mut facts, NOW, &secrets);
        assert!(file.write(ticket));
        let raw = fs::read_to_string(&file.path).unwrap();
        assert!(!raw.to_lowercase().contains(secret));
        assert!(!raw.contains("://"));
        assert!(raw.contains("Good Film"));
        let loaded = file.load(NOW);
        let film = loaded.trending_films.as_ref().expect("film ranking");
        assert_eq!(film.titles.len(), 1);
        assert_eq!(film.titles[0].tmdb_id, "42");
        assert_eq!(film.titles[0].names, vec!["Good Film".to_string()]);

        // A bad id written by hand is dropped at load.
        let mut saved: serde_json::Value = serde_json::from_str(&raw).unwrap();
        saved["trending_films"]["titles"] = serde_json::json!([
            {"tmdb_id": "bad", "names": ["Bad Id"]},
            {"tmdb_id": "43", "names": ["Good"]}
        ]);
        let dir2 = temp_dir("trending_bad_id_load");
        let file2 = FactsFile::new(&dir2);
        fs::write(&file2.path, serde_json::to_vec(&saved).unwrap()).unwrap();
        let loaded2 = file2.load(NOW);
        let film2 = loaded2.trending_films.expect("film ranking");
        assert_eq!(film2.titles.len(), 1);
        assert_eq!(film2.titles[0].tmdb_id, "43");
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&dir2);
    }

    #[test]
    fn trending_through_imdb_id_mapping_and_ended_lifetime() {
        let now = Instant::now();
        let mut facts = LabelFacts::default();
        store_find(&mut facts, true, "tt1", NOW, Some("55"));
        store_trending(&mut facts, true, NOW, vec![ranked("55", &["Serie"])]);
        let title = title_ref(true, None, Some("tt1"));
        assert_eq!(facts.tmdb_id_of(&title), Some("55"));
        assert!(facts.is_trending(&title));
        assert!(!facts.is_trending(&title_ref(false, None, Some("tt1"))));
        assert!(!facts.is_trending(&title_ref(true, None, Some("tt9"))));

        // Ended series answers live 30 days; running series answers one day.
        let ended = TitleDates {
            release_date: Some("2020-01-01".to_string()),
            ended: true,
            ..TitleDates::default()
        };
        store_title(&mut facts, true, "60", NOW, ended);
        let ended_ref = title_ref(true, Some("60"), None);
        assert_eq!(
            facts.next_step(&ended_ref, NOW + 29 * 86_400, now),
            Step::Known {
                until: NOW + FILM_FRESH_SECS
            }
        );
        assert_eq!(
            facts.next_step(&ended_ref, NOW + 31 * 86_400, now),
            Step::Ask(title_query(true, "60"))
        );
        store_title(&mut facts, true, "61", NOW, dates("2026-01-02"));
        let running_ref = title_ref(true, Some("61"), None);
        assert_eq!(
            facts.next_step(&running_ref, NOW + SERIES_FRESH_SECS - 1, now),
            Step::Known {
                until: NOW + SERIES_FRESH_SECS
            }
        );
        assert_eq!(
            facts.next_step(&running_ref, NOW + SERIES_FRESH_SECS, now),
            Step::Ask(title_query(true, "61"))
        );
        let dir = temp_dir("ended_lifetime");
        let file = FactsFile::new(&dir);
        let ticket = file.ticket(&mut facts, NOW, &[]);
        assert!(file.write(ticket));
        let at29 = file.load(NOW + 29 * 86_400);
        assert!(at29.dates_for(&ended_ref).is_some());
        assert!(at29.dates_for(&running_ref).is_none());
        let at31 = file.load(NOW + 31 * 86_400);
        assert!(at31.dates_for(&ended_ref).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_file_without_trending_fields_loads() {
        let dir = temp_dir("old_file");
        let file = FactsFile::new(&dir);
        let old = serde_json::json!({
            "titles": {
                "series:10": {
                    "at": NOW,
                    "dates": {"release_date": "2020-01-01", "last_episode_date": "2026-01-02"}
                }
            },
            "ids": {
                "film:tt5": {"at": NOW, "tmdb_id": "55"}
            }
        });
        fs::write(&file.path, serde_json::to_vec(&old).unwrap()).unwrap();
        let loaded = file.load(NOW);
        let dates = loaded
            .dates_for(&title_ref(true, Some("10"), None))
            .expect("title loaded");
        assert_eq!(dates.last_episode_date.as_deref(), Some("2026-01-02"));
        assert_eq!(dates.season_start, None);
        assert!(!dates.miniseries);
        assert!(!dates.ended);
        assert_eq!(
            loaded.tmdb_id_of(&title_ref(false, None, Some("tt5"))),
            Some("55")
        );
        assert!(!loaded.is_trending(&title_ref(false, Some("55"), None)));
        assert_eq!(
            loaded.trending_step(false, NOW, Instant::now()),
            Step::Ask(FactsQuery::Trending { series: false })
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn trending_finish_reports_when_ranking_changed() {
        let now = Instant::now();
        let mut facts = LabelFacts::default();
        let query = FactsQuery::Trending { series: false };
        assert!(facts.start(&query));
        assert!(facts.finish(
            &query,
            &FactsOutcome::Answer(FactsAnswer::Trending(vec![ranked("1", &["A"])])),
            NOW,
            now
        ));
        assert!(facts.is_dirty());
        assert!(facts.start(&query));
        assert!(!facts.finish(
            &query,
            &FactsOutcome::Answer(FactsAnswer::Trending(vec![ranked("1", &["A"])])),
            NOW + 1,
            now
        ));
        assert!(facts.start(&query));
        assert!(facts.finish(
            &query,
            &FactsOutcome::Answer(FactsAnswer::Trending(vec![
                ranked("bad", &[]),
                ranked("2", &["B"])
            ])),
            NOW + 2,
            now
        ));
        assert!(facts.is_trending(&title_ref(false, Some("2"), None)));
        assert!(!facts.is_trending(&title_ref(false, Some("1"), None)));
        // A wrong answer kind counts as failed.
        assert!(facts.start(&query));
        assert!(!facts.finish(
            &query,
            &FactsOutcome::Answer(FactsAnswer::Dates(TitleDates::default())),
            NOW + 3,
            now
        ));
        let title_q = title_query(false, "2");
        assert!(facts.start(&title_q));
        assert!(!facts.finish(
            &title_q,
            &FactsOutcome::Answer(FactsAnswer::Trending(vec![ranked("9", &[])])),
            NOW + 4,
            now
        ));
    }

    #[test]
    fn next_id_step_never_asks_the_title() {
        let now = Instant::now();
        let mut facts = LabelFacts::default();
        let title = title_ref(false, None, Some("tt77"));
        let find = find_query(false, "tt77");
        assert_eq!(
            facts.next_id_step(&title, NOW, now),
            Step::Ask(find.clone())
        );
        assert!(facts.start(&find));
        facts.finish(
            &find,
            &FactsOutcome::Answer(FactsAnswer::TmdbId(Some("77".to_string()))),
            NOW,
            now,
        );
        assert_eq!(
            facts.next_id_step(&title, NOW + 1, now),
            Step::Known {
                until: NOW + FILM_FRESH_SECS
            }
        );
        assert_eq!(
            facts.next_id_step(&title, NOW + FILM_FRESH_SECS, now),
            Step::Ask(find)
        );
        let known_id = title_ref(false, Some("77"), Some("tt77"));
        assert_eq!(facts.next_id_step(&known_id, NOW, now), Step::Nothing);
    }
}

