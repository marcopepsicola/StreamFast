use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::types::Profile;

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

fn image_path(url: &str) -> Option<PathBuf> {
    Some(cache_dir()?.join("images").join(format!("{}.img", hash_key(url))))
}

pub fn load_image_bytes(url: &str) -> Option<Vec<u8>> {
    let path = image_path(url)?;
    fs::read(path).ok().filter(|b| !b.is_empty())
}

pub fn save_image_bytes(url: &str, bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    if let Some(path) = image_path(url) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, bytes);
    }
}

fn profiles_path() -> Option<PathBuf> {
    Some(cache_dir()?.join("profiles.json"))
}

pub fn save_profiles(profiles: &[Profile]) {
    let Some(path) = profiles_path() else {
        return;
    };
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

pub fn load_profiles() -> Vec<Profile> {
    let Some(path) = profiles_path() else {
        return Vec::new();
    };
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
                .and_then(load_image_bytes)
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

pub fn save_catalogs(
    manifest: &crate::types::Manifest,
    rows: &std::collections::HashMap<String, Vec<crate::types::CatalogItem>>,
) {
    let Some(path) = catalogs_path() else {
        return;
    };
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

pub fn load_catalogs() -> Option<(
    crate::types::Manifest,
    std::collections::HashMap<String, Vec<crate::types::CatalogItem>>,
)> {
    let path = catalogs_path()?;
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
                })
                .collect();
            (k, v)
        })
        .collect();
    Some((payload.manifest, rows))
}

pub fn clear_catalogs() {
    if let Some(path) = catalogs_path() {
        let _ = fs::remove_file(path);
    }
}
