use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use ureq::tls::{TlsConfig, TlsProvider};
use ureq::Agent;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/marcopepsicola/StreamFast/releases/latest";
const MSG_DIGEST_MISMATCH: &str = "File diverso da quello pubblicato, nulla è stato installato. Riprova o scaricalo dalla pagina delle release.";
const MSG_DIGEST_MISSING: &str = "Non posso verificare il file, nulla è stato installato. Riprova o scaricalo dalla pagina delle release.";

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub download_url: String,
    pub asset_name: String,
    pub digest: Option<String>,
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
    #[serde(default)]
    digest: Option<String>,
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
    check_for_update_at(LATEST_RELEASE_API)
}

fn check_for_update_at(api_url: &str) -> Result<Option<UpdateInfo>, String> {
    let agent = build_agent();
    let resp = agent
        .get(api_url)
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
        digest: asset.digest,
    }))
}

/// Accepts `sha256:<64 hex digits>`, any letter case, outer spaces trimmed.
fn parse_published_digest(digest: Option<&str>) -> Result<&str, ()> {
    let raw = digest.ok_or(())?.trim();
    let (prefix, hex) = raw.split_once(':').ok_or(())?;
    if !prefix.eq_ignore_ascii_case("sha256") {
        return Err(());
    }
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(());
    }
    Ok(hex)
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect()
}

pub fn cleanup_old_files_in_dirs(
    exe_dir: Option<&std::path::Path>,
    current_exe: Option<&std::path::Path>,
    local_streamfast_dir: Option<&std::path::Path>,
    current_pkg_version: &str,
) {
    if let Some(exe) = current_exe {
        let old = exe.with_extension("old");
        if old.exists() {
            let _ = std::fs::remove_file(&old);
        }
    }
    if let Some(parent) = exe_dir {
        if let Ok(entries) = std::fs::read_dir(parent) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name_str = name.to_string_lossy();
                if name_str.starts_with(".streamfast-update-") || name_str.ends_with(".old") {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }
    if let Some(sf_dir) = local_streamfast_dir {
        let keep = format!("libmpv-2-{current_pkg_version}.dll");
        if let Ok(entries) = std::fs::read_dir(sf_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name_str = name.to_string_lossy();
                let is_old_versioned = name_str.starts_with("libmpv-2-")
                    && name_str.ends_with(".dll")
                    && name_str != keep;
                let is_stale_tmp = (name_str.starts_with(".libmpv-2") && name_str.ends_with(".tmp"))
                    || name_str.starts_with(".streamfast-update-")
                    || name_str == "streamfast-prev.old";
                if is_old_versioned || is_stale_tmp {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }
}

pub fn cleanup_old_files() {
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        let exe = std::env::current_exe().ok();
        let exe_dir = exe.as_deref().and_then(|p| p.parent());
        #[cfg(target_os = "windows")]
        let local_sf = std::env::var_os("LOCALAPPDATA")
            .map(|d| std::path::PathBuf::from(d).join("StreamFast"));
        #[cfg(not(target_os = "windows"))]
        let local_sf: Option<std::path::PathBuf> = None;
        cleanup_old_files_in_dirs(
            exe_dir,
            exe.as_deref(),
            local_sf.as_deref(),
            CURRENT_VERSION,
        );
    }
}

pub fn download_and_install(info: &UpdateInfo) -> Result<String, String> {
    let bytes = download_verified(info)?;
    install_update(info, &bytes)
}

fn download_verified(info: &UpdateInfo) -> Result<Vec<u8>, String> {
    // The digest check catches a damaged or altered download, not a compromised release.
    let expected = parse_published_digest(info.digest.as_deref())
        .map_err(|_| MSG_DIGEST_MISSING.to_string())?;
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
    let actual = sha256_hex(&bytes);
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(MSG_DIGEST_MISMATCH.to_string());
    }
    Ok(bytes)
}

fn install_update(info: &UpdateInfo, bytes: &[u8]) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")
            .ok_or_else(|| "Impossibile trovare HOME su macOS".to_string())?;
        let dest = std::path::PathBuf::from(home)
            .join("Downloads")
            .join(format!("StreamFast-v{}.dmg", info.version));
        std::fs::write(&dest, bytes)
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
        let staging_dir = {
            #[cfg(target_os = "windows")]
            {
                std::env::var_os("LOCALAPPDATA")
                    .map(|d| std::path::PathBuf::from(d).join("StreamFast"))
                    .filter(|d| std::fs::create_dir_all(d).is_ok())
                    .unwrap_or_else(|| parent.to_path_buf())
            }
            #[cfg(not(target_os = "windows"))]
            {
                parent.to_path_buf()
            }
        };
        let mut tmp_path = staging_dir.join(format!(".streamfast-update-{}.tmp", info.version));
        let mut backup_path = if staging_dir != parent {
            staging_dir.join("streamfast-prev.old")
        } else {
            exe.with_extension("old")
        };

        std::fs::write(&tmp_path, bytes)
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
        if std::fs::rename(&exe, &backup_path).is_err() && staging_dir != parent {
            // Cross-volume fallback: keep staging next to exe only when drives differ.
            backup_path = exe.with_extension("old");
            let _ = std::fs::remove_file(&backup_path);
            std::fs::rename(&exe, &backup_path)
                .map_err(|e| format!("Impossibile spostare eseguibile corrente: {e}"))?;
            let local_tmp = parent.join(format!(".streamfast-update-{}.tmp", info.version));
            if std::fs::copy(&tmp_path, &local_tmp).is_ok() {
                let _ = std::fs::remove_file(&tmp_path);
                tmp_path = local_tmp;
            }
        }
        if let Err(e) = std::fs::rename(&tmp_path, &exe) {
            // Cross-volume rename fallback for tmp -> exe.
            if std::fs::copy(&tmp_path, &exe).is_ok() {
                let _ = std::fs::remove_file(&tmp_path);
            } else {
                let _ = std::fs::rename(&backup_path, &exe);
                return Err(format!("Impossibile installare aggiornamento: {e}"));
            }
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
        std::env::var_os("LOCALAPPDATA").map(|d| {
            std::path::PathBuf::from(d)
                .join("StreamFast")
                .join(format!("libmpv-2-{CURRENT_VERSION}.dll"))
        })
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
        let agent = build_agent();
        let rel_resp = agent
            .get(LATEST_RELEASE_API)
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", &format!("StreamFast/{CURRENT_VERSION}"))
            .call()
            .map_err(|e| format!("Controllo release libmpv fallito: {e}"))?;
        let rel_bytes = rel_resp
            .into_body()
            .read_to_vec()
            .map_err(|e| format!("Errore lettura release libmpv: {e}"))?;
        let release: ReleaseDto = serde_json::from_slice(&rel_bytes)
            .map_err(|e| format!("Errore parsing release libmpv: {e}"))?;
        let asset = release
            .assets
            .into_iter()
            .find(|a| a.name.eq_ignore_ascii_case("libmpv-2.dll"))
            .ok_or_else(|| {
                "libmpv-2.dll è già integrata nell'eseguibile ufficiale streamfast-windows-x86_64.exe (nessun download separato disponibile).".to_string()
            })?;
        let resp = agent
            .get(&asset.browser_download_url)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpListener};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;

    static SEQ: AtomicU64 = AtomicU64::new(1);

    struct TestServer {
        addr: SocketAddr,
        requests: Arc<Mutex<HashMap<String, usize>>>,
        stop: Arc<AtomicBool>,
        handle: Option<JoinHandle<()>>,
    }

    impl TestServer {
        fn start<F>(build_routes: F) -> Self
        where
            F: FnOnce(&str) -> HashMap<String, Vec<u8>>,
        {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let routes = build_routes(&format!("http://{addr}"));
            listener.set_nonblocking(true).unwrap();
            let requests = Arc::new(Mutex::new(HashMap::new()));
            let stop = Arc::new(AtomicBool::new(false));
            let reqs = Arc::clone(&requests);
            let stop_flag = Arc::clone(&stop);
            let handle = std::thread::spawn(move || loop {
                if stop_flag.load(Ordering::SeqCst) {
                    break;
                }
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let mut buf = Vec::new();
                        let mut chunk = [0u8; 1024];
                        loop {
                            match stream.read(&mut chunk) {
                                Ok(0) | Err(_) => break,
                                Ok(n) => {
                                    buf.extend_from_slice(&chunk[..n]);
                                    if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                                        break;
                                    }
                                }
                            }
                        }
                        let text = String::from_utf8_lossy(&buf);
                        let path = text
                            .lines()
                            .next()
                            .and_then(|l| l.split_whitespace().nth(1))
                            .unwrap_or("")
                            .to_string();
                        *reqs.lock().unwrap().entry(path.clone()).or_insert(0) += 1;
                        let body = routes.get(&path).cloned().unwrap_or_default();
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(header.as_bytes());
                        let _ = stream.write_all(&body);
                        let _ = stream.flush();
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            });
            Self {
                addr,
                requests,
                stop,
                handle: Some(handle),
            }
        }

        fn url(&self, path: &str) -> String {
            format!("http://{}{}", self.addr, path)
        }

        fn count(&self, path: &str) -> usize {
            *self.requests.lock().unwrap().get(path).unwrap_or(&0)
        }
    }

    impl Drop for TestServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
        }
    }

    const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    fn this_os_asset_name() -> &'static str {
        if cfg!(target_os = "windows") {
            "streamfast-windows-x86_64.exe"
        } else if cfg!(target_os = "linux") {
            "streamfast-linux-x86_64"
        } else {
            "StreamFast-macos-arm64.dmg"
        }
    }

    fn asset(name: &str, url: &str, digest: &str) -> serde_json::Value {
        serde_json::json!({
            "name": name,
            "browser_download_url": url,
            "digest": digest,
        })
    }

    fn release_json(tag: &str, assets: Vec<serde_json::Value>) -> Vec<u8> {
        serde_json::json!({ "tag_name": tag, "assets": assets })
            .to_string()
            .into_bytes()
    }

    #[test]
    fn test_parse_version() {
        assert_eq!(parse_version("v1.1.1"), Some((1, 1, 1)));
        assert_eq!(parse_version("1.2.3-beta"), Some((1, 2, 3)));
        assert_eq!(parse_version("V2.0"), Some((2, 0, 0)));
        assert_eq!(parse_version("invalid"), None);
        assert_eq!(CURRENT_VERSION, env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn test_cleanup_old_files_removes_stale_dlls_and_keeps_current() {
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let root = base.join(format!(
            "sf_updater_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let exe_dir = root.join("bin");
        let sf_dir = root.join("local");
        std::fs::create_dir_all(&exe_dir).unwrap();
        std::fs::create_dir_all(&sf_dir).unwrap();

        let cur_exe = exe_dir.join("streamfast.exe");
        let old_exe = exe_dir.join("streamfast.old");
        let upd_tmp = exe_dir.join(".streamfast-update-1.1.1.tmp");
        let old_dll = sf_dir.join("libmpv-2-1.1.0.dll");
        let cur_dll = sf_dir.join("libmpv-2-1.1.1.dll");
        let tmp_dll = sf_dir.join(".libmpv-2-1.1.1.dll.1234.tmp");
        let other_file = sf_dir.join("keep.txt");

        for p in [
            &cur_exe,
            &old_exe,
            &upd_tmp,
            &old_dll,
            &cur_dll,
            &tmp_dll,
            &other_file,
        ] {
            std::fs::write(p, b"data").unwrap();
        }

        cleanup_old_files_in_dirs(Some(&exe_dir), Some(&cur_exe), Some(&sf_dir), "1.1.1");

        assert!(cur_exe.exists());
        assert!(!old_exe.exists());
        assert!(!upd_tmp.exists());
        assert!(!old_dll.exists());
        assert!(cur_dll.exists());
        assert!(!tmp_dll.exists());
        assert!(other_file.exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_sha256_hex_known_vectors() {
        assert_eq!(sha256_hex(b"abc"), ABC_SHA256);
        assert_eq!(sha256_hex(b""), EMPTY_SHA256);
    }

    #[test]
    fn test_parse_published_digest() {
        let valid = format!("sha256:{ABC_SHA256}");
        assert_eq!(parse_published_digest(Some(&valid)), Ok(ABC_SHA256));

        let upper_prefix = format!("SHA256:{ABC_SHA256}");
        assert_eq!(parse_published_digest(Some(&upper_prefix)), Ok(ABC_SHA256));

        let upper_hex = ABC_SHA256.to_ascii_uppercase();
        let upper_digest = format!("sha256:{upper_hex}");
        assert_eq!(
            parse_published_digest(Some(&upper_digest)),
            Ok(upper_hex.as_str())
        );

        let spaced = format!("  sha256:{ABC_SHA256}  ");
        assert_eq!(parse_published_digest(Some(&spaced)), Ok(ABC_SHA256));

        assert!(parse_published_digest(None).is_err());
        assert!(parse_published_digest(Some("")).is_err());
        assert!(parse_published_digest(Some(ABC_SHA256)).is_err());
        assert!(parse_published_digest(Some(&format!("sha512:{ABC_SHA256}"))).is_err());
        assert!(parse_published_digest(Some(&format!("sha256:{}", &ABC_SHA256[..63]))).is_err());
        assert!(parse_published_digest(Some(&format!("sha256:{ABC_SHA256}0"))).is_err());
        let mut non_hex = ABC_SHA256.to_string();
        non_hex.replace_range(0..1, "g");
        assert!(parse_published_digest(Some(&format!("sha256:{non_hex}"))).is_err());
        assert!(parse_published_digest(Some("sha256:")).is_err());
    }

    #[test]
    fn test_check_for_update_at_returns_this_os_asset_digest_and_url() {
        let server = TestServer::start(|base| {
            let mut routes = HashMap::new();
            let assets = vec![
                asset(
                    "streamfast-windows-x86_64.exe",
                    &format!("{base}/windows"),
                    &format!("sha256:{}", "11".repeat(32)),
                ),
                asset(
                    "streamfast-linux-x86_64",
                    &format!("{base}/linux"),
                    &format!("sha256:{}", "22".repeat(32)),
                ),
                asset(
                    "StreamFast-macos-arm64.dmg",
                    &format!("{base}/macos"),
                    &format!("sha256:{}", "33".repeat(32)),
                ),
            ];
            routes.insert("/api.json".to_string(), release_json("v99.0.0", assets));
            routes
        });
        let info = check_for_update_at(&server.url("/api.json"))
            .unwrap()
            .unwrap();
        let (name, path, hex) = if cfg!(target_os = "windows") {
            (
                "streamfast-windows-x86_64.exe",
                "/windows",
                "11".repeat(32),
            )
        } else if cfg!(target_os = "linux") {
            ("streamfast-linux-x86_64", "/linux", "22".repeat(32))
        } else {
            ("StreamFast-macos-arm64.dmg", "/macos", "33".repeat(32))
        };
        assert_eq!(expected_asset_name(), name);
        assert_eq!(info.version, "99.0.0");
        assert_eq!(info.asset_name, name);
        assert_eq!(info.download_url, server.url(path));
        assert_eq!(info.digest, Some(format!("sha256:{hex}")));
    }

    #[test]
    fn test_missing_or_null_digest_returns_update_and_fails_before_download() {
        for (api_path, null) in [("/absent.json", false), ("/null.json", true)] {
            let server = TestServer::start(|base| {
                let name = this_os_asset_name();
                let this_url = format!("{base}/this");
                let this_asset = if null {
                    serde_json::json!({
                        "name": name,
                        "browser_download_url": this_url,
                        "digest": null,
                    })
                } else {
                    serde_json::json!({
                        "name": name,
                        "browser_download_url": this_url,
                    })
                };
                let other_asset = asset(
                    "other-platform-asset",
                    &format!("{base}/other"),
                    &format!("sha256:{}", "44".repeat(32)),
                );
                let mut routes = HashMap::new();
                routes.insert(
                    api_path.to_string(),
                    release_json("v99.0.0", vec![other_asset, this_asset]),
                );
                routes.insert("/this".to_string(), b"abc".to_vec());
                routes
            });
            let info = check_for_update_at(&server.url(api_path))
                .unwrap()
                .unwrap();
            assert_eq!(info.digest, None);
            let err = download_verified(&info).unwrap_err();
            assert_eq!(err, MSG_DIGEST_MISSING);
            assert_eq!(server.count("/this"), 0);
        }
    }

    #[test]
    fn test_download_verified_accepts_served_bytes_and_uppercase_digest() {
        let lower = format!("sha256:{ABC_SHA256}");
        let upper = format!("SHA256:{}", ABC_SHA256.to_ascii_uppercase());
        for digest in [lower, upper] {
            let server = TestServer::start(|base| {
                let name = this_os_asset_name();
                let mut routes = HashMap::new();
                routes.insert(
                    "/api.json".to_string(),
                    release_json(
                        "v99.0.0",
                        vec![asset(name, &format!("{base}/file"), &digest)],
                    ),
                );
                routes.insert("/file".to_string(), b"abc".to_vec());
                routes
            });
            let info = check_for_update_at(&server.url("/api.json"))
                .unwrap()
                .unwrap();
            assert_eq!(info.digest.as_deref(), Some(digest.as_str()));
            let bytes = download_verified(&info).unwrap();
            assert_eq!(bytes, b"abc");
            assert_eq!(server.count("/file"), 1);
        }
    }

    #[test]
    fn test_download_verified_rejects_altered_file() {
        let digest = format!("sha256:{ABC_SHA256}");
        let server = TestServer::start(|base| {
            let name = this_os_asset_name();
            let mut routes = HashMap::new();
            routes.insert(
                "/api.json".to_string(),
                release_json(
                    "v99.0.0",
                    vec![asset(name, &format!("{base}/file"), &digest)],
                ),
            );
            routes.insert("/file".to_string(), b"abd".to_vec());
            routes
        });
        let info = check_for_update_at(&server.url("/api.json"))
            .unwrap()
            .unwrap();
        let err = download_verified(&info).unwrap_err();
        assert_eq!(err, MSG_DIGEST_MISMATCH);
        assert_eq!(server.count("/file"), 1);
    }

    #[test]
    fn test_download_verified_rejects_unknown_digest_format_without_download() {
        for digest in [
            format!("md5:{}", "00".repeat(16)),
            format!("sha512:{}", "00".repeat(64)),
        ] {
            let server = TestServer::start(|base| {
                let name = this_os_asset_name();
                let mut routes = HashMap::new();
                routes.insert(
                    "/api.json".to_string(),
                    release_json(
                        "v99.0.0",
                        vec![asset(name, &format!("{base}/file"), &digest)],
                    ),
                );
                routes.insert("/file".to_string(), b"abc".to_vec());
                routes
            });
            let info = check_for_update_at(&server.url("/api.json"))
                .unwrap()
                .unwrap();
            let err = download_verified(&info).unwrap_err();
            assert_eq!(err, MSG_DIGEST_MISSING);
            assert_eq!(server.count("/file"), 0);
        }
    }
}
