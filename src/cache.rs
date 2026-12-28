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
