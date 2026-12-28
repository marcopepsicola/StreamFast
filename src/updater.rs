use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use ureq::tls::{TlsConfig, TlsProvider};
use ureq::Agent;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/marcopepsicola/StreamFast/releases/latest";

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub download_url: String,
    pub asset_name: String,
}

#[derive(Debug, Deserialize)]
struct ReleaseDto {
    tag_name: String,
    #[serde(default)]
    assets: Vec<AssetDto>,
}

#[derive(Debug, Deserialize)]
struct AssetDto {
    name: String,
    browser_download_url: String,
}

fn build_agent() -> Agent {
    let crypto = Arc::new(rustls_rustcrypto::provider());
    Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(6)))
        .timeout_recv_response(Some(Duration::from_secs(15)))
        .timeout_recv_body(Some(Duration::from_secs(120)))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::Rustls)
                .unversioned_rustls_crypto_provider(crypto)
                .build(),
        )
        .build()
        .new_agent()
}

fn parse_version(v: &str) -> Option<(u32, u32, u32)> {
    let trimmed = v.trim().trim_start_matches('v').trim_start_matches('V');
    let mut parts = trimmed.split(|c: char| c == '.' || c == '-' || c == '+');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((major, minor, patch))
}

fn expected_asset_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "streamfast-windows-x86_64.exe"
    }
    #[cfg(target_os = "linux")]
    {
        "streamfast-linux-x86_64"
    }
    #[cfg(target_os = "macos")]
    {
        "StreamFast-macos-arm64.dmg"
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        ""
    }
}

pub fn check_for_update() -> Result<Option<UpdateInfo>, String> {
    let agent = build_agent();
    let resp = agent
        .get(LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", &format!("StreamFast/{CURRENT_VERSION}"))
        .call()
        .map_err(|e| format!("Controllo aggiornamenti fallito: {e}"))?;
    let bytes = resp
        .into_body()
        .read_to_vec()
        .map_err(|e| format!("Errore lettura risposta updater: {e}"))?;
    let release: ReleaseDto = serde_json::from_slice(&bytes)
        .map_err(|e| format!("Errore parsing release GitHub: {e}"))?;

    let latest_ver = parse_version(&release.tag_name)
        .ok_or_else(|| format!("Tag versione non valido: {}", release.tag_name))?;
    let current_ver = parse_version(CURRENT_VERSION).unwrap_or((0, 0, 0));

    if latest_ver <= current_ver {
        return Ok(None);
    }

    let target = expected_asset_name();
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name.eq_ignore_ascii_case(target))
        .ok_or_else(|| format!("Asset {target} non trovato nella release {}", release.tag_name))?;

    Ok(Some(UpdateInfo {
        version: release.tag_name.trim_start_matches('v').to_string(),
        download_url: asset.browser_download_url,
        asset_name: asset.name,
    }))
}

pub fn cleanup_old_files() {
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        if let Ok(exe) = std::env::current_exe() {
            let old = exe.with_extension("old");
            if old.exists() {
                let _ = std::fs::remove_file(&old);
            }
            if let Some(parent) = exe.parent() {
                if let Ok(entries) = std::fs::read_dir(parent) {
                    for entry in entries.flatten() {
                        let name = entry.file_name();
                        let name_str = name.to_string_lossy();
                        if name_str.starts_with(".streamfast-update-")
                            || name_str.ends_with(".old")
                        {
                            let _ = std::fs::remove_file(entry.path());
                        }
                    }
                }
            }
        }
    }
}

pub fn download_and_install(info: &UpdateInfo) -> Result<String, String> {
    let agent = build_agent();
    let resp = agent
        .get(&info.download_url)
        .header("User-Agent", &format!("StreamFast/{CURRENT_VERSION}"))
        .call()
        .map_err(|e| format!("Download aggiornamento fallito: {e}"))?;
    let bytes = resp
        .into_body()
        .with_config()
        .limit(250 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| format!("Errore lettura file aggiornamento: {e}"))?;
    if bytes.is_empty() {
        return Err("File scaricato vuoto.".to_string());
    }

    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")
            .ok_or_else(|| "Impossibile trovare HOME su macOS".to_string())?;
        let dest = std::path::PathBuf::from(home)
            .join("Downloads")
            .join(format!("StreamFast-v{}.dmg", info.version));
        std::fs::write(&dest, &bytes)
            .map_err(|e| format!("Impossibile salvare {}: {e}", dest.display()))?;
        let _ = std::process::Command::new("open").arg(&dest).spawn();
        Ok(format!(
            "Scaricato in {}. Trascina StreamFast in Applicazioni.",
            dest.display()
        ))
    }

    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Impossibile individuare l'eseguibile corrente: {e}"))?;
        let parent = exe
            .parent()
            .ok_or_else(|| "Cartella eseguibile non valida".to_string())?;
        let tmp_path = parent.join(format!(".streamfast-update-{}.tmp", info.version));
        let backup_path = exe.with_extension("old");

        std::fs::write(&tmp_path, &bytes)
            .map_err(|e| format!("Errore scrittura aggiornamento: {e}"))?;

        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&tmp_path)
                .map_err(|e| format!("Errore permessi temp: {e}"))?
                .permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&tmp_path, perms)
                .map_err(|e| format!("Errore chmod aggiornamento: {e}"))?;
        }

        let _ = std::fs::remove_file(&backup_path);
        std::fs::rename(&exe, &backup_path)
            .map_err(|e| format!("Impossibile spostare eseguibile corrente: {e}"))?;
        if let Err(e) = std::fs::rename(&tmp_path, &exe) {
            let _ = std::fs::rename(&backup_path, &exe);
            return Err(format!("Impossibile installare aggiornamento: {e}"));
        }

        let _ = std::process::Command::new(&exe)
            .arg("--cleanup-old")
            .spawn();
        std::process::exit(0);
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        Err("Auto-aggiornamento non supportato su questa piattaforma.".to_string())
    }
}

pub fn local_libmpv_path() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(|d| std::path::PathBuf::from(d).join("StreamFast").join("libmpv-2.dll"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

pub fn download_libmpv() -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        let dest = local_libmpv_path()
            .ok_or_else(|| "Impossibile trovare LOCALAPPDATA".to_string())?;
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Errore creazione cartella: {e}"))?;
        }
        let url =
            "https://github.com/marcopepsicola/StreamFast/releases/latest/download/libmpv-2.dll";
        let agent = build_agent();
        let resp = agent
            .get(url)
            .header("User-Agent", &format!("StreamFast/{CURRENT_VERSION}"))
            .call()
            .map_err(|e| format!("Download libmpv-2.dll fallito: {e}"))?;
        let bytes = resp
            .into_body()
            .with_config()
            .limit(250 * 1024 * 1024)
            .read_to_vec()
            .map_err(|e| format!("Errore lettura libmpv-2.dll: {e}"))?;
        if bytes.len() < 100_000 {
            return Err("File libmpv-2.dll scaricato non valido o troppo piccolo.".to_string());
        }
        let tmp = dest.with_extension("dll.tmp");
        std::fs::write(&tmp, &bytes)
            .map_err(|e| format!("Errore scrittura libmpv-2.dll: {e}"))?;
        let _ = std::fs::remove_file(&dest);
        std::fs::rename(&tmp, &dest)
            .map_err(|e| format!("Errore installazione libmpv-2.dll: {e}"))?;
        Ok("libmpv installato! Motore universale attivo.".to_string())
    }
    #[cfg(target_os = "macos")]
    {
        Err("Su macOS installa libmpv con: brew install mpv".to_string())
    }
    #[cfg(target_os = "linux")]
    {
        Err("Su Linux installa libmpv con: sudo apt install libmpv2".to_string())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        Err("Piattaforma non supportata.".to_string())
    }
}
