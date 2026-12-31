//! Saved Home data on disk: per-account catalogs and per-profile "Continua a guardare".

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::cache::{self, CachedCatalogItem};
use crate::poster_labels::WatchedTitles;
use crate::types::{CatalogItem, EpisodeOf, Manifest};

/// Key identifying one account's saved catalogs; it is only ever hashed, never written.
pub fn account_key(base_url: &str, uuid: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    format!("{base}\n{}", uuid.trim())
}

/// Catalogs and manifest of one account, as read back from disk.
pub struct SavedCatalogs {
    pub manifest: Manifest,
    pub rows: HashMap<String, Vec<CatalogItem>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredCatalogs {
    manifest: Manifest,
    rows: HashMap<String, Vec<CachedCatalogItem>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredResume {
    items: Vec<StoredResumeItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredResumeItem {
    item: CachedCatalogItem,
    resume_position_secs: Option<f64>,
    episode_of: Option<StoredEpisodeOf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredEpisodeOf {
    series_id: String,
    season: Option<u32>,
    number: Option<u32>,
}

impl From<&EpisodeOf> for StoredEpisodeOf {
    fn from(ep: &EpisodeOf) -> Self {
        Self {
            series_id: ep.series_id.clone(),
            season: ep.season,
            number: ep.number,
        }
    }
}

impl From<StoredEpisodeOf> for EpisodeOf {
    fn from(ep: StoredEpisodeOf) -> Self {
        Self {
            series_id: ep.series_id,
            season: ep.season,
            number: ep.number,
        }
    }
}

fn home_dir(dir: &Path) -> PathBuf {
    dir.join("home")
}

fn catalogs_path(dir: &Path, account: &str) -> PathBuf {
    home_dir(dir).join(format!("cat-{}.json", cache::hash_key(account)))
}

fn resume_path(dir: &Path, owner: &str) -> PathBuf {
    home_dir(dir).join(format!("res-{}.json", cache::hash_key(owner)))
}

fn watched_path(dir: &Path, owner: &str) -> PathBuf {
    home_dir(dir).join(format!("seen-{}.json", cache::hash_key(owner)))
}

pub(crate) fn contains_secret(url: &str, secrets: &[String]) -> bool {
    secrets.iter().any(|s| {
        if s.chars().count() < 4 {
            return false;
        }
        url.contains(s.as_str()) || url.contains(&crate::aiostreams::percent_encode(s))
    })
}

pub(crate) fn safe_url(url: Option<String>, secrets: &[String]) -> Option<String> {
    let url = crate::title_index::scrub_url(url)?;
    if contains_secret(&url, secrets) {
        None
    } else {
        Some(url)
    }
}

fn scrubbed_item(item: &CatalogItem, secrets: &[String]) -> CatalogItem {
    let mut copy = item.clone();
    copy.poster = safe_url(copy.poster, secrets);
    copy.backdrop = safe_url(copy.backdrop, secrets);
    copy.logo = safe_url(copy.logo, secrets);
    copy.landscape = copy
        .landscape
        .iter()
        .filter_map(|url| safe_url(Some(url.clone()), secrets))
        .collect();
    copy.poster_rgba = None;
    copy
}

/// Saves the manifest and the rows of its catalogs for one account.
pub fn save_catalogs_in(
    dir: &Path,
    account: &str,
    manifest: &Manifest,
    rows: &HashMap<String, Vec<CatalogItem>>,
    secrets: &[String],
) {
    let mut stored_manifest = manifest.clone();
    stored_manifest.logo = None;
    stored_manifest.description = None;
    let catalog_ids: HashSet<&str> = stored_manifest
        .catalogs
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    let stored_rows: HashMap<String, Vec<CachedCatalogItem>> = rows
        .iter()
        .filter(|(id, _)| catalog_ids.contains(id.as_str()))
        .map(|(id, items)| {
            let cached = items
                .iter()
                .map(|it| CachedCatalogItem::from(&scrubbed_item(it, secrets)))
                .collect();
            (id.clone(), cached)
        })
        .collect();
    let payload = StoredCatalogs {
        manifest: stored_manifest,
        rows: stored_rows,
    };
    if let Ok(json) = serde_json::to_vec(&payload) {
        let _ = cache::write_file_atomic(&catalogs_path(dir, account), &json);
    }
}

/// Loads one account's catalogs; a missing or broken file gives `None`, a broken file is deleted.
pub fn load_catalogs_in(dir: &Path, account: &str) -> Option<SavedCatalogs> {
    let path = catalogs_path(dir, account);
    let bytes = fs::read(&path).ok()?;
    let Ok(payload) = serde_json::from_slice::<StoredCatalogs>(&bytes) else {
        let _ = fs::remove_file(&path);
        return None;
    };
    if payload.manifest.catalogs.is_empty() {
        return None;
    }
    let mut rows = HashMap::new();
    let mut changed = false;
    for (id, items) in &payload.rows {
        let mut cleaned = Vec::with_capacity(items.len());
        for cached in items {
            let before = CatalogItem::from(cached.clone());
            let after = scrubbed_item(&before, &[]);
            if after != before {
                changed = true;
            }
            cleaned.push(after);
        }
        rows.insert(id.clone(), cleaned);
    }
    if changed {
        let stored_rows: HashMap<String, Vec<CachedCatalogItem>> = rows
            .iter()
            .map(|(id, items)| {
                (
                    id.clone(),
                    items.iter().map(CachedCatalogItem::from).collect(),
                )
            })
            .collect();
        let stored = StoredCatalogs {
            manifest: payload.manifest.clone(),
            rows: stored_rows,
        };
        if let Ok(json) = serde_json::to_vec(&stored) {
            let _ = cache::write_file_atomic(&path, &json);
        }
    }
    Some(SavedCatalogs {
        manifest: payload.manifest,
        rows,
    })
}

/// Saves one profile's "Continua a guardare" list in order.
pub fn save_resume_in(dir: &Path, owner: &str, items: &[CatalogItem], secrets: &[String]) {
    let stored = items
        .iter()
        .map(|it| StoredResumeItem {
            item: CachedCatalogItem::from(&scrubbed_item(it, secrets)),
            resume_position_secs: it.resume_position_secs,
            episode_of: it.episode_of.as_ref().map(StoredEpisodeOf::from),
        })
        .collect();
    let payload = StoredResume { items: stored };
    if let Ok(json) = serde_json::to_vec(&payload) {
        let _ = cache::write_file_atomic(&resume_path(dir, owner), &json);
    }
}

/// Loads one profile's resume list in order; a missing or broken file gives an empty list.
pub fn load_resume_in(dir: &Path, owner: &str) -> Vec<CatalogItem> {
    let path = resume_path(dir, owner);
    let Ok(bytes) = fs::read(&path) else {
        return Vec::new();
    };
    let Ok(payload) = serde_json::from_slice::<StoredResume>(&bytes) else {
        let _ = fs::remove_file(&path);
        return Vec::new();
    };
    payload
        .items
        .into_iter()
        .map(|entry| {
            let mut item = scrubbed_item(&CatalogItem::from(entry.item), &[]);
            item.resume_position_secs = entry.resume_position_secs;
            item.episode_of = entry.episode_of.map(EpisodeOf::from);
            item
        })
        .collect()
}

/// Saves one profile's watched titles, dropping any key or name carrying a secret
/// or an address; a title left without keys is dropped.
pub fn save_watched_in(dir: &Path, owner: &str, watched: &WatchedTitles, secrets: &[String]) {
    let mut clean = watched.clone();
    let lower_secrets: Vec<String> = secrets.iter().map(|s| s.to_lowercase()).collect();
    clean.scrub(|text| {
        text.contains("://")
            || contains_secret(text, secrets)
            || contains_secret(&text.to_lowercase(), &lower_secrets)
    });
    if let Ok(json) = serde_json::to_vec(&clean) {
        let _ = cache::write_file_atomic(&watched_path(dir, owner), &json);
    }
}

/// Loads one profile's watched titles; a missing or broken file gives the default
/// and a broken file is deleted.
pub fn load_watched_in(dir: &Path, owner: &str) -> WatchedTitles {
    let path = watched_path(dir, owner);
    let Ok(bytes) = fs::read(&path) else {
        return WatchedTitles::default();
    };
    let Ok(mut watched) = serde_json::from_slice::<WatchedTitles>(&bytes) else {
        let _ = fs::remove_file(&path);
        return WatchedTitles::default();
    };
    watched.rebuild_keys();
    watched
}

/// Removes the saved Home folder and the old `catalogs.json`.
pub fn clear_in(dir: &Path) {
    let _ = fs::remove_dir_all(home_dir(dir));
    let _ = fs::remove_file(dir.join("catalogs.json"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::CatalogRef;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(1);

    fn temp_dir(name: &str) -> PathBuf {
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let d = base.join(format!(
            "sf_saved_home_{name}_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn catalog_ref(id: &str) -> CatalogRef {
        CatalogRef {
            media_type: "movie".into(),
            id: id.into(),
            name: format!("Catalogo {id}"),
        }
    }

    fn manifest(ids: &[&str]) -> Manifest {
        Manifest {
            id: "m".into(),
            name: "AIO".into(),
            version: "1.0".into(),
            description: Some("descrizione".into()),
            logo: Some("https://cdn.example/manifest-logo.png".into()),
            types: vec!["movie".into()],
            catalogs: ids.iter().map(|id| catalog_ref(id)).collect(),
            search_catalogs: Vec::new(),
        }
    }

    fn item(id: &str, name: &str) -> CatalogItem {
        CatalogItem {
            id: id.into(),
            media_type: "movie".into(),
            name: name.into(),
            ..Default::default()
        }
    }

    #[test]
    fn account_key_trims_parts_and_strips_a_trailing_slash() {
        assert_eq!(
            account_key("  https://base.example/  ", "  uuid-1 "),
            "https://base.example\nuuid-1"
        );
        assert_eq!(
            account_key("https://base.example", "u"),
            account_key("https://base.example/", "u")
        );
    }

    #[test]
    fn catalogs_round_trip_and_rows_outside_manifest_are_not_saved() {
        let dir = temp_dir("catalogs_round");
        let account = account_key("https://base.example", "uuid-1");
        let mut m = manifest(&["movies", "series"]);
        m.logo = Some("https://cdn.example/manifest-logo.png".into());
        m.description = Some("descrizione".into());
        let mut rich = item("m1", "Élève Rich");
        rich.poster = Some("https://clean.example/poster.jpg".into());
        rich.backdrop = Some("https://clean.example/back.jpg".into());
        rich.logo = Some("https://clean.example/logo.png".into());
        rich.landscape = vec!["https://clean.example/land.jpg".into()];
        rich.poster_shape = Some("landscape".into());
        rich.description = Some("desc".into());
        rich.release_info = Some("2024".into());
        rich.imdb_rating = Some("8.1".into());
        rich.imdb_id = Some("tt1".into());
        rich.tmdb_id = Some("27".into());
        rich.progress_percent = Some(40.0);
        rich.genres = vec!["Drama".into()];
        rich.cast = vec!["Ada".into()];
        rich.release_date = Some("2026-12-01".into());
        rich.directors = vec!["Ada Director".into(), "Bo".into()];
        rich.series_ended = true;
        let mut rows = HashMap::new();
        rows.insert("movies".to_string(), vec![rich, item("m2", "Second")]);
        rows.insert("series".to_string(), vec![item("s1", "Serie")]);
        rows.insert("outside".to_string(), vec![item("x1", "Fuori")]);
        save_catalogs_in(&dir, &account, &m, &rows, &[]);

        let loaded = load_catalogs_in(&dir, &account).expect("catalogs saved");
        assert!(loaded.manifest.logo.is_none());
        assert!(loaded.manifest.description.is_none());
        assert_eq!(loaded.manifest.id, "m");
        assert_eq!(
            loaded.manifest.catalogs.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            vec!["movies", "series"]
        );
        assert!(!loaded.rows.contains_key("outside"));
        assert_eq!(loaded.rows.len(), 2);
        let movies = &loaded.rows["movies"];
        assert_eq!(movies.len(), 2);
        let got = &movies[0];
        assert_eq!(got.name, "Élève Rich");
        assert_eq!(got.poster.as_deref(), Some("https://clean.example/poster.jpg"));
        assert_eq!(got.backdrop.as_deref(), Some("https://clean.example/back.jpg"));
        assert_eq!(got.logo.as_deref(), Some("https://clean.example/logo.png"));
        assert_eq!(got.landscape, vec!["https://clean.example/land.jpg".to_string()]);
        assert_eq!(got.poster_shape.as_deref(), Some("landscape"));
        assert_eq!(got.description.as_deref(), Some("desc"));
        assert_eq!(got.release_info.as_deref(), Some("2024"));
        assert_eq!(got.imdb_rating.as_deref(), Some("8.1"));
        assert_eq!(got.imdb_id.as_deref(), Some("tt1"));
        assert_eq!(got.tmdb_id.as_deref(), Some("27"));
        assert_eq!(got.progress_percent, Some(40.0));
        assert_eq!(got.genres, vec!["Drama".to_string()]);
        assert_eq!(got.cast, vec!["Ada".to_string()]);
        assert_eq!(got.release_date.as_deref(), Some("2026-12-01"));
        assert_eq!(
            got.directors,
            vec!["Ada Director".to_string(), "Bo".to_string()]
        );
        assert!(got.series_ended);
        assert!(got.poster_rgba.is_none());
        assert!(got.resume_position_secs.is_none());
        assert!(got.episode_of.is_none());
        assert_eq!(movies[1].name, "Second");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resume_round_trip_keeps_order_position_and_episode() {
        let dir = temp_dir("resume_round");
        let owner = crate::title_index::owner_key("https://base.example", "uuid-1", "profile-1");
        let mut first = item("e1", "Pilota");
        first.media_type = "episode".into();
        first.poster = Some("https://clean.example/ep1.jpg".into());
        first.backdrop = Some("https://clean.example/b1.jpg".into());
        first.logo = Some("https://clean.example/l1.png".into());
        first.landscape = vec!["https://clean.example/land1.jpg".into()];
        first.progress_percent = Some(25.5);
        first.release_date = Some("2026-12-01".into());
        first.directors = vec!["Ada Director".into(), "Bo".into()];
        first.series_ended = true;
        first.resume_position_secs = Some(1234.5);
        first.episode_of = Some(EpisodeOf {
            series_id: "s1".into(),
            season: Some(1),
            number: Some(3),
        });
        let mut second = item("m2", "Film Due");
        second.resume_position_secs = Some(0.0);
        let mut third = item("s3", "Serie Tre");
        third.episode_of = Some(EpisodeOf {
            series_id: "s3".into(),
            season: None,
            number: Some(2),
        });
        let items = vec![first, second, third];
        save_resume_in(&dir, &owner, &items, &[]);

        let loaded = load_resume_in(&dir, &owner);
        assert_eq!(
            loaded.iter().map(|it| it.id.as_str()).collect::<Vec<_>>(),
            vec!["e1", "m2", "s3"]
        );
        assert_eq!(loaded[0].name, "Pilota");
        assert_eq!(loaded[0].media_type, "episode");
        assert_eq!(loaded[0].poster.as_deref(), Some("https://clean.example/ep1.jpg"));
        assert_eq!(loaded[0].backdrop.as_deref(), Some("https://clean.example/b1.jpg"));
        assert_eq!(loaded[0].logo.as_deref(), Some("https://clean.example/l1.png"));
        assert_eq!(loaded[0].landscape, vec!["https://clean.example/land1.jpg".to_string()]);
        assert_eq!(loaded[0].progress_percent, Some(25.5));
        assert_eq!(loaded[0].release_date.as_deref(), Some("2026-12-01"));
        assert_eq!(
            loaded[0].directors,
            vec!["Ada Director".to_string(), "Bo".to_string()]
        );
        assert!(loaded[0].series_ended);
        assert_eq!(loaded[0].resume_position_secs, Some(1234.5));
        assert_eq!(
            loaded[0].episode_of,
            Some(EpisodeOf {
                series_id: "s1".into(),
                season: Some(1),
                number: Some(3),
            })
        );
        assert_eq!(loaded[1].resume_position_secs, Some(0.0));
        assert!(loaded[1].episode_of.is_none());
        assert_eq!(loaded[2].resume_position_secs, None);
        assert_eq!(
            loaded[2].episode_of,
            Some(EpisodeOf {
                series_id: "s3".into(),
                season: None,
                number: Some(2),
            })
        );
        assert!(loaded.iter().all(|it| it.poster_rgba.is_none()));

        // An empty list is saved too and reads back empty.
        save_resume_in(&dir, &owner, &[], &[]);
        assert!(load_resume_in(&dir, &owner).is_empty());
        let raw = fs::read_to_string(resume_path(&dir, &owner)).expect("resume file");
        assert_eq!(raw, r#"{"items":[]}"#);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_resume_old_item_without_new_fields_yields_empty_values() {
        let dir = temp_dir("resume_old_shape");
        let owner = crate::title_index::owner_key("https://base.example", "uuid-1", "profile-1");
        let old_shape = r#"{
            "items": [{
                "item": {
                    "id": "m1",
                    "media_type": "movie",
                    "name": "Film 1",
                    "poster": null,
                    "backdrop": null,
                    "poster_shape": null,
                    "description": null,
                    "release_info": null,
                    "imdb_rating": null,
                    "progress_percent": null,
                    "genres": [],
                    "cast": []
                },
                "resume_position_secs": 12.5,
                "episode_of": null
            }]
        }"#;
        let path = resume_path(&dir, &owner);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, old_shape).unwrap();
        let loaded = load_resume_in(&dir, &owner);
        assert_eq!(loaded.len(), 1);
        let item = &loaded[0];
        assert_eq!(item.name, "Film 1");
        assert_eq!(item.resume_position_secs, Some(12.5));
        assert_eq!(item.release_date, None);
        assert!(item.directors.is_empty());
        assert!(!item.series_ended);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_accounts_and_two_profiles_never_read_each_others_files() {
        let dir = temp_dir("two_owners");
        let account_a = account_key("https://a.example", "uuid-a");
        let account_b = account_key("https://b.example", "uuid-b");
        let mut rows_a = HashMap::new();
        rows_a.insert("movies".to_string(), vec![item("a1", "Alice Title")]);
        let mut rows_b = HashMap::new();
        rows_b.insert("movies".to_string(), vec![item("b1", "Bob Title")]);
        save_catalogs_in(&dir, &account_a, &manifest(&["movies"]), &rows_a, &[]);
        save_catalogs_in(&dir, &account_b, &manifest(&["movies"]), &rows_b, &[]);
        let loaded_a = load_catalogs_in(&dir, &account_a).expect("A catalogs");
        let loaded_b = load_catalogs_in(&dir, &account_b).expect("B catalogs");
        assert_eq!(loaded_a.rows["movies"][0].id, "a1");
        assert_eq!(loaded_b.rows["movies"][0].id, "b1");
        assert!(load_catalogs_in(&dir, &account_key("https://c.example", "uuid-c")).is_none());

        let owner_a = crate::title_index::owner_key("https://a.example", "uuid-a", "profile-a");
        let owner_b = crate::title_index::owner_key("https://a.example", "uuid-a", "profile-b");
        save_resume_in(&dir, &owner_a, &[item("ra1", "Alice Resume")], &[]);
        save_resume_in(&dir, &owner_b, &[item("rb1", "Bob Resume")], &[]);
        let resume_a = load_resume_in(&dir, &owner_a);
        let resume_b = load_resume_in(&dir, &owner_b);
        assert_eq!(resume_a.iter().map(|it| it.id.as_str()).collect::<Vec<_>>(), vec!["ra1"]);
        assert_eq!(resume_b.iter().map(|it| it.id.as_str()).collect::<Vec<_>>(), vec!["rb1"]);
        assert!(load_resume_in(&dir, &crate::title_index::owner_key("https://a.example", "uuid-a", "profile-c")).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_and_broken_files_give_none_or_empty_and_broken_is_deleted() {
        let dir = temp_dir("missing_broken");
        let account = account_key("https://base.example", "uuid-1");
        let owner = crate::title_index::owner_key("https://base.example", "uuid-1", "profile-1");
        assert!(load_catalogs_in(&dir, &account).is_none());
        assert!(load_resume_in(&dir, &owner).is_empty());

        let cat_path = catalogs_path(&dir, &account);
        let res_path = resume_path(&dir, &owner);
        fs::create_dir_all(cat_path.parent().unwrap()).unwrap();
        fs::write(&cat_path, b"{ not json").unwrap();
        assert!(load_catalogs_in(&dir, &account).is_none());
        assert!(!cat_path.exists(), "broken catalogs file is deleted");
        fs::write(&cat_path, br#"{"manifest": "wrong", "rows": {}}"#).unwrap();
        assert!(load_catalogs_in(&dir, &account).is_none());
        assert!(!cat_path.exists(), "wrong-shape catalogs file is deleted");

        fs::write(&res_path, b"{ not json").unwrap();
        assert!(load_resume_in(&dir, &owner).is_empty());
        assert!(!res_path.exists(), "broken resume file is deleted");
        fs::write(&res_path, br#"{"items": "wrong"}"#).unwrap();
        assert!(load_resume_in(&dir, &owner).is_empty());
        assert!(!res_path.exists(), "wrong-shape resume file is deleted");

        // A valid catalogs file whose manifest has no catalogs is not usable.
        save_catalogs_in(&dir, &account, &manifest(&[]), &HashMap::new(), &[]);
        assert!(load_catalogs_in(&dir, &account).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_files_have_no_secret_addresses_and_no_owner_parts() {
        let dir = temp_dir("no_secrets");
        let account = account_key("https://ssh.example-secret-host", "uuid-secret-9");
        let owner = crate::title_index::owner_key(
            "https://ssh.example-secret-host",
            "uuid-secret-9",
            "profile-secret-7",
        );
        let password = "Pass/Word 42!";
        let secrets = vec![password.to_string(), "abc".to_string(), String::new()];
        let mut m = manifest(&["movies"]);
        m.logo = Some("https://cdn.example/manifest-secret.png?token=SECRET_TOK".into());
        m.description = Some("descrizione".into());
        let mut clean = item("clean", "Clean One");
        clean.poster = Some("https://clean.example/poster.jpg".into());
        clean.backdrop = Some("https://cdn.example/b.jpg?token=SECRET_TOK".into());
        clean.logo = Some("https://cdn.example/l.png?Password=SECRET_PW".into());
        clean.landscape = vec![
            "https://cdn.example/land.jpg?auth=SECRET_AUTH".into(),
            "https://bob:secretpw@img.example/userinfo.jpg".into(),
            "https://ratingposterdb.com/poster/abc.jpg".into(),
            format!("https://cdn.example/files/{password}/pic.jpg"),
            format!(
                "https://cdn.example/files/{}/pic.jpg",
                crate::aiostreams::percent_encode(password)
            ),
        ];
        let mut query_key = item("qkey", "Query Key");
        query_key.poster = Some("https://cdn.example/p.jpg?X-Api-Key=SECRET_KEY".into());
        query_key.backdrop = Some("https://cdn.example/b.jpg?api_key=SECRET_APIKEY".into());
        let mut rows = HashMap::new();
        rows.insert("movies".to_string(), vec![clean, query_key]);
        save_catalogs_in(&dir, &account, &m, &rows, &secrets);

        let mut resume_item = item("clean", "Clean One");
        resume_item.poster = Some("https://clean.example/poster.jpg".into());
        resume_item.backdrop = Some("https://cdn.example/b.jpg?token=SECRET_TOK".into());
        resume_item.logo = Some(format!("https://cdn.example/files/{password}/l.png"));
        resume_item.landscape = vec![
            "https://cdn.example/land.jpg?auth=SECRET_AUTH".into(),
            "https://bob:secretpw@img.example/userinfo.jpg".into(),
            "https://ratingposterdb.com/poster/abc.jpg".into(),
        ];
        save_resume_in(&dir, &owner, &[resume_item], &secrets);

        let cat_raw = fs::read_to_string(catalogs_path(&dir, &account)).expect("catalogs file");
        let res_raw = fs::read_to_string(resume_path(&dir, &owner)).expect("resume file");
        for raw in [&cat_raw, &res_raw] {
            assert!(
                raw.contains("https://clean.example/poster.jpg"),
                "clean address missing: {raw}"
            );
        }
        let encoded_password = crate::aiostreams::percent_encode(password);
        for raw in [&cat_raw, &res_raw] {
            let lower = raw.to_ascii_lowercase();
            for marker in [
                "secret",
                "token",
                "auth",
                "password",
                "ratingposterdb",
                "user:pass",
                "api_key",
                "apikey",
                "api-key",
                "key=",
            ] {
                assert!(!lower.contains(marker), "leaked '{marker}' in {raw}");
            }
            for secret_text in [
                "SECRET_TOK",
                "SECRET_PW",
                "SECRET_AUTH",
                "SECRET_KEY",
                "SECRET_APIKEY",
                "secretpw",
                password,
                encoded_password.as_str(),
            ] {
                assert!(!raw.contains(secret_text), "leaked token '{secret_text}' in {raw}");
            }
            for part in [
                "ssh.example-secret-host",
                "uuid-secret-9",
                "profile-secret-7",
            ] {
                assert!(!raw.contains(part), "owner part '{part}' leaked in {raw}");
            }
        }

        let loaded = load_catalogs_in(&dir, &account).expect("catalogs");
        let movies = &loaded.rows["movies"];
        assert_eq!(movies.len(), 2, "titles survive dropped addresses");
        assert_eq!(movies[0].name, "Clean One");
        assert_eq!(
            movies[0].poster.as_deref(),
            Some("https://clean.example/poster.jpg")
        );
        assert_eq!(movies[0].backdrop, None, "keyed query backdrop");
        assert_eq!(movies[0].logo, None, "keyed query logo");
        assert!(movies[0].landscape.is_empty());
        assert_eq!(movies[1].name, "Query Key");
        assert_eq!(movies[1].poster, None);
        assert_eq!(movies[1].backdrop, None);

        let resume = load_resume_in(&dir, &owner);
        assert_eq!(resume.len(), 1);
        assert_eq!(
            resume[0].poster.as_deref(),
            Some("https://clean.example/poster.jpg")
        );
        assert_eq!(resume[0].backdrop, None);
        assert_eq!(resume[0].logo, None);
        assert!(resume[0].landscape.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_in_removes_home_folder_and_old_catalogs_file() {
        let dir = temp_dir("clear");
        let account = account_key("https://base.example", "uuid-1");
        let owner = crate::title_index::owner_key("https://base.example", "uuid-1", "profile-1");
        let mut rows = HashMap::new();
        rows.insert("movies".to_string(), vec![item("m1", "Film")]);
        save_catalogs_in(&dir, &account, &manifest(&["movies"]), &rows, &[]);
        save_resume_in(&dir, &owner, &[item("m1", "Film")], &[]);
        fs::write(dir.join("catalogs.json"), b"{}").unwrap();
        assert!(dir.join("home").exists());
        assert!(dir.join("catalogs.json").exists());

        clear_in(&dir);
        assert!(!dir.join("home").exists());
        assert!(!dir.join("catalogs.json").exists());
        assert!(load_catalogs_in(&dir, &account).is_none());
        assert!(load_resume_in(&dir, &owner).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    fn test_item(id: &str, poster: Option<String>, backdrop: Option<String>) -> CatalogItem {
        CatalogItem {
            id: id.into(),
            media_type: "movie".into(),
            name: "Film".into(),
            poster,
            backdrop,
            ..Default::default()
        }
    }

    fn test_manifest() -> Manifest {
        Manifest {
            id: "m".into(),
            name: "AIO".into(),
            version: "1.0".into(),
            description: None,
            logo: None,
            types: vec!["movie".into()],
            catalogs: vec![CatalogRef {
                media_type: "movie".into(),
                id: "movies".into(),
                name: "Film".into(),
            }],
            search_catalogs: Vec::new(),
        }
    }

    fn write_raw_catalogs(dir: &Path, account: &str, content: &[u8]) {
        let path = catalogs_path(dir, account);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
    }

    #[test]
    fn catalogs_roundtrip_keeps_progress_and_corrupt_gives_none() {
        let dir = temp_dir("progress_corrupt");
        let account = account_key("https://base.example", "uuid-1");
        let mut film = item("m1", "Film 1");
        film.progress_percent = Some(33.5);
        film.description = Some("Desc".into());
        let mut rows = HashMap::new();
        rows.insert("movies".to_string(), vec![film]);
        save_catalogs_in(&dir, &account, &test_manifest(), &rows, &[]);
        let back = load_catalogs_in(&dir, &account).expect("catalogs roundtrip");
        assert_eq!(back.rows["movies"][0].name, "Film 1");
        assert_eq!(back.rows["movies"][0].progress_percent, Some(33.5));

        fs::write(catalogs_path(&dir, &account), b"{corrupt").unwrap();
        assert!(load_catalogs_in(&dir, &account).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_catalogs_old_shape_without_search_catalogs_yields_empty_search_catalogs() {
        let dir = temp_dir("old_shape");
        let account = account_key("https://base.example", "uuid-1");
        let old_shape = r#"{
            "manifest": {
                "id": "m",
                "name": "AIO",
                "version": "1.0",
                "description": null,
                "logo": null,
                "types": ["movie"],
                "catalogs": [{"type": "movie", "id": "movies", "name": "Film"}]
            },
            "rows": {
                "movies": [{
                    "id": "m1",
                    "media_type": "movie",
                    "name": "Film 1",
                    "poster": null,
                    "backdrop": null,
                    "poster_shape": null,
                    "description": null,
                    "release_info": null,
                    "imdb_rating": null,
                    "progress_percent": null,
                    "genres": [],
                    "cast": []
                }]
            }
        }"#;
        write_raw_catalogs(&dir, &account, old_shape.as_bytes());
        let loaded = load_catalogs_in(&dir, &account).expect("old-shape catalogs load");
        assert_eq!(loaded.manifest.catalogs.len(), 1);
        assert_eq!(loaded.manifest.catalogs[0].id, "movies");
        assert!(loaded.manifest.search_catalogs.is_empty());
        assert_eq!(loaded.rows["movies"].len(), 1);
        assert_eq!(loaded.rows["movies"][0].name, "Film 1");
        assert_eq!(loaded.rows["movies"][0].release_date, None);
        assert!(loaded.rows["movies"][0].directors.is_empty());
        assert!(!loaded.rows["movies"][0].series_ended);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_catalogs_cleans_old_api_key_addresses_and_rewrites_file() {
        let dir = temp_dir("old_catalogs_key");
        let account = account_key("https://base.example", "uuid-1");
        let old = r#"{
            "manifest": {
                "id": "m",
                "name": "AIO",
                "version": "1.0",
                "description": "d",
                "logo": null,
                "types": ["movie"],
                "catalogs": [{"type": "movie", "id": "movies", "name": "Film"}]
            },
            "rows": {
                "movies": [{
                    "id": "m1",
                    "media_type": "movie",
                    "name": "Film 1",
                    "poster": "http://h/jellyfin/Items/m1/Images/Primary?tag=t&api_key=TOKEN123",
                    "backdrop": "http://h/jellyfin/Items/m1/Images/Backdrop?maxWidth=800&api_key=TOKEN123",
                    "poster_shape": "poster",
                    "description": "Desc",
                    "release_info": "2024",
                    "imdb_rating": "8.1",
                    "progress_percent": 12.5,
                    "genres": ["A"],
                    "cast": ["B"]
                }]
            }
        }"#;
        write_raw_catalogs(&dir, &account, old.as_bytes());
        let path = catalogs_path(&dir, &account);

        let loaded = load_catalogs_in(&dir, &account).expect("old catalogs load");
        assert_eq!(loaded.manifest.name, "AIO");
        let item = &loaded.rows["movies"][0];
        assert_eq!(
            item.poster.as_deref(),
            Some("http://h/jellyfin/Items/m1/Images/Primary?tag=t")
        );
        assert_eq!(
            item.backdrop.as_deref(),
            Some("http://h/jellyfin/Items/m1/Images/Backdrop?maxWidth=800")
        );
        assert_eq!(item.name, "Film 1");
        assert_eq!(item.poster_shape.as_deref(), Some("poster"));
        assert_eq!(item.description.as_deref(), Some("Desc"));
        assert_eq!(item.release_info.as_deref(), Some("2024"));
        assert_eq!(item.imdb_rating.as_deref(), Some("8.1"));
        assert_eq!(item.progress_percent, Some(12.5));
        assert_eq!(item.genres, vec!["A".to_string()]);
        assert_eq!(item.cast, vec!["B".to_string()]);

        let disk = fs::read_to_string(&path).unwrap();
        let lower = disk.to_ascii_lowercase();
        assert!(!lower.contains("api_key"), "token query left on disk: {disk}");
        assert!(!disk.contains("TOKEN123"), "token value left on disk: {disk}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_catalogs_strips_or_drops_api_key_addresses_and_keeps_clean_ones() {
        let dir = temp_dir("save_catalogs_key");
        let account = account_key("https://base.example", "uuid-1");
        let mut rows = HashMap::new();
        rows.insert(
            "movies".to_string(),
            vec![
                test_item(
                    "m1",
                    Some("http://h/jellyfin/Items/m1/Images/Primary?tag=t&api_key=TOKEN1".into()),
                    Some("http://h/jellyfin/Items/m1/Images/Backdrop?api_key=TOKEN1".into()),
                ),
                test_item(
                    "m2",
                    Some("https://image.tmdb.org/t/p/w500/x.jpg?api_key=tmdb-secret".into()),
                    Some("https://cdn.example/back.jpg?w=800".into()),
                ),
            ],
        );
        save_catalogs_in(&dir, &account, &test_manifest(), &rows, &[]);

        let disk = fs::read_to_string(catalogs_path(&dir, &account)).unwrap();
        let lower = disk.to_ascii_lowercase();
        assert!(!lower.contains("api_key"), "api_key written to disk: {disk}");
        assert!(!disk.contains("TOKEN1"));
        assert!(!disk.contains("tmdb-secret"));

        let loaded = load_catalogs_in(&dir, &account).expect("saved catalogs load");
        let items = &loaded.rows["movies"];
        assert_eq!(
            items[0].poster.as_deref(),
            Some("http://h/jellyfin/Items/m1/Images/Primary?tag=t")
        );
        assert_eq!(
            items[0].backdrop.as_deref(),
            Some("http://h/jellyfin/Items/m1/Images/Backdrop")
        );
        assert_eq!(items[1].poster, None, "other-site keyed poster must be absent");
        assert_eq!(
            items[1].backdrop.as_deref(),
            Some("https://cdn.example/back.jpg?w=800")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unparseable_catalogs_file_with_api_key_is_deleted() {
        let dir = temp_dir("bad_key_file");
        let account = account_key("https://base.example", "uuid-1");
        let path = catalogs_path(&dir, &account);
        write_raw_catalogs(&dir, &account, b"{ broken api_key=secret");
        assert!(load_catalogs_in(&dir, &account).is_none());
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_catalogs_written_without_new_media_fields_yields_them_empty() {
        let dir = temp_dir("old_catalogs_no_media_fields");
        let account = account_key("https://base.example", "uuid-1");
        let old = r#"{
            "manifest": {
                "id": "m",
                "name": "AIO",
                "version": "1.0",
                "description": null,
                "logo": null,
                "types": ["movie"],
                "catalogs": [{"type": "movie", "id": "movies", "name": "Film"}]
            },
            "rows": {
                "movies": [{
                    "id": "m1",
                    "media_type": "movie",
                    "name": "Film 1",
                    "poster": "http://h/jellyfin/Items/m1/Images/Primary?tag=t",
                    "backdrop": null,
                    "poster_shape": "poster",
                    "description": null,
                    "release_info": null,
                    "imdb_rating": null,
                    "progress_percent": null,
                    "genres": [],
                    "cast": []
                }]
            }
        }"#;
        write_raw_catalogs(&dir, &account, old.as_bytes());
        let loaded = load_catalogs_in(&dir, &account).expect("old catalogs load");
        let item = &loaded.rows["movies"][0];
        assert_eq!(item.id, "m1");
        assert_eq!(item.logo, None);
        assert!(item.landscape.is_empty());
        assert_eq!(item.imdb_id, None);
        assert_eq!(item.tmdb_id, None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn catalogs_roundtrip_keeps_logo_landscape_and_provider_ids() {
        let dir = temp_dir("media_fields_roundtrip");
        let account = account_key("https://base.example", "uuid-1");
        let mut item = test_item("m1", None, None);
        item.logo =
            Some("http://h/jellyfin/Items/m1/Images/Logo?tag=l&maxWidth=500&quality=90".into());
        item.landscape = vec![
            "http://h/jellyfin/Items/m1/Images/Thumb?tag=t&maxWidth=560&quality=85".into(),
            "http://h/jellyfin/Items/m1/Images/Backdrop/0?tag=b&maxWidth=1280&quality=78".into(),
        ];
        item.imdb_id = Some("tt0133093".into());
        item.tmdb_id = Some("603".into());
        let mut rows = HashMap::new();
        rows.insert("movies".to_string(), vec![item]);

        save_catalogs_in(&dir, &account, &test_manifest(), &rows, &[]);
        let loaded = load_catalogs_in(&dir, &account).expect("saved catalogs load");
        let back = &loaded.rows["movies"][0];
        assert_eq!(back.logo, rows["movies"][0].logo);
        assert_eq!(back.landscape, rows["movies"][0].landscape);
        assert_eq!(back.imdb_id.as_deref(), Some("tt0133093"));
        assert_eq!(back.tmdb_id.as_deref(), Some("603"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_catalogs_cleans_api_key_in_logo_and_landscape() {
        let dir = temp_dir("save_logo_landscape_key");
        let account = account_key("https://base.example", "uuid-1");
        let mut item = test_item("m1", None, None);
        item.logo = Some("http://h/jellyfin/Items/m1/Images/Logo?tag=l&api_key=TOKEN1".into());
        item.landscape = vec![
            "http://h/jellyfin/Items/m1/Images/Thumb?tag=t&api_key=TOKEN1".into(),
            "https://posters.example/clean.jpg".into(),
            "https://posters.example/keyed.jpg?api_key=TOKEN2".into(),
        ];
        let mut rows = HashMap::new();
        rows.insert("movies".to_string(), vec![item]);

        save_catalogs_in(&dir, &account, &test_manifest(), &rows, &[]);
        let disk = fs::read_to_string(catalogs_path(&dir, &account)).unwrap();
        let lower = disk.to_ascii_lowercase();
        assert!(!lower.contains("api_key"), "api_key written to disk: {disk}");
        assert!(!disk.contains("TOKEN1"));
        assert!(!disk.contains("TOKEN2"));

        let loaded = load_catalogs_in(&dir, &account).expect("saved catalogs load");
        let back = &loaded.rows["movies"][0];
        assert_eq!(
            back.logo.as_deref(),
            Some("http://h/jellyfin/Items/m1/Images/Logo?tag=l")
        );
        assert_eq!(
            back.landscape,
            vec![
                "http://h/jellyfin/Items/m1/Images/Thumb?tag=t".to_string(),
                "https://posters.example/clean.jpg".to_string(),
            ]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_catalogs_cleans_api_key_in_logo_and_landscape_and_rewrites_file() {
        let dir = temp_dir("old_logo_landscape_key");
        let account = account_key("https://base.example", "uuid-1");
        let old = r#"{
            "manifest": {
                "id": "m",
                "name": "AIO",
                "version": "1.0",
                "description": null,
                "logo": null,
                "types": ["movie"],
                "catalogs": [{"type": "movie", "id": "movies", "name": "Film"}]
            },
            "rows": {
                "movies": [{
                    "id": "m1",
                    "media_type": "movie",
                    "name": "Film 1",
                    "poster": null,
                    "backdrop": null,
                    "poster_shape": null,
                    "description": null,
                    "release_info": null,
                    "imdb_rating": null,
                    "progress_percent": null,
                    "genres": [],
                    "cast": [],
                    "logo": "http://h/jellyfin/Items/m1/Images/Logo?tag=l&api_key=TOKEN1",
                    "landscape": [
                        "http://h/jellyfin/Items/m1/Images/Thumb?tag=t&api_key=TOKEN1",
                        "https://posters.example/keyed.jpg?api_key=TOKEN2"
                    ],
                    "imdb_id": "tt1",
                    "tmdb_id": "7"
                }]
            }
        }"#;
        write_raw_catalogs(&dir, &account, old.as_bytes());
        let path = catalogs_path(&dir, &account);

        let loaded = load_catalogs_in(&dir, &account).expect("old catalogs load");
        let back = &loaded.rows["movies"][0];
        assert_eq!(
            back.logo.as_deref(),
            Some("http://h/jellyfin/Items/m1/Images/Logo?tag=l")
        );
        assert_eq!(
            back.landscape,
            vec!["http://h/jellyfin/Items/m1/Images/Thumb?tag=t".to_string()]
        );
        assert_eq!(back.imdb_id.as_deref(), Some("tt1"));
        assert_eq!(back.tmdb_id.as_deref(), Some("7"));

        let disk = fs::read_to_string(&path).unwrap();
        let lower = disk.to_ascii_lowercase();
        assert!(!lower.contains("api_key"), "api_key left on disk: {disk}");
        assert!(!disk.contains("TOKEN1"));
        assert!(!disk.contains("TOKEN2"));
        let _ = fs::remove_dir_all(&dir);
    }

    fn watched_item(
        id: &str,
        imdb_id: Option<&str>,
        directors: &[&str],
        cast: &[&str],
    ) -> CatalogItem {
        CatalogItem {
            id: id.into(),
            media_type: "movie".into(),
            name: id.into(),
            imdb_id: imdb_id.map(str::to_string),
            directors: directors.iter().map(|s| s.to_string()).collect(),
            cast: cast.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn watched_round_trip_keeps_day_titles_and_people() {
        let dir = temp_dir("watched_round");
        let owner = crate::title_index::owner_key("https://base.example", "uuid-1", "profile-1");
        let film = watched_item("m1", Some("tt1"), &["Bea Director"], &["Alice Actor"]);
        let watched = WatchedTitles::from_items("2026-12-31", &[film.clone()]);
        save_watched_in(&dir, &owner, &watched, &[]);
        let path = watched_path(&dir, &owner);
        assert!(path.exists());
        assert_eq!(
            path,
            dir.join("home")
                .join(format!("seen-{}.json", cache::hash_key(&owner)))
        );
        let loaded = load_watched_in(&dir, &owner);
        assert_eq!(loaded, watched);
        assert_eq!(loaded.day, "2026-12-31");
        assert_eq!(loaded.titles.len(), 1);
        assert!(loaded.contains(&film));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn watched_files_of_two_owners_never_read_each_other() {
        let dir = temp_dir("watched_two_owners");
        let owner_a = crate::title_index::owner_key("https://a.example", "uuid-a", "profile-a");
        let owner_b = crate::title_index::owner_key("https://a.example", "uuid-a", "profile-b");
        let a = WatchedTitles::from_items("2026-12-31", &[watched_item("a1", None, &["Bea"], &[])]);
        let b = WatchedTitles::from_items("2026-12-30", &[watched_item("b1", None, &["Cara"], &[])]);
        save_watched_in(&dir, &owner_a, &a, &[]);
        save_watched_in(&dir, &owner_b, &b, &[]);
        assert_eq!(load_watched_in(&dir, &owner_a), a);
        assert_eq!(load_watched_in(&dir, &owner_b), b);
        assert_eq!(
            load_watched_in(
                &dir,
                &crate::title_index::owner_key("https://a.example", "uuid-a", "profile-c")
            ),
            WatchedTitles::default()
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_watched_file_gives_default_and_is_deleted() {
        let dir = temp_dir("watched_broken");
        let owner = crate::title_index::owner_key("https://base.example", "uuid-1", "profile-1");
        assert_eq!(load_watched_in(&dir, &owner), WatchedTitles::default());
        let path = watched_path(&dir, &owner);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"{ not json").unwrap();
        assert_eq!(load_watched_in(&dir, &owner), WatchedTitles::default());
        assert!(!path.exists(), "broken watched file is deleted");
        fs::write(&path, br#"{"titles": "wrong", "people": 3}"#).unwrap();
        assert_eq!(load_watched_in(&dir, &owner), WatchedTitles::default());
        assert!(!path.exists(), "wrong-shape watched file is deleted");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_in_removes_watched_file() {
        let dir = temp_dir("watched_clear");
        let owner = crate::title_index::owner_key("https://base.example", "uuid-1", "profile-1");
        let watched =
            WatchedTitles::from_items("2026-12-31", &[watched_item("m1", None, &["Bea"], &[])]);
        save_watched_in(&dir, &owner, &watched, &[]);
        let path = watched_path(&dir, &owner);
        assert!(path.exists());
        clear_in(&dir);
        assert!(!path.exists());
        assert_eq!(load_watched_in(&dir, &owner), WatchedTitles::default());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn watched_file_has_no_password_or_address_in_names_keys_or_bytes() {
        let dir = temp_dir("watched_secrets");
        let owner = crate::title_index::owner_key("https://base.example", "uuid-1", "profile-1");
        let password = "s3cr3t-pass";
        let secrets = vec![password.to_string(), "abc".to_string(), String::new()];
        let clean = watched_item("keep-1", Some("tt1"), &["Bea Director"], &["Alice Actor"]);
        let secret_director = format!("Bea {password}");
        let secret_actor = format!("Alice {password}");
        let named = watched_item(
            "name-1",
            None,
            &[&secret_director],
            &[&secret_actor],
        );
        let keyed_id = format!("film-{password}");
        let keyed = watched_item(&keyed_id, None, &["Cara"], &[]);
        let addressed = watched_item("https://host.example/film", None, &["Dino"], &[]);
        let watched = WatchedTitles::from_items(
            "2026-12-31",
            &[clean.clone(), named.clone(), keyed.clone(), addressed.clone()],
        );
        save_watched_in(&dir, &owner, &watched, &secrets);

        let raw = fs::read_to_string(watched_path(&dir, &owner)).expect("watched file");
        assert!(!raw.contains(password), "password in file: {raw}");
        assert!(!raw.contains("://"), "address in file: {raw}");
        assert!(raw.contains("keep-1"), "clean key missing: {raw}");
        assert!(raw.contains("bea director"), "clean name missing: {raw}");

        let loaded = load_watched_in(&dir, &owner);
        assert_eq!(loaded.day, "2026-12-31");
        assert!(loaded.contains(&clean));
        assert!(loaded.contains(&named));
        assert!(!loaded.contains(&keyed));
        assert!(!loaded.contains(&addressed));
        assert_eq!(loaded.titles.len(), 2, "titles left without keys are dropped");
        let saved: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let directors = saved["people"]["directors"].as_object().unwrap();
        let actors = saved["people"]["actors"].as_object().unwrap();
        assert!(directors.keys().all(|name| !name.contains(password)));
        assert!(actors.keys().all(|name| !name.contains(password)));
        assert_eq!(directors.get("bea director"), Some(&serde_json::json!(1)));
        assert_eq!(actors.get("alice actor"), Some(&serde_json::json!(1)));
        let _ = fs::remove_dir_all(&dir);
    }
}
