//! Picks at most one label for a poster from a title's facts and the profile's watched history.
//! Pure: no UI, network, clock, files or logging.

use std::collections::HashMap;

use crate::tmdb_titles::days_between;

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
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WatchedPeople {
    directors: HashMap<String, usize>,
    actors: HashMap<String, usize>,
}

impl WatchedPeople {
    /// Adds the people of one title. The caller adds each watched title once;
    /// repeated names in the same title count once per role.
    pub fn add_title(&mut self, directors: &[String], cast: &[String]) {
        count_names(&mut self.directors, directors);
        count_names(&mut self.actors, cast);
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
}
