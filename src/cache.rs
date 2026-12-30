use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::image_cache::ImageCache;
use crate::types::{LastVersion, Profile};
use crate::web_address::without_api_key;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedProfile {
    pub id: String,
    pub name: String,
    pub uuid: String,
    pub avatar_url: Option<String>,
}

pub fn cache_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(|d| PathBuf::from(d).join("StreamFast").join("cache"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library").join("Caches").join("StreamFast"))
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME") {
            Some(PathBuf::from(xdg).join("streamfast"))
        } else {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache").join("streamfast"))
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        None
    }
}

pub(crate) fn hash_key(s: &str) -> String {
    // Fast deterministic FNV-1a 64-bit hash
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn has_api_key_query(url: &str) -> bool {
    let head = url.split('#').next().unwrap_or(url);
    let Some((_, query)) = head.split_once('?') else {
        return false;
    };
    query.split('&').any(|part| {
        let name = part.split_once('=').map_or(part, |(name, _)| name);
        name.eq_ignore_ascii_case("api_key") || name.eq_ignore_ascii_case("ApiKey")
    })
}

fn saved_image_url(url: Option<String>) -> Option<String> {
    let url = url?;
    if !has_api_key_query(&url) {
        return Some(url);
    }
    let path = url.split(|c| c == '?' || c == '#').next().unwrap_or("");
    if path.contains("/Images/") {
        Some(without_api_key(&url))
    } else {
        None
    }
}

fn contains_api_key(bytes: &[u8]) -> bool {
    String::from_utf8_lossy(bytes)
        .to_ascii_lowercase()
        .contains("api_key")
}

fn write_file_atomic(path: &Path, bytes: &[u8]) -> bool {
    static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let Some(parent) = path.parent() else {
        return false;
    };
    let _ = fs::create_dir_all(parent);
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("tmp");
    let tmp = parent.join(format!(
        ".{name}.{}.{}.tmp",
        std::process::id(),
        TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    if fs::write(&tmp, bytes).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    true
}

fn profiles_path() -> Option<PathBuf> {
    Some(cache_dir()?.join("profiles.json"))
}

pub fn save_profiles_in(dir: &Path, profiles: &[Profile]) {
    let path = dir.join("profiles.json");
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let cached: Vec<CachedProfile> = profiles
        .iter()
        .map(|p| CachedProfile {
            id: p.id.clone(),
            name: p.name.clone(),
            uuid: p.uuid.clone(),
            avatar_url: saved_image_url(p.avatar_url.clone()),
        })
        .collect();
    if let Ok(json) = serde_json::to_vec(&cached) {
        let _ = fs::write(path, json);
    }
}

pub fn save_profiles(profiles: &[Profile]) {
    if let Some(dir) = cache_dir() {
        save_profiles_in(&dir, profiles);
    }
}

pub fn load_profiles_in(dir: &Path) -> Vec<Profile> {
    let path = dir.join("profiles.json");
    let Ok(bytes) = fs::read(&path) else {
        return Vec::new();
    };
    let Ok(mut cached) = serde_json::from_slice::<Vec<CachedProfile>>(&bytes) else {
        if contains_api_key(&bytes) {
            let _ = fs::remove_file(&path);
        }
        return Vec::new();
    };
    let mut changed = false;
    for p in &mut cached {
        let cleaned = saved_image_url(p.avatar_url.clone());
        if cleaned != p.avatar_url {
            p.avatar_url = cleaned;
            changed = true;
        }
    }
    if changed {
        if let Ok(json) = serde_json::to_vec(&cached) {
            write_file_atomic(&path, &json);
        }
    }
    let image_cache = ImageCache::new(dir.to_path_buf());
    cached
        .into_iter()
        .map(|p| {
            let avatar_rgba = p
                .avatar_url
                .as_deref()
                .and_then(|u| image_cache.load(u))
                .and_then(|b| image::load_from_memory(&b).ok())
                .map(|img| {
                    let rgba = img.to_rgba8();
                    let (width, height) = rgba.dimensions();
                    crate::types::ImageRgba {
                        width,
                        height,
                        pixels: rgba.into_raw(),
                    }
                });
            Profile {
                id: p.id,
                name: p.name,
                uuid: p.uuid,
                password: None,
                avatar_url: p.avatar_url,
                avatar_rgba,
            }
        })
        .collect()
}

pub fn load_profiles() -> Vec<Profile> {
    let Some(dir) = cache_dir() else {
        return Vec::new();
    };
    load_profiles_in(&dir)
}

pub fn clear_profiles() {
    if let Some(path) = profiles_path() {
        let _ = fs::remove_file(path);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedCatalogItem {
    id: String,
    media_type: String,
    name: String,
    poster: Option<String>,
    backdrop: Option<String>,
    poster_shape: Option<String>,
    description: Option<String>,
    release_info: Option<String>,
    imdb_rating: Option<String>,
    progress_percent: Option<f32>,
    genres: Vec<String>,
    cast: Vec<String>,
    #[serde(default)]
    logo: Option<String>,
    #[serde(default)]
    landscape: Vec<String>,
    #[serde(default)]
    imdb_id: Option<String>,
    #[serde(default)]
    tmdb_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedCatalogs {
    manifest: crate::types::Manifest,
    rows: std::collections::HashMap<String, Vec<CachedCatalogItem>>,
}

pub fn save_catalogs_in(
    dir: &Path,
    manifest: &crate::types::Manifest,
    rows: &std::collections::HashMap<String, Vec<crate::types::CatalogItem>>,
) {
    let path = dir.join("catalogs.json");
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let ser_rows = rows
        .iter()
        .map(|(k, items)| {
            let v = items
                .iter()
                .map(|it| CachedCatalogItem {
                    id: it.id.clone(),
                    media_type: it.media_type.clone(),
                    name: it.name.clone(),
                    poster: saved_image_url(it.poster.clone()),
                    backdrop: saved_image_url(it.backdrop.clone()),
                    poster_shape: it.poster_shape.clone(),
                    description: it.description.clone(),
                    release_info: it.release_info.clone(),
                    imdb_rating: it.imdb_rating.clone(),
                    progress_percent: it.progress_percent,
                    genres: it.genres.clone(),
                    cast: it.cast.clone(),
                    logo: saved_image_url(it.logo.clone()),
                    landscape: it
                        .landscape
                        .iter()
                        .filter_map(|url| saved_image_url(Some(url.clone())))
                        .collect(),
                    imdb_id: it.imdb_id.clone(),
                    tmdb_id: it.tmdb_id.clone(),
                })
                .collect();
            (k.clone(), v)
        })
        .collect();
    let payload = CachedCatalogs {
        manifest: manifest.clone(),
        rows: ser_rows,
    };
    if let Ok(json) = serde_json::to_vec(&payload) {
        let _ = fs::write(path, json);
    }
}

pub fn load_catalogs_in(
    dir: &Path,
) -> Option<(
    crate::types::Manifest,
    std::collections::HashMap<String, Vec<crate::types::CatalogItem>>,
)> {
    let path = dir.join("catalogs.json");
    let bytes = fs::read(&path).ok()?;
    let mut payload: CachedCatalogs = match serde_json::from_slice(&bytes) {
        Ok(payload) => payload,
        Err(_) => {
            if contains_api_key(&bytes) {
                let _ = fs::remove_file(&path);
            }
            return None;
        }
    };
    let mut changed = false;
    for items in payload.rows.values_mut() {
        for it in items {
            let poster = saved_image_url(it.poster.clone());
            if poster != it.poster {
                it.poster = poster;
                changed = true;
            }
            let backdrop = saved_image_url(it.backdrop.clone());
            if backdrop != it.backdrop {
                it.backdrop = backdrop;
                changed = true;
            }
            let logo = saved_image_url(it.logo.clone());
            if logo != it.logo {
                it.logo = logo;
                changed = true;
            }
            let landscape: Vec<String> = it
                .landscape
                .iter()
                .filter_map(|url| saved_image_url(Some(url.clone())))
                .collect();
            if landscape != it.landscape {
                it.landscape = landscape;
                changed = true;
            }
        }
    }
    if changed {
        if let Ok(json) = serde_json::to_vec(&payload) {
            write_file_atomic(&path, &json);
        }
    }
    let rows = payload
        .rows
        .into_iter()
        .map(|(k, items)| {
            let v = items
                .into_iter()
                .map(|it| crate::types::CatalogItem {
                    id: it.id,
                    media_type: it.media_type,
                    name: it.name,
                    poster: it.poster,
                    backdrop: it.backdrop,
                    logo: it.logo,
                    landscape: it.landscape,
                    poster_shape: it.poster_shape,
                    description: it.description,
                    release_info: it.release_info,
                    imdb_rating: it.imdb_rating,
                    imdb_id: it.imdb_id,
                    tmdb_id: it.tmdb_id,
                    progress_percent: it.progress_percent,
                    genres: it.genres,
                    cast: it.cast,
                    poster_rgba: None,
                    resume_position_secs: None,
                    episode_of: None,
                })
                .collect();
            (k, v)
        })
        .collect();
    Some((payload.manifest, rows))
}

pub fn load_catalogs() -> Option<(
    crate::types::Manifest,
    std::collections::HashMap<String, Vec<crate::types::CatalogItem>>,
)> {
    let dir = cache_dir()?;
    load_catalogs_in(&dir)
}

pub fn clear_catalogs_in(dir: &Path) {
    let _ = fs::remove_file(dir.join("catalogs.json"));
}

/// Profile id, then title id (movie or episode), to last-used version.
pub type LastVersions =
    std::collections::BTreeMap<String, std::collections::BTreeMap<String, LastVersion>>;

pub fn load_last_versions_in(dir: &Path) -> LastVersions {
    let path = dir.join("last_versions.json");
    let Ok(bytes) = fs::read(path) else {
        return LastVersions::new();
    };
    serde_json::from_slice::<LastVersions>(&bytes).unwrap_or_default()
}

pub fn load_last_versions() -> LastVersions {
    let Some(dir) = cache_dir() else {
        return LastVersions::new();
    };
    load_last_versions_in(&dir)
}

pub fn save_last_versions_in(dir: &Path, map: &LastVersions) {
    let path = dir.join("last_versions.json");
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_vec(map) {
        let _ = fs::write(path, json);
    }
}

pub fn save_last_versions(map: &LastVersions) {
    if let Some(dir) = cache_dir() {
        save_last_versions_in(&dir, map);
    }
}

pub fn clear_last_versions_in(dir: &Path) {
    let _ = fs::remove_file(dir.join("last_versions.json"));
}

pub fn clear_last_versions() {
    if let Some(dir) = cache_dir() {
        clear_last_versions_in(&dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{CatalogItem, CatalogRef, Manifest};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(1);

    fn temp_dir(name: &str) -> PathBuf {
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let d = base.join(format!(
            "sf_cache_{name}_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn test_hash_key_deterministic_fnv1a() {
        let a = hash_key("https://example.com/poster.png");
        let b = hash_key("https://example.com/poster.png");
        let c = hash_key("https://example.com/other.png");
        assert_eq!(a.len(), 16);
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn test_cached_profiles_and_catalogs_roundtrip_and_corrupt() {
        let dir = temp_dir("roundtrip");
        let profiles = vec![Profile {
            id: "p1".into(),
            name: "Marco".into(),
            uuid: "u1".into(),
            password: Some("secret-not-cached".into()),
            avatar_url: Some("https://example.com/a.png".into()),
            avatar_rgba: None,
        }];
        save_profiles_in(&dir, &profiles);
        let loaded = load_profiles_in(&dir);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, "p1");
        assert_eq!(loaded[0].name, "Marco");
        assert_eq!(loaded[0].uuid, "u1");
        assert!(loaded[0].password.is_none());

        // Corrupt JSON gracefully returns empty Vec.
        fs::write(dir.join("profiles.json"), b"{not json").unwrap();
        assert!(load_profiles_in(&dir).is_empty());

        let mut rows = HashMap::new();
        rows.insert(
            "movies".into(),
            vec![CatalogItem {
                id: "m1".into(),
                media_type: "movie".into(),
                name: "Film 1".into(),
                poster: None,
                backdrop: None,
                poster_shape: None,
                description: Some("Desc".into()),
                release_info: Some("2024".into()),
                imdb_rating: Some("8.1".into()),
                progress_percent: Some(33.5),
                genres: vec!["Sci-Fi".into()],
                cast: vec!["Actor".into()],
                poster_rgba: None,
                resume_position_secs: None,
                ..Default::default()
            }],
        );
        let manifest = Manifest {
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
        };
        save_catalogs_in(&dir, &manifest, &rows);
        let (back_manifest, back_rows) = load_catalogs_in(&dir).expect("catalogs roundtrip");
        assert_eq!(back_manifest.catalogs[0].id, "movies");
        assert_eq!(back_rows["movies"][0].name, "Film 1");
        assert_eq!(back_rows["movies"][0].progress_percent, Some(33.5));

        // Corrupt catalogs JSON gracefully returns None.
        fs::write(dir.join("catalogs.json"), b"{corrupt").unwrap();
        assert!(load_catalogs_in(&dir).is_none());

        // Image cache roundtrip through the bounded cache.
        let image_cache = std::sync::Arc::new(ImageCache::new(dir.clone()));
        let ticket = image_cache.ticket();
        image_cache.save("https://example.com/poster.png", b"PNGDATA", ticket);
        assert_eq!(
            image_cache
                .load("https://example.com/poster.png")
                .as_deref(),
            Some(&b"PNGDATA"[..])
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_load_catalogs_old_shape_without_search_catalogs_yields_empty_search_catalogs() {
        let dir = temp_dir("old_shape");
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
        fs::write(dir.join("catalogs.json"), old_shape).unwrap();
        let (manifest, rows) = load_catalogs_in(&dir).expect("old-shape catalogs load");
        assert_eq!(manifest.catalogs.len(), 1);
        assert_eq!(manifest.catalogs[0].id, "movies");
        assert!(manifest.search_catalogs.is_empty());
        assert_eq!(rows["movies"].len(), 1);
        assert_eq!(rows["movies"][0].name, "Film 1");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_last_versions_are_separate_per_profile() {
        let dir = temp_dir("last_versions_profiles");
        let mut map = LastVersions::new();
        let mut p1 = std::collections::BTreeMap::new();
        p1.insert(
            "movie-1".to_string(),
            LastVersion {
                version_id: Some("v-a".to_string()),
                release: Some("REL-A".to_string()),
            },
        );
        p1.insert(
            "episode-2".to_string(),
            LastVersion {
                version_id: None,
                release: Some("REL-EP".to_string()),
            },
        );
        let mut p2 = std::collections::BTreeMap::new();
        p2.insert(
            "movie-1".to_string(),
            LastVersion {
                version_id: Some("v-b".to_string()),
                release: Some("REL-B".to_string()),
            },
        );
        map.insert("profile-1".to_string(), p1);
        map.insert("profile-2".to_string(), p2);

        save_last_versions_in(&dir, &map);
        let loaded = load_last_versions_in(&dir);
        assert_eq!(loaded, map);
        assert_eq!(
            loaded["profile-1"]["movie-1"].version_id.as_deref(),
            Some("v-a")
        );
        assert_eq!(
            loaded["profile-2"]["movie-1"].version_id.as_deref(),
            Some("v-b")
        );
        assert_eq!(
            loaded["profile-1"]["episode-2"],
            LastVersion {
                version_id: None,
                release: Some("REL-EP".to_string()),
            }
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_last_versions_missing_or_corrupt_file_is_empty() {
        let dir = temp_dir("last_versions_corrupt");
        assert!(load_last_versions_in(&dir).is_empty());

        fs::write(dir.join("last_versions.json"), b"{not json").unwrap();
        assert!(load_last_versions_in(&dir).is_empty());

        fs::write(dir.join("last_versions.json"), br#"{"title":"version"}"#).unwrap();
        assert!(load_last_versions_in(&dir).is_empty());

        fs::write(dir.join("last_versions.json"), b"").unwrap();
        assert!(load_last_versions_in(&dir).is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_clear_last_versions_removes_memory() {
        let dir = temp_dir("last_versions_clear");
        let mut map = LastVersions::new();
        let mut titles = std::collections::BTreeMap::new();
        titles.insert(
            "movie-1".to_string(),
            LastVersion {
                version_id: Some("v-a".to_string()),
                release: None,
            },
        );
        map.insert("profile-1".to_string(), titles);

        save_last_versions_in(&dir, &map);
        assert!(!load_last_versions_in(&dir).is_empty());

        clear_last_versions_in(&dir);
        assert!(!dir.join("last_versions.json").exists());
        assert!(load_last_versions_in(&dir).is_empty());

        clear_last_versions_in(&dir);

        let _ = fs::remove_dir_all(&dir);
    }

    fn test_item(id: &str, poster: Option<String>, backdrop: Option<String>) -> CatalogItem {
        CatalogItem {
            id: id.into(),
            media_type: "movie".into(),
            name: "Film".into(),
            poster,
            backdrop,
            poster_shape: None,
            description: None,
            release_info: None,
            imdb_rating: None,
            progress_percent: None,
            genres: Vec::new(),
            cast: Vec::new(),
            poster_rgba: None,
            resume_position_secs: None,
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

    #[test]
    fn test_saved_image_url_drops_both_spellings_of_the_key() {
        for name in ["api_key", "ApiKey", "apikey"] {
            let ours = format!("http://h/jellyfin/Items/m1/Images/Primary?tag=t&{name}=TOKEN123");
            assert_eq!(
                saved_image_url(Some(ours)).as_deref(),
                Some("http://h/jellyfin/Items/m1/Images/Primary?tag=t")
            );
            let other = format!("https://posters.example/m1.jpg?{name}=TOKEN123");
            assert_eq!(saved_image_url(Some(other)), None);
        }
    }

    #[test]
    fn test_load_catalogs_cleans_old_api_key_addresses_and_rewrites_file() {
        let dir = temp_dir("old_catalogs_key");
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
        fs::write(dir.join("catalogs.json"), old).unwrap();

        let (manifest, rows) = load_catalogs_in(&dir).expect("old catalogs load");
        assert_eq!(manifest.name, "AIO");
        let item = &rows["movies"][0];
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

        let disk = fs::read_to_string(dir.join("catalogs.json")).unwrap();
        let lower = disk.to_ascii_lowercase();
        assert!(!lower.contains("api_key"), "token query left on disk: {disk}");
        assert!(!disk.contains("TOKEN123"), "token value left on disk: {disk}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_load_profiles_cleans_old_api_key_addresses_and_rewrites_file() {
        let dir = temp_dir("old_profiles_key");
        let old = r#"[{"id":"p1","name":"Marco","uuid":"u1","avatar_url":"http://h/jellyfin/Users/u1/Images/Primary?tag=t&api_key=TOKEN456"}]"#;
        fs::write(dir.join("profiles.json"), old).unwrap();

        let profiles = load_profiles_in(&dir);
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].id, "p1");
        assert_eq!(profiles[0].name, "Marco");
        assert_eq!(profiles[0].uuid, "u1");
        assert_eq!(
            profiles[0].avatar_url.as_deref(),
            Some("http://h/jellyfin/Users/u1/Images/Primary?tag=t")
        );

        let disk = fs::read_to_string(dir.join("profiles.json")).unwrap();
        let lower = disk.to_ascii_lowercase();
        assert!(!lower.contains("api_key"), "token query left on disk: {disk}");
        assert!(!disk.contains("TOKEN456"), "token value left on disk: {disk}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_save_catalogs_strips_or_drops_api_key_addresses_and_keeps_clean_ones() {
        let dir = temp_dir("save_catalogs_key");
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
        save_catalogs_in(&dir, &test_manifest(), &rows);

        let disk = fs::read_to_string(dir.join("catalogs.json")).unwrap();
        let lower = disk.to_ascii_lowercase();
        assert!(!lower.contains("api_key"), "api_key written to disk: {disk}");
        assert!(!disk.contains("TOKEN1"));
        assert!(!disk.contains("tmdb-secret"));

        let (_, loaded) = load_catalogs_in(&dir).expect("saved catalogs load");
        let items = &loaded["movies"];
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
    fn test_unparseable_file_with_api_key_is_deleted() {
        let dir = temp_dir("bad_key_file");
        fs::write(dir.join("catalogs.json"), b"{ broken api_key=secret").unwrap();
        assert!(load_catalogs_in(&dir).is_none());
        assert!(!dir.join("catalogs.json").exists());

        fs::write(dir.join("catalogs.json"), b"{ broken").unwrap();
        assert!(load_catalogs_in(&dir).is_none());
        assert!(dir.join("catalogs.json").exists(), "unrelated corrupt file stays");

        fs::write(dir.join("profiles.json"), b"[\"Api_Key\"").unwrap();
        assert!(load_profiles_in(&dir).is_empty());
        assert!(!dir.join("profiles.json").exists());

        fs::write(dir.join("profiles.json"), b"{not json").unwrap();
        assert!(load_profiles_in(&dir).is_empty());
        assert!(dir.join("profiles.json").exists(), "unrelated corrupt file stays");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_load_catalogs_written_without_new_media_fields_yields_them_empty() {
        let dir = temp_dir("old_catalogs_no_media_fields");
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
        fs::write(dir.join("catalogs.json"), old).unwrap();

        let (_, rows) = load_catalogs_in(&dir).expect("old catalogs load");
        let item = &rows["movies"][0];
        assert_eq!(item.id, "m1");
        assert_eq!(item.logo, None);
        assert!(item.landscape.is_empty());
        assert_eq!(item.imdb_id, None);
        assert_eq!(item.tmdb_id, None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_catalogs_roundtrip_keeps_logo_landscape_and_provider_ids() {
        let dir = temp_dir("media_fields_roundtrip");
        let mut item = test_item("m1", None, None);
        item.logo = Some("http://h/jellyfin/Items/m1/Images/Logo?tag=l&maxWidth=500&quality=90".into());
        item.landscape = vec![
            "http://h/jellyfin/Items/m1/Images/Thumb?tag=t&maxWidth=560&quality=85".into(),
            "http://h/jellyfin/Items/m1/Images/Backdrop/0?tag=b&maxWidth=1280&quality=78".into(),
        ];
        item.imdb_id = Some("tt0133093".into());
        item.tmdb_id = Some("603".into());
        let mut rows = HashMap::new();
        rows.insert("movies".to_string(), vec![item]);

        save_catalogs_in(&dir, &test_manifest(), &rows);
        let (_, loaded) = load_catalogs_in(&dir).expect("saved catalogs load");
        let back = &loaded["movies"][0];
        assert_eq!(back.logo, rows["movies"][0].logo);
        assert_eq!(back.landscape, rows["movies"][0].landscape);
        assert_eq!(back.imdb_id.as_deref(), Some("tt0133093"));
        assert_eq!(back.tmdb_id.as_deref(), Some("603"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_save_catalogs_cleans_api_key_in_logo_and_landscape() {
        let dir = temp_dir("save_logo_landscape_key");
        let mut item = test_item("m1", None, None);
        item.logo = Some("http://h/jellyfin/Items/m1/Images/Logo?tag=l&api_key=TOKEN1".into());
        item.landscape = vec![
            "http://h/jellyfin/Items/m1/Images/Thumb?tag=t&api_key=TOKEN1".into(),
            "https://posters.example/clean.jpg".into(),
            "https://posters.example/keyed.jpg?api_key=TOKEN2".into(),
        ];
        let mut rows = HashMap::new();
        rows.insert("movies".to_string(), vec![item]);

        save_catalogs_in(&dir, &test_manifest(), &rows);
        let disk = fs::read_to_string(dir.join("catalogs.json")).unwrap();
        let lower = disk.to_ascii_lowercase();
        assert!(!lower.contains("api_key"), "api_key written to disk: {disk}");
        assert!(!disk.contains("TOKEN1"));
        assert!(!disk.contains("TOKEN2"));

        let (_, loaded) = load_catalogs_in(&dir).expect("saved catalogs load");
        let back = &loaded["movies"][0];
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
    fn test_load_catalogs_cleans_api_key_in_logo_and_landscape_and_rewrites_file() {
        let dir = temp_dir("old_logo_landscape_key");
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
        fs::write(dir.join("catalogs.json"), old).unwrap();

        let (_, rows) = load_catalogs_in(&dir).expect("old catalogs load");
        let back = &rows["movies"][0];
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

        let disk = fs::read_to_string(dir.join("catalogs.json")).unwrap();
        let lower = disk.to_ascii_lowercase();
        assert!(!lower.contains("api_key"), "api_key left on disk: {disk}");
        assert!(!disk.contains("TOKEN1"));
        assert!(!disk.contains("TOKEN2"));
        let _ = fs::remove_dir_all(&dir);
    }
}
