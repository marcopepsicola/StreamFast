use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::json;

use crate::aiostreams::base64_encode;
use crate::fixtures::{
    encode_png_rgba, generate_codec_probe_mp4, generate_playable_h264_mp4, CodecFixtureKind,
};
use crate::types::AioConfig;

const PRIMARY_UUID: &str = "demo-user-uuid";
const PRIMARY_PASS: &str = "demo-pass-123";
const SECONDARY_UUID: &str = "cinema-4k-uuid";
const SECONDARY_PASS: &str = "cinema-pass-456";

pub const SLOW_CATALOG_ID: &str = "mock_slow";
pub const FAILING_CATALOG_ID: &str = "mock_failing";
pub const SLOW_CATALOG_DELAY: Duration = Duration::from_secs(2);

// Every catalog request waits briefly so local requests overlap; without it
// local requests would finish before the next one starts and the open-request
// peak below would mean nothing.
const CATALOG_LATENCY: Duration = Duration::from_millis(30);

const ITEMS_PER_CATALOG: usize = 24;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CatalogKind {
    Plain,
    Slow,
    Failing,
    SearchOptional,
    RequiredGenre,
    SearchOnly,
}

struct CatalogSpec {
    media_type: &'static str,
    id: &'static str,
    name: &'static str,
    kind: CatalogKind,
}

// 36 catalogs the client shows (plus three hidden in the middle and the
// switchable failing one at the 6th slot). Order is the manifest order.
const CATALOGS: &[CatalogSpec] = &[
    CatalogSpec { media_type: "movie", id: "popular_movies", name: "Popular Movies", kind: CatalogKind::SearchOptional },
    CatalogSpec { media_type: "series", id: "top_series", name: "Top Series", kind: CatalogKind::SearchOptional },
    CatalogSpec { media_type: "series", id: "mock_crime", name: "Serie Crime", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "movie", id: SLOW_CATALOG_ID, name: "Lentezza Assoluta", kind: CatalogKind::Slow },
    CatalogSpec { media_type: "movie", id: "mock_azione", name: "Azione e Adrenalina", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "movie", id: FAILING_CATALOG_ID, name: "Catalogo che non risponde", kind: CatalogKind::Failing },
    CatalogSpec { media_type: "series", id: "mock_commedia", name: "Commedie Brillanti", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "movie", id: "mock_anni2000", name: "Capolavori degli Anni 2000", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "tv", id: "mock_tv", name: "Canali TV", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "movie", id: "mock_fantascienza", name: "Fantascienza Italiana", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "series", id: "mock_thriller", name: "Thriller Mozzafiato", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "movie", id: "mock_animazione", name: "Animazione per Tutti", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "series", id: "mock_documentari", name: "Documentari Sorprendenti", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "movie", id: "mock_genre_required", name: "Genere Obbligatorio", kind: CatalogKind::RequiredGenre },
    CatalogSpec { media_type: "movie", id: "mock_romantici", name: "Storie Romantiche", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "series", id: "mock_horror", name: "Notte Horror", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "movie", id: "mock_search_only", name: "Solo Ricerca", kind: CatalogKind::SearchOnly },
    CatalogSpec { media_type: "movie", id: "mock_avventura", name: "Avventure Epiche", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "series", id: "mock_polizieschi", name: "Polizieschi Classici", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "series", id: "mock_famiglia", name: "Serie per la Famiglia", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "movie", id: "mock_drammatici", name: "Drammi Intensi", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "series", id: "mock_storici", name: "Grandi Eventi Storici", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "movie", id: "mock_musical", name: "Musical Indimenticabili", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "series", id: "mock_guerra", name: "Racconti di Guerra", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "movie", id: "mock_west", name: "Western Solitari", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "series", id: "mock_biografie", name: "Biografie Illustri", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "movie", id: "mock_mistero", name: "Misteri Irrisolti", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "series", id: "mock_sport", name: "Storie di Sport", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "movie", id: "mock_cucina", name: "Cinema e Cucina", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "series", id: "mock_viaggi", name: "Viaggi Straordinari", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "movie", id: "mock_natura", name: "Meraviglie della Natura", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "series", id: "mock_arte", name: "Arte e Cultura", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "movie", id: "mock_musica", name: "Note e Melodie", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "series", id: "mock_letteratura", name: "Classici della Letteratura", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "movie", id: "mock_spionaggio", name: "Spionaggio Internazionale", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "series", id: "mock_mitologia", name: "Miti e Leggende", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "movie", id: "mock_giallo", name: "Gialli da Brivido", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "series", id: "mock_satira", name: "Satira Tagliente", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "movie", id: "mock_danze", name: "Danza e Spettacolo", kind: CatalogKind::Plain },
    CatalogSpec { media_type: "series", id: "mock_fantasy", name: "Mondi Fantastici", kind: CatalogKind::Plain },
];

const ADJECTIVES: [&str; 40] = [
    "Antico", "Brillante", "Celato", "Dorato", "Eterno", "Fuggente", "Gelido", "Impetuoso",
    "Lontano", "Lucente", "Misterioso", "Nascosto", "Ombroso", "Perduto", "Quieto", "Radioso",
    "Segreto", "Tenace", "Unico", "Vivido", "Zaffiro", "Ardente", "Calmo", "Deciso",
    "Errante", "Fedele", "Gentile", "Inquieto", "Leggero", "Maestoso", "Nobile", "Oscuro",
    "Pacifico", "Rapido", "Sereno", "Tranquillo", "Vetusto", "Selvaggio", "Prezioso", "Silenzioso",
];

const NOUNS: [&str; 25] = [
    "Orizzonte", "Cristallo", "Sentiero", "Faro", "Giardino", "Palazzo", "Ponte", "Bosco",
    "Fiume", "Deserto", "Castello", "Specchio", "Tamburo", "Giglio", "Corvo", "Cometa",
    "Lanterna", "Radura", "Vela", "Campanile", "Mosaico", "Meridiano", "Rifugio", "Aurora",
    "Vespro",
];

struct MockState {
    fixtures: MediaFixtures,
    failing_catalog: AtomicBool,
    open_catalog_requests: AtomicUsize,
    max_open_catalog_requests: AtomicUsize,
}

struct OpenCatalogGuard<'a> {
    state: &'a MockState,
}

impl Drop for OpenCatalogGuard<'_> {
    fn drop(&mut self) {
        self.state.open_catalog_requests.fetch_sub(1, Ordering::SeqCst);
    }
}

impl MockState {
    fn begin_catalog_request(&self) -> OpenCatalogGuard<'_> {
        let open = self.open_catalog_requests.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_open_catalog_requests.fetch_max(open, Ordering::SeqCst);
        OpenCatalogGuard { state: self }
    }
}

struct MediaFixtures {
    sample_mp4: Vec<u8>,
    hdr10_mp4: Vec<u8>,
    hlg_mp4: Vec<u8>,
    dv_mp4: Vec<u8>,
    dd_mp4: Vec<u8>,
    atmos_mp4: Vec<u8>,
}

impl MediaFixtures {
    fn generate() -> Self {
        Self {
            sample_mp4: generate_playable_h264_mp4(160, 96, 30, 15),
            hdr10_mp4: generate_codec_probe_mp4(CodecFixtureKind::Hdr10),
            hlg_mp4: generate_codec_probe_mp4(CodecFixtureKind::Hlg),
            dv_mp4: generate_codec_probe_mp4(CodecFixtureKind::DolbyVision),
            dd_mp4: generate_codec_probe_mp4(CodecFixtureKind::DolbyDigital),
            atmos_mp4: generate_codec_probe_mp4(CodecFixtureKind::DolbyAtmos),
        }
    }

    fn get(&self, name: &str) -> Option<&[u8]> {
        match name {
            "sample.mp4" => Some(&self.sample_mp4),
            "hdr10.mp4" => Some(&self.hdr10_mp4),
            "hlg.mp4" => Some(&self.hlg_mp4),
            "dv.mp4" => Some(&self.dv_mp4),
            "dd.mp4" => Some(&self.dd_mp4),
            "atmos.mp4" => Some(&self.atmos_mp4),
            _ => None,
        }
    }
}

pub struct MockAioStreamsServer {
    addr: SocketAddr,
    base_url: String,
    stop: Arc<AtomicBool>,
    state: Arc<MockState>,
    handle: Option<JoinHandle<()>>,
}

impl MockAioStreamsServer {
    pub fn start() -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("failed to bind mock server: {e}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("failed to set mock server nonblocking: {e}"))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("failed to get mock server local addr: {e}"))?;
        let base_url = format!("http://{addr}");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let state = Arc::new(MockState {
            fixtures: MediaFixtures::generate(),
            failing_catalog: AtomicBool::new(false),
            open_catalog_requests: AtomicUsize::new(0),
            max_open_catalog_requests: AtomicUsize::new(0),
        });
        let state_bg = Arc::clone(&state);

        let handle = thread::spawn(move || {
            while !stop_bg.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        if stop_bg.load(Ordering::Acquire) {
                            break;
                        }
                        let _ = stream.set_nonblocking(false);
                        let state = Arc::clone(&state_bg);
                        thread::spawn(move || handle_connection(stream, &state));
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });

        Ok(Self {
            addr,
            base_url,
            stop,
            state,
            handle: Some(handle),
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn set_failing_catalog(&self, on: bool) {
        self.state.failing_catalog.store(on, Ordering::Release);
    }

    pub fn max_open_catalog_requests(&self) -> usize {
        self.state.max_open_catalog_requests.load(Ordering::Acquire)
    }

    pub fn default_config(&self) -> AioConfig {
        AioConfig {
            base_url: self.base_url.clone(),
            uuid: PRIMARY_UUID.to_string(),
            password: PRIMARY_PASS.to_string(),
            active_profile_id: Some("profile-1".to_string()),
            default_audio_lang: None,
            default_sub_lang: None,
            auto_play_first_stream: false,
            top10_mode: None,
            top10_catalog_ids: Vec::new(),
            default_volume: None,
            poster_labels_enabled: None,
            prepare_ahead: None,
            tmdb_filters: Default::default(),
            search_source: Default::default(),
            badge_prefs: Default::default(),
            badge_languages: Default::default(),
        }
    }
}

impl Drop for MockAioStreamsServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(200));
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn handle_connection(mut stream: TcpStream, state: &MockState) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let mut reader = BufReader::new(&stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
        return;
    }

    let mut parts = request_line.trim_end_matches(['\r', '\n']).split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_target = parts.next().unwrap_or("/");
    let path = raw_target.split('?').next().unwrap_or("/");

    let mut auth_header: Option<String> = None;
    let mut range_header: Option<String> = None;
    for _ in 0..64 {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let trimmed = line.trim_end_matches(['\r', '\n']);
                if trimmed.is_empty() {
                    break;
                }
                if let Some((k, v)) = trimmed.split_once(':') {
                    if k.eq_ignore_ascii_case("authorization") {
                        auth_header = Some(v.trim().to_string());
                    } else if k.eq_ignore_ascii_case("range") {
                        range_header = Some(v.trim().to_string());
                    }
                }
            }
        }
    }

    if !matches!(method, "GET" | "HEAD") {
        write_response(
            &mut stream,
            "405 Method Not Allowed",
            "text/plain",
            b"Method Not Allowed",
            method == "HEAD",
            &[],
        );
        return;
    }

    let is_head = method == "HEAD";

    if path.starts_with("/api/v1/") {
        if !is_valid_basic_auth(auth_header.as_deref()) {
            write_response(
                &mut stream,
                "401 Unauthorized",
                "application/json",
                br#"{"success":false,"error":"Unauthorized"}"#,
                is_head,
                &[("WWW-Authenticate", "Basic realm=\"AIOStreams\"")],
            );
            return;
        }

        match path {
            "/api/v1/profiles" => {
                let body = format!(
                    r#"{{
  "success": true,
  "data": {{
    "profiles": [
      {{
        "id": "profile-1",
        "name": "Primary Profile",
        "uuid": "{PRIMARY_UUID}",
        "password": "{PRIMARY_PASS}",
        "avatarUrl": "/assets/profile/1.png"
      }},
      {{
        "id": "profile-2",
        "name": "Cinema 4K",
        "uuid": "{SECONDARY_UUID}",
        "password": "{SECONDARY_PASS}",
        "avatarUrl": "/assets/profile/2.png"
      }}
    ]
  }}
}}"#
                );
                write_response(&mut stream, "200 OK", "application/json", body.as_bytes(), is_head, &[]);
            }
            "/api/v1/user" => {
                let body = format!(
                    r#"{{"success":true,"data":{{"uuid":"{PRIMARY_UUID}","name":"Primary Profile","avatarUrl":"/assets/profile/1.png"}}}}"#
                );
                write_response(&mut stream, "200 OK", "application/json", body.as_bytes(), is_head, &[]);
            }
            _ => {
                write_response(
                    &mut stream,
                    "404 Not Found",
                    "application/json",
                    br#"{"success":false,"error":"Not Found"}"#,
                    is_head,
                    &[],
                );
            }
        }
        return;
    }

    if let Some(rest) = path.strip_prefix("/stremio/") {
        let mut segs = rest.splitn(3, '/');
        let raw_uuid = segs.next().unwrap_or("");
        let raw_pass = segs.next().unwrap_or("");
        let route = segs.next().unwrap_or("");
        let uuid = percent_decode(raw_uuid);
        let pass = percent_decode(raw_pass);

        if !is_valid_credentials(&uuid, &pass) {
            write_response(
                &mut stream,
                "401 Unauthorized",
                "application/json",
                br#"{"error":"Invalid credentials"}"#,
                is_head,
                &[],
            );
            return;
        }

        if route == "manifest.json" {
            let body = manifest_json(state.failing_catalog.load(Ordering::Acquire));
            write_response(&mut stream, "200 OK", "application/json", body.as_bytes(), is_head, &[]);
            return;
        }

        if let Some((media_type, cat_id)) = parse_catalog_route(route) {
            let guard = state.begin_catalog_request();
            let delay = if cat_id == SLOW_CATALOG_ID {
                SLOW_CATALOG_DELAY
            } else {
                CATALOG_LATENCY
            };
            thread::sleep(delay);
            let failing_on = state.failing_catalog.load(Ordering::Acquire);
            let (status, body) = match find_catalog(media_type, &cat_id) {
                Some((_, spec)) if spec.kind == CatalogKind::Failing => {
                    if failing_on {
                        (
                            "500 Internal Server Error",
                            r#"{"error":"Internal Server Error"}"#.to_string(),
                        )
                    } else {
                        ("404 Not Found", r#"{"error":"Not Found"}"#.to_string())
                    }
                }
                Some((pos, spec)) => ("200 OK", catalog_json(pos, spec)),
                None => ("404 Not Found", r#"{"error":"Not Found"}"#.to_string()),
            };
            drop(guard);
            write_response(&mut stream, status, "application/json", body.as_bytes(), is_head, &[]);
            return;
        }

        if let Some(stream_rest) = route.strip_prefix("stream/") {
            if let Some((_media_type, item_file)) = stream_rest.split_once('/') {
                if item_file.ends_with(".json") {
                    let body = streams_json();
                    write_response(
                        &mut stream,
                        "200 OK",
                        "application/json",
                        body.as_bytes(),
                        is_head,
                        &[],
                    );
                    return;
                }
            }
        }

        write_response(
            &mut stream,
            "404 Not Found",
            "application/json",
            br#"{"error":"Not Found"}"#,
            is_head,
            &[],
        );
        return;
    }

    if let Some(asset_rest) = path.strip_prefix("/assets/") {
        if let Some((kind, file)) = asset_rest.split_once('/') {
            if let Some(id) = file.strip_suffix(".png") {
                let png = generate_asset_png(kind, id);
                write_response(&mut stream, "200 OK", "image/png", &png, is_head, &[]);
                return;
            }
        }
    }

    if let Some(media_name) = path.strip_prefix("/media/") {
        if let Some(bytes) = state.fixtures.get(media_name) {
            serve_ranged_mp4(&mut stream, bytes, range_header.as_deref(), is_head);
            return;
        }
    }

    write_response(&mut stream, "404 Not Found", "text/plain", b"Not Found", is_head, &[]);
}

fn is_valid_credentials(uuid: &str, pass: &str) -> bool {
    (uuid == PRIMARY_UUID && pass == PRIMARY_PASS)
        || (uuid == SECONDARY_UUID && pass == SECONDARY_PASS)
}

fn is_valid_basic_auth(header: Option<&str>) -> bool {
    let Some(hdr) = header else {
        return false;
    };
    let expected_primary = format!(
        "Basic {}",
        base64_encode(format!("{PRIMARY_UUID}:{PRIMARY_PASS}").as_bytes())
    );
    let expected_secondary = format!(
        "Basic {}",
        base64_encode(format!("{SECONDARY_UUID}:{SECONDARY_PASS}").as_bytes())
    );
    hdr == expected_primary || hdr == expected_secondary
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn manifest_json(failing_on: bool) -> String {
    let mut catalogs = Vec::new();
    for spec in CATALOGS {
        if spec.kind == CatalogKind::Failing && !failing_on {
            continue;
        }
        let extra = match spec.kind {
            CatalogKind::SearchOptional => {
                Some(json!([{ "name": "search", "isRequired": false }]))
            }
            CatalogKind::RequiredGenre => {
                Some(json!([{ "name": "genre", "isRequired": true }]))
            }
            CatalogKind::SearchOnly => {
                Some(json!([{ "name": "search", "isRequired": true }]))
            }
            _ => None,
        };
        let entry = match extra {
            Some(extra) => json!({
                "type": spec.media_type,
                "id": spec.id,
                "name": spec.name,
                "extra": extra,
            }),
            None => json!({
                "type": spec.media_type,
                "id": spec.id,
                "name": spec.name,
            }),
        };
        catalogs.push(entry);
    }
    json!({
        "id": "com.streamfast.mock.aiostreams",
        "name": "AIOStreams Mock",
        "version": "1.0.0",
        "description": "Local pure-Rust mock AIOStreams server",
        "logo": "/assets/profile/1.png",
        "types": ["movie", "series", "tv"],
        "catalogs": catalogs,
    })
    .to_string()
}

fn parse_catalog_route(route: &str) -> Option<(&str, String)> {
    let cat_rest = route.strip_prefix("catalog/")?;
    let (media_type, cat_file) = cat_rest.split_once('/')?;
    if media_type.is_empty() {
        return None;
    }
    let without_json = cat_file.strip_suffix(".json")?;
    let raw_id = match without_json.split_once("/search=") {
        Some((id, _query)) => id,
        None => {
            if without_json.contains('/') {
                return None;
            }
            without_json
        }
    };
    if raw_id.is_empty() {
        return None;
    }
    Some((media_type, percent_decode(raw_id)))
}

fn find_catalog(media_type: &str, catalog_id: &str) -> Option<(usize, &'static CatalogSpec)> {
    CATALOGS
        .iter()
        .enumerate()
        .find(|(_, spec)| spec.media_type == media_type && spec.id == catalog_id)
}

fn catalog_json(table_pos: usize, spec: &CatalogSpec) -> String {
    let mut metas = Vec::with_capacity(ITEMS_PER_CATALOG);
    for item_pos in 0..ITEMS_PER_CATALOG {
        let item = legacy_item(spec.id, item_pos)
            .unwrap_or_else(|| generated_item(table_pos, item_pos, spec));
        metas.push(item);
    }
    json!({ "metas": metas }).to_string()
}

fn legacy_item(catalog_id: &str, item_pos: usize) -> Option<serde_json::Value> {
    match (catalog_id, item_pos) {
        ("popular_movies", 0) => Some(json!({
            "id": "tt1254207",
            "type": "movie",
            "name": "Big Buck Synthetic",
            "poster": "/assets/poster/tt1254207.png",
            "posterShape": "poster",
            "description": "Playable H.264/AAC & HDR/Dolby test feature.",
            "releaseInfo": "2025",
            "imdbRating": "8.5"
        })),
        ("popular_movies", 1) => Some(json!({
            "id": "tt3896198",
            "type": "movie",
            "name": "Nebula Frame",
            "poster": "/assets/poster/tt3896198.png",
            "posterShape": "poster",
            "description": "4K Dolby Vision and Dolby Atmos sample entry.",
            "releaseInfo": "2026",
            "imdbRating": "8.9"
        })),
        ("top_series", 0) => Some(json!({
            "id": "tt0903747",
            "type": "series",
            "name": "Signal Horizon",
            "poster": "/assets/poster/tt0903747.png",
            "posterShape": "poster",
            "description": "High-bitrate synthetic test series for StreamFast.",
            "releaseInfo": "2024",
            "imdbRating": "9.1"
        })),
        ("top_series", 1) => Some(json!({
            "id": "tt7366338",
            "type": "series",
            "name": "Chromatic Pulse",
            "poster": "/assets/poster/tt7366338.png",
            "posterShape": "poster",
            "description": "HDR and Dolby Audio verification series.",
            "releaseInfo": "2025",
            "imdbRating": "8.7"
        })),
        _ => None,
    }
}

fn generated_item(table_pos: usize, item_pos: usize, spec: &CatalogSpec) -> serde_json::Value {
    let word_index = table_pos * ITEMS_PER_CATALOG + item_pos;
    let name = format!(
        "{} {}",
        ADJECTIVES[word_index / NOUNS.len()],
        NOUNS[word_index % NOUNS.len()]
    );
    let id = format!("mock-{}-{:02}", spec.id, item_pos);
    let poster = format!("/assets/poster/{id}.png");
    let description = format!("Titolo di prova generato per il catalogo {}.", spec.name);
    let release_info = (2010 + (word_index % 15)).to_string();
    let rating_tenths = 60 + (word_index % 35);
    let imdb_rating = format!("{}.{}", rating_tenths / 10, rating_tenths % 10);
    json!({
        "id": id,
        "type": spec.media_type,
        "name": name,
        "poster": poster,
        "posterShape": "poster",
        "description": description,
        "releaseInfo": release_info,
        "imdbRating": imdb_rating
    })
}

fn streams_json() -> String {
    r#"{
  "streams": [
    {
      "name": "StreamFast | 1080p SDR ⚡",
      "title": "Big.Buck.Synthetic.2025.1080p.H264.AAC-SF [1.2 GB]",
      "url": "/media/sample.mp4"
    },
    {
      "name": "StreamFast | 4K DV Atmos ⚡",
      "title": "Big.Buck.Synthetic.2025.2160p.Dolby.Vision.HEVC.Dolby.Atmos-SF [18.4 GB]",
      "url": "/media/dv.mp4"
    },
    {
      "name": "StreamFast | 4K HDR10 DD+ ⚡",
      "title": "Big.Buck.Synthetic.2025.2160p.HDR10.x265.DD+5.1-SF [12.1 GB]",
      "url": "/media/hdr10.mp4"
    },
    {
      "name": "StreamFast | 4K HLG DD 5.1",
      "title": "Big.Buck.Synthetic.2025.2160p.HLG.H.265.AC3-SF [9.8 GB]",
      "url": "/media/hlg.mp4"
    },
    {
      "name": "StreamFast | 1080p EAC3 Atmos ⚡",
      "title": "Big.Buck.Synthetic.2025.1080p.H.264.EAC3.Atmos-SF [4.5 GB]",
      "url": "/media/atmos.mp4"
    },
    {
      "name": "StreamFast | 1080p AC3",
      "title": "Big.Buck.Synthetic.2025.1080p.AVC.DD5.1-SF [3.1 GB]",
      "url": "/media/dd.mp4"
    },
    {
      "name": "P2P Torrent (No HTTP URL)",
      "title": "Big.Buck.Synthetic.2025.1080p.x264 [2.0 GB]",
      "infoHash": "0123456789abcdef0123456789abcdef01234567"
    }
  ]
}"#
    .to_string()
}

fn generate_asset_png(kind: &str, id: &str) -> Vec<u8> {
    let (w, h) = if kind == "profile" { (48u32, 48u32) } else { (64u32, 96u32) };
    let seed = id.bytes().fold(17u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
    let r_base = ((seed.wrapping_mul(53)) % 180 + 40) as u8;
    let g_base = ((seed.wrapping_mul(97)) % 180 + 40) as u8;
    let b_base = ((seed.wrapping_mul(151)) % 180 + 40) as u8;

    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let idx = ((y * w + x) * 4) as usize;
            let checker = ((x / 8 + y / 8) % 2) as u8 * 30;
            rgba[idx] = r_base.saturating_add(((x * 2) as u8) ^ checker);
            rgba[idx + 1] = g_base.saturating_add(((y * 2) as u8) ^ checker);
            rgba[idx + 2] = b_base.saturating_add(checker);
            rgba[idx + 3] = 255;
        }
    }
    encode_png_rgba(w, h, &rgba)
}

pub(crate) fn serve_ranged_mp4(stream: &mut TcpStream, data: &[u8], range_header: Option<&str>, is_head: bool) {
    let total = data.len();
    let Some(range_hdr) = range_header else {
        write_response(
            stream,
            "200 OK",
            "video/mp4",
            data,
            is_head,
            &[("Accept-Ranges", "bytes")],
        );
        return;
    };

    match parse_byte_range(range_hdr, total) {
        Some((start, end)) => {
            let slice = &data[start..=end];
            let content_range = format!("bytes {start}-{end}/{total}");
            write_response(
                stream,
                "206 Partial Content",
                "video/mp4",
                slice,
                is_head,
                &[
                    ("Accept-Ranges", "bytes"),
                    ("Content-Range", &content_range),
                ],
            );
        }
        None => {
            let content_range = format!("bytes */{total}");
            write_response(
                stream,
                "416 Range Not Satisfiable",
                "text/plain",
                b"Range Not Satisfiable",
                is_head,
                &[
                    ("Accept-Ranges", "bytes"),
                    ("Content-Range", &content_range),
                ],
            );
        }
    }
}

pub(crate) fn parse_byte_range(header: &str, total: usize) -> Option<(usize, usize)> {
    if total == 0 {
        return None;
    }
    let spec = header.trim().strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (start_s, end_s) = first.split_once('-')?;

    if start_s.is_empty() {
        let suffix: usize = end_s.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total.saturating_sub(suffix);
        Some((start, total - 1))
    } else {
        let start: usize = start_s.parse().ok()?;
        if start >= total {
            return None;
        }
        let end = if end_s.is_empty() {
            total - 1
        } else {
            let parsed: usize = end_s.parse().ok()?;
            if parsed < start {
                return None;
            }
            parsed.min(total - 1)
        };
        Some((start, end))
    }
}

pub(crate) fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    is_head: bool,
    extra_headers: &[(&str, &str)],
) {
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");

    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    if !is_head && !body.is_empty() {
        let _ = stream.write_all(body);
    }
    let _ = stream.flush();
}
