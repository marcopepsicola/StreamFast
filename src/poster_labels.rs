//! Picks at most one label for a poster from a title's facts and the profile's watched history.
//! Pure: no UI, network, clock, files or logging.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::tmdb_titles::days_between;
use crate::types::CatalogItem;
use crate::ui::is_series;

pub const NEW_RELEASE_DAYS: i64 = 45;
pub const NEW_EPISODES_DAYS: i64 = 14;
pub const LEADING_ACTORS: usize = 3;
pub const MIN_TITLES_FOR_ACTOR: usize = 2;
pub const MIN_TITLES_FOR_DIRECTOR: usize = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PosterLabel {
    NewRelease,
    NewEpisodes,
    ByDirector(String),
    WithActor(String),
}

impl PosterLabel {
    pub fn text(&self) -> String {
        match self {
            PosterLabel::NewRelease => "Nuova uscita".to_string(),
            PosterLabel::NewEpisodes => "Nuovi episodi".to_string(),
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
    }
}

/// The label text of each title, worked out once and redone when its facts, the day or the profile change.
#[derive(Debug, Clone)]
pub struct PosterLabels {
    enabled: bool,
    today: String,
    watched: WatchedTitles,
    known: HashMap<String, KnownLabel>,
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
        self.watched = watched;
    }

    pub fn text_for(&mut self, item: &CatalogItem) -> Option<&str> {
        if !self.enabled {
            return None;
        }
        let hit = matches!(self.known.get(&item.id), Some(known) if known.matches(item));
        if !hit {
            let facts = TitleFacts {
                is_series: is_series(&item.media_type),
                already_watched: self.watched.contains(item)
                    || item.progress_percent.is_some(),
                release_date: item.release_date.as_deref(),
                last_episode_date: None,
                directors: &item.directors,
                cast: &item.cast,
            };
            let text = pick_label(&facts, &self.watched.people, &self.today)
                .map(|label| label.text());
            #[cfg(test)]
            {
                self.worked_out += 1;
            }
            let known = KnownLabel {
                is_series: facts.is_series,
                release_date: item.release_date.clone(),
                imdb_id: item.imdb_id.clone(),
                tmdb_id: item.tmdb_id.clone(),
                progress: item.progress_percent.is_some(),
                directors: item.directors.clone(),
                cast: item.cast.clone(),
                text,
            };
            self.known.insert(item.id.clone(), known);
        }
        self.known.get(&item.id).and_then(|known| known.text.as_deref())
    }

    pub fn forget(&mut self) {
        self.known.clear();
        self.watched = WatchedTitles::default();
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
        assert_eq!(
            PosterLabel::ByDirector("Bea".to_string()).text(),
            "Dal regista Bea"
        );
        assert_eq!(
            PosterLabel::WithActor("Alice".to_string()).text(),
            "Con Alice"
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
}
