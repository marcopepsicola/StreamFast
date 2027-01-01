//! Picks at most one label for a poster from a title's facts and the profile's watched history.
//! Pure: no UI, network, clock, files or logging.
//!
//! Rules approved by the developer in phase 2.7; the numbers are the constants below.
//! One label per poster, the first rule that holds wins. "Today" is the UTC date.
//! 1. "Nuova uscita": film released, or series first aired, 0 to 45 days ago. A new
//!    series says this, not "Nuovi episodi".
//! 2. "Nuovi episodi": series only, last episode aired 0 to 14 days ago.
//! 3. "Vincitore Oscar" / "Candidato Oscar": a title that won or was only nominated for
//!    an Academy Award. The fact comes from the catalog's awards text when it names an
//!    Oscar, otherwise from the list `assets/oscars.txt` built into the app.
//! 4. "Dal regista X": films only, the first of the film's directors with at least one
//!    title already watched by the profile.
//! 5. "Con X": films and series, the first of the title's first three actors found in
//!    at least two titles already watched by the profile.
//!
//! - Rules 4 and 5 suggest: a title already watched or started never gets them; the
//!   Oscar label is a fact, so it also shows on a title already watched or started.
//! - No label from a future date or from missing data, never a guess. 1 January means
//!   "day unknown": AIOStreams turns a bare year into it.
//! - Dates and people come from the instance, TMDB only fills what it lacks; the last
//!   episode's date comes only from TMDB.
//! - One profile's watched people never mix with another's.
//! - "Continua a guardare" has no labels: its wide cards never ask for one.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::label_facts::{FactsFile, LabelFacts, Step, Ticket, TitleRef, MAX_OPEN_FACTS};
use crate::oscars::{self, Oscar};
use crate::tmdb_search::{valid_imdb_id, valid_tmdb_id, FactsOutcome, FactsQuery, TitleDates};
use crate::tmdb_titles::days_between;
use crate::types::CatalogItem;
use crate::ui::is_series;

pub const NEW_RELEASE_DAYS: i64 = 45;
pub const NEW_EPISODES_DAYS: i64 = 14;
pub const LEADING_ACTORS: usize = 3;
pub const MIN_TITLES_FOR_ACTOR: usize = 2;
pub const MIN_TITLES_FOR_DIRECTOR: usize = 1;
/// How long a poster must stay in view before its facts are asked.
pub const IN_VIEW_FOR: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PosterLabel {
    NewRelease,
    NewEpisodes,
    OscarWinner,
    OscarNominee,
    ByDirector(String),
    WithActor(String),
}

impl PosterLabel {
    pub fn text(&self) -> String {
        match self {
            PosterLabel::NewRelease => "Nuova uscita".to_string(),
            PosterLabel::NewEpisodes => "Nuovi episodi".to_string(),
            PosterLabel::OscarWinner => "Vincitore Oscar".to_string(),
            PosterLabel::OscarNominee => "Candidato Oscar".to_string(),
            PosterLabel::ByDirector(name) => format!("Dal regista {name}"),
            PosterLabel::WithActor(name) => format!("Con {name}"),
        }
    }
}

/// People of the titles one profile has watched, with the number of titles for each.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchedPeople {
    #[serde(default)]
    directors: HashMap<String, usize>,
    #[serde(default)]
    actors: HashMap<String, usize>,
}

impl WatchedPeople {
    /// Adds the people of one title. The caller adds each watched title once;
    /// repeated names in the same title count once per role.
    pub fn add_title(&mut self, directors: &[String], cast: &[String]) {
        count_names(&mut self.directors, directors);
        count_names(&mut self.actors, cast);
    }

    /// Removes the people of one title; counts never fall below zero and a name
    /// at zero leaves the map.
    pub fn remove_title(&mut self, directors: &[String], cast: &[String]) {
        uncount_names(&mut self.directors, directors);
        uncount_names(&mut self.actors, cast);
    }

    /// Whether some director was watched at least `MIN_TITLES_FOR_DIRECTOR` times.
    pub fn has_director(&self) -> bool {
        self.directors
            .values()
            .any(|&count| count >= MIN_TITLES_FOR_DIRECTOR)
    }

    /// Whether some actor was watched at least `MIN_TITLES_FOR_ACTOR` times.
    pub fn has_actor(&self) -> bool {
        self.actors.values().any(|&count| count >= MIN_TITLES_FOR_ACTOR)
    }
}

fn count_names(counts: &mut HashMap<String, usize>, names: &[String]) {
    let mut seen: Vec<String> = Vec::new();
    for raw in names {
        let key = normalize(raw);
        if key.is_empty() || seen.contains(&key) {
            continue;
        }
        seen.push(key.clone());
        *counts.entry(key).or_insert(0) += 1;
    }
}

fn uncount_names(counts: &mut HashMap<String, usize>, names: &[String]) {
    let mut seen: Vec<String> = Vec::new();
    for raw in names {
        let key = normalize(raw);
        if key.is_empty() || seen.contains(&key) {
            continue;
        }
        seen.push(key.clone());
        if let Some(count) = counts.get_mut(&key) {
            if *count <= 1 {
                counts.remove(&key);
            } else {
                *count -= 1;
            }
        }
    }
}

/// Keys of an item: its id and its provider ids typed by film or series.
/// Two items are the same title when they share a key (the rule of `same_title`).
fn item_keys(item: &CatalogItem) -> Vec<String> {
    let mut keys = Vec::with_capacity(3);
    keys.push(format!("id:{}", item.id));
    let kind = if is_series(&item.media_type) {
        "series"
    } else {
        "film"
    };
    if let Some(imdb) = item.imdb_id.as_deref().filter(|s| !s.is_empty()) {
        keys.push(format!("{kind}:imdb:{imdb}"));
    }
    if let Some(tmdb) = item.tmdb_id.as_deref().filter(|s| !s.is_empty()) {
        keys.push(format!("{kind}:tmdb:{tmdb}"));
    }
    keys
}

/// Titles a profile has watched and the people of those titles.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WatchedTitles {
    /// Day of the last request, YYYY-MM-DD; empty when never requested.
    #[serde(default)]
    pub day: String,
    /// The keys of each title.
    #[serde(default)]
    pub titles: Vec<Vec<String>>,
    #[serde(default)]
    pub people: WatchedPeople,
    #[serde(skip)]
    keys: HashSet<String>,
}

impl PartialEq for WatchedTitles {
    fn eq(&self, other: &Self) -> bool {
        self.day == other.day && self.titles == other.titles && self.people == other.people
    }
}

impl Eq for WatchedTitles {}

impl WatchedTitles {
    pub fn from_items(day: &str, items: &[CatalogItem]) -> Self {
        let mut watched = Self {
            day: day.to_string(),
            ..Self::default()
        };
        for item in items {
            watched.add(item);
        }
        watched
    }

    /// Adds one title; false and nothing changed when a title sharing a key is already there.
    pub fn add(&mut self, item: &CatalogItem) -> bool {
        let keys = item_keys(item);
        if keys.iter().any(|key| self.keys.contains(key)) {
            return false;
        }
        for key in &keys {
            self.keys.insert(key.clone());
        }
        self.titles.push(keys);
        self.people.add_title(&item.directors, &item.cast);
        true
    }

    /// Adds a title of which only the id is known, with no people.
    pub fn add_id(&mut self, id: &str) -> bool {
        let key = format!("id:{id}");
        if !self.keys.insert(key.clone()) {
            return false;
        }
        self.titles.push(vec![key]);
        true
    }

    /// Drops the titles sharing a key with `item`; when any was dropped, takes
    /// the item's people away once.
    pub fn remove(&mut self, item: &CatalogItem) -> bool {
        let keys = item_keys(item);
        let mut dropped = false;
        let mut kept = Vec::with_capacity(self.titles.len());
        for title in self.titles.drain(..) {
            if title.iter().any(|key| keys.contains(key)) {
                for key in &title {
                    self.keys.remove(key);
                }
                dropped = true;
            } else {
                kept.push(title);
            }
        }
        self.titles = kept;
        if dropped {
            self.people.remove_title(&item.directors, &item.cast);
        }
        dropped
    }

    pub fn contains(&self, item: &CatalogItem) -> bool {
        item_keys(item).iter().any(|key| self.keys.contains(key))
    }

    /// Rebuilds the key set from the stored titles, after loading from disk.
    pub(crate) fn rebuild_keys(&mut self) {
        self.keys.clear();
        for title in &self.titles {
            for key in title {
                self.keys.insert(key.clone());
            }
        }
    }

    /// Drops every key and every name for which `bad` is true; a title left
    /// without keys is dropped too.
    pub(crate) fn scrub(&mut self, bad: impl Fn(&str) -> bool) {
        self.titles.retain_mut(|keys| {
            keys.retain(|key| !bad(key));
            !keys.is_empty()
        });
        self.people.directors.retain(|name, _| !bad(name));
        self.people.actors.retain(|name, _| !bad(name));
        self.rebuild_keys();
    }
}

#[derive(Debug, Clone, Default)]
pub struct TitleFacts<'a> {
    pub is_series: bool,
    /// Watched to the end or started by the profile.
    pub already_watched: bool,
    /// Film release, or first episode of a series.
    pub release_date: Option<&'a str>,
    /// Last aired episode; read only for series.
    pub last_episode_date: Option<&'a str>,
    pub oscar: Option<Oscar>,
    pub directors: &'a [String],
    pub cast: &'a [String],
}

pub fn pick_label(title: &TitleFacts<'_>, watched: &WatchedPeople, today: &str) -> Option<PosterLabel> {
    if let Some(date) = title.release_date {
        if recent_date(date, today, NEW_RELEASE_DAYS) {
            return Some(PosterLabel::NewRelease);
        }
    }
    if title.is_series {
        if let Some(date) = title.last_episode_date {
            if recent_date(date, today, NEW_EPISODES_DAYS) {
                return Some(PosterLabel::NewEpisodes);
            }
        }
    }
    if let Some(oscar) = title.oscar {
        return Some(match oscar {
            Oscar::Winner => PosterLabel::OscarWinner,
            Oscar::Nominee => PosterLabel::OscarNominee,
        });
    }
    if !title.is_series && !title.already_watched {
        for name in title.directors {
            let key = normalize(name);
            if key.is_empty() {
                continue;
            }
            let count = watched.directors.get(&key).copied().unwrap_or(0);
            if count >= MIN_TITLES_FOR_DIRECTOR {
                return Some(PosterLabel::ByDirector(collapse(name)));
            }
        }
    }
    if !title.already_watched {
        let mut places = 0usize;
        for name in title.cast {
            let key = normalize(name);
            if key.is_empty() {
                continue;
            }
            if places >= LEADING_ACTORS {
                break;
            }
            places += 1;
            let count = watched.actors.get(&key).copied().unwrap_or(0);
            if count >= MIN_TITLES_FOR_ACTOR {
                return Some(PosterLabel::WithActor(collapse(name)));
            }
        }
    }
    None
}

/// Whether TMDB's facts for this title could add a label the instance cannot give.
pub fn needs_facts(
    item: &CatalogItem,
    already_watched: bool,
    has_director: bool,
    has_actor: bool,
    today: &str,
) -> bool {
    let has_tmdb = item.tmdb_id.as_deref().is_some_and(valid_tmdb_id);
    let has_imdb = item.imdb_id.as_deref().is_some_and(valid_imdb_id);
    if !has_tmdb && !has_imdb {
        return false;
    }
    if item.episode_of.is_some() {
        return false;
    }
    if let Some(date) = item.release_date.as_deref() {
        if recent_date(date, today, NEW_RELEASE_DAYS) {
            return false;
        }
    }
    if is_series(&item.media_type) {
        return !item.series_ended;
    }
    let date_missing_or_january = item
        .release_date
        .as_deref()
        .map_or(true, |date| date.is_empty() || is_january_first(date));
    if date_missing_or_january && year_is_recent(item, today) {
        return true;
    }
    !already_watched
        && oscars::of(item).is_none()
        && ((item.directors.is_empty() && has_director)
            || (item.cast.is_empty() && has_actor))
}

fn year_is_recent(item: &CatalogItem, today: &str) -> bool {
    let Some(today_year) = first_four_digits(today) else {
        return false;
    };
    let Some(year) = item
        .release_date
        .as_deref()
        .and_then(first_four_digits)
        .or_else(|| item.release_info.as_deref().and_then(first_four_digits))
    else {
        return false;
    };
    year == today_year || year + 1 == today_year
}

fn first_four_digits(text: &str) -> Option<i64> {
    let head = text.get(..4)?;
    if !head.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    head.parse().ok()
}

/// The facts a label text came from, with that text; `text` is `None` when no label applies.
#[derive(Debug, Clone, PartialEq, Eq)]
struct KnownLabel {
    is_series: bool,
    release_date: Option<String>,
    imdb_id: Option<String>,
    tmdb_id: Option<String>,
    progress: bool,
    directors: Vec<String>,
    cast: Vec<String>,
    series_ended: bool,
    release_info: Option<String>,
    episode_of: bool,
    oscar_in_awards: Option<Oscar>,
    needs: bool,
    text: Option<String>,
}

impl KnownLabel {
    fn matches(&self, item: &CatalogItem) -> bool {
        self.is_series == is_series(&item.media_type)
            && self.release_date == item.release_date
            && self.imdb_id == item.imdb_id
            && self.tmdb_id == item.tmdb_id
            && self.progress == item.progress_percent.is_some()
            && self.directors == item.directors
            && self.cast == item.cast
            && self.series_ended == item.series_ended
            && self.release_info == item.release_info
            && self.episode_of == item.episode_of.is_some()
            && self.oscar_in_awards == item.oscar_in_awards
    }
}

/// A poster in view whose label may need TMDB's facts.
#[derive(Debug, Clone)]
struct InView {
    id: String,
    title: TitleRef,
    since: Instant,
    frame: u64,
    known_until: u64,
}

/// The queries to send now and the wait until another poster becomes due.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Due {
    pub ask: Vec<FactsQuery>,
    pub next_in: Option<Duration>,
    /// Some poster old enough has a question that was not started now.
    pub waiting: bool,
}

/// The label text of each title, worked out once and redone when its facts, the day or the profile change.
#[derive(Debug, Clone)]
pub struct PosterLabels {
    enabled: bool,
    today: String,
    watched: WatchedTitles,
    known: HashMap<String, KnownLabel>,
    has_director: bool,
    has_actor: bool,
    facts: LabelFacts,
    view: Vec<InView>,
    frame_no: u64,
    frame_at: Option<Instant>,
    /// Bumped by `forget`: answers to questions started before a profile change are stale.
    session: u64,
    open_session: HashMap<FactsQuery, u64>,
    #[cfg(test)]
    worked_out: usize,
}

impl Default for PosterLabels {
    fn default() -> Self {
        Self::new()
    }
}

impl PosterLabels {
    /// Labels on, no day yet: the first `set_day` sets it and starts the memory empty.
    pub fn new() -> Self {
        Self {
            enabled: true,
            today: String::new(),
            watched: WatchedTitles::default(),
            known: HashMap::new(),
            has_director: false,
            has_actor: false,
            facts: LabelFacts::default(),
            view: Vec::new(),
            frame_no: 0,
            frame_at: None,
            session: 0,
            open_session: HashMap::new(),
            #[cfg(test)]
            worked_out: 0,
        }
    }

    pub fn set_day(&mut self, enabled: bool, today: &str) {
        if self.today != today {
            self.known.clear();
        }
        self.enabled = enabled;
        self.today.clear();
        self.today.push_str(today);
    }

    /// Replaces the watched titles; a change of titles or people forgets the
    /// remembered labels, a different day alone keeps them.
    pub fn set_watched(&mut self, watched: WatchedTitles) {
        let mut watched = watched;
        watched.rebuild_keys();
        if self.watched.titles != watched.titles || self.watched.people != watched.people {
            self.known.clear();
        }
        self.has_director = watched.people.has_director();
        self.has_actor = watched.people.has_actor();
        self.watched = watched;
    }

    pub fn facts(&self) -> &LabelFacts {
        &self.facts
    }

    pub fn set_facts(&mut self, mut facts: LabelFacts) {
        facts.adopt_open(&self.facts);
        self.facts = facts;
        self.known.clear();
        for entry in &mut self.view {
            entry.known_until = 0;
        }
    }

    /// Says the facts in memory need no save without dropping them.
    pub fn mark_facts_saved(&mut self) {
        self.facts.mark_saved();
    }

    pub fn clear_failed_facts(&mut self) {
        self.facts.clear_failed();
    }

    /// Makes the snapshot ticket for the facts file; clears the dirty flag.
    pub fn ticket_facts(&mut self, file: &FactsFile, now_secs: u64, secrets: &[String]) -> Ticket {
        file.ticket(&mut self.facts, now_secs, secrets)
    }

    pub fn finish(
        &mut self,
        query: &FactsQuery,
        outcome: &FactsOutcome,
        now_secs: u64,
        now: Instant,
    ) -> bool {
        self.open_session.remove(query);
        let changed = self.facts.finish(query, outcome, now_secs, now);
        if changed {
            self.known.clear();
        }
        changed
    }

    pub fn drop_open(&mut self, query: &FactsQuery) {
        self.open_session.remove(query);
        self.facts.drop_open(query);
    }

    /// Whether the question was started since the last `forget`.
    pub fn answer_is_current(&self, query: &FactsQuery) -> bool {
        self.open_session.get(query) == Some(&self.session)
    }

    pub fn begin_frame(&mut self, now: Instant) {
        self.frame_no = self.frame_no.wrapping_add(1);
        self.frame_at = Some(now);
    }

    pub fn text_for(&mut self, item: &CatalogItem) -> Option<&str> {
        if !self.enabled {
            return None;
        }
        let hit = matches!(self.known.get(&item.id), Some(known) if known.matches(item));
        if !hit {
            let is_series_item = is_series(&item.media_type);
            let already_watched =
                self.watched.contains(item) || item.progress_percent.is_some();
            let needs = needs_facts(
                item,
                already_watched,
                self.has_director,
                self.has_actor,
                &self.today,
            );
            let tmdb: Option<&TitleDates> = if needs {
                let title_ref = TitleRef {
                    series: is_series_item,
                    tmdb_id: item.tmdb_id.clone(),
                    imdb_id: item.imdb_id.clone(),
                };
                self.facts.dates_for(&title_ref)
            } else {
                None
            };
            let item_date = item.release_date.as_deref();
            let release_date = if item_date
                .map_or(true, |date| date.is_empty() || is_january_first(date))
            {
                tmdb.and_then(|dates| dates.release_date.as_deref())
                    .filter(|date| !date.is_empty())
                    .or(item_date)
            } else {
                item_date
            };
            let directors: &[String] = if item.directors.is_empty() {
                tmdb.map(|dates| dates.directors.as_slice()).unwrap_or(&[])
            } else {
                &item.directors
            };
            let cast: &[String] = if item.cast.is_empty() {
                tmdb.map(|dates| dates.cast.as_slice()).unwrap_or(&[])
            } else {
                &item.cast
            };
            let last_episode_date = tmdb.and_then(|dates| dates.last_episode_date.as_deref());
            let facts = TitleFacts {
                is_series: is_series_item,
                already_watched,
                release_date,
                last_episode_date,
                oscar: oscars::of(item),
                directors,
                cast,
            };
            let text = pick_label(&facts, &self.watched.people, &self.today)
                .map(|label| label.text());
            #[cfg(test)]
            {
                self.worked_out += 1;
            }
            let known = KnownLabel {
                is_series: is_series_item,
                release_date: item.release_date.clone(),
                imdb_id: item.imdb_id.clone(),
                tmdb_id: item.tmdb_id.clone(),
                progress: item.progress_percent.is_some(),
                directors: item.directors.clone(),
                cast: item.cast.clone(),
                series_ended: item.series_ended,
                release_info: item.release_info.clone(),
                episode_of: item.episode_of.is_some(),
                oscar_in_awards: item.oscar_in_awards,
                needs,
                text,
            };
            self.known.insert(item.id.clone(), known);
        }
        let needs = self
            .known
            .get(&item.id)
            .map(|known| known.needs)
            .unwrap_or(false);
        if needs {
            self.note_in_view(item);
        }
        self.known
            .get(&item.id)
            .and_then(|known| known.text.as_deref())
    }

    fn note_in_view(&mut self, item: &CatalogItem) {
        let Some(frame_at) = self.frame_at else {
            return;
        };
        let series = is_series(&item.media_type);
        if let Some(entry) = self.view.iter_mut().find(|entry| entry.id == item.id) {
            let last = entry.frame;
            entry.frame = self.frame_no;
            let away = last != self.frame_no
                && last != self.frame_no.wrapping_sub(1);
            if away
                || entry.title.series != series
                || entry.title.tmdb_id.as_deref() != item.tmdb_id.as_deref()
                || entry.title.imdb_id.as_deref() != item.imdb_id.as_deref()
            {
                entry.title = TitleRef {
                    series,
                    tmdb_id: item.tmdb_id.clone(),
                    imdb_id: item.imdb_id.clone(),
                };
                entry.since = frame_at;
                entry.known_until = 0;
            }
        } else {
            self.view.push(InView {
                id: item.id.clone(),
                title: TitleRef {
                    series,
                    tmdb_id: item.tmdb_id.clone(),
                    imdb_id: item.imdb_id.clone(),
                },
                since: frame_at,
                frame: self.frame_no,
                known_until: 0,
            });
        }
    }

    /// Called after drawing: drops posters not seen this frame and picks the
    /// queries of the posters in view long enough, within the free places.
    /// With `can_ask` false it still drops the posters left and gives `next_in`,
    /// but starts nothing and leaves `ask` empty.
    pub fn due(&mut self, now_secs: u64, can_ask: bool) -> Due {
        if !self.enabled || self.view.is_empty() {
            return Due::default();
        }
        let Some(frame_at) = self.frame_at else {
            return Due::default();
        };
        let frame = self.frame_no;
        self.view.retain(|entry| entry.frame == frame);
        if self.view.is_empty() {
            return Due::default();
        }
        let mut ask = Vec::new();
        let mut budget = if can_ask {
            MAX_OPEN_FACTS.saturating_sub(self.facts.open_count())
        } else {
            0
        };
        let mut next_in: Option<Duration> = None;
        let mut waiting = false;
        for index in 0..self.view.len() {
            let age = frame_at.saturating_duration_since(self.view[index].since);
            if age < IN_VIEW_FOR {
                let left = IN_VIEW_FOR - age;
                next_in = Some(match next_in {
                    Some(current) if current <= left => current,
                    _ => left,
                });
                continue;
            }
            if now_secs < self.view[index].known_until {
                continue;
            }
            match self
                .facts
                .next_step(&self.view[index].title, now_secs, frame_at)
            {
                Step::Known { until } => {
                    self.view[index].known_until = until;
                }
                Step::Ask(query) => {
                    if can_ask && budget > 0 && self.facts.start(&query) {
                        budget -= 1;
                        self.open_session.insert(query.clone(), self.session);
                        ask.push(query);
                    } else {
                        waiting = true;
                    }
                }
                Step::Wait | Step::Nothing => {}
            }
        }
        Due {
            ask,
            next_in,
            waiting,
        }
    }

    /// Clears the profile's watched titles and remembered labels; the TMDB
    /// facts stay, because they are about titles and not about a profile.
    pub fn forget(&mut self) {
        self.known.clear();
        self.watched = WatchedTitles::default();
        self.has_director = false;
        self.has_actor = false;
        self.session = self.session.wrapping_add(1);
    }

    pub fn forget_facts(&mut self) {
        self.facts.forget();
        self.known.clear();
        for entry in &mut self.view {
            entry.known_until = 0;
        }
    }
}

fn recent_date(date: &str, today: &str, max_days: i64) -> bool {
    if is_january_first(date) {
        return false;
    }
    matches!(days_between(date, today), Some(delta) if (0..=max_days).contains(&delta))
}

fn is_january_first(date: &str) -> bool {
    date.get(..10).is_some_and(|head| head.ends_with("-01-01"))
}

fn normalize(name: &str) -> String {
    collapse(name).to_lowercase()
}

fn collapse(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const TODAY: &str = "2026-12-31";

    fn names(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    fn film<'a>(
        release_date: Option<&'a str>,
        directors: &'a [String],
        cast: &'a [String],
    ) -> TitleFacts<'a> {
        TitleFacts {
            is_series: false,
            already_watched: false,
            release_date,
            last_episode_date: None,
            oscar: None,
            directors,
            cast,
        }
    }

    fn series<'a>(
        release_date: Option<&'a str>,
        last_episode_date: Option<&'a str>,
        directors: &'a [String],
        cast: &'a [String],
    ) -> TitleFacts<'a> {
        TitleFacts {
            is_series: true,
            already_watched: false,
            release_date,
            last_episode_date,
            oscar: None,
            directors,
            cast,
        }
    }

    fn watched_titles(titles: &[(&[&str], &[&str])]) -> WatchedPeople {
        let mut watched = WatchedPeople::default();
        for (directors, cast) in titles {
            watched.add_title(&names(directors), &names(cast));
        }
        watched
    }

    #[test]
    fn test_film_released_today_gets_new_release() {
        let title = film(Some("2026-12-31"), &[], &[]);
        assert_eq!(
            pick_label(&title, &WatchedPeople::default(), TODAY),
            Some(PosterLabel::NewRelease)
        );
    }

    #[test]
    fn test_film_released_45_days_ago_gets_new_release() {
        let title = film(Some("2026-11-16"), &[], &[]);
        assert_eq!(
            pick_label(&title, &WatchedPeople::default(), TODAY),
            Some(PosterLabel::NewRelease)
        );
    }

    #[test]
    fn test_film_released_46_days_ago_gets_no_label() {
        let title = film(Some("2026-11-15"), &[], &[]);
        assert_eq!(pick_label(&title, &WatchedPeople::default(), TODAY), None);
    }

    #[test]
    fn test_film_released_tomorrow_gets_no_label() {
        let title = film(Some("2026-12-11"), &[], &[]);
        assert_eq!(pick_label(&title, &WatchedPeople::default(), "2026-12-10"), None);
    }

    #[test]
    fn test_series_last_episode_today_gets_new_episodes() {
        let title = series(None, Some("2026-12-31"), &[], &[]);
        assert_eq!(
            pick_label(&title, &WatchedPeople::default(), TODAY),
            Some(PosterLabel::NewEpisodes)
        );
    }

    #[test]
    fn test_series_last_episode_14_days_ago_gets_new_episodes() {
        let title = series(None, Some("2026-12-17"), &[], &[]);
        assert_eq!(
            pick_label(&title, &WatchedPeople::default(), TODAY),
            Some(PosterLabel::NewEpisodes)
        );
    }

    #[test]
    fn test_series_last_episode_15_days_ago_gets_no_label() {
        let title = series(None, Some("2026-12-16"), &[], &[]);
        assert_eq!(pick_label(&title, &WatchedPeople::default(), TODAY), None);
    }

    #[test]
    fn test_series_last_episode_tomorrow_gets_no_label() {
        let title = series(None, Some("2026-12-11"), &[], &[]);
        assert_eq!(pick_label(&title, &WatchedPeople::default(), "2026-12-10"), None);
    }

    #[test]
    fn test_january_first_release_date_gets_no_label() {
        let title = film(Some("2026-01-01"), &[], &[]);
        assert_eq!(pick_label(&title, &WatchedPeople::default(), "2026-01-03"), None);
    }

    #[test]
    fn test_january_first_last_episode_date_gets_no_label() {
        let title = series(None, Some("2026-01-01"), &[], &[]);
        assert_eq!(pick_label(&title, &WatchedPeople::default(), "2026-01-03"), None);
    }

    #[test]
    fn test_today_january_first_still_labels_december_release() {
        let title = film(Some("2025-12-20"), &[], &[]);
        assert_eq!(
            pick_label(&title, &WatchedPeople::default(), "2026-01-01"),
            Some(PosterLabel::NewRelease)
        );
    }

    #[test]
    fn test_broken_release_date_gets_no_label() {
        let broken = film(Some("2026-12-1"), &[], &[]);
        assert_eq!(pick_label(&broken, &WatchedPeople::default(), TODAY), None);
        let letters = film(Some("not-a-date"), &[], &[]);
        assert_eq!(pick_label(&letters, &WatchedPeople::default(), TODAY), None);
        let month = film(Some("2026-13-01"), &[], &[]);
        assert_eq!(pick_label(&month, &WatchedPeople::default(), "2026-12-10"), None);
    }

    #[test]
    fn test_impossible_release_and_episode_dates_get_no_label() {
        let title = film(Some("2026-02-30"), &[], &[]);
        assert_eq!(pick_label(&title, &WatchedPeople::default(), "2026-03-05"), None);
        let episode = series(None, Some("2026-02-30"), &[], &[]);
        assert_eq!(pick_label(&episode, &WatchedPeople::default(), "2026-03-05"), None);
    }

    #[test]
    fn test_empty_dates_get_no_label() {
        let title = film(Some(""), &[], &[]);
        assert_eq!(pick_label(&title, &WatchedPeople::default(), TODAY), None);
        let episode = series(None, Some(""), &[], &[]);
        assert_eq!(pick_label(&episode, &WatchedPeople::default(), TODAY), None);
    }

    #[test]
    fn test_broken_today_gets_no_label() {
        let title = film(Some("2026-12-30"), &[], &[]);
        assert_eq!(pick_label(&title, &WatchedPeople::default(), "today"), None);
        assert_eq!(pick_label(&title, &WatchedPeople::default(), "2026-02-30"), None);
    }

    #[test]
    fn test_date_with_time_suffix_gets_label() {
        let title = film(Some("2026-12-01T00:00:00.000Z"), &[], &[]);
        assert_eq!(
            pick_label(&title, &WatchedPeople::default(), "2026-12-03"),
            Some(PosterLabel::NewRelease)
        );
        let episode = series(None, Some("2026-12-01T00:00:00.000Z"), &[], &[]);
        assert_eq!(
            pick_label(&episode, &WatchedPeople::default(), "2026-12-03"),
            Some(PosterLabel::NewEpisodes)
        );
    }

    #[test]
    fn test_debut_series_gets_new_release_before_other_rules() {
        let directors = names(&["Bea Director"]);
        let cast = names(&["Alice Actor"]);
        let watched = watched_titles(&[
            (&["Bea Director"], &[]),
            (&[], &["Alice Actor"]),
            (&[], &["Alice Actor"]),
        ]);
        let title = series(
            Some("2026-12-20"),
            Some("2026-12-30"),
            &directors,
            &cast,
        );
        assert_eq!(
            pick_label(&title, &watched, TODAY),
            Some(PosterLabel::NewRelease)
        );
    }

    #[test]
    fn test_new_episodes_before_with_actor() {
        let cast = names(&["Alice Actor"]);
        let watched = watched_titles(&[(&[], &["Alice Actor"]), (&[], &["Alice Actor"])]);
        let title = series(Some("2020-01-01"), Some("2026-12-30"), &[], &cast);
        assert_eq!(
            pick_label(&title, &watched, TODAY),
            Some(PosterLabel::NewEpisodes)
        );
    }

    #[test]
    fn test_new_release_before_by_director() {
        let directors = names(&["Bea Director"]);
        let watched = watched_titles(&[(&["Bea Director"], &[])]);
        let title = film(Some("2026-12-20"), &directors, &[]);
        assert_eq!(
            pick_label(&title, &watched, TODAY),
            Some(PosterLabel::NewRelease)
        );
    }

    #[test]
    fn test_by_director_before_with_actor() {
        let directors = names(&["Bea Director"]);
        let cast = names(&["Alice Actor"]);
        let watched = watched_titles(&[
            (&["Bea Director"], &[]),
            (&[], &["Alice Actor"]),
            (&[], &["Alice Actor"]),
        ]);
        let title = film(Some("2020-01-01"), &directors, &cast);
        assert_eq!(
            pick_label(&title, &watched, TODAY),
            Some(PosterLabel::ByDirector("Bea Director".to_string()))
        );
    }

    #[test]
    fn test_series_debut_with_both_dates_recent_gets_new_release() {
        let title = series(Some("2026-12-30"), Some("2026-12-30"), &[], &[]);
        assert_eq!(
            pick_label(&title, &WatchedPeople::default(), TODAY),
            Some(PosterLabel::NewRelease)
        );
    }

    #[test]
    fn test_film_with_recent_last_episode_date_gets_no_label() {
        let mut title = film(Some("2020-01-01"), &[], &[]);
        title.last_episode_date = Some("2026-12-30");
        assert_eq!(pick_label(&title, &WatchedPeople::default(), TODAY), None);
    }

    #[test]
    fn test_series_with_watched_director_gets_no_label() {
        let directors = names(&["Bea Director"]);
        let watched = watched_titles(&[(&["Bea Director"], &[])]);
        let title = series(Some("2020-01-01"), Some("2020-01-01"), &directors, &[]);
        assert_eq!(pick_label(&title, &watched, TODAY), None);
    }

    #[test]
    fn test_future_release_still_allows_director_label() {
        let directors = names(&["Bea Director"]);
        let watched = watched_titles(&[(&["Bea Director"], &[])]);
        let title = film(Some("2026-12-11"), &directors, &[]);
        assert_eq!(
            pick_label(&title, &watched, "2026-12-10"),
            Some(PosterLabel::ByDirector("Bea Director".to_string()))
        );
    }

    #[test]
    fn test_missing_release_still_allows_director_label() {
        let directors = names(&["Bea Director"]);
        let watched = watched_titles(&[(&["Bea Director"], &[])]);
        let title = film(None, &directors, &[]);
        assert_eq!(
            pick_label(&title, &watched, TODAY),
            Some(PosterLabel::ByDirector("Bea Director".to_string()))
        );
    }

    #[test]
    fn test_first_matching_director_wins() {
        let directors = names(&["Nobody", "Bea", "Cara"]);
        let watched = watched_titles(&[(&["Bea"], &[]), (&["Cara"], &[])]);
        let title = film(Some("2020-01-01"), &directors, &[]);
        assert_eq!(
            pick_label(&title, &watched, TODAY),
            Some(PosterLabel::ByDirector("Bea".to_string()))
        );
    }

    #[test]
    fn test_director_watched_once_is_enough() {
        let directors = names(&["Bea"]);
        let watched = watched_titles(&[(&["Bea"], &[])]);
        let title = film(Some("2020-01-01"), &directors, &[]);
        assert_eq!(
            pick_label(&title, &watched, TODAY),
            Some(PosterLabel::ByDirector("Bea".to_string()))
        );
    }

    #[test]
    fn test_actor_watched_once_gets_no_label() {
        let cast = names(&["Alice"]);
        let watched = watched_titles(&[(&[], &["Alice"])]);
        let title = film(Some("2020-01-01"), &[], &cast);
        assert_eq!(pick_label(&title, &watched, TODAY), None);
    }

    #[test]
    fn test_actor_watched_twice_gets_label() {
        let cast = names(&["Alice"]);
        let watched = watched_titles(&[(&[], &["Alice"]), (&[], &["Alice"])]);
        let title = film(Some("2020-01-01"), &[], &cast);
        assert_eq!(
            pick_label(&title, &watched, TODAY),
            Some(PosterLabel::WithActor("Alice".to_string()))
        );
    }

    #[test]
    fn test_same_actor_listed_twice_in_one_title_counts_once() {
        let cast = names(&["Alice"]);
        let watched = watched_titles(&[(&[], &["Alice", "alice"])]);
        let title = film(Some("2020-01-01"), &[], &cast);
        assert_eq!(pick_label(&title, &watched, TODAY), None);
    }

    #[test]
    fn test_fourth_actor_watched_twice_gets_no_label() {
        let cast = names(&["A", "B", "C", "D"]);
        let watched = watched_titles(&[(&[], &["D"]), (&[], &["D"])]);
        let title = film(Some("2020-01-01"), &[], &cast);
        assert_eq!(pick_label(&title, &watched, TODAY), None);
    }

    #[test]
    fn test_third_actor_watched_twice_gets_label() {
        let cast = names(&["A", "B", "C", "D"]);
        let watched = watched_titles(&[(&[], &["C"]), (&[], &["C"])]);
        let title = film(Some("2020-01-01"), &[], &cast);
        assert_eq!(
            pick_label(&title, &watched, TODAY),
            Some(PosterLabel::WithActor("C".to_string()))
        );
    }

    #[test]
    fn test_blank_actor_does_not_use_place() {
        let cast = names(&["", "Alice", "Bob", "Carol"]);
        let watched = watched_titles(&[(&[], &["Carol"]), (&[], &["Carol"])]);
        let title = film(Some("2020-01-01"), &[], &cast);
        assert_eq!(
            pick_label(&title, &watched, TODAY),
            Some(PosterLabel::WithActor("Carol".to_string()))
        );
    }

    #[test]
    fn test_already_watched_blocks_people_labels_for_film_and_series() {
        let watched = watched_titles(&[
            (&["Bea"], &["Alice"]),
            (&[], &["Alice"]),
        ]);
        let directors = names(&["Bea"]);
        let cast = names(&["Alice"]);
        let mut movie = film(Some("2020-01-01"), &directors, &cast);
        movie.already_watched = true;
        assert_eq!(pick_label(&movie, &watched, TODAY), None);
        let mut show = series(Some("2020-01-01"), Some("2020-01-01"), &[], &cast);
        show.already_watched = true;
        assert_eq!(pick_label(&show, &watched, TODAY), None);
    }

    #[test]
    fn test_already_watched_still_gets_new_release() {
        let mut title = film(Some("2026-12-30"), &[], &[]);
        title.already_watched = true;
        assert_eq!(
            pick_label(&title, &WatchedPeople::default(), TODAY),
            Some(PosterLabel::NewRelease)
        );
    }

    #[test]
    fn test_already_watched_still_gets_new_episodes() {
        let mut title = series(Some("2020-01-01"), Some("2026-12-30"), &[], &[]);
        title.already_watched = true;
        assert_eq!(
            pick_label(&title, &WatchedPeople::default(), TODAY),
            Some(PosterLabel::NewEpisodes)
        );
    }

    #[test]
    fn test_names_match_ignoring_case_and_spaces_and_keep_title_spelling() {
        let watched = watched_titles(&[
            (&["  bea   DIRECTOR "], &[]),
            (&[], &["  alice   SMITH "]),
            (&[], &["alice smith"]),
        ]);
        let directors = names(&["Bea   Director"]);
        let cast = names(&["Alice   Smith"]);
        let by_director = film(Some("2020-01-01"), &directors, &[]);
        assert_eq!(
            pick_label(&by_director, &watched, TODAY),
            Some(PosterLabel::ByDirector("Bea Director".to_string()))
        );
        let by_actor = film(Some("2020-01-01"), &[], &cast);
        assert_eq!(
            pick_label(&by_actor, &watched, TODAY),
            Some(PosterLabel::WithActor("Alice Smith".to_string()))
        );
    }

    #[test]
    fn test_actor_watched_twice_is_not_a_director_match() {
        let watched = watched_titles(&[(&[], &["Alice"]), (&[], &["Alice"])]);
        let directors = names(&["Alice"]);
        let title = film(Some("2020-01-01"), &directors, &[]);
        assert_eq!(pick_label(&title, &watched, TODAY), None);
    }

    #[test]
    fn test_label_text() {
        assert_eq!(PosterLabel::NewRelease.text(), "Nuova uscita");
        assert_eq!(PosterLabel::NewEpisodes.text(), "Nuovi episodi");
        assert_eq!(PosterLabel::OscarWinner.text(), "Vincitore Oscar");
        assert_eq!(PosterLabel::OscarNominee.text(), "Candidato Oscar");
        assert_eq!(
            PosterLabel::ByDirector("Bea".to_string()).text(),
            "Dal regista Bea"
        );
        assert_eq!(
            PosterLabel::WithActor("Alice".to_string()).text(),
            "Con Alice"
        );
    }

    #[test]
    fn pick_label_order_is_release_episodes_oscar_director_actor() {
        let watched = watched_titles(&[(&["Bea"], &["Alice"]), (&[], &["Alice"])]);
        let directors = names(&["Bea"]);
        let cast = names(&["Alice"]);

        let mut recent_film = film(Some("2026-12-30"), &directors, &cast);
        recent_film.oscar = Some(Oscar::Winner);
        assert_eq!(
            pick_label(&recent_film, &watched, TODAY),
            Some(PosterLabel::NewRelease)
        );

        let mut recent_series =
            series(Some("2020-01-01"), Some("2026-12-30"), &directors, &cast);
        recent_series.oscar = Some(Oscar::Winner);
        assert_eq!(
            pick_label(&recent_series, &watched, TODAY),
            Some(PosterLabel::NewEpisodes)
        );

        let mut winner = film(Some("2020-01-01"), &directors, &cast);
        winner.oscar = Some(Oscar::Winner);
        assert_eq!(
            pick_label(&winner, &watched, TODAY),
            Some(PosterLabel::OscarWinner)
        );

        let mut nominee = film(Some("2020-01-01"), &directors, &cast);
        nominee.oscar = Some(Oscar::Nominee);
        assert_eq!(
            pick_label(&nominee, &watched, TODAY),
            Some(PosterLabel::OscarNominee)
        );

        let directed = film(Some("2020-01-01"), &directors, &cast);
        assert_eq!(
            pick_label(&directed, &watched, TODAY),
            Some(PosterLabel::ByDirector("Bea".to_string()))
        );

        let acted = film(Some("2020-01-01"), &[], &cast);
        assert_eq!(
            pick_label(&acted, &watched, TODAY),
            Some(PosterLabel::WithActor("Alice".to_string()))
        );
    }

    #[test]
    fn already_watched_still_gets_oscar_winner() {
        let mut title = film(Some("2020-01-01"), &[], &[]);
        title.already_watched = true;
        title.oscar = Some(Oscar::Winner);
        assert_eq!(
            pick_label(&title, &WatchedPeople::default(), TODAY),
            Some(PosterLabel::OscarWinner)
        );
    }

    fn cached_item(
        id: &str,
        release_date: Option<&str>,
        directors: &[&str],
        cast: &[&str],
    ) -> CatalogItem {
        CatalogItem {
            id: id.to_string(),
            media_type: "movie".to_string(),
            name: id.to_string(),
            release_date: release_date.map(|d| d.to_string()),
            directors: names(directors),
            cast: names(cast),
            ..Default::default()
        }
    }

    fn labels_on(today: &str) -> PosterLabels {
        let mut labels = PosterLabels::new();
        labels.set_day(true, today);
        labels
    }

    fn titled_item(
        id: &str,
        imdb_id: Option<&str>,
        tmdb_id: Option<&str>,
        directors: &[&str],
        cast: &[&str],
    ) -> CatalogItem {
        let mut item = cached_item(id, None, directors, cast);
        item.imdb_id = imdb_id.map(str::to_string);
        item.tmdb_id = tmdb_id.map(str::to_string);
        item
    }

    #[test]
    fn test_tv_title_counts_as_series() {
        let mut item = cached_item("t", None, &["Regista Visto"], &[]);
        let mut labels = labels_on(TODAY);
        labels.watched.people = watched_titles(&[(&["Regista Visto"], &[])]);
        assert_eq!(labels.text_for(&item), Some("Dal regista Regista Visto"));
        item.media_type = "tv".to_string();
        assert_eq!(labels.text_for(&item), None);
    }

    #[test]
    fn test_same_facts_worked_out_once() {
        let mut labels = labels_on(TODAY);
        let recent = cached_item("a", Some("2026-12-30"), &[], &[]);
        let old = cached_item("b", Some("2020-01-01"), &[], &[]);
        assert_eq!(labels.text_for(&recent), Some("Nuova uscita"));
        assert_eq!(labels.worked_out, 1);
        assert_eq!(labels.text_for(&recent), Some("Nuova uscita"));
        assert_eq!(labels.worked_out, 1);
        assert_eq!(labels.text_for(&old), None);
        assert_eq!(labels.worked_out, 2);
        assert_eq!(labels.text_for(&old), None);
        assert_eq!(labels.worked_out, 2);
    }

    #[test]
    fn test_changed_release_date_worked_out_again() {
        let mut labels = labels_on(TODAY);
        let mut movie = cached_item("a", Some("2026-12-30"), &[], &[]);
        assert_eq!(labels.text_for(&movie), Some("Nuova uscita"));
        movie.release_date = Some("2020-01-01".to_string());
        assert_eq!(labels.text_for(&movie), None);
        assert_eq!(labels.worked_out, 2);
    }

    #[test]
    fn test_changed_directors_worked_out_again() {
        let mut labels = labels_on(TODAY);
        labels.watched.people.add_title(&names(&["Bea"]), &[]);
        let mut movie = cached_item("a", Some("2020-01-01"), &[], &[]);
        assert_eq!(labels.text_for(&movie), None);
        movie.directors = names(&["Bea"]);
        assert_eq!(labels.text_for(&movie), Some("Dal regista Bea"));
        assert_eq!(labels.worked_out, 2);
    }

    #[test]
    fn test_changed_cast_worked_out_again() {
        let mut labels = labels_on(TODAY);
        labels.watched.people.add_title(&[], &names(&["Alice"]));
        labels.watched.people.add_title(&[], &names(&["Alice"]));
        let mut movie = cached_item("a", Some("2020-01-01"), &[], &[]);
        assert_eq!(labels.text_for(&movie), None);
        movie.cast = names(&["Alice"]);
        assert_eq!(labels.text_for(&movie), Some("Con Alice"));
        assert_eq!(labels.worked_out, 2);
    }

    #[test]
    fn test_changed_oscar_in_awards_worked_out_again() {
        let mut labels = labels_on(TODAY);
        let mut movie = cached_item("a", Some("2020-01-01"), &[], &[]);
        movie.oscar_in_awards = Some(Oscar::Winner);
        assert_eq!(labels.text_for(&movie), Some("Vincitore Oscar"));
        assert_eq!(labels.text_for(&movie), Some("Vincitore Oscar"));
        assert_eq!(labels.worked_out, 1);
        movie.oscar_in_awards = Some(Oscar::Nominee);
        assert_eq!(labels.text_for(&movie), Some("Candidato Oscar"));
        assert_eq!(labels.worked_out, 2);
        movie.oscar_in_awards = None;
        assert_eq!(labels.text_for(&movie), None);
        assert_eq!(labels.worked_out, 3);
    }

    #[test]
    fn test_oscar_from_list_labelled_once_and_off_switches_it_off() {
        let mut labels = labels_on(TODAY);
        let listed = cached_item("tt0068646", Some("2020-01-01"), &[], &[]);
        assert_eq!(labels.text_for(&listed), Some("Vincitore Oscar"));
        assert_eq!(labels.text_for(&listed), Some("Vincitore Oscar"));
        assert_eq!(labels.worked_out, 1);
        let nominee = cached_item("tt0111161", Some("2020-01-01"), &[], &[]);
        assert_eq!(labels.text_for(&nominee), Some("Candidato Oscar"));
        let mut listed = listed;
        listed.oscar_in_awards = Some(Oscar::Nominee);
        assert_eq!(labels.text_for(&listed), Some("Candidato Oscar"));
        assert_eq!(labels.worked_out, 3);
        labels.set_day(false, TODAY);
        assert_eq!(labels.text_for(&nominee), None);
        assert_eq!(labels.worked_out, 3);
    }

    #[test]
    fn test_new_day_worked_out_again_and_old_label_expires() {
        let mut labels = labels_on(TODAY);
        let movie = cached_item("a", Some("2026-11-16"), &[], &[]);
        assert_eq!(labels.text_for(&movie), Some("Nuova uscita"));
        assert_eq!(labels.worked_out, 1);
        labels.set_day(true, "2027-01-01");
        assert_eq!(labels.text_for(&movie), None);
        assert_eq!(labels.worked_out, 2);
    }

    #[test]
    fn test_disabled_gives_none_and_works_nothing_out() {
        let mut labels = labels_on(TODAY);
        let movie = cached_item("a", Some("2026-12-30"), &[], &[]);
        labels.set_day(false, TODAY);
        assert_eq!(labels.text_for(&movie), None);
        assert_eq!(labels.worked_out, 0);
        labels.set_day(true, TODAY);
        assert_eq!(labels.text_for(&movie), Some("Nuova uscita"));
        assert_eq!(labels.worked_out, 1);
    }

    #[test]
    fn test_forget_empties_known_and_watched() {
        let mut labels = labels_on(TODAY);
        labels.watched.people.add_title(&names(&["Bea"]), &[]);
        let recent = cached_item("a", Some("2026-12-30"), &["Bea"], &[]);
        let directed = cached_item("b", Some("2020-01-01"), &["Bea"], &[]);
        assert_eq!(labels.text_for(&recent), Some("Nuova uscita"));
        assert_eq!(labels.text_for(&directed), Some("Dal regista Bea"));
        assert_eq!(labels.worked_out, 2);
        labels.forget();
        assert_eq!(labels.text_for(&recent), Some("Nuova uscita"));
        assert_eq!(labels.worked_out, 3);
        assert_eq!(labels.text_for(&directed), None);
        assert_eq!(labels.worked_out, 4);
    }

    #[test]
    fn same_film_twice_with_another_id_and_same_imdb_counts_once() {
        let first = titled_item("a", Some("tt1"), None, &["Bea"], &["Alice"]);
        let second = titled_item("b", Some("tt1"), None, &["Bea"], &["Alice"]);
        let mut watched =
            WatchedTitles::from_items(TODAY, &[first.clone(), second.clone()]);
        assert_eq!(watched.titles.len(), 1);
        assert!(!watched.add(&second));
        assert_eq!(watched.titles.len(), 1);
        assert_eq!(
            watched,
            WatchedTitles::from_items(TODAY, &[first])
        );
        let mut labels = labels_on(TODAY);
        labels.set_watched(watched);
        assert_eq!(
            labels.text_for(&titled_item("d", None, None, &["Bea"], &[])),
            Some("Dal regista Bea")
        );
        // Alice was counted once, below the two-title threshold for "Con".
        assert_eq!(
            labels.text_for(&titled_item("c", None, None, &[], &["Alice"])),
            None
        );
    }

    #[test]
    fn film_and_series_with_the_same_tmdb_number_are_two_titles() {
        let film = titled_item("f", None, Some("42"), &[], &["Alice"]);
        let mut show = titled_item("s", None, Some("42"), &[], &["Alice"]);
        show.media_type = "series".to_string();
        let mut watched = WatchedTitles::from_items(TODAY, &[film.clone(), show.clone()]);
        assert_eq!(watched.titles.len(), 2);
        assert!(watched.contains(&film));
        assert!(watched.contains(&show));
        assert!(!watched.add(&film));
        assert!(!watched.add(&show));
        let mut labels = labels_on(TODAY);
        labels.set_watched(watched);
        assert_eq!(
            labels.text_for(&titled_item("x", None, None, &[], &["Alice"])),
            Some("Con Alice")
        );
    }

    #[test]
    fn remove_undoes_add_and_keeps_other_titles_counts() {
        let first = titled_item("a", Some("tt1"), None, &["Bea"], &["Alice"]);
        let second = titled_item("b", Some("tt2"), None, &["Bea"], &["Alice"]);
        let mut watched =
            WatchedTitles::from_items(TODAY, &[first.clone(), second.clone()]);
        assert_eq!(watched.titles.len(), 2);
        assert!(watched.remove(&first));
        assert!(!watched.remove(&first), "already removed");
        assert!(!watched.contains(&first));
        assert!(watched.contains(&second));
        assert_eq!(
            watched,
            WatchedTitles::from_items(TODAY, &[second.clone()])
        );
        assert!(watched.remove(&second));
        assert_eq!(watched, WatchedTitles::from_items(TODAY, &[]));
        assert!(watched.people.directors.is_empty());
        assert!(watched.people.actors.is_empty());
        // Removing never takes a count below zero.
        watched.people.remove_title(&names(&["Bea"]), &names(&["Alice"]));
        assert!(watched.people.directors.is_empty());
        assert!(watched.people.actors.is_empty());
    }

    #[test]
    fn add_id_adds_a_title_with_no_people() {
        let item = titled_item("m1", Some("tt1"), None, &["Bea"], &["Alice"]);
        let mut watched = WatchedTitles::default();
        assert!(watched.add_id("m1"));
        assert!(!watched.add_id("m1"));
        assert!(watched.contains(&item));
        assert_eq!(watched.titles, vec![vec!["id:m1".to_string()]]);
        assert!(watched.people.directors.is_empty());
        assert!(watched.people.actors.is_empty());
        assert!(!watched.add(&item));
        assert!(watched.people.directors.is_empty());
        assert!(watched.remove(&item));
        assert!(watched.titles.is_empty());
    }

    #[test]
    fn watched_under_another_id_with_same_imdb_gets_no_people_label_but_keeps_new_release() {
        let watched_a =
            titled_item("a", Some("tt1"), None, &["Bea"], &["Alice"]);
        let watched_z = titled_item("z", Some("tt9"), None, &["Cara"], &["Alice"]);
        let mut labels = labels_on(TODAY);
        labels.set_watched(WatchedTitles::from_items(
            TODAY,
            &[watched_a, watched_z],
        ));
        let mut same = titled_item("b", Some("tt1"), None, &["Bea"], &["Alice"]);
        assert_eq!(labels.text_for(&same), None);
        same.release_date = Some("2026-12-30".to_string());
        assert_eq!(labels.text_for(&same), Some("Nuova uscita"));
    }

    #[test]
    fn title_with_progress_gets_neither_director_nor_actor_label() {
        let mut labels = labels_on(TODAY);
        labels.set_watched(WatchedTitles::from_items(
            TODAY,
            &[
                titled_item("a", None, None, &["Bea"], &["Alice"]),
                titled_item("b", None, None, &[], &["Alice"]),
            ],
        ));
        let mut in_progress =
            titled_item("c", None, None, &["Bea"], &["Alice"]);
        in_progress.progress_percent = Some(30.0);
        assert_eq!(labels.text_for(&in_progress), None);
        let mut fresh = titled_item("d", None, None, &["Bea"], &["Alice"]);
        fresh.progress_percent = Some(10.0);
        fresh.release_date = Some("2026-12-30".to_string());
        assert_eq!(labels.text_for(&fresh), Some("Nuova uscita"));
    }

    #[test]
    fn set_watched_new_people_changes_text_and_equal_ones_work_nothing_out() {
        let mut labels = labels_on(TODAY);
        let movie = titled_item("a", Some("tt1"), Some("7"), &["Bea"], &["Alice"]);
        labels.set_watched(WatchedTitles::from_items(
            TODAY,
            &[titled_item("w", None, None, &["Bea"], &[])],
        ));
        assert_eq!(labels.text_for(&movie), Some("Dal regista Bea"));
        assert_eq!(labels.worked_out, 1);

        // Same titles and people under another day: remembered, nothing redone.
        labels.set_watched(WatchedTitles::from_items(
            "2026-12-30",
            &[titled_item("w", None, None, &["Bea"], &[])],
        ));
        assert_eq!(labels.watched.day, "2026-12-30");
        assert_eq!(labels.text_for(&movie), Some("Dal regista Bea"));
        assert_eq!(labels.worked_out, 1);

        // New people: the remembered text changes and is worked out again.
        labels.set_watched(WatchedTitles::from_items(
            TODAY,
            &[titled_item("v", None, None, &["Cara"], &[])],
        ));
        assert_eq!(labels.text_for(&movie), None);
        assert_eq!(labels.worked_out, 2);
    }

    #[test]
    fn progress_appearing_on_the_same_item_removes_the_label() {
        let mut labels = labels_on(TODAY);
        labels.set_watched(WatchedTitles::from_items(
            TODAY,
            &[titled_item("w", None, None, &["Bea"], &[])],
        ));
        let mut movie = titled_item("m", Some("tt1"), None, &["Bea"], &[]);
        assert_eq!(labels.text_for(&movie), Some("Dal regista Bea"));
        assert_eq!(labels.worked_out, 1);
        movie.progress_percent = Some(12.0);
        assert_eq!(labels.text_for(&movie), None);
        assert_eq!(labels.worked_out, 2);
    }

    #[test]
    fn changed_imdb_or_tmdb_id_redoes_the_label() {
        let mut labels = labels_on(TODAY);
        labels.set_watched(WatchedTitles::from_items(
            TODAY,
            &[titled_item("w", Some("tt1"), Some("10"), &["Bea"], &[])],
        ));
        let mut movie = titled_item("m", Some("tt1"), Some("10"), &["Bea"], &[]);
        assert_eq!(labels.text_for(&movie), None);
        assert_eq!(labels.worked_out, 1);
        // New provider ids: no longer the watched title, so the director label shows.
        movie.imdb_id = Some("tt2".to_string());
        movie.tmdb_id = Some("20".to_string());
        assert_eq!(labels.text_for(&movie), Some("Dal regista Bea"));
        assert_eq!(labels.worked_out, 2);
        // Only the TMDB id matching the watched title is enough to be watched again.
        movie.tmdb_id = Some("10".to_string());
        assert_eq!(labels.text_for(&movie), None);
        assert_eq!(labels.worked_out, 3);
        movie.tmdb_id = Some("20".to_string());
        assert_eq!(labels.text_for(&movie), Some("Dal regista Bea"));
        // Only the IMDb id matching is enough too.
        movie.imdb_id = Some("tt1".to_string());
        assert_eq!(labels.text_for(&movie), None);
        assert_eq!(labels.worked_out, 5);
    }

    const FACT_NOW: u64 = 1_000_000_000;

    fn store_fact_dates(facts: &mut LabelFacts, is_series: bool, tmdb: &str, dates: TitleDates) {
        let query = FactsQuery::Title {
            series: is_series,
            tmdb_id: tmdb.to_string(),
        };
        assert!(facts.start(&query));
        facts.finish(
            &query,
            &FactsOutcome::Answer(crate::tmdb_search::FactsAnswer::Dates(dates)),
            FACT_NOW,
            Instant::now(),
        );
    }

    fn item_with_tmdb(id: &str, is_series_item: bool, tmdb: &str) -> CatalogItem {
        let mut item = cached_item(id, None, &[], &[]);
        if is_series_item {
            item.media_type = "series".to_string();
        }
        item.tmdb_id = Some(tmdb.to_string());
        item
    }

    fn needs_film() -> CatalogItem {
        let mut item = cached_item("f", None, &[], &[]);
        item.tmdb_id = Some("5".to_string());
        item
    }

    #[test]
    fn needs_facts_requires_an_id_and_skips_episode_cards_and_recent_release() {
        let mut item = cached_item("f", None, &[], &[]);
        assert!(!needs_facts(&item, false, false, false, TODAY));
        item.tmdb_id = Some("abc".to_string());
        item.imdb_id = Some("ttx".to_string());
        assert!(!needs_facts(&item, false, false, false, TODAY));
        item.tmdb_id = None;
        item.imdb_id = Some("tt5".to_string());
        item.release_date = Some("2020-05-05".to_string());
        assert!(!needs_facts(&item, false, false, false, TODAY));
        item.release_date = None;
        item.release_info = Some("2026".to_string());
        assert!(needs_facts(&item, false, false, false, TODAY));
        item.release_info = None;
        item.release_date = Some("2020-05-05".to_string());
        item.media_type = "series".to_string();
        assert!(needs_facts(&item, false, false, false, TODAY));
        item.series_ended = true;
        assert!(!needs_facts(&item, false, false, false, TODAY));
        item.media_type = "movie".to_string();
        item.series_ended = false;
        item.release_date = None;
        item.release_info = Some("2026".to_string());
        assert!(needs_facts(&item, false, false, false, TODAY));
        item.episode_of = Some(crate::types::EpisodeOf {
            series_id: "s".to_string(),
            season: Some(1),
            number: Some(2),
        });
        assert!(!needs_facts(&item, false, false, false, TODAY));
        item.episode_of = None;
        item.release_date = Some("2026-12-30".to_string());
        item.media_type = "series".to_string();
        assert!(!needs_facts(&item, false, false, false, TODAY));
        item.media_type = "movie".to_string();
        item.release_date = Some("2026-12-30".to_string());
        assert!(!needs_facts(&item, false, true, true, TODAY));
    }

    #[test]
    fn needs_facts_series_follows_series_ended() {
        let mut item = item_with_tmdb("s", true, "5");
        item.release_date = Some("2020-05-05".to_string());
        assert!(needs_facts(&item, false, false, false, TODAY));
        item.series_ended = true;
        assert!(!needs_facts(&item, false, false, false, TODAY));
    }

    #[test]
    fn needs_facts_film_date_year_limits() {
        let mut item = needs_film();
        // This year, missing date.
        item.release_info = Some("2026".to_string());
        assert!(needs_facts(&item, false, false, false, TODAY));
        // Last year, missing date.
        item.release_info = Some("2025-05-01".to_string());
        assert!(needs_facts(&item, false, false, false, TODAY));
        // The year before.
        item.release_info = Some("2024".to_string());
        assert!(!needs_facts(&item, false, false, false, TODAY));
        // Unknown year.
        item.release_info = None;
        assert!(!needs_facts(&item, false, false, false, TODAY));
        item.release_info = Some("soon".to_string());
        assert!(!needs_facts(&item, false, false, false, TODAY));
        // A January first date takes its year from release_date.
        item.release_date = Some("2026-01-01".to_string());
        assert!(needs_facts(&item, false, false, false, TODAY));
        item.release_date = Some("2025-01-01".to_string());
        assert!(needs_facts(&item, false, false, false, TODAY));
        item.release_date = Some("2024-01-01".to_string());
        assert!(!needs_facts(&item, false, false, false, TODAY));
        // release_date wins over release_info for the year.
        item.release_date = Some("2024-01-01".to_string());
        item.release_info = Some("2026".to_string());
        assert!(!needs_facts(&item, false, false, false, TODAY));
        // A good date is left alone by the year rule.
        item.release_date = Some("2026-05-05".to_string());
        assert!(!needs_facts(&item, false, false, false, TODAY));
    }

    #[test]
    fn needs_facts_film_people_conditions_each_alone() {
        let mut item = needs_film();
        item.release_date = Some("2020-05-05".to_string());
        // Director condition alone.
        assert!(needs_facts(&item, false, true, false, TODAY));
        assert!(!needs_facts(&item, false, false, false, TODAY));
        item.directors = names(&["Bea"]);
        assert!(!needs_facts(&item, false, true, false, TODAY));
        item.directors.clear();
        // Actor condition alone.
        item.cast = Vec::new();
        assert!(needs_facts(&item, false, false, true, TODAY));
        assert!(!needs_facts(&item, false, false, false, TODAY));
        item.cast = names(&["Alice"]);
        assert!(!needs_facts(&item, false, false, true, TODAY));
        // Already watched blocks both.
        let mut empty = needs_film();
        empty.release_date = Some("2020-05-05".to_string());
        assert!(needs_facts(&empty, false, true, true, TODAY));
        assert!(!needs_facts(&empty, true, true, true, TODAY));
    }

    #[test]
    fn needs_facts_people_condition_false_for_a_listed_oscar_film() {
        let mut listed = needs_film();
        listed.id = "tt0068646".to_string();
        listed.release_date = Some("2020-05-05".to_string());
        assert!(oscars::of(&listed).is_some());
        assert!(!needs_facts(&listed, false, true, true, TODAY));

        let mut unlisted = needs_film();
        unlisted.id = "tt0050307".to_string();
        unlisted.release_date = Some("2020-05-05".to_string());
        assert!(oscars::of(&unlisted).is_none());
        assert!(needs_facts(&unlisted, false, true, false, TODAY));

        // The date conditions stay ahead of the Oscar fact.
        let mut recent = needs_film();
        recent.id = "tt0068646".to_string();
        recent.release_date = None;
        recent.release_info = Some("2026".to_string());
        assert!(needs_facts(&recent, false, true, true, TODAY));
    }

    #[test]
    fn tmdb_last_episode_gives_new_episodes_14_days_yes_and_15_no() {
        let mut facts = LabelFacts::default();
        store_fact_dates(
            &mut facts,
            true,
            "100",
            TitleDates {
                last_episode_date: Some("2026-12-17".to_string()),
                ..TitleDates::default()
            },
        );
        let mut labels = labels_on(TODAY);
        labels.set_facts(facts);
        let item = item_with_tmdb("s", true, "100");
        assert_eq!(labels.text_for(&item), Some("Nuovi episodi"));
        let mut labels = labels_on(TODAY);
        let mut facts = LabelFacts::default();
        store_fact_dates(
            &mut facts,
            true,
            "100",
            TitleDates {
                last_episode_date: Some("2026-12-16".to_string()),
                ..TitleDates::default()
            },
        );
        labels.set_facts(facts);
        assert_eq!(labels.text_for(&item), None);
    }

    #[test]
    fn tmdb_debut_date_gives_new_release() {
        let mut facts = LabelFacts::default();
        store_fact_dates(
            &mut facts,
            true,
            "101",
            TitleDates {
                last_episode_date: Some("2020-01-01".to_string()),
                ..TitleDates {
                    release_date: Some("2026-12-30".to_string()),
                    ..TitleDates::default()
                }
            },
        );
        let mut labels = labels_on(TODAY);
        labels.set_facts(facts);
        let item = item_with_tmdb("s", true, "101");
        assert_eq!(labels.text_for(&item), Some("Nuova uscita"));
    }

    #[test]
    fn tmdb_release_fills_a_january_first_film_date() {
        let mut facts = LabelFacts::default();
        store_fact_dates(
            &mut facts,
            false,
            "102",
            TitleDates {
                release_date: Some("2026-12-21".to_string()),
                ..TitleDates::default()
            },
        );
        let mut labels = labels_on(TODAY);
        labels.set_facts(facts);
        let mut item = item_with_tmdb("f", false, "102");
        item.release_date = Some("2026-01-01".to_string());
        assert_eq!(labels.text_for(&item), Some("Nuova uscita"));
    }

    #[test]
    fn tmdb_does_not_change_a_film_with_its_own_good_date() {
        let mut facts = LabelFacts::default();
        store_fact_dates(
            &mut facts,
            false,
            "103",
            TitleDates {
                release_date: Some("2026-12-21".to_string()),
                ..TitleDates::default()
            },
        );
        let mut labels = labels_on(TODAY);
        labels.set_facts(facts);
        let mut item = item_with_tmdb("f", false, "103");
        item.release_date = Some("2020-05-05".to_string());
        item.directors = names(&["Bea"]);
        item.cast = names(&["Alice"]);
        assert_eq!(labels.text_for(&item), None);
        let mut recent = item_with_tmdb("g", false, "103");
        recent.release_date = Some("2026-12-25".to_string());
        assert_eq!(labels.text_for(&recent), Some("Nuova uscita"));
    }

    #[test]
    fn tmdb_director_gives_by_director() {
        let mut facts = LabelFacts::default();
        store_fact_dates(
            &mut facts,
            false,
            "104",
            TitleDates {
                directors: names(&["Bea Director"]),
                ..TitleDates::default()
            },
        );
        let mut labels = labels_on(TODAY);
        labels.set_watched(WatchedTitles::from_items(
            TODAY,
            &[titled_item("w", None, None, &["Bea Director"], &[])],
        ));
        labels.set_facts(facts);
        let mut item = item_with_tmdb("f", false, "104");
        item.release_date = Some("2020-05-05".to_string());
        assert_eq!(labels.text_for(&item), Some("Dal regista Bea Director"));
    }

    #[test]
    fn text_changes_after_finish() {
        let mut labels = labels_on(TODAY);
        let item = item_with_tmdb("s", true, "105");
        assert_eq!(labels.text_for(&item), None);
        let query = FactsQuery::Title {
            series: true,
            tmdb_id: "105".to_string(),
        };
        assert!(labels.facts.start(&query));
        assert!(labels.finish(
            &query,
            &FactsOutcome::Answer(crate::tmdb_search::FactsAnswer::Dates(TitleDates {
                last_episode_date: Some("2026-12-30".to_string()),
                ..TitleDates::default()
            })),
            FACT_NOW,
            Instant::now(),
        ));
        assert_eq!(labels.text_for(&item), Some("Nuovi episodi"));
    }

    #[test]
    fn forget_keeps_facts_and_forget_facts_does_not() {
        let mut facts = LabelFacts::default();
        store_fact_dates(
            &mut facts,
            true,
            "106",
            TitleDates {
                last_episode_date: Some("2026-12-30".to_string()),
                ..TitleDates::default()
            },
        );
        let mut labels = labels_on(TODAY);
        labels.set_facts(facts);
        let item = item_with_tmdb("s", true, "106");
        assert_eq!(labels.text_for(&item), Some("Nuovi episodi"));
        labels.forget();
        assert_eq!(labels.text_for(&item), Some("Nuovi episodi"));
        assert!(labels.facts().dates_for(&TitleRef {
            series: true,
            tmdb_id: Some("106".to_string()),
            imdb_id: None,
        }).is_some());
        labels.forget_facts();
        assert_eq!(labels.text_for(&item), None);
        assert!(labels.facts().dates_for(&TitleRef {
            series: true,
            tmdb_id: Some("106".to_string()),
            imdb_id: None,
        }).is_none());
    }

    #[test]
    fn remembered_text_is_redone_when_series_ended_changes() {
        let mut facts = LabelFacts::default();
        store_fact_dates(
            &mut facts,
            true,
            "107",
            TitleDates {
                last_episode_date: Some("2026-12-30".to_string()),
                ..TitleDates::default()
            },
        );
        let mut labels = labels_on(TODAY);
        labels.set_facts(facts);
        let mut item = item_with_tmdb("s", true, "107");
        assert_eq!(labels.text_for(&item), Some("Nuovi episodi"));
        assert_eq!(labels.worked_out, 1);
        item.series_ended = true;
        assert_eq!(labels.text_for(&item), None);
        assert_eq!(labels.worked_out, 2);
    }

    #[test]
    fn due_waits_499_ms_and_asks_at_500_ms() {
        let base = Instant::now();
        let mut labels = labels_on(TODAY);
        let item = item_with_tmdb("s", true, "200");
        labels.begin_frame(base);
        assert_eq!(labels.text_for(&item), None);
        let first = labels.due(FACT_NOW, true);
        assert!(first.ask.is_empty());
        assert_eq!(first.next_in, Some(Duration::from_millis(500)));
        labels.begin_frame(base + Duration::from_millis(499));
        labels.text_for(&item);
        let second = labels.due(FACT_NOW, true);
        assert!(second.ask.is_empty());
        assert_eq!(second.next_in, Some(Duration::from_millis(1)));
        labels.begin_frame(base + Duration::from_millis(500));
        labels.text_for(&item);
        let third = labels.due(FACT_NOW, true);
        assert_eq!(
            third.ask,
            vec![FactsQuery::Title {
                series: true,
                tmdb_id: "200".to_string()
            }]
        );
        assert_eq!(third.next_in, None);
    }

    #[test]
    fn due_restarts_the_count_after_a_frame_without_the_poster() {
        let base = Instant::now();
        let mut labels = labels_on(TODAY);
        let item = item_with_tmdb("s", true, "201");
        labels.begin_frame(base);
        labels.text_for(&item);
        assert!(labels.due(FACT_NOW, true).ask.is_empty());
        labels.begin_frame(base + Duration::from_millis(400));
        assert!(labels.due(FACT_NOW, true).ask.is_empty());
        labels.begin_frame(base + Duration::from_millis(500));
        labels.text_for(&item);
        let restarted = labels.due(FACT_NOW, true);
        assert!(restarted.ask.is_empty());
        assert_eq!(restarted.next_in, Some(Duration::from_millis(500)));
        labels.begin_frame(base + Duration::from_millis(1000));
        labels.text_for(&item);
        assert_eq!(labels.due(FACT_NOW, true).ask.len(), 1);
    }

    #[test]
    fn due_asks_the_same_title_under_two_item_ids_once() {
        let base = Instant::now();
        let mut labels = labels_on(TODAY);
        let first = item_with_tmdb("a", true, "202");
        let second = item_with_tmdb("b", true, "202");
        labels.begin_frame(base);
        labels.text_for(&first);
        labels.text_for(&second);
        labels.begin_frame(base + Duration::from_millis(500));
        labels.text_for(&first);
        labels.text_for(&second);
        let due = labels.due(FACT_NOW, true);
        assert_eq!(due.ask.len(), 1);
        assert_eq!(labels.facts().open_count(), 1);
    }

    #[test]
    fn due_uses_only_the_free_places() {
        let base = Instant::now();
        let mut labels = labels_on(TODAY);
        let items: Vec<CatalogItem> = (0..3)
            .map(|index| item_with_tmdb(&format!("i{index}"), true, &format!("{}", 300 + index)))
            .collect();
        labels.begin_frame(base);
        for item in &items {
            labels.text_for(item);
        }
        labels.begin_frame(base + Duration::from_millis(500));
        for item in &items {
            labels.text_for(item);
        }
        let first = labels.due(FACT_NOW, true);
        assert_eq!(first.ask.len(), MAX_OPEN_FACTS);
        assert_eq!(labels.facts().open_count(), MAX_OPEN_FACTS);
        let opened = first.ask[0].clone();
        assert!(labels.finish(
            &opened,
            &FactsOutcome::Answer(crate::tmdb_search::FactsAnswer::Dates(TitleDates::default())),
            FACT_NOW,
            base,
        ));
        labels.begin_frame(base + Duration::from_millis(600));
        for item in &items {
            labels.text_for(item);
        }
        let second = labels.due(FACT_NOW, true);
        assert_eq!(second.ask.len(), 1);
        assert_eq!(labels.facts().open_count(), MAX_OPEN_FACTS);
    }

    #[test]
    fn due_picks_queries_in_drawing_order() {
        let base = Instant::now();
        let mut labels = labels_on(TODAY);
        let items = [
            item_with_tmdb("z", true, "403"),
            item_with_tmdb("a", true, "401"),
            item_with_tmdb("m", true, "402"),
        ];
        labels.begin_frame(base);
        for item in &items {
            labels.text_for(item);
        }
        labels.begin_frame(base + Duration::from_millis(500));
        for item in &items {
            labels.text_for(item);
        }
        let due = labels.due(FACT_NOW, true);
        assert_eq!(
            due.ask,
            vec![
                FactsQuery::Title {
                    series: true,
                    tmdb_id: "403".to_string()
                },
                FactsQuery::Title {
                    series: true,
                    tmdb_id: "401".to_string()
                },
            ]
        );
    }

    #[test]
    fn due_next_in_is_the_shortest_wait_of_young_posters() {
        let base = Instant::now();
        let mut labels = labels_on(TODAY);
        let first = item_with_tmdb("a", true, "501");
        let second = item_with_tmdb("b", true, "502");
        labels.begin_frame(base);
        labels.text_for(&first);
        labels.begin_frame(base + Duration::from_millis(100));
        labels.text_for(&first);
        labels.text_for(&second);
        let due = labels.due(FACT_NOW, true);
        assert!(due.ask.is_empty());
        assert_eq!(due.next_in, Some(Duration::from_millis(400)));
    }

    #[test]
    fn due_gives_nothing_with_labels_off() {
        let base = Instant::now();
        let item = item_with_tmdb("s", true, "601");
        let mut labels = labels_on(TODAY);
        labels.set_day(false, TODAY);
        labels.begin_frame(base);
        assert_eq!(labels.text_for(&item), None);
        let due = labels.due(FACT_NOW, true);
        assert!(due.ask.is_empty());
        assert_eq!(due.next_in, None);
        labels.begin_frame(base + Duration::from_millis(600));
        assert!(labels.due(FACT_NOW, true).ask.is_empty());
    }

    #[test]
    fn due_without_permission_drops_left_posters_waits_and_starts_nothing() {
        let base = Instant::now();
        let mut labels = labels_on(TODAY);
        let old = item_with_tmdb("a", true, "801");
        let left = item_with_tmdb("b", true, "802");
        let young = item_with_tmdb("c", true, "803");
        labels.begin_frame(base);
        labels.text_for(&old);
        labels.text_for(&left);
        labels.begin_frame(base + Duration::from_millis(500));
        labels.text_for(&old);
        labels.text_for(&young);
        let blocked = labels.due(FACT_NOW, false);
        assert!(blocked.ask.is_empty());
        assert!(blocked.waiting);
        assert_eq!(blocked.next_in, Some(Duration::from_millis(500)));
        assert_eq!(labels.facts().open_count(), 0);
        assert_eq!(labels.view.len(), 2, "the poster left in view was dropped");
        assert!(labels.view.iter().all(|entry| entry.id != left.id));
        let allowed = labels.due(FACT_NOW, true);
        assert_eq!(allowed.ask.len(), 1);
        assert!(!allowed.waiting);
        assert_eq!(allowed.ask[0], FactsQuery::Title {
            series: true,
            tmdb_id: "801".to_string(),
        });

        // A young poster alone gives the wait, with no question waiting yet.
        let mut labels = labels_on(TODAY);
        labels.begin_frame(base);
        labels.text_for(&young);
        labels.begin_frame(base + Duration::from_millis(100));
        labels.text_for(&young);
        let blocked = labels.due(FACT_NOW, false);
        assert!(blocked.ask.is_empty());
        assert!(!blocked.waiting);
        assert_eq!(blocked.next_in, Some(Duration::from_millis(400)));
        assert_eq!(labels.facts().open_count(), 0);
    }

    #[test]
    fn note_in_view_restarts_after_a_gap_or_switched_off_labels() {
        let base = Instant::now();
        let mut labels = labels_on(TODAY);
        let item = item_with_tmdb("s", true, "811");
        labels.begin_frame(base);
        labels.text_for(&item);
        // Two consecutive frames keep counting from the first.
        labels.begin_frame(base + Duration::from_millis(600));
        labels.text_for(&item);
        assert_eq!(labels.due(FACT_NOW, true).ask.len(), 1);

        // A frame the poster was not seen in restarts its stay, even with no due in between.
        let mut labels = labels_on(TODAY);
        labels.begin_frame(base);
        labels.text_for(&item);
        labels.begin_frame(base + Duration::from_millis(300));
        labels.begin_frame(base + Duration::from_millis(600));
        labels.text_for(&item);
        let due = labels.due(FACT_NOW, true);
        assert!(due.ask.is_empty());
        assert_eq!(due.next_in, Some(Duration::from_millis(500)));
        labels.begin_frame(base + Duration::from_millis(1100));
        labels.text_for(&item);
        assert_eq!(labels.due(FACT_NOW, true).ask.len(), 1);

        // Labels off and on again do not ask at once.
        let mut labels = labels_on(TODAY);
        labels.begin_frame(base);
        labels.text_for(&item);
        labels.set_day(false, TODAY);
        labels.begin_frame(base + Duration::from_millis(300));
        assert_eq!(labels.text_for(&item), None);
        labels.begin_frame(base + Duration::from_millis(600));
        labels.set_day(true, TODAY);
        labels.text_for(&item);
        let due = labels.due(FACT_NOW, true);
        assert!(due.ask.is_empty());
        assert_eq!(due.next_in, Some(Duration::from_millis(500)));
        labels.begin_frame(base + Duration::from_millis(1100));
        labels.text_for(&item);
        assert_eq!(labels.due(FACT_NOW, true).ask.len(), 1);
    }

    #[test]
    fn set_facts_keeps_the_open_questions_of_the_replaced_facts() {
        let base = Instant::now();
        let mut labels = labels_on(TODAY);
        let first = item_with_tmdb("a", true, "821");
        let second = item_with_tmdb("b", true, "822");
        let third = item_with_tmdb("c", true, "823");
        labels.begin_frame(base);
        labels.text_for(&first);
        labels.text_for(&second);
        labels.text_for(&third);
        labels.begin_frame(base + Duration::from_millis(500));
        labels.text_for(&first);
        labels.text_for(&second);
        labels.text_for(&third);
        let opened = labels.due(FACT_NOW, true);
        assert_eq!(opened.ask.len(), 2);
        let q1 = opened.ask[0].clone();

        // Replacing the facts keeps the two open questions, also across a logout and login.
        labels.forget_facts();
        let mut replacement = LabelFacts::default();
        store_fact_dates(
            &mut replacement,
            true,
            "824",
            TitleDates {
                last_episode_date: Some("2026-12-30".to_string()),
                ..TitleDates::default()
            },
        );
        labels.set_facts(replacement);
        assert_eq!(labels.facts().open_count(), 2);
        labels.begin_frame(base + Duration::from_millis(600));
        for item in [&first, &second, &third] {
            labels.text_for(item);
        }
        let blocked = labels.due(FACT_NOW, true);
        assert!(blocked.ask.is_empty(), "a third question started over the cap");
        assert!(blocked.waiting);
        labels.drop_open(&q1);
        assert_eq!(labels.facts().open_count(), 1);
        labels.begin_frame(base + Duration::from_millis(700));
        for item in [&first, &second, &third] {
            labels.text_for(item);
        }
        let next = labels.due(FACT_NOW, true);
        assert_eq!(next.ask.len(), 1);
        assert_eq!(labels.facts().open_count(), 2);
        assert!(labels.facts().dates_for(&TitleRef {
            series: true,
            tmdb_id: Some("824".to_string()),
            imdb_id: None,
        }).is_some(), "the new facts must stay in memory");
    }

    #[test]
    fn repeated_frames_work_nothing_out_again() {
        let base = Instant::now();
        let mut labels = labels_on(TODAY);
        let item = item_with_tmdb("s", true, "701");
        labels.begin_frame(base);
        assert_eq!(labels.text_for(&item), None);
        assert_eq!(labels.worked_out, 1);
        for step in 1..=3 {
            labels.begin_frame(base + Duration::from_millis(100 * step));
            assert_eq!(labels.text_for(&item), None);
            assert!(labels.due(FACT_NOW, true).ask.is_empty());
        }
        assert_eq!(labels.worked_out, 1);
    }
}
