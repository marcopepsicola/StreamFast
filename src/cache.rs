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

pub(crate) fn saved_image_url(url: Option<String>) -> Option<String> {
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

pub(crate) fn write_file_atomic(path: &Path, bytes: &[u8]) -> bool {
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
            avatar_url: crate::title_index::scrub_url(p.avatar_url.clone()),
        })
        .collect();
    if let Ok(json) = serde_json::to_vec(&cached) {
        write_file_atomic(&path, &json);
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
        let cleaned = crate::title_index::scrub_url(p.avatar_url.clone());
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

pub fn clear_profiles_in(dir: &Path) {
    let _ = fs::remove_file(dir.join("profiles.json"));
}

pub fn clear_profiles() {
    if let Some(dir) = cache_dir() {
        clear_profiles_in(&dir);
    } else if let Some(path) = profiles_path() {
        let _ = fs::remove_file(path);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct CachedCatalogItem {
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
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    directors: Vec<String>,
    #[serde(default)]
    series_ended: bool,
    #[serde(default)]
    oscar_in_awards: Option<crate::oscars::Oscar>,
}

impl From<&crate::types::CatalogItem> for CachedCatalogItem {
    fn from(it: &crate::types::CatalogItem) -> Self {
        Self {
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
            release_date: it.release_date.clone(),
            directors: it.directors.clone(),
            series_ended: it.series_ended,
            oscar_in_awards: it.oscar_in_awards,
        }
    }
}

impl From<CachedCatalogItem> for crate::types::CatalogItem {
    fn from(it: CachedCatalogItem) -> Self {
        Self {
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
            release_date: it.release_date,
            directors: it.directors,
            series_ended: it.series_ended,
            poster_rgba: None,
            resume_position_secs: None,
            episode_of: None,
            oscar_in_awards: it.oscar_in_awards,
        }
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
    fn test_cached_profiles_roundtrip_and_corrupt() {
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
    fn test_unparseable_profiles_file_with_api_key_is_deleted() {
        let dir = temp_dir("bad_key_file");
        fs::write(dir.join("profiles.json"), b"[\"Api_Key\"").unwrap();
        assert!(load_profiles_in(&dir).is_empty());
        assert!(!dir.join("profiles.json").exists());

        fs::write(dir.join("profiles.json"), b"{not json").unwrap();
        assert!(load_profiles_in(&dir).is_empty());
        assert!(dir.join("profiles.json").exists(), "unrelated corrupt file stays");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_cached_item_keeps_oscar_and_old_item_without_it_loads_none() {
        let mut item = crate::types::CatalogItem {
            id: "tt0068646".to_string(),
            media_type: "movie".to_string(),
            name: "The Godfather".to_string(),
            release_date: Some("1972-03-24".to_string()),
            imdb_id: Some("tt0068646".to_string()),
            oscar_in_awards: Some(crate::oscars::Oscar::Winner),
            ..Default::default()
        };
        item.release_info = Some("1972".to_string());
        let cached = CachedCatalogItem::from(&item);
        let json = serde_json::to_string(&cached).expect("serialize cached item");
        let back: CachedCatalogItem = serde_json::from_str(&json).expect("deserialize cached item");
        let back: crate::types::CatalogItem = back.into();
        assert_eq!(back.id, "tt0068646");
        assert_eq!(back.release_date.as_deref(), Some("1972-03-24"));
        assert_eq!(back.oscar_in_awards, Some(crate::oscars::Oscar::Winner));

        let old = r#"{"id":"tt0111161","media_type":"movie","name":"The Shawshank Redemption",
            "poster":null,"backdrop":null,"poster_shape":null,"description":null,
            "release_info":"1994","imdb_rating":"9.3","progress_percent":null,
            "genres":[],"cast":[]}"#;
        let old: CachedCatalogItem = serde_json::from_str(old).expect("old cached item");
        let old: crate::types::CatalogItem = old.into();
        assert_eq!(old.id, "tt0111161");
        assert_eq!(old.oscar_in_awards, None);
    }
}
