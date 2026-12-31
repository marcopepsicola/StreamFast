//! Saved series data on disk: seasons and episodes per account, and the point reached per profile.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::cache;
use crate::saved_home::safe_url;
use crate::types::{Episode, Season};

const MAX_SERIES_FILES: usize = 200;
const MAX_REACHED_SERIES: usize = 500;

/// Seasons and loaded episodes of one series, as read back from disk.
pub struct SavedSeries {
    pub seasons: Vec<Season>,
    /// Episodes by season id.
    pub episodes: HashMap<String, Vec<Episode>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredSeries {
    seasons: Vec<StoredSeason>,
    episodes: HashMap<String, Vec<StoredEpisode>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredSeason {
    id: String,
    number: u32,
    name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredEpisode {
    id: String,
    season_number: u32,
    episode_number: u32,
    name: String,
    description: Option<String>,
    runtime_minutes: Option<u32>,
    image_url: Option<String>,
    premiere_date: Option<String>,
}

impl From<StoredSeason> for Season {
    fn from(s: StoredSeason) -> Self {
        Self {
            id: s.id,
            number: s.number,
            name: s.name,
        }
    }
}

impl From<&Season> for StoredSeason {
    fn from(s: &Season) -> Self {
        Self {
            id: s.id.clone(),
            number: s.number,
            name: s.name.clone(),
        }
    }
}

impl From<StoredEpisode> for Episode {
    fn from(e: StoredEpisode) -> Self {
        Self {
            id: e.id,
            season_number: e.season_number,
            episode_number: e.episode_number,
            name: e.name,
            description: e.description,
            runtime_minutes: e.runtime_minutes,
            image_url: e.image_url,
            premiere_date: e.premiere_date,
        }
    }
}

impl From<&Episode> for StoredEpisode {
    fn from(e: &Episode) -> Self {
        Self {
            id: e.id.clone(),
            season_number: e.season_number,
            episode_number: e.episode_number,
            name: e.name.clone(),
            description: e.description.clone(),
            runtime_minutes: e.runtime_minutes,
            image_url: e.image_url.clone(),
            premiere_date: e.premiere_date.clone(),
        }
    }
}

fn scrubbed_episode(ep: &Episode, secrets: &[String]) -> Episode {
    let mut copy = ep.clone();
    copy.image_url = safe_url(copy.image_url, secrets);
    copy
}

fn home_dir(dir: &Path) -> PathBuf {
    dir.join("home")
}

fn series_dir(dir: &Path) -> PathBuf {
    home_dir(dir).join("series")
}

fn series_path(dir: &Path, account: &str, series_id: &str) -> PathBuf {
    let key = format!("{account}\n{series_id}");
    series_dir(dir).join(format!("{}.json", cache::hash_key(&key)))
}

fn reached_path(dir: &Path, owner: &str) -> PathBuf {
    home_dir(dir).join(format!("ser-{}.json", cache::hash_key(owner)))
}

/// Saves seasons and episodes of one series for one account, cleaning every image address.
pub fn save_series_in(
    dir: &Path,
    account: &str,
    series_id: &str,
    series: &SavedSeries,
    secrets: &[String],
) {
    let stored = StoredSeries {
        seasons: series.seasons.iter().map(StoredSeason::from).collect(),
        episodes: series
            .episodes
            .iter()
            .map(|(season_id, eps)| {
                (
                    season_id.clone(),
                    eps.iter()
                        .map(|ep| StoredEpisode::from(&scrubbed_episode(ep, secrets)))
                        .collect(),
                )
            })
            .collect(),
    };
    if let Ok(json) = serde_json::to_vec(&stored) {
        let _ = cache::write_file_atomic(&series_path(dir, account, series_id), &json);
    }
    prune_series_files(&series_dir(dir));
}

/// Keeps only the 200 most recently written `.json` files; other files are left alone.
fn prune_series_files(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, String, PathBuf)> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry.path().extension().and_then(|e| e.to_str()) == Some("json")
                && entry.file_type().map(|t| t.is_file()).unwrap_or(false)
        })
        .map(|entry| {
            let modified = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            let name = entry.file_name().to_string_lossy().into_owned();
            (modified, name, entry.path())
        })
        .collect();
    if files.len() <= MAX_SERIES_FILES {
        return;
    }
    files.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let remove = files.len() - MAX_SERIES_FILES;
    for (_, _, path) in files.into_iter().take(remove) {
        let _ = fs::remove_file(path);
    }
}

/// Loads one series; a missing file or no seasons gives `None`, a broken file is deleted.
pub fn load_series_in(dir: &Path, account: &str, series_id: &str) -> Option<SavedSeries> {
    let path = series_path(dir, account, series_id);
    let bytes = fs::read(&path).ok()?;
    let Ok(payload) = serde_json::from_slice::<StoredSeries>(&bytes) else {
        let _ = fs::remove_file(&path);
        return None;
    };
    if payload.seasons.is_empty() {
        return None;
    }
    let seasons: Vec<Season> = payload.seasons.into_iter().map(Season::from).collect();
    let mut episodes = HashMap::new();
    let mut changed = false;
    for (season_id, eps) in payload.episodes {
        let mut cleaned = Vec::with_capacity(eps.len());
        for stored in eps {
            let before = Episode::from(stored);
            let after = scrubbed_episode(&before, &[]);
            if after != before {
                changed = true;
            }
            cleaned.push(after);
        }
        episodes.insert(season_id, cleaned);
    }
    if changed {
        let stored = StoredSeries {
            seasons: seasons.iter().map(StoredSeason::from).collect(),
            episodes: episodes
                .iter()
                .map(|(id, eps)| {
                    (
                        id.clone(),
                        eps.iter().map(StoredEpisode::from).collect(),
                    )
                })
                .collect(),
        };
        if let Ok(json) = serde_json::to_vec(&stored) {
            let _ = cache::write_file_atomic(&path, &json);
        }
    }
    Some(SavedSeries { seasons, episodes })
}

/// Removes every saved series and point reached under `dir`.
pub fn clear_in(dir: &Path) {
    clear_series_in(dir);
    clear_reached_in(dir);
}

/// Removes only the saved series folder under `dir`, keeping the points reached.
pub fn clear_series_in(dir: &Path) {
    let _ = fs::remove_dir_all(series_dir(dir));
}

/// Removes only the saved points reached under `dir`.
pub fn clear_reached_in(dir: &Path) {
    let Ok(entries) = fs::read_dir(home_dir(dir)) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("ser-") && name.ends_with(".json") {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Where a profile stopped in one series.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reached {
    pub season: u32,
    pub number: u32,
    pub episode_id: String,
    pub finished: bool,
    /// Unix seconds.
    pub at: u64,
}

/// Saves the points reached of one profile, keeping at most the 500 most recent.
pub fn save_reached_in(dir: &Path, owner: &str, reached: &HashMap<String, Reached>) {
    let mut entries: Vec<(&String, &Reached)> = reached.iter().collect();
    entries.sort_by(|a, b| b.1.at.cmp(&a.1.at).then_with(|| a.0.cmp(b.0)));
    entries.truncate(MAX_REACHED_SERIES);
    let payload: HashMap<&str, &Reached> = entries
        .into_iter()
        .map(|(id, r)| (id.as_str(), r))
        .collect();
    if let Ok(json) = serde_json::to_vec(&payload) {
        let _ = cache::write_file_atomic(&reached_path(dir, owner), &json);
    }
}

/// Loads the points reached of one profile; a missing or broken file gives an empty map.
pub fn load_reached_in(dir: &Path, owner: &str) -> HashMap<String, Reached> {
    let path = reached_path(dir, owner);
    let Ok(bytes) = fs::read(&path) else {
        return HashMap::new();
    };
    match serde_json::from_slice(&bytes) {
        Ok(map) => map,
        Err(_) => {
            let _ = fs::remove_file(&path);
            HashMap::new()
        }
    }
}

/// Where to open the series sheet: `At` that episode, `After` the one following a finished one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    At { season: u32, number: u32 },
    After { season: u32, number: u32 },
}

/// Season index and, when known, the episode id to highlight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub season_idx: usize,
    pub episode_id: Option<String>,
}

fn default_place(seasons: &[Season]) -> Place {
    let season_idx = seasons
        .iter()
        .position(|s| s.number >= 1)
        .unwrap_or(0);
    Place {
        season_idx,
        episode_id: None,
    }
}

/// Picks the season and episode the sheet shows; no I/O, `episodes_of` is by season id.
pub fn place(
    target: Option<Target>,
    seasons: &[Season],
    episodes_of: &dyn Fn(&str) -> Option<Vec<Episode>>,
) -> Option<Place> {
    if seasons.is_empty() {
        return None;
    }
    let Some(target) = target else {
        return Some(default_place(seasons));
    };
    let (season_num, number, want_after) = match target {
        Target::At { season, number } => (season, number, false),
        Target::After { season, number } => (season, number, true),
    };
    let Some(season_idx) = seasons.iter().position(|s| s.number == season_num) else {
        return Some(default_place(seasons));
    };
    let season = &seasons[season_idx];
    let loaded = episodes_of(&season.id);
    if !want_after {
        let episode_id = loaded.and_then(|eps| {
            eps.into_iter()
                .find(|ep| ep.episode_number == number)
                .map(|ep| ep.id)
        });
        return Some(Place {
            season_idx,
            episode_id,
        });
    }
    let Some(eps) = loaded else {
        return Some(Place {
            season_idx,
            episode_id: None,
        });
    };
    if let Some(next_ep) = eps
        .iter()
        .filter(|ep| ep.episode_number > number)
        .min_by_key(|ep| ep.episode_number)
    {
        return Some(Place {
            season_idx,
            episode_id: Some(next_ep.id.clone()),
        });
    }
    let next_season = seasons
        .iter()
        .enumerate()
        .filter(|(_, s)| s.number > season_num)
        .min_by_key(|(_, s)| s.number);
    if let Some((next_idx, next)) = next_season {
        match episodes_of(&next.id) {
            None => {
                return Some(Place {
                    season_idx: next_idx,
                    episode_id: None,
                })
            }
            Some(next_eps) => {
                if let Some(first) = next_eps.iter().min_by_key(|ep| ep.episode_number) {
                    return Some(Place {
                        season_idx: next_idx,
                        episode_id: Some(first.id.clone()),
                    });
                }
            }
        }
    }
    let last = eps
        .iter()
        .max_by_key(|ep| ep.episode_number)
        .map(|ep| ep.id.clone());
    Some(Place {
        season_idx,
        episode_id: last,
    })
}

/// Chooses the target from the saved point reached and the series' episode in "Continua a guardare".
pub fn guess(reached: Option<&Reached>, resume: Option<(u32, u32)>) -> Option<Target> {
    match (reached, resume) {
        (None, None) => None,
        (Some(r), None) => Some(if r.finished {
            Target::After {
                season: r.season,
                number: r.number,
            }
        } else {
            Target::At {
                season: r.season,
                number: r.number,
            }
        }),
        (None, Some((season, number))) => Some(Target::At { season, number }),
        (Some(r), Some((rs, rn))) => {
            if !r.finished || (rs, rn) > (r.season, r.number) {
                Some(Target::At {
                    season: rs,
                    number: rn,
                })
            } else {
                Some(Target::After {
                    season: r.season,
                    number: r.number,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(1);

    fn temp_dir(name: &str) -> PathBuf {
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let d = base.join(format!(
            "sf_saved_series_{name}_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn account() -> String {
        "https://base.example\nuuid-1".to_string()
    }

    fn season(id: &str, number: u32) -> Season {
        Season {
            id: id.into(),
            number,
            name: format!("Stagione {number}"),
        }
    }

    fn episode(id: &str, season: u32, number: u32) -> Episode {
        Episode {
            id: id.into(),
            season_number: season,
            episode_number: number,
            name: format!("Episodio {number}"),
            description: Some(format!("desc {number}")),
            runtime_minutes: Some(42),
            image_url: Some(format!("https://cdn.example/{id}.jpg")),
            premiere_date: Some("2024-01-02".into()),
        }
    }

    #[test]
    fn series_round_trip_per_account() {
        let dir = temp_dir("round_trip");
        let seasons = vec![season("s1", 1), season("s2", 2)];
        let mut episodes = HashMap::new();
        episodes.insert("s1".to_string(), vec![episode("e1", 1, 1), episode("e2", 1, 2)]);
        episodes.insert("s2".to_string(), vec![episode("e3", 2, 1)]);
        let series = SavedSeries {
            seasons: seasons.clone(),
            episodes,
        };
        save_series_in(&dir, &account(), "series-a", &series, &[]);
        let loaded = load_series_in(&dir, &account(), "series-a").expect("series saved");
        assert_eq!(loaded.seasons, seasons);
        assert_eq!(loaded.episodes.len(), 2);
        assert_eq!(loaded.episodes["s1"].len(), 2);
        assert_eq!(loaded.episodes["s1"][1], episode("e2", 1, 2));
        assert_eq!(loaded.episodes["s2"][0], episode("e3", 2, 1));
        assert!(load_series_in(&dir, "https://other.example\nuuid-2", "series-a").is_none());
        assert!(load_series_in(&dir, &account(), "series-b").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn series_secrets_never_reach_the_bytes() {
        let dir = temp_dir("secrets");
        let password = "Pass/Word 42!";
        let secrets = vec![password.to_string(), "abc".to_string(), String::new()];
        let mut clean = episode("e1", 1, 1);
        clean.image_url = Some("https://clean.example/p.jpg".to_string());
        let mut keyed = episode("e2", 1, 2);
        keyed.image_url =
            Some("https://cdn.example/Images/primary.jpg?api_key=SECRET_APIKEY".to_string());
        let mut secret_path = episode("e3", 1, 3);
        secret_path.image_url = Some(format!("https://cdn.example/files/{password}/p.jpg"));
        let mut encoded = episode("e4", 1, 4);
        encoded.image_url = Some(format!(
            "https://cdn.example/files/{}/p.jpg",
            crate::aiostreams::percent_encode(password)
        ));
        let mut query_token = episode("e5", 1, 5);
        query_token.image_url = Some("https://cdn.example/p.jpg?token=SECRET_TOK".to_string());
        let mut userinfo = episode("e6", 1, 6);
        userinfo.image_url = Some("https://bob:secretpw@img.example/p.jpg".to_string());
        let series = SavedSeries {
            seasons: vec![season("s1", 1)],
            episodes: [(
                "s1".to_string(),
                vec![clean, keyed, secret_path, encoded, query_token, userinfo],
            )]
            .into_iter()
            .collect(),
        };
        save_series_in(&dir, &account(), "series-a", &series, &secrets);
        let raw = fs::read_to_string(series_path(&dir, &account(), "series-a")).expect("series file");
        let lower = raw.to_ascii_lowercase();
        for marker in ["pass/word", "pass%2fword", "secret", "token", "secretpw"] {
            assert!(!lower.contains(marker), "secret {marker} in saved bytes: {raw}");
        }
        let loaded = load_series_in(&dir, &account(), "series-a").expect("series loaded");
        let eps = &loaded.episodes["s1"];
        assert_eq!(eps[0].image_url.as_deref(), Some("https://clean.example/p.jpg"));
        assert_eq!(
            eps[1].image_url.as_deref(),
            Some("https://cdn.example/Images/primary.jpg")
        );
        assert!(eps[2].image_url.is_none());
        assert!(eps[3].image_url.is_none());
        assert!(eps[4].image_url.is_none());
        assert!(eps[5].image_url.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_and_broken_series_files_give_none_and_broken_is_deleted() {
        let dir = temp_dir("missing_broken");
        let path = series_path(&dir, &account(), "series-a");
        assert!(load_series_in(&dir, &account(), "series-a").is_none());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"{ not json").unwrap();
        assert!(load_series_in(&dir, &account(), "series-a").is_none());
        assert!(!path.exists(), "broken series file is deleted");
        fs::write(&path, br#"{"seasons": "wrong", "episodes": {}}"#).unwrap();
        assert!(load_series_in(&dir, &account(), "series-a").is_none());
        assert!(!path.exists(), "wrong-shape series file is deleted");
        // A valid file with no seasons is not usable.
        fs::write(&path, br#"{"seasons": [], "episodes": {}}"#).unwrap();
        assert!(load_series_in(&dir, &account(), "series-a").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_cleans_old_image_urls_and_rewrites_the_file() {
        let dir = temp_dir("load_cleans");
        let path = series_path(&dir, &account(), "series-a");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            r#"{"seasons":[{"id":"s1","number":1,"name":"Stagione 1"}],"episodes":{"s1":[{"id":"e1","season_number":1,"episode_number":1,"name":"Episodio 1","description":null,"runtime_minutes":null,"image_url":"https://cdn.example/p.jpg?token=SECRET","premiere_date":null},{"id":"e2","season_number":1,"episode_number":2,"name":"Episodio 2","description":null,"runtime_minutes":null,"image_url":"https://clean.example/q.jpg","premiere_date":null}]}}"#,
        )
        .unwrap();
        let loaded = load_series_in(&dir, &account(), "series-a").expect("series loaded");
        let eps = &loaded.episodes["s1"];
        assert!(eps[0].image_url.is_none());
        assert_eq!(eps[1].image_url.as_deref(), Some("https://clean.example/q.jpg"));
        let raw = fs::read_to_string(&path).expect("rewritten file");
        assert!(!raw.contains("SECRET"), "unsafe url stayed on disk: {raw}");
        assert!(raw.contains("https://clean.example/q.jpg"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn series_folder_keeps_only_the_last_200_json_files() {
        let dir = temp_dir("prune_200");
        let folder = series_dir(&dir);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("notes.txt"), b"keep me").unwrap();
        let series = SavedSeries {
            seasons: vec![season("s1", 1)],
            episodes: HashMap::new(),
        };
        for i in 0..205 {
            save_series_in(&dir, &account(), &format!("series-{i}"), &series, &[]);
        }
        let names: Vec<String> = fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        let json_count = names.iter().filter(|n| n.ends_with(".json")).count();
        assert_eq!(json_count, 200, "json files left: {json_count}");
        assert!(folder.join("notes.txt").exists(), "non-json file must stay");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reached_round_trip_per_owner_and_damaged_files_are_empty() {
        let dir = temp_dir("reached");
        let mut map = HashMap::new();
        map.insert(
            "series-a".to_string(),
            Reached {
                season: 2,
                number: 4,
                episode_id: "e24".into(),
                finished: true,
                at: 1_700_000_000,
            },
        );
        map.insert(
            "series-b".to_string(),
            Reached {
                season: 1,
                number: 1,
                episode_id: "e11".into(),
                finished: false,
                at: 1_700_000_100,
            },
        );
        save_reached_in(&dir, "owner-a", &map);
        let loaded = load_reached_in(&dir, "owner-a");
        assert_eq!(loaded, map);
        assert!(load_reached_in(&dir, "owner-b").is_empty());

        let path = reached_path(&dir, "owner-b");
        fs::write(&path, b"{ not json").unwrap();
        assert!(load_reached_in(&dir, "owner-b").is_empty());
        assert!(!path.exists(), "broken reached file is deleted");
        fs::write(&path, br#"[1, 2]"#).unwrap();
        assert!(load_reached_in(&dir, "owner-b").is_empty());
        assert!(!path.exists(), "wrong-shape reached file is deleted");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reached_keeps_only_the_500_most_recent() {
        let dir = temp_dir("reached_limit");
        let reached = |id: &str, at: u64| Reached {
            season: 1,
            number: 1,
            episode_id: id.to_string(),
            finished: false,
            at,
        };
        let mut map = HashMap::new();
        for i in 0..505u64 {
            map.insert(format!("s{i:03}"), reached(&format!("e{i}"), i));
        }
        save_reached_in(&dir, "owner", &map);
        let loaded = load_reached_in(&dir, "owner");
        assert_eq!(loaded.len(), 500);
        for i in 0..5 {
            assert!(!loaded.contains_key(&format!("s{i:03}")), "old s{i:03} kept");
        }
        assert_eq!(loaded["s005"].at, 5);
        assert_eq!(loaded["s504"].at, 504);

        // Equal `at`: the series id breaks the tie (smallest kept).
        let mut tied = HashMap::new();
        for i in 0..501u64 {
            tied.insert(format!("s{i:03}"), reached(&format!("e{i}"), 10));
        }
        save_reached_in(&dir, "owner", &tied);
        let loaded = load_reached_in(&dir, "owner");
        assert_eq!(loaded.len(), 500);
        assert!(loaded.contains_key("s000"));
        assert!(!loaded.contains_key("s500"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn place_with_no_seasons_is_none() {
        let no_episodes = |_: &str| None;
        assert_eq!(place(None, &[], &no_episodes), None);
        assert_eq!(
            place(
                Some(Target::At {
                    season: 1,
                    number: 1
                }),
                &[],
                &no_episodes
            ),
            None
        );
        assert_eq!(
            place(Some(Target::After { season: 1, number: 1 }), &[], &no_episodes),
            None
        );
    }

    #[test]
    fn place_without_target_or_unknown_season_picks_first_regular_season() {
        let seasons = vec![season("s0", 0), season("s1", 1), season("s2", 2)];
        let none_loaded = |_: &str| None;
        assert_eq!(
            place(None, &seasons, &none_loaded),
            Some(Place {
                season_idx: 1,
                episode_id: None,
            })
        );
        for target in [
            Target::At {
                season: 9,
                number: 1,
            },
            Target::After {
                season: 9,
                number: 1,
            },
        ] {
            assert_eq!(
                place(Some(target), &seasons, &none_loaded),
                Some(Place {
                    season_idx: 1,
                    episode_id: None,
                })
            );
        }
        let only_specials = vec![season("s0", 0)];
        assert_eq!(
            place(None, &only_specials, &none_loaded),
            Some(Place {
                season_idx: 0,
                episode_id: None,
            })
        );
    }

    #[test]
    fn place_at_finds_the_episode_number_when_loaded() {
        let seasons = vec![season("s1", 1), season("s2", 2)];
        let episodes_of = |id: &str| -> Option<Vec<Episode>> {
            match id {
                "s1" => Some(vec![episode("e1", 1, 1), episode("e3", 1, 3)]),
                _ => None,
            }
        };
        assert_eq!(
            place(
                Some(Target::At {
                    season: 1,
                    number: 3
                }),
                &seasons,
                &episodes_of
            ),
            Some(Place {
                season_idx: 0,
                episode_id: Some("e3".into()),
            })
        );
        assert_eq!(
            place(
                Some(Target::At {
                    season: 1,
                    number: 2
                }),
                &seasons,
                &episodes_of
            ),
            Some(Place {
                season_idx: 0,
                episode_id: None,
            })
        );
        assert_eq!(
            place(
                Some(Target::At {
                    season: 2,
                    number: 1
                }),
                &seasons,
                &episodes_of
            ),
            Some(Place {
                season_idx: 1,
                episode_id: None,
            })
        );
    }

    #[test]
    fn place_after_keeps_the_season_while_its_episodes_are_not_loaded() {
        let seasons = vec![season("s1", 1), season("s2", 2)];
        let episodes_of = |id: &str| -> Option<Vec<Episode>> {
            match id {
                "s2" => Some(vec![episode("e21", 2, 1)]),
                _ => None,
            }
        };
        assert_eq!(
            place(
                Some(Target::After {
                    season: 1,
                    number: 1
                }),
                &seasons,
                &episodes_of
            ),
            Some(Place {
                season_idx: 0,
                episode_id: None,
            })
        );
    }

    #[test]
    fn place_after_picks_the_next_episode_number() {
        let seasons = vec![season("s1", 1), season("s2", 2)];
        let episodes_of = |id: &str| -> Option<Vec<Episode>> {
            match id {
                "s1" => Some(vec![
                    episode("e5", 1, 5),
                    episode("e1", 1, 1),
                    episode("e3", 1, 3),
                ]),
                "s2" => Some(vec![episode("e21", 2, 1)]),
                _ => None,
            }
        };
        for (from, expected) in [(1u32, "e3"), (2, "e3"), (3, "e5")] {
            assert_eq!(
                place(
                    Some(Target::After {
                        season: 1,
                        number: from
                    }),
                    &seasons,
                    &episodes_of
                ),
                Some(Place {
                    season_idx: 0,
                    episode_id: Some(expected.into()),
                }),
                "after {from}"
            );
        }
    }

    #[test]
    fn place_after_moves_to_the_next_season() {
        let seasons = vec![
            season("s0", 0),
            season("s1", 1),
            season("s2", 2),
            season("s3", 3),
        ];
        let base = |s2: Option<Vec<Episode>>| {
            move |id: &str| -> Option<Vec<Episode>> {
                match id {
                    "s1" => Some(vec![episode("e1", 1, 1), episode("e8", 1, 8)]),
                    "s2" => s2.clone(),
                    "s3" => Some(vec![episode("e31", 3, 1)]),
                    _ => None,
                }
            }
        };
        assert_eq!(
            place(
                Some(Target::After {
                    season: 1,
                    number: 8
                }),
                &seasons,
                &base(Some(vec![episode("e22", 2, 2), episode("e21", 2, 1)]))
            ),
            Some(Place {
                season_idx: 2,
                episode_id: Some("e21".into()),
            })
        );
        assert_eq!(
            place(
                Some(Target::After {
                    season: 1,
                    number: 8
                }),
                &seasons,
                &base(None)
            ),
            Some(Place {
                season_idx: 2,
                episode_id: None,
            })
        );
    }

    #[test]
    fn place_after_falls_back_to_the_last_episode_of_the_target_season() {
        let target_s1_end = Some(Target::After {
            season: 1,
            number: 3,
        });
        // No next season at all: last episode of the target season, even with specials before it.
        let seasons = vec![season("s0", 0), season("s1", 1)];
        let episodes_of = |id: &str| -> Option<Vec<Episode>> {
            match id {
                "s1" => Some(vec![
                    episode("e1", 1, 1),
                    episode("e2", 1, 2),
                    episode("e3", 1, 3),
                ]),
                _ => None,
            }
        };
        assert_eq!(
            place(target_s1_end, &seasons, &episodes_of),
            Some(Place {
                season_idx: 1,
                episode_id: Some("e3".into()),
            })
        );
        // The next season is loaded and empty: last episode of the target season, not s3.
        let seasons = vec![season("s1", 1), season("s2", 2), season("s3", 3)];
        let episodes_of = |id: &str| -> Option<Vec<Episode>> {
            match id {
                "s1" => Some(vec![episode("e1", 1, 1), episode("e3", 1, 3)]),
                "s2" => Some(Vec::new()),
                "s3" => Some(vec![episode("e31", 3, 1)]),
                _ => None,
            }
        };
        assert_eq!(
            place(target_s1_end, &seasons[..], &episodes_of),
            Some(Place {
                season_idx: 0,
                episode_id: Some("e3".into()),
            })
        );
        // Target season loaded but empty: no episode to show.
        let seasons = vec![season("s1", 1)];
        let empty = |_: &str| -> Option<Vec<Episode>> { Some(Vec::new()) };
        assert_eq!(
            place(target_s1_end, &seasons, &empty),
            Some(Place {
                season_idx: 0,
                episode_id: None,
            })
        );
    }

    #[test]
    fn guess_covers_every_combination() {
        let reached = |season, number, finished| Reached {
            season,
            number,
            episode_id: format!("e{season}-{number}"),
            finished,
            at: 100,
        };
        assert_eq!(guess(None, None), None);
        assert_eq!(
            guess(Some(&reached(2, 5, false)), None),
            Some(Target::At {
                season: 2,
                number: 5
            })
        );
        assert_eq!(
            guess(Some(&reached(2, 5, true)), None),
            Some(Target::After {
                season: 2,
                number: 5
            })
        );
        assert_eq!(
            guess(None, Some((1, 3))),
            Some(Target::At {
                season: 1,
                number: 3
            })
        );
        // Reached unfinished: resume wins even when earlier.
        assert_eq!(
            guess(Some(&reached(2, 5, false)), Some((1, 3))),
            Some(Target::At {
                season: 1,
                number: 3
            })
        );
        // Reached finished: resume wins only when after the reached episode.
        assert_eq!(
            guess(Some(&reached(2, 5, true)), Some((3, 1))),
            Some(Target::At {
                season: 3,
                number: 1
            })
        );
        assert_eq!(
            guess(Some(&reached(2, 5, true)), Some((2, 6))),
            Some(Target::At {
                season: 2,
                number: 6
            })
        );
        assert_eq!(
            guess(Some(&reached(2, 5, true)), Some((2, 5))),
            Some(Target::After {
                season: 2,
                number: 5
            })
        );
        assert_eq!(
            guess(Some(&reached(2, 5, true)), Some((1, 9))),
            Some(Target::After {
                season: 2,
                number: 5
            })
        );
    }
}
