use std::fs;
use std::path::PathBuf;

use crate::types::AioConfig;

pub fn config_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .map(|d| PathBuf::from(d).join("StreamFast").join("config.json"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|h| {
            PathBuf::from(h)
                .join("Library")
                .join("Application Support")
                .join("StreamFast")
                .join("config.json")
        })
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            Some(PathBuf::from(xdg).join("streamfast").join("config.json"))
        } else {
            std::env::var_os("HOME")
                .map(|h| PathBuf::from(h).join(".config").join("streamfast").join("config.json"))
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        None
    }
}

pub fn load_config() -> Option<AioConfig> {
    let path = config_path()?;
    let bytes = fs::read(path).ok()?;
    let cfg: AioConfig = serde_json::from_slice(&bytes).ok()?;
    if cfg.base_url.trim().is_empty() {
        return None;
    }
    Some(cfg)
}

pub fn save_config(cfg: &AioConfig) -> Result<(), String> {
    let path = config_path().ok_or_else(|| "Impossibile determinare la cartella config".to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Errore creazione cartella config: {e}"))?;
    }
    let json = serde_json::to_vec_pretty(cfg)
        .map_err(|e| format!("Errore serializzazione config: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Errore salvataggio config: {e}"))
}

pub fn clear_config() {
    if let Some(path) = config_path() {
        let _ = fs::remove_file(path);
    }
}
