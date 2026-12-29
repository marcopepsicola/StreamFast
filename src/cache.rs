use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::types::{LastVersion, Profile};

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

fn hash_key(s: &str) -> String {
    // Fast deterministic FNV-1a 64-bit hash
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn image_path_in(dir: &Path, url: &str) -> PathBuf {
    dir.join("images").join(format!("{}.img", hash_key(url)))
}

pub fn load_image_bytes_in(dir: &Path, url: &str) -> Option<Vec<u8>> {
    let path = image_path_in(dir, url);
    fs::read(path).ok().filter(|b| !b.is_empty())
}

pub fn save_image_bytes_in(dir: &Path, url: &str, bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    let path = image_path_in(dir, url);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, bytes);
}

pub fn load_image_bytes(url: &str) -> Option<Vec<u8>> {
    let dir = cache_dir()?;
    load_image_bytes_in(&dir, url)
}

pub fn save_image_bytes(url: &str, bytes: &[u8]) {
    if let Some(dir) = cache_dir() {
        save_image_bytes_in(&dir, url, bytes);
    }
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
            avatar_url: p.avatar_url.clone(),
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
    let Ok(bytes) = fs::read(path) else {
        return Vec::new();
    };
    let Ok(cached) = serde_json::from_slice::<Vec<CachedProfile>>(&bytes) else {
        return Vec::new();
    };
    cached
        .into_iter()
        .map(|p| {
            let avatar_rgba = p
                .avatar_url
                .as_deref()
                .and_then(|u| load_image_bytes_in(dir, u))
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedCatalogs {
    manifest: crate::types::Manifest,
    rows: std::collections::HashMap<String, Vec<CachedCatalogItem>>,
}

fn catalogs_path() -> Option<PathBuf> {
    Some(cache_dir()?.join("catalogs.json"))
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
                    poster: it.poster.clone(),
                    backdrop: it.backdrop.clone(),
                    poster_shape: it.poster_shape.clone(),
                    description: it.description.clone(),
                    release_info: it.release_info.clone(),
                    imdb_rating: it.imdb_rating.clone(),
                    progress_percent: it.progress_percent,
                    genres: it.genres.clone(),
                    cast: it.cast.clone(),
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

pub fn save_catalogs(
    manifest: &crate::types::Manifest,
    rows: &std::collections::HashMap<String, Vec<crate::types::CatalogItem>>,
) {
    if let Some(dir) = cache_dir() {
        save_catalogs_in(&dir, manifest, rows);
    }
}

pub fn load_catalogs_in(
    dir: &Path,
) -> Option<(
    crate::types::Manifest,
    std::collections::HashMap<String, Vec<crate::types::CatalogItem>>,
)> {
    let path = dir.join("catalogs.json");
    let bytes = fs::read(path).ok()?;
    let payload: CachedCatalogs = serde_json::from_slice(&bytes).ok()?;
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
                    poster_shape: it.poster_shape,
                    description: it.description,
                    release_info: it.release_info,
                    imdb_rating: it.imdb_rating,
                    progress_percent: it.progress_percent,
                    genres: it.genres,
                    cast: it.cast,
                    poster_rgba: None,
                    resume_position_secs: None,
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

pub fn clear_catalogs() {
    if let Some(path) = catalogs_path() {
        let _ = fs::remove_file(path);
    }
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

        // Image byte cache roundtrip & empty-byte guard.
        save_image_bytes_in(&dir, "https://example.com/empty.png", &[]);
        assert!(load_image_bytes_in(&dir, "https://example.com/empty.png").is_none());
        save_image_bytes_in(&dir, "https://example.com/poster.png", b"PNGDATA");
        assert_eq!(
            load_image_bytes_in(&dir, "https://example.com/poster.png").as_deref(),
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
}
