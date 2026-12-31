//! Saved Home data on disk: per-account catalogs and per-profile "Continua a guardare".

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::cache::{self, CachedCatalogItem};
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

fn contains_secret(url: &str, secrets: &[String]) -> bool {
    secrets.iter().any(|s| {
        if s.chars().count() < 4 {
            return false;
        }
        url.contains(s.as_str()) || url.contains(&crate::aiostreams::percent_encode(s))
    })
}

fn safe_url(url: Option<String>, secrets: &[String]) -> Option<String> {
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
    let rows = payload
        .rows
        .into_iter()
        .map(|(id, items)| {
            let cleaned = items
                .into_iter()
                .map(|cached| scrubbed_item(&CatalogItem::from(cached), &[]))
                .collect();
            (id, cleaned)
        })
        .collect();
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
}
