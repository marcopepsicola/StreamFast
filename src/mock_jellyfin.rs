use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::aiostreams::base64_encode;
use crate::fixtures::{encode_png_rgba, generate_playable_h264_mp4};
use crate::mock_server::{serve_ranged_mp4, write_response};
use crate::types::AioConfig;

pub const MOCK_TMDB_API_KEY: &str = "mock-tmdb-api-key";
pub const MOCK_TMDB_ACCESS_TOKEN: &str = "mock-tmdb-access-token";

/// Per-hop delay for item images (before the 302 and before the image file).
pub const DEMO_IMAGE_DELAY: Duration = Duration::from_millis(150);

pub const MOVIE_LOGO_WIDE: &str = "a1000000000000000000000000000001";
pub const MOVIE_LOGO_TALL: &str = "a1000000000000000000000000000002";
pub const MOVIE_LOGO_DARK: &str = "a1000000000000000000000000000003";
pub const MOVIE_LOGO_PADDED: &str = "a1000000000000000000000000000004";
pub const MOVIE_NO_LOGO: &str = "a1000000000000000000000000000005";
pub const MOVIE_WITH_THUMB: &str = "a1000000000000000000000000000006";
pub const MOVIE_ONLY_BACKDROP: &str = "a1000000000000000000000000000007";
pub const MOVIE_NO_IMAGES: &str = "a1000000000000000000000000000008";
pub const MOVIE_IMAGES_404: &str = "a1000000000000000000000000000009";
pub const SERIES_WITH_LOGO: &str = "a2000000000000000000000000000001";
pub const SERIES_NO_LOGO: &str = "a2000000000000000000000000000002";
pub const EPISODE_WITH_IMAGE: &str = "a3000000000000000000000000000001";
pub const EPISODE_WITHOUT_IMAGE: &str = "a3000000000000000000000000000002";

const SPECIAL_MOVIE_IDS: [&str; 9] = [
    MOVIE_LOGO_WIDE,
    MOVIE_LOGO_TALL,
    MOVIE_LOGO_DARK,
    MOVIE_LOGO_PADDED,
    MOVIE_NO_LOGO,
    MOVIE_WITH_THUMB,
    MOVIE_ONLY_BACKDROP,
    MOVIE_NO_IMAGES,
    MOVIE_IMAGES_404,
];

const SPECIAL_SERIES_IDS: [&str; 2] = [SERIES_WITH_LOGO, SERIES_NO_LOGO];

const USER1_ID: &str = "b1000000000000000000000000000001";
const USER2_ID: &str = "b1000000000000000000000000000002";

struct UserDef {
    id: &'static str,
    name: &'static str,
    uuid: &'static str,
    pass: &'static str,
    avatar_tag: &'static str,
    auth_token: &'static str,
    profile_token: &'static str,
}

const USERS: [UserDef; 2] = [
    UserDef {
        id: USER1_ID,
        name: "Marco",
        uuid: "mock-user-uuid-1",
        pass: "mock-user-pass-1",
        avatar_tag: "avatar-tag-1",
        auth_token: "mock-auth-token-1",
        profile_token: "mock-profile-token-1",
    },
    UserDef {
        id: USER2_ID,
        name: "Giulia",
        uuid: "mock-user-uuid-2",
        pass: "mock-user-pass-2",
        avatar_tag: "avatar-tag-2",
        auth_token: "mock-auth-token-2",
        profile_token: "mock-profile-token-2",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MockHost {
    Instance,
    Images,
}

#[derive(Debug, Clone)]
pub struct RecordedRequest {
    pub host: MockHost,
    pub method: String,
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub received_at: Instant,
    pub answered_at: Option<Instant>,
}

impl RecordedRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TmdbKeys {
    None,
    ApiKey,
    AccessToken,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ItemKind {
    Movie,
    Series,
}

#[derive(Debug, Clone, Copy)]
struct ImageFlags {
    primary: bool,
    logo: bool,
    thumb: bool,
    backdrop: bool,
}

struct ItemInfo {
    id: String,
    name: String,
    kind: ItemKind,
    overview: String,
    year: u32,
    rating: f32,
    genres: Vec<String>,
    people: Vec<String>,
    directors: Vec<String>,
    premiere_date: Option<String>,
    status: Option<&'static str>,
    imdb_id: String,
    tmdb_id: String,
    has: ImageFlags,
    always_404: bool,
    logo_override: Option<&'static str>,
    seed: usize,
}

struct EpisodeInfo {
    id: String,
    series_id: String,
    season: u32,
    episode: u32,
    name: String,
    overview: String,
    runtime_ticks: u64,
    premiere_date: String,
    own_image: bool,
}

struct CatalogDef {
    id: String,
    name: String,
    collection_type: &'static str,
    genre_required: bool,
}

struct CatalogData {
    id: String,
    name: String,
    collection_type: &'static str,
    genre_required: bool,
    item_ids: Vec<String>,
}

struct Dataset {
    catalogs: Vec<CatalogData>,
    items: HashMap<String, ItemInfo>,
    episodes: HashMap<String, EpisodeInfo>,
    episode_index: HashMap<(String, u32, u32), String>,
    all_title_ids: Vec<String>,
    by_imdb: HashMap<String, String>,
    by_tmdb: HashMap<String, String>,
}

const MADE_COPY_MARK: &str = "-copy";

/// Id of the `copy`-th additional entry made from a catalog base item (1-based).
fn made_item_id(base_id: &str, copy: usize) -> String {
    format!("{base_id}{MADE_COPY_MARK}{copy}")
}

/// Splits a made id back into its base id and copy number.
fn made_item_origin(id: &str) -> Option<(&str, usize)> {
    let (base_id, suffix) = id.rsplit_once(MADE_COPY_MARK)?;
    if base_id.is_empty() || suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let copy: usize = suffix.parse().ok()?;
    if copy == 0 {
        return None;
    }
    Some((base_id, copy))
}

fn made_item_name(base: &ItemInfo, copy: usize) -> String {
    format!("{} {}", base.name, copy)
}

impl Dataset {
    /// Resolves a real or made item id to its base item, with the copy number for made ids.
    fn resolve_item_with_copy(&self, id: &str) -> Option<(&ItemInfo, Option<usize>)> {
        if let Some(item) = self.items.get(id) {
            return Some((item, None));
        }
        let (base_id, copy) = made_item_origin(id)?;
        self.items
            .get(base_id)
            .map(|item| (item, Some(copy)))
    }

    fn resolve_item(&self, id: &str) -> Option<&ItemInfo> {
        self.resolve_item_with_copy(id).map(|(item, _)| item)
    }
}

struct ImageAsset {
    width: u32,
    height: u32,
    bytes: Vec<u8>,
}

struct Assets {
    images: HashMap<String, ImageAsset>,
    sample_mp4: Vec<u8>,
    dataset: Dataset,
}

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

const GENRES: [&str; 10] = [
    "Avventura", "Drammatico", "Commedia", "Fantascienza", "Thriller", "Mistero", "Storico",
    "Azione", "Romantico", "Animazione",
];

const ACTORS: [&str; 10] = [
    "Aurelio Castaldi",
    "Beatrice Moretti",
    "Corrado Lampredi",
    "Dalia Ferretti",
    "Elio Marchetti",
    "Fiamma Rinaldi",
    "Gaspare Orsini",
    "Ilaria Bellandri",
    "Lorenzo Vitale",
    "Mirella Sanna",
];

const DIRECTORS: [&str; 6] = [
    "Ettore Baldassini",
    "Giovanna Sartori",
    "Ludovico Ferrante",
    "Margherita Colonna",
    "Nicola Trevisan",
    "Ornella Bragaglia",
];

const EPISODE_NOUNS: [&str; 8] = [
    "Inizio", "Sospetto", "Incontro", "Silenzio", "Viaggio", "Segreto", "Ritorno", "Confine",
];

const MOVIE_CATALOG_NAMES: [&str; 18] = [
    "Film d'Azione",
    "Commedie Italiane",
    "Fantascienza",
    "Thriller Mozzafiato",
    "Drammi Intensi",
    "Cinema Classico",
    "Avventure Epiche",
    "Animazione per Tutti",
    "Gialli da Brivido",
    "Western Solitari",
    "Musical Indimenticabili",
    "Documentari di Viaggio",
    "Storie Romantiche",
    "Horror Notturno",
    "Spionaggio Internazionale",
    "Mondi Fantastici",
    "Racconti di Guerra",
    "Cinema e Cucina",
];

const SERIES_CATALOG_NAMES: [&str; 18] = [
    "Serie Crime",
    "Serie per la Famiglia",
    "Polizieschi Classici",
    "Grandi Eventi Storici",
    "Commedie Brillanti",
    "Misteri Irrisolti",
    "Storie di Sport",
    "Viaggi Straordinari",
    "Arte e Cultura",
    "Classici della Letteratura",
    "Miti e Leggende",
    "Satira Tagliente",
    "Serie Drammatiche",
    "Fantasy Epico",
    "Serie Mediche",
    "Avventure in Mare",
    "Serie Storiche",
    "Racconti del Brivido",
];

fn fnv1a64(bytes: &[u8], seed: u64) -> u64 {
    let mut h = seed;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

fn generated_id(tag: &str, index: u64) -> String {
    let key = format!("{tag}:{index}");
    let hi = fnv1a64(key.as_bytes(), 0xcbf2_9ce4_8422_2325);
    let lo = fnv1a64(key.as_bytes(), 0x8422_2325_cbf2_9ce4);
    format!("{hi:016x}{lo:016x}")
}

fn season_id(series_id: &str, season: u32) -> String {
    generated_id(&format!("season:{series_id}"), season as u64)
}

fn primary_tag(id: &str) -> String {
    format!("{id}-primary")
}

fn logo_tag(id: &str) -> String {
    format!("{id}-logo")
}

fn thumb_tag(id: &str) -> String {
    format!("{id}-thumb")
}

fn backdrop_tag(id: &str) -> String {
    format!("{id}-backdrop")
}

fn poster_file(seed: usize) -> String {
    format!("poster_{:02}.png", seed % 12)
}

fn backdrop_file(seed: usize) -> String {
    format!("backdrop_{:02}.png", seed % 6)
}

fn thumb_file(seed: usize) -> String {
    format!("thumb_{:02}.png", seed % 4)
}

fn still_file_for_id(id: &str) -> String {
    let idx = (fnv1a64(id.as_bytes(), 0x517c_c1b7_2722_0a95) % 4) as usize;
    format!("still_{idx:02}.png")
}

fn logo_file(item: &ItemInfo) -> String {
    match item.logo_override {
        Some(name) => name.to_string(),
        None => format!("logo_{:02}.png", item.seed % 8),
    }
}

fn special_title(id: &str) -> Option<(&'static str, ImageFlags, Option<&'static str>, bool)> {
    let all = ImageFlags {
        primary: true,
        logo: true,
        thumb: true,
        backdrop: true,
    };
    let primary_backdrop = ImageFlags {
        primary: true,
        logo: false,
        thumb: false,
        backdrop: true,
    };
    match id {
        MOVIE_LOGO_WIDE => Some(("L'Orizzonte di Valdoro", all, Some("logo_wide.png"), false)),
        MOVIE_LOGO_TALL => Some(("La Torre di Pietrasecca", all, Some("logo_tall.png"), false)),
        MOVIE_LOGO_DARK => Some(("L'Ombra di Nottefonda", all, Some("logo_dark.png"), false)),
        MOVIE_LOGO_PADDED => Some((
            "Il Giardino di Villa Bruma",
            all,
            Some("logo_padded.png"),
            false,
        )),
        MOVIE_NO_LOGO => Some((
            "Il Viaggio verso Selvaluna",
            primary_backdrop,
            None,
            false,
        )),
        MOVIE_WITH_THUMB => Some(("La Casa sul Lago di Vellora", all, None, false)),
        MOVIE_ONLY_BACKDROP => Some((
            "Il Silenzio di Marefreddo",
            primary_backdrop,
            None,
            false,
        )),
        MOVIE_NO_IMAGES => Some((
            "La Città di Ombravia",
            ImageFlags {
                primary: false,
                logo: false,
                thumb: false,
                backdrop: false,
            },
            None,
            false,
        )),
        MOVIE_IMAGES_404 => Some(("Il Ponte di Cristalsera", all, None, true)),
        SERIES_WITH_LOGO => Some(("Le Cronache di Vallebruna", all, None, false)),
        SERIES_NO_LOGO => Some((
            "I Segreti di Villa Rosaspina",
            primary_backdrop,
            None,
            false,
        )),
        _ => None,
    }
}

fn catalog_defs() -> Vec<CatalogDef> {
    let mut out = Vec::with_capacity(38);
    for i in 0..18 {
        out.push(CatalogDef {
            id: format!("catalogo-film-{:02}", i + 1),
            name: MOVIE_CATALOG_NAMES[i].to_string(),
            collection_type: "movies",
            genre_required: false,
        });
        out.push(CatalogDef {
            id: format!("catalogo-serie-{:02}", i + 1),
            name: SERIES_CATALOG_NAMES[i].to_string(),
            collection_type: "tvshows",
            genre_required: false,
        });
    }
    out.push(CatalogDef {
        id: "catalogo-tv-diretta".to_string(),
        name: "Canali TV in Diretta".to_string(),
        collection_type: "livetv",
        genre_required: false,
    });
    out.push(CatalogDef {
        id: "catalogo-genere-obbligatorio".to_string(),
        name: "Genere Obbligatorio".to_string(),
        collection_type: "movies",
        genre_required: true,
    });
    out
}

/// Today in UTC as days since 1970-01-01.
fn utc_today_days() -> i64 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    (secs / 86_400) as i64
}

/// Recent release date for the wide-logo film: 10 days before `today_days`
/// (days since 1970-01-01), or 11 when that falls on 1 January.
fn recent_release_date(today_days: i64) -> String {
    let mut days = today_days - 10;
    if crate::tmdb_titles::date_from_days(days).ends_with("-01-01") {
        days -= 1;
    }
    crate::tmdb_titles::date_from_days(days)
}

fn build_dataset() -> Dataset {
    let defs = catalog_defs();
    let today_days = utc_today_days();
    let current_year = crate::tmdb_titles::date_from_days(today_days)[..4].to_string();
    let mut dataset = Dataset {
        catalogs: Vec::with_capacity(defs.len()),
        items: HashMap::new(),
        episodes: HashMap::new(),
        episode_index: HashMap::new(),
        all_title_ids: Vec::new(),
        by_imdb: HashMap::new(),
        by_tmdb: HashMap::new(),
    };
    let mut ordinal: usize = 0;
    let mut series_ids: Vec<String> = Vec::new();
    for (c, def) in defs.iter().enumerate() {
        let kind = if def.collection_type == "tvshows" {
            ItemKind::Series
        } else {
            ItemKind::Movie
        };
        let mut item_ids = Vec::with_capacity(24);
        for pos in 0..24 {
            let (id, name, has, logo_override, always_404) =
                if (c == 0 && pos < SPECIAL_MOVIE_IDS.len())
                    || (c == 1 && pos < SPECIAL_SERIES_IDS.len())
                {
                    let special_id = if c == 0 {
                        SPECIAL_MOVIE_IDS[pos]
                    } else {
                        SPECIAL_SERIES_IDS[pos]
                    };
                    let (name, has, logo_override, always_404) =
                        special_title(special_id).expect("special title");
                    (
                        special_id.to_string(),
                        name.to_string(),
                        has,
                        logo_override,
                        always_404,
                    )
                } else {
                    let word_index = c * 24 + pos;
                    let name = format!(
                        "{} {}",
                        ADJECTIVES[word_index / NOUNS.len()],
                        NOUNS[word_index % NOUNS.len()]
                    );
                    let id = generated_id(
                        if kind == ItemKind::Series {
                            "series"
                        } else {
                            "movie"
                        },
                        word_index as u64,
                    );
                    let has = ImageFlags {
                        primary: true,
                        logo: word_index % 2 == 0,
                        thumb: (word_index / 2) % 2 == 0,
                        backdrop: true,
                    };
                    (id, name, has, None, false)
                };
            let imdb = format!("tt{:08}", 70_000_000 + ordinal);
            let tmdb = format!("{}", 500_000 + ordinal);
            let year = 2000 + (ordinal % 25) as u32;
            let directors = if kind == ItemKind::Movie && id != MOVIE_NO_IMAGES {
                vec![DIRECTORS[ordinal % DIRECTORS.len()].to_string()]
            } else {
                Vec::new()
            };
            let premiere_date = match id.as_str() {
                MOVIE_LOGO_WIDE => Some(format!(
                    "{}T00:00:00.000Z",
                    recent_release_date(today_days)
                )),
                MOVIE_NO_LOGO => Some(format!("{current_year}-01-01T00:00:00.000Z")),
                MOVIE_NO_IMAGES => None,
                _ => Some(format!(
                    "{year:04}-{:02}-{:02}T00:00:00.000Z",
                    1 + ordinal % 12,
                    2 + ordinal % 27
                )),
            };
            let status = if kind == ItemKind::Series {
                Some(match id.as_str() {
                    SERIES_WITH_LOGO => "Continuing",
                    SERIES_NO_LOGO => "Ended",
                    _ if ordinal % 2 == 0 => "Ended",
                    _ => "Continuing",
                })
            } else {
                None
            };
            let info = ItemInfo {
                id: id.clone(),
                name: name.clone(),
                kind,
                overview: format!(
                    "Una storia inventata per questa dimostrazione: {name}."
                ),
                year,
                rating: 6.0 + (ordinal % 40) as f32 / 10.0,
                genres: vec![
                    GENRES[ordinal % GENRES.len()].to_string(),
                    GENRES[(ordinal + 3) % GENRES.len()].to_string(),
                ],
                people: vec![
                    ACTORS[ordinal % ACTORS.len()].to_string(),
                    ACTORS[(ordinal + 4) % ACTORS.len()].to_string(),
                ],
                directors,
                premiere_date,
                status,
                imdb_id: imdb.clone(),
                tmdb_id: tmdb.clone(),
                has,
                always_404,
                logo_override,
                seed: ordinal,
            };
            dataset.by_imdb.insert(imdb, id.clone());
            dataset.by_tmdb.insert(tmdb, id.clone());
            dataset.items.insert(id.clone(), info);
            dataset.all_title_ids.push(id.clone());
            if kind == ItemKind::Series {
                series_ids.push(id.clone());
            }
            item_ids.push(id);
            ordinal += 1;
        }
        dataset.catalogs.push(CatalogData {
            id: def.id.clone(),
            name: def.name.clone(),
            collection_type: def.collection_type,
            genre_required: def.genre_required,
            item_ids,
        });
    }

    let mut episode_counter: u64 = 0;
    for series_id in &series_ids {
        let (series_name, series_seed) = {
            let series = dataset.items.get(series_id).expect("series exists");
            (series.name.clone(), series.seed)
        };
        for season in 1..=2u32 {
            for ep in 1..=8u32 {
                let (ep_id, own_image, ep_name) =
                    if series_id == SERIES_WITH_LOGO && season == 1 && ep == 3 {
                        (
                            EPISODE_WITH_IMAGE.to_string(),
                            true,
                            "Il Primo Indizio".to_string(),
                        )
                    } else if series_id == SERIES_NO_LOGO && season == 1 && ep == 3 {
                        (
                            EPISODE_WITHOUT_IMAGE.to_string(),
                            false,
                            "La Porta Chiusa".to_string(),
                        )
                    } else {
                        let id = generated_id("episode", episode_counter);
                        let name = format!(
                            "Capitolo {} - {}",
                            ep,
                            EPISODE_NOUNS[(series_seed + ep as usize) % EPISODE_NOUNS.len()]
                        );
                        (id, ep % 2 == 1, name)
                    };
                episode_counter += 1;
                let year = 2018 + ((series_seed + season as usize) % 7) as u32;
                let month = 1 + ((series_seed + ep as usize) % 12) as u32;
                let day = 1 + ((series_seed + ep as usize * 3) % 28) as u32;
                let episode = EpisodeInfo {
                    id: ep_id.clone(),
                    series_id: series_id.clone(),
                    season,
                    episode: ep,
                    name: ep_name,
                    overview: format!(
                        "Episodio {} della stagione {} di {}.",
                        ep, season, series_name
                    ),
                    runtime_ticks: (25 + ((series_seed + ep as usize) % 15)) as u64
                        * 60
                        * 10_000_000,
                    premiere_date: format!(
                        "{year:04}-{month:02}-{day:02}T00:00:00.0000000Z"
                    ),
                    own_image,
                };
                dataset
                    .episode_index
                    .insert((series_id.clone(), season, ep), ep_id.clone());
                dataset.episodes.insert(ep_id, episode);
            }
        }
    }
    dataset
}

fn fill_rect(
    rgba: &mut [u8],
    width: u32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    color: [u8; 4],
) {
    let w = width as i32;
    if w <= 0 {
        return;
    }
    let h = (rgba.len() / 4) as i32 / w;
    let x0 = x0.clamp(0, w);
    let x1 = x1.clamp(0, w);
    let y0 = y0.clamp(0, h);
    let y1 = y1.clamp(0, h);
    for y in y0..y1 {
        let row = (y * w) as usize * 4;
        for x in x0..x1 {
            let idx = row + x as usize * 4;
            rgba[idx] = color[0];
            rgba[idx + 1] = color[1];
            rgba[idx + 2] = color[2];
            rgba[idx + 3] = color[3];
        }
    }
}

fn make_background_png(width: u32, height: u32, base: [u8; 3], accent: [u8; 3]) -> Vec<u8> {
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    fill_rect(
        &mut rgba,
        width,
        0,
        0,
        width as i32,
        height as i32,
        [base[0], base[1], base[2], 255],
    );
    fill_rect(
        &mut rgba,
        width,
        (width / 6) as i32,
        (height / 4) as i32,
        (width * 5 / 6) as i32,
        (height * 3 / 4) as i32,
        [accent[0], accent[1], accent[2], 255],
    );
    encode_png_rgba(width, height, &rgba)
}

fn make_logo_png(width: u32, height: u32, blocks: &[(i32, i32, i32, i32, [u8; 4])]) -> Vec<u8> {
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for &(x0, y0, x1, y1, color) in blocks {
        fill_rect(&mut rgba, width, x0, y0, x1, y1, color);
    }
    encode_png_rgba(width, height, &rgba)
}

fn build_assets() -> Assets {
    let mut images = HashMap::new();
    let palette: [[u8; 3]; 12] = [
        [58, 110, 165],
        [165, 58, 58],
        [58, 140, 90],
        [170, 120, 40],
        [120, 70, 150],
        [40, 140, 150],
        [160, 80, 110],
        [90, 120, 50],
        [100, 100, 180],
        [150, 90, 50],
        [60, 130, 120],
        [130, 60, 60],
    ];
    for (i, base) in palette.iter().enumerate() {
        let accent = [base[0] / 2 + 40, base[1] / 2 + 40, base[2] / 2 + 40];
        let bytes = make_background_png(300, 450, *base, accent);
        images.insert(
            format!("poster_{i:02}.png"),
            ImageAsset {
                width: 300,
                height: 450,
                bytes,
            },
        );
    }
    for i in 0..6usize {
        let base = palette[i];
        let accent = [base[0] / 2 + 25, base[1] / 2 + 25, base[2] / 2 + 25];
        let bytes = make_background_png(960, 540, base, accent);
        images.insert(
            format!("backdrop_{i:02}.png"),
            ImageAsset {
                width: 960,
                height: 540,
                bytes,
            },
        );
    }
    for i in 0..4usize {
        let base = palette[(i * 3) % palette.len()];
        let accent = [base[0] / 2 + 40, base[1] / 2 + 40, base[2] / 2 + 40];
        let bytes = make_background_png(560, 315, base, accent);
        images.insert(
            format!("thumb_{i:02}.png"),
            ImageAsset {
                width: 560,
                height: 315,
                bytes,
            },
        );
    }
    for i in 0..4usize {
        let base = palette[(i * 5 + 2) % palette.len()];
        let accent = [base[0] / 2 + 35, base[1] / 2 + 35, base[2] / 2 + 35];
        let bytes = make_background_png(360, 203, base, accent);
        images.insert(
            format!("still_{i:02}.png"),
            ImageAsset {
                width: 360,
                height: 203,
                bytes,
            },
        );
    }
    for i in 0..8usize {
        let c1 = palette[i];
        let c2 = palette[(i + 5) % palette.len()];
        let blocks = [
            (30, 25, 200, 75, [c1[0], c1[1], c1[2], 255]),
            (220, 25, 390, 75, [c2[0], c2[1], c2[2], 255]),
        ];
        let bytes = make_logo_png(420, 100, &blocks);
        images.insert(
            format!("logo_{i:02}.png"),
            ImageAsset {
                width: 420,
                height: 100,
                bytes,
            },
        );
    }
    let wide = make_logo_png(
        500,
        100,
        &[
            (40, 25, 250, 75, [220, 80, 60, 255]),
            (280, 25, 470, 75, [60, 150, 200, 255]),
        ],
    );
    images.insert(
        "logo_wide.png".to_string(),
        ImageAsset {
            width: 500,
            height: 100,
            bytes: wide,
        },
    );
    let tall = make_logo_png(
        120,
        300,
        &[
            (25, 30, 95, 150, [70, 160, 110, 255]),
            (25, 180, 95, 270, [190, 150, 50, 255]),
        ],
    );
    images.insert(
        "logo_tall.png".to_string(),
        ImageAsset {
            width: 120,
            height: 300,
            bytes: tall,
        },
    );
    let dark = make_logo_png(
        420,
        84,
        &[
            (30, 20, 200, 64, [8, 8, 8, 255]),
            (220, 20, 390, 64, [20, 20, 20, 255]),
        ],
    );
    images.insert(
        "logo_dark.png".to_string(),
        ImageAsset {
            width: 420,
            height: 84,
            bytes: dark,
        },
    );
    let padded = make_logo_png(
        500,
        160,
        &[
            (150, 50, 245, 110, [70, 130, 180, 255]),
            (255, 50, 350, 110, [200, 160, 60, 255]),
        ],
    );
    images.insert(
        "logo_padded.png".to_string(),
        ImageAsset {
            width: 500,
            height: 160,
            bytes: padded,
        },
    );
    for i in 0..2usize {
        let base = palette[i * 4];
        let accent = [base[0] / 2 + 50, base[1] / 2 + 50, base[2] / 2 + 50];
        let bytes = make_background_png(48, 48, base, accent);
        images.insert(
            format!("avatar_{}.png", i + 1),
            ImageAsset {
                width: 48,
                height: 48,
                bytes,
            },
        );
    }
    Assets {
        images,
        sample_mp4: generate_playable_h264_mp4(160, 96, 30, 15),
        dataset: build_dataset(),
    }
}

fn assets() -> &'static Assets {
    static ASSETS: OnceLock<Assets> = OnceLock::new();
    ASSETS.get_or_init(build_assets)
}

/// Favourite and vote of one title for one user.
#[derive(Clone, Copy, Default)]
struct MockItemMarks {
    favorite: bool,
    likes: Option<bool>,
    rating: Option<f64>,
}

struct ServerState {
    assets: &'static Assets,
    images_origin: String,
    requests: Mutex<Vec<RecordedRequest>>,
    open_image_requests: AtomicUsize,
    max_open_image_requests: AtomicUsize,
    fail_w500_images: AtomicBool,
    image_delay_nanos: AtomicU64,
    tmdb_keys: Mutex<TmdbKeys>,
    tmdb_limited: AtomicBool,
    tmdb_rejects: AtomicBool,
    /// Bodies answering `/3/tv/{id}` or `/3/movie/{id}` instead of the default.
    tmdb_titles: Mutex<HashMap<(bool, String), Value>>,
    /// Bodies answering `/3/trending/movie/week` or `/3/trending/tv/week`.
    tmdb_trending: Mutex<HashMap<bool, Value>>,
    /// Answers for `/3/find/{imdb_id}` ids not in the dataset.
    tmdb_found: Mutex<HashMap<(bool, String), Option<String>>>,
    open_tmdb_facts: AtomicUsize,
    max_open_tmdb_facts: AtomicUsize,
    tmdb_facts_delay_nanos: AtomicU64,
    fail_tmdb_facts_requests: AtomicUsize,
    rotate_tokens: AtomicBool,
    login_seq: AtomicU64,
    issued_tokens: Mutex<HashMap<String, String>>,
    catalog_size: AtomicUsize,
    catalog_delay_nanos: AtomicU64,
    ignores_start_index: AtomicBool,
    max_page: AtomicUsize,
    fail_catalog_requests: AtomicUsize,
    poster_segment: Mutex<Option<String>>,
    image_bandwidth: AtomicU64,
    image_link: Mutex<()>,
    /// While true every answer waits on `hold_cv` until released.
    hold_answers: Mutex<bool>,
    hold_cv: Condvar,
    stopped: AtomicBool,
    /// While true connections are closed without an answer.
    close_connections: AtomicBool,
    /// While true every instance request answers 401.
    refuse_unauthorized: AtomicBool,
    /// While true catalog queries list `-copy-1` items (new ids and names).
    catalog_changed: AtomicBool,
    /// While true catalog queries list the titles in reverse order.
    catalog_reversed: AtomicBool,
    /// While true `Shows/.../Episodes` answers names with a ` - Nuovo` suffix.
    episodes_changed: AtomicBool,
    /// Resume list per user id (a key with an empty list answers nothing).
    profile_resume: Mutex<HashMap<String, Vec<String>>>,
    /// Watched film ids per user id, in the server's order.
    profile_watched: Mutex<HashMap<String, Vec<String>>>,
    watched_delay_nanos: AtomicU64,
    fail_watched_requests: AtomicUsize,
    /// Chosen `Shows/NextUp` episode per series id.
    series_next_up: Mutex<HashMap<String, String>>,
    next_up_delay_nanos: AtomicU64,
    next_up_unstarted: AtomicBool,
    fail_next_up_requests: AtomicUsize,
    /// Favourite and vote per (user id, item id); empty user id when the token is unknown.
    item_marks: Mutex<HashMap<(String, String), MockItemMarks>>,
}

impl ServerState {
    fn record(&self, req: RecordedRequest) -> usize {
        let mut guard = self.requests.lock().unwrap();
        let idx = guard.len();
        guard.push(req);
        idx
    }

    fn mark_answered(&self, idx: usize) {
        let mut guard = self.requests.lock().unwrap();
        if let Some(req) = guard.get_mut(idx) {
            req.answered_at = Some(Instant::now());
        }
    }

    fn image_delay(&self) -> Duration {
        Duration::from_nanos(self.image_delay_nanos.load(Ordering::Acquire))
    }

    fn catalog_delay(&self) -> Duration {
        Duration::from_nanos(self.catalog_delay_nanos.load(Ordering::Acquire))
    }

    fn next_up_delay(&self) -> Duration {
        Duration::from_nanos(self.next_up_delay_nanos.load(Ordering::Acquire))
    }

    fn watched_delay(&self) -> Duration {
        Duration::from_nanos(self.watched_delay_nanos.load(Ordering::Acquire))
    }

    fn tmdb_facts_delay(&self) -> Duration {
        Duration::from_nanos(self.tmdb_facts_delay_nanos.load(Ordering::Acquire))
    }

    fn catalog_size(&self) -> usize {
        self.catalog_size.load(Ordering::Acquire)
    }

    fn max_page(&self) -> usize {
        self.max_page.load(Ordering::Acquire)
    }

    fn ignores_start_index(&self) -> bool {
        self.ignores_start_index.load(Ordering::Acquire)
    }

    fn poster_segment(&self) -> Option<String> {
        self.poster_segment.lock().unwrap().clone()
    }

    fn image_bandwidth(&self) -> u64 {
        self.image_bandwidth.load(Ordering::Acquire)
    }

    /// True when a catalog request must answer 500; counts down the configured failures.
    fn take_catalog_failure(&self) -> bool {
        loop {
            let current = self.fail_catalog_requests.load(Ordering::Acquire);
            if current == 0 {
                return false;
            }
            if self
                .fail_catalog_requests
                .compare_exchange(current, current - 1, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return true;
            }
        }
    }

    /// True when a `Shows/NextUp` request must answer 500; counts down the configured failures.
    fn take_next_up_failure(&self) -> bool {
        loop {
            let current = self.fail_next_up_requests.load(Ordering::Acquire);
            if current == 0 {
                return false;
            }
            if self
                .fail_next_up_requests
                .compare_exchange(current, current - 1, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return true;
            }
        }
    }

    /// True when a watched query must answer 500; counts down the configured failures.
    fn take_watched_failure(&self) -> bool {
        loop {
            let current = self.fail_watched_requests.load(Ordering::Acquire);
            if current == 0 {
                return false;
            }
            if self
                .fail_watched_requests
                .compare_exchange(current, current - 1, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return true;
            }
        }
    }

    /// True when a TMDB title facts request must answer 500; counts down the configured failures.
    fn take_tmdb_facts_failure(&self) -> bool {
        loop {
            let current = self.fail_tmdb_facts_requests.load(Ordering::Acquire);
            if current == 0 {
                return false;
            }
            if self
                .fail_tmdb_facts_requests
                .compare_exchange(current, current - 1, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return true;
            }
        }
    }
}

pub struct MockJellyfinServer {
    origin: String,
    base_url: String,
    images_origin: String,
    stop: Arc<AtomicBool>,
    state: Arc<ServerState>,
    instance_addr: SocketAddr,
    images_addr: SocketAddr,
    instance_handle: Option<JoinHandle<()>>,
    images_handle: Option<JoinHandle<()>>,
}

impl MockJellyfinServer {
    pub fn start() -> Result<Self, String> {
        let assets = assets();
        let instance_listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("failed to bind mock jellyfin server: {e}"))?;
        let images_listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("failed to bind mock jellyfin images server: {e}"))?;
        let instance_addr = instance_listener
            .local_addr()
            .map_err(|e| format!("failed to get mock jellyfin local addr: {e}"))?;
        let images_addr = images_listener
            .local_addr()
            .map_err(|e| format!("failed to get mock jellyfin images local addr: {e}"))?;
        let origin = format!("http://{instance_addr}");
        let base_url = format!("{origin}/jellyfin");
        let images_origin = format!("http://{images_addr}");
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::new(ServerState {
            assets,
            images_origin: images_origin.clone(),
            requests: Mutex::new(Vec::new()),
            open_image_requests: AtomicUsize::new(0),
            max_open_image_requests: AtomicUsize::new(0),
            fail_w500_images: AtomicBool::new(false),
            image_delay_nanos: AtomicU64::new(0),
            tmdb_keys: Mutex::new(TmdbKeys::Both),
            tmdb_limited: AtomicBool::new(false),
            tmdb_rejects: AtomicBool::new(false),
            tmdb_titles: Mutex::new(HashMap::new()),
            tmdb_trending: Mutex::new(HashMap::new()),
            tmdb_found: Mutex::new(HashMap::new()),
            open_tmdb_facts: AtomicUsize::new(0),
            max_open_tmdb_facts: AtomicUsize::new(0),
            tmdb_facts_delay_nanos: AtomicU64::new(0),
            fail_tmdb_facts_requests: AtomicUsize::new(0),
            rotate_tokens: AtomicBool::new(false),
            login_seq: AtomicU64::new(0),
            issued_tokens: Mutex::new(HashMap::new()),
            catalog_size: AtomicUsize::new(0),
            catalog_delay_nanos: AtomicU64::new(0),
            ignores_start_index: AtomicBool::new(false),
            max_page: AtomicUsize::new(0),
            fail_catalog_requests: AtomicUsize::new(0),
            poster_segment: Mutex::new(None),
            image_bandwidth: AtomicU64::new(0),
            image_link: Mutex::new(()),
            hold_answers: Mutex::new(false),
            hold_cv: Condvar::new(),
            stopped: AtomicBool::new(false),
            close_connections: AtomicBool::new(false),
            refuse_unauthorized: AtomicBool::new(false),
            catalog_changed: AtomicBool::new(false),
            catalog_reversed: AtomicBool::new(false),
            episodes_changed: AtomicBool::new(false),
            profile_resume: Mutex::new(HashMap::new()),
            profile_watched: Mutex::new(HashMap::new()),
            watched_delay_nanos: AtomicU64::new(0),
            fail_watched_requests: AtomicUsize::new(0),
            series_next_up: Mutex::new(HashMap::new()),
            next_up_delay_nanos: AtomicU64::new(0),
            next_up_unstarted: AtomicBool::new(false),
            fail_next_up_requests: AtomicUsize::new(0),
            item_marks: Mutex::new(HashMap::new()),
        });
        let instance_stop = Arc::clone(&stop);
        let instance_state = Arc::clone(&state);
        let instance_handle = thread::spawn(move || {
            accept_loop(
                instance_listener,
                instance_stop,
                instance_state,
                MockHost::Instance,
            )
        });
        let images_stop = Arc::clone(&stop);
        let images_state = Arc::clone(&state);
        let images_handle = thread::spawn(move || {
            accept_loop(
                images_listener,
                images_stop,
                images_state,
                MockHost::Images,
            )
        });
        Ok(Self {
            origin,
            base_url,
            images_origin,
            stop,
            state,
            instance_addr,
            images_addr,
            instance_handle: Some(instance_handle),
            images_handle: Some(images_handle),
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn origin(&self) -> &str {
        &self.origin
    }

    pub fn images_origin(&self) -> &str {
        &self.images_origin
    }

    pub fn default_config(&self) -> AioConfig {
        AioConfig {
            base_url: self.base_url.clone(),
            uuid: USERS[0].uuid.to_string(),
            password: USERS[0].pass.to_string(),
            active_profile_id: Some(USERS[0].id.to_string()),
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

    pub fn set_image_delay(&self, delay: Duration) {
        let nanos = delay.as_nanos().min(u64::MAX as u128) as u64;
        self.state
            .image_delay_nanos
            .store(nanos, Ordering::Release);
    }

    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.state.requests.lock().unwrap().clone()
    }

    pub fn clear_requests(&self) {
        self.state.requests.lock().unwrap().clear();
        self.state
            .max_open_image_requests
            .store(0, Ordering::SeqCst);
        self.state
            .max_open_tmdb_facts
            .store(0, Ordering::SeqCst);
    }

    pub fn max_open_image_requests(&self) -> usize {
        self.state
            .max_open_image_requests
            .load(Ordering::SeqCst)
    }

    /// While on, the images host answers 404 to `/t/p/w500/...` file requests.
    pub fn set_w500_images_404(&self, on: bool) {
        self.state
            .fail_w500_images
            .store(on, Ordering::Release);
    }

    pub fn set_tmdb_keys(&self, keys: TmdbKeys) {
        *self.state.tmdb_keys.lock().unwrap() = keys;
    }

    pub fn set_tmdb_limited(&self, on: bool) {
        self.state.tmdb_limited.store(on, Ordering::Release);
    }

    pub fn set_tmdb_rejects(&self, on: bool) {
        self.state.tmdb_rejects.store(on, Ordering::Release);
    }

    /// Answers `/3/tv/{id}` or `/3/movie/{id}` with `body` instead of the default,
    /// also for an id not in the dataset.
    pub fn set_tmdb_title(&self, series: bool, tmdb_id: &str, body: Value) {
        self.state
            .tmdb_titles
            .lock()
            .unwrap()
            .insert((series, tmdb_id.to_string()), body);
    }

    /// Answers `/3/find/{imdb_id}` for an id not in the dataset; `None` gives empty lists.
    pub fn set_tmdb_found(&self, series: bool, imdb_id: &str, tmdb_id: Option<&str>) {
        self.state
            .tmdb_found
            .lock()
            .unwrap()
            .insert((series, imdb_id.to_string()), tmdb_id.map(str::to_string));
    }

    /// Answers `/3/trending/movie/week` (`series` false) or `/3/trending/tv/week`
    /// with `body` instead of the default empty `results`.
    pub fn set_tmdb_trending(&self, series: bool, body: Value) {
        self.state
            .tmdb_trending
            .lock()
            .unwrap()
            .insert(series, body);
    }

    /// While set, `/3/tv/{id}` and `/3/movie/{id}` wait before answering.
    pub fn set_tmdb_facts_delay(&self, delay: Duration) {
        let nanos = delay.as_nanos().min(u64::MAX as u128) as u64;
        self.state.tmdb_facts_delay_nanos.store(nanos, Ordering::Release);
    }

    /// The next `n` `/3/tv/{id}` and `/3/movie/{id}` requests answer 500.
    pub fn fail_next_tmdb_facts(&self, n: usize) {
        self.state.fail_tmdb_facts_requests.store(n, Ordering::Release);
    }

    pub fn max_open_tmdb_facts(&self) -> usize {
        self.state
            .max_open_tmdb_facts
            .load(Ordering::SeqCst)
    }

    pub fn set_rotate_tokens(&self, rotate: bool) {
        self.state.rotate_tokens.store(rotate, Ordering::Release);
    }

    /// A `ParentId` query sees a catalog of `n` titles (0 = the dataset's own catalog).
    pub fn set_catalog_size(&self, n: usize) {
        self.state.catalog_size.store(n, Ordering::Release);
    }

    pub fn set_ignores_start_index(&self, on: bool) {
        self.state.ignores_start_index.store(on, Ordering::Release);
    }

    /// At most `n` items per answer even when `Limit` is larger (0 = no cap).
    pub fn set_max_page(&self, n: usize) {
        self.state.max_page.store(n, Ordering::Release);
    }

    pub fn set_catalog_delay(&self, delay: Duration) {
        let nanos = delay.as_nanos().min(u64::MAX as u128) as u64;
        self.state.catalog_delay_nanos.store(nanos, Ordering::Release);
    }

    /// The next `n` `ParentId` queries answer 500.
    pub fn fail_next_catalog_requests(&self, n: usize) {
        self.state.fail_catalog_requests.store(n, Ordering::Release);
    }

    /// Size segment used in the 302 `Location` of a Primary image of a movie or series.
    pub fn set_poster_segment(&self, segment: &str) {
        *self.state.poster_segment.lock().unwrap() = Some(segment.to_string());
    }

    /// Shared image-host link in bytes per second (0 = off).
    pub fn set_image_bandwidth(&self, bytes_per_sec: u64) {
        self.state.image_bandwidth.store(bytes_per_sec, Ordering::Release);
    }

    /// While on, every answer (both hosts) waits until turned off.
    pub fn set_hold_answers(&self, on: bool) {
        *self.state.hold_answers.lock().unwrap() = on;
        if !on {
            self.state.hold_cv.notify_all();
        }
    }

    /// While on, connections are closed without an answer.
    pub fn set_close_connections(&self, on: bool) {
        self.state.close_connections.store(on, Ordering::Release);
    }

    /// While on, every instance request answers 401.
    pub fn set_refuse_unauthorized(&self, on: bool) {
        self.state.refuse_unauthorized.store(on, Ordering::Release);
    }

    /// While on, catalog queries return `-copy-1` items with new ids and names.
    pub fn set_catalog_changed(&self, on: bool) {
        self.state.catalog_changed.store(on, Ordering::Release);
    }

    /// While on, catalog queries list the titles in reverse order.
    pub fn set_catalog_reversed(&self, on: bool) {
        self.state.catalog_reversed.store(on, Ordering::Release);
    }

    /// While on, `Shows/.../Episodes` answers append ` - Nuovo` to episode names.
    pub fn set_episodes_changed(&self, on: bool) {
        self.state.episodes_changed.store(on, Ordering::Release);
    }

    /// Resume list of one user id; an empty `ids` answers no items.
    pub fn set_profile_resume(&self, user_id: &str, ids: &[&str]) {
        self.state
            .profile_resume
            .lock()
            .unwrap()
            .insert(user_id.to_string(), ids.iter().map(|s| s.to_string()).collect());
    }

    /// Watched film ids of one user id, in order; an empty `ids` has watched nothing.
    pub fn set_profile_watched(&self, user_id: &str, ids: &[&str]) {
        self.state
            .profile_watched
            .lock()
            .unwrap()
            .insert(user_id.to_string(), ids.iter().map(|s| s.to_string()).collect());
    }

    /// Favourite and vote answered by `GET UserItems/{id}/UserData` for one user id.
    pub fn set_item_marks(
        &self,
        user_id: &str,
        item_id: &str,
        favorite: bool,
        likes: Option<bool>,
        rating: Option<f64>,
    ) {
        self.state.item_marks.lock().unwrap().insert(
            (user_id.to_string(), item_id.to_string()),
            MockItemMarks {
                favorite,
                likes,
                rating,
            },
        );
    }

    /// Episode `GET /Shows/NextUp` answers for `series_id`; `None` removes the choice.
    pub fn set_series_next_up(&self, series_id: &str, episode_id: Option<&str>) {
        let mut map = self.state.series_next_up.lock().unwrap();
        match episode_id {
            Some(id) => {
                map.insert(series_id.to_string(), id.to_string());
            }
            None => {
                map.remove(series_id);
            }
        }
    }

    /// While on, `GET /Shows/NextUp` sleeps before answering.
    pub fn set_next_up_delay(&self, delay: Duration) {
        let nanos = delay.as_nanos().min(u64::MAX as u128) as u64;
        self.state.next_up_delay_nanos.store(nanos, Ordering::Release);
    }

    /// The next `n` `GET /Shows/NextUp` queries answer 500.
    pub fn fail_next_up_requests(&self, n: usize) {
        self.state.fail_next_up_requests.store(n, Ordering::Release);
    }

    /// While set, `Filters=IsPlayed` queries sleep before answering.
    pub fn set_watched_delay(&self, delay: Duration) {
        let nanos = delay.as_nanos().min(u64::MAX as u128) as u64;
        self.state.watched_delay_nanos.store(nanos, Ordering::Release);
    }

    /// The next `n` `Filters=IsPlayed` queries answer 500.
    pub fn fail_next_watched_requests(&self, n: usize) {
        self.state.fail_watched_requests.store(n, Ordering::Release);
    }

    /// While on, `GET /Shows/NextUp` answers with zero playback ticks (not started).
    pub fn set_next_up_unstarted(&self, on: bool) {
        self.state.next_up_unstarted.store(on, Ordering::Release);
    }
}

impl Drop for MockJellyfinServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.state.stopped.store(true, Ordering::Release);
        *self.state.hold_answers.lock().unwrap() = false;
        self.state.hold_cv.notify_all();
        let _ = TcpStream::connect_timeout(&self.instance_addr, Duration::from_millis(200));
        let _ = TcpStream::connect_timeout(&self.images_addr, Duration::from_millis(200));
        if let Some(handle) = self.instance_handle.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.images_handle.take() {
            let _ = handle.join();
        }
    }
}

fn accept_loop(
    listener: TcpListener,
    stop: Arc<AtomicBool>,
    state: Arc<ServerState>,
    host: MockHost,
) {
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                if stop.load(Ordering::Acquire) {
                    break;
                }
                let state = Arc::clone(&state);
                thread::spawn(move || handle_connection(stream, state, host));
            }
            Err(_) => break,
        }
    }
}

fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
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

fn decode_query(input: &str) -> String {
    percent_decode(input).replace('+', " ")
}

fn query_param(target: &str, name: &str) -> Option<String> {
    let (_, query) = target.split_once('?')?;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        if decode_query(k) == name {
            return Some(decode_query(v));
        }
    }
    None
}

fn path_segments(rest: &str) -> Option<Vec<String>> {
    let trimmed = rest.strip_prefix('/')?;
    if trimmed.is_empty() {
        return None;
    }
    let parts: Vec<String> = trimmed.split('/').map(percent_decode).collect();
    if parts.iter().any(|p| p.is_empty()) {
        return None;
    }
    Some(parts)
}

fn parse_item_image_from_segs(segs: &[String]) -> Option<(String, String)> {
    if (segs.len() == 4 || segs.len() == 5) && segs[0] == "Items" && segs[2] == "Images" {
        return Some((segs[1].clone(), segs[3].clone()));
    }
    None
}

fn user_avatar_id(segs: &[String]) -> Option<String> {
    if segs.len() == 4 && segs[0] == "Users" && segs[2] == "Images" && segs[3] == "Primary"
    {
        return Some(segs[1].clone());
    }
    None
}

fn user_exists(id: &str) -> bool {
    USERS.iter().any(|u| u.id == id)
}

fn is_valid_emby_token(state: &ServerState, tok: &str) -> bool {
    USERS.iter().any(|u| tok == u.auth_token || tok == u.profile_token)
        || state.issued_tokens.lock().unwrap().contains_key(tok)
}

fn token_user_id(state: &ServerState, tok: &str) -> Option<String> {
    if let Some(user) = USERS
        .iter()
        .find(|u| tok == u.auth_token || tok == u.profile_token)
    {
        return Some(user.id.to_string());
    }
    state.issued_tokens.lock().unwrap().get(tok).cloned()
}

/// The user a request belongs to; empty when the token cannot be tied to a user.
fn request_owner(state: &ServerState, target: &str, headers: &[(String, String)]) -> String {
    let token = header_value(headers, "X-Emby-Token")
        .map(str::to_string)
        .or_else(|| query_param(target, "api_key"));
    token
        .and_then(|tok| token_user_id(state, &tok))
        .unwrap_or_default()
}

fn is_authorized(state: &ServerState, target: &str, headers: &[(String, String)]) -> bool {
    if let Some(tok) = header_value(headers, "X-Emby-Token") {
        if is_valid_emby_token(state, tok) {
            return true;
        }
    }
    if let Some(key) = query_param(target, "api_key") {
        if is_valid_emby_token(state, &key) {
            return true;
        }
    }
    false
}

fn basic_auth_user(headers: &[(String, String)]) -> Option<&'static UserDef> {
    let raw = header_value(headers, "Authorization")?.trim();
    let encoded = raw.strip_prefix("Basic ")?.trim();
    USERS.iter().find(|u| {
        let expected = base64_encode(format!("{}:{}", u.uuid, u.pass).as_bytes());
        encoded == expected
    })
}

fn tmdb_authorized(target: &str, headers: &[(String, String)]) -> bool {
    if let Some(auth) = header_value(headers, "Authorization") {
        let trimmed = auth.trim();
        if let Some(tok) = trimmed
            .strip_prefix("Bearer ")
            .or_else(|| trimmed.strip_prefix("bearer "))
        {
            if tok.trim() == MOCK_TMDB_ACCESS_TOKEN {
                return true;
            }
        }
    }
    if let Some(key) = query_param(target, "api_key") {
        if key == MOCK_TMDB_API_KEY {
            return true;
        }
    }
    false
}

enum BodyBytes {
    Owned(Vec<u8>),
    Static(&'static [u8]),
}

impl BodyBytes {
    fn as_slice(&self) -> &[u8] {
        match self {
            BodyBytes::Owned(v) => v.as_slice(),
            BodyBytes::Static(s) => s,
        }
    }
}

struct HttpResponse {
    status: &'static str,
    content_type: &'static str,
    body: BodyBytes,
    headers: Vec<(String, String)>,
}

impl HttpResponse {
    fn json(status: &'static str, value: Value) -> Self {
        let body = serde_json::to_vec(&value).unwrap_or_default();
        Self {
            status,
            content_type: "application/json",
            body: BodyBytes::Owned(body),
            headers: Vec::new(),
        }
    }

    fn empty(status: &'static str, content_type: &'static str) -> Self {
        Self {
            status,
            content_type,
            body: BodyBytes::Owned(Vec::new()),
            headers: Vec::new(),
        }
    }

    fn static_bytes(status: &'static str, content_type: &'static str, bytes: &'static [u8]) -> Self {
        Self {
            status,
            content_type,
            body: BodyBytes::Static(bytes),
            headers: Vec::new(),
        }
    }

    fn with_header(mut self, name: &str, value: String) -> Self {
        self.headers.push((name.to_string(), value));
        self
    }
}

enum Action {
    Response(HttpResponse),
    Mp4 { range: Option<String> },
}

fn unauthorized() -> HttpResponse {
    HttpResponse::json(
        "401 Unauthorized",
        json!({"success": false, "error": "Unauthorized"}),
    )
}

fn not_found() -> HttpResponse {
    HttpResponse::empty("404 Not Found", "text/plain")
}

fn tmdb_unauthorized() -> HttpResponse {
    HttpResponse::json(
        "401 Unauthorized",
        json!({"success": false, "status_code": 7, "status_message": "Invalid API key"}),
    )
}

fn tmdb_not_found() -> HttpResponse {
    HttpResponse::json(
        "404 Not Found",
        json!({
            "success": false,
            "status_code": 34,
            "status_message": "The resource you requested could not be found."
        }),
    )
}

fn auth_response(user: &UserDef, token: &str) -> Value {
    json!({
        "AccessToken": token,
        "User": {
            "Id": user.id,
            "Name": user.name,
            "PrimaryImageTag": user.avatar_tag,
        }
    })
}

fn users_json() -> Value {
    Value::Array(
        USERS
            .iter()
            .map(|u| {
                json!({
                    "Id": u.id,
                    "Name": u.name,
                    "PrimaryImageTag": u.avatar_tag,
                })
            })
            .collect(),
    )
}

fn api_user_json(state: &ServerState, user: &UserDef) -> Value {
    let keys = *state.tmdb_keys.lock().unwrap();
    let mut user_data = serde_json::Map::new();
    user_data.insert("uuid".to_string(), json!(user.uuid));
    user_data.insert("name".to_string(), json!(user.name));
    match keys {
        TmdbKeys::None => {}
        TmdbKeys::ApiKey => {
            user_data.insert("tmdbApiKey".to_string(), json!(MOCK_TMDB_API_KEY));
        }
        TmdbKeys::AccessToken => {
            user_data.insert(
                "tmdbAccessToken".to_string(),
                json!(MOCK_TMDB_ACCESS_TOKEN),
            );
        }
        TmdbKeys::Both => {
            user_data.insert("tmdbApiKey".to_string(), json!(MOCK_TMDB_API_KEY));
            user_data.insert(
                "tmdbAccessToken".to_string(),
                json!(MOCK_TMDB_ACCESS_TOKEN),
            );
        }
    }
    json!({
        "success": true,
        "detail": Value::Null,
        "data": {
            "userData": Value::Object(user_data),
            "encryptedPassword": "mock-encrypted-password",
        }
    })
}

fn views_json(dataset: &Dataset) -> Value {
    let items: Vec<Value> = dataset
        .catalogs
        .iter()
        .map(|c| {
            let mut obj = json!({
                "Id": c.id,
                "Name": c.name,
                "CollectionType": c.collection_type,
                "Type": "CollectionFolder",
            });
            if c.genre_required {
                obj["aiostreams"] = json!({"genreRequired": true});
            }
            obj
        })
        .collect();
    json!({"Items": items})
}

fn movie_series_json(item: &ItemInfo) -> Value {
    movie_series_json_as(item, &item.id, &item.name)
}

fn movie_series_json_as(item: &ItemInfo, id: &str, name: &str) -> Value {
    let mut tags = serde_json::Map::new();
    if item.has.primary {
        tags.insert("Primary".to_string(), json!(primary_tag(&item.id)));
    }
    if item.has.logo {
        tags.insert("Logo".to_string(), json!(logo_tag(&item.id)));
    }
    if item.has.thumb {
        tags.insert("Thumb".to_string(), json!(thumb_tag(&item.id)));
    }
    let backdrop_tags = if item.has.backdrop {
        vec![backdrop_tag(&item.id)]
    } else {
        Vec::new()
    };
    let item_type = match item.kind {
        ItemKind::Movie => "Movie",
        ItemKind::Series => "Series",
    };
    let people: Vec<Value> = item
        .people
        .iter()
        .map(|n| json!({"Name": n, "Type": "Actor"}))
        .chain(
            item.directors
                .iter()
                .map(|n| json!({"Name": n, "Type": "Director"})),
        )
        .collect();
    let mut body = json!({
        "Id": id,
        "Name": name,
        "Type": item_type,
        "Overview": item.overview,
        "ProductionYear": item.year,
        "CommunityRating": item.rating,
        "Genres": item.genres,
        "People": people,
        "ProviderIds": {"Imdb": item.imdb_id, "Tmdb": item.tmdb_id},
        "ImageTags": Value::Object(tags),
        "BackdropImageTags": backdrop_tags,
    });
    let obj = body.as_object_mut().expect("item object");
    if let Some(date) = &item.premiere_date {
        obj.insert("PremiereDate".to_string(), json!(date));
    }
    if let Some(status) = item.status {
        obj.insert("Status".to_string(), json!(status));
    }
    body
}

fn item_json_for_id(dataset: &Dataset, id: &str) -> Option<Value> {
    let (base, copy) = dataset.resolve_item_with_copy(id)?;
    match copy {
        None => Some(movie_series_json(base)),
        Some(copy) => Some(movie_series_json_as(base, id, &made_item_name(base, copy))),
    }
}

fn episode_json(dataset: &Dataset, ep: &EpisodeInfo) -> Value {
    let series = dataset
        .items
        .get(&ep.series_id)
        .expect("episode series exists");
    let mut tags = serde_json::Map::new();
    if ep.own_image {
        tags.insert("Primary".to_string(), json!(primary_tag(&ep.id)));
    }
    let mut obj = json!({
        "Id": ep.id,
        "Name": ep.name,
        "Type": "Episode",
        "Overview": ep.overview,
        "RunTimeTicks": ep.runtime_ticks,
        "PremiereDate": ep.premiere_date,
        "IndexNumber": ep.episode,
        "ParentIndexNumber": ep.season,
        "SeriesId": series.id,
        "SeriesName": series.name,
        "ImageTags": Value::Object(tags),
        "BackdropImageTags": [],
    });
    if series.has.logo {
        obj["ParentLogoItemId"] = json!(series.id);
        obj["ParentLogoImageTag"] = json!(logo_tag(&series.id));
    }
    if series.has.thumb {
        obj["ParentThumbItemId"] = json!(series.id);
        obj["ParentThumbImageTag"] = json!(thumb_tag(&series.id));
    }
    if series.has.backdrop {
        obj["ParentBackdropItemId"] = json!(series.id);
        obj["ParentBackdropImageTags"] = json!([backdrop_tag(&series.id)]);
    }
    if series.has.primary {
        obj["SeriesPrimaryImageTag"] = json!(primary_tag(&series.id));
    }
    obj
}

const RESUME_OVERRIDE_PCT: f32 = 50.0;
const RESUME_OVERRIDE_TICKS: u64 = 20_000_000_000;
const RESUME_DEFAULT: [(&str, f32, u64); 5] = [
    (EPISODE_WITH_IMAGE, 42.0, 12_000_000_000),
    (MOVIE_WITH_THUMB, 65.5, 30_000_000_000),
    (EPISODE_WITHOUT_IMAGE, 18.0, 3_000_000_000),
    (MOVIE_ONLY_BACKDROP, 55.0, 24_000_000_000),
    (MOVIE_NO_IMAGES, 25.0, 9_000_000_000),
];

fn resume_json(dataset: &Dataset, override_ids: Option<&[String]>) -> Value {
    if let Some(ids) = override_ids {
        let items: Vec<Value> = ids
            .iter()
            .filter_map(|id| {
                let mut obj = if let Some(item) = dataset.items.get(id) {
                    movie_series_json(item)
                } else if let Some(ep) = dataset.episodes.get(id) {
                    episode_json(dataset, ep)
                } else {
                    let (base, copy) = dataset.resolve_item_with_copy(id)?;
                    movie_series_json_as(base, id, &made_item_name(base, copy?))
                };
                obj["UserData"] = json!({
                    "PlayedPercentage": RESUME_OVERRIDE_PCT,
                    "PlaybackPositionTicks": RESUME_OVERRIDE_TICKS,
                });
                Some(obj)
            })
            .collect();
        return json!({"Items": items});
    }
    let items: Vec<Value> = RESUME_DEFAULT
        .iter()
        .filter_map(|&(id, pct, ticks)| {
            let mut obj = if let Some(item) = dataset.items.get(id) {
                movie_series_json(item)
            } else {
                episode_json(dataset, dataset.episodes.get(id)?)
            };
            obj["UserData"] = json!({
                "PlayedPercentage": pct,
                "PlaybackPositionTicks": ticks,
            });
            Some(obj)
        })
        .collect();
    json!({"Items": items})
}

/// `Shows/NextUp` for one series: a chosen episode, or the episode among the resume entries.
fn next_up_json(
    dataset: &Dataset,
    series_id: &str,
    override_ids: Option<&[String]>,
    chosen_id: Option<&str>,
) -> Value {
    let find_episode = |id: &str| {
        dataset
            .episodes
            .get(id)
            .filter(|ep| ep.series_id.eq_ignore_ascii_case(series_id))
    };
    let (episode, pct, ticks) = if let Some(id) = chosen_id {
        (
            find_episode(id),
            RESUME_OVERRIDE_PCT,
            RESUME_OVERRIDE_TICKS,
        )
    } else if let Some(ids) = override_ids {
        (
            ids.iter().find_map(|id| find_episode(id)),
            RESUME_OVERRIDE_PCT,
            RESUME_OVERRIDE_TICKS,
        )
    } else {
        match RESUME_DEFAULT
            .iter()
            .find_map(|&(id, pct, ticks)| find_episode(id).map(|ep| (ep, pct, ticks)))
        {
            Some((ep, pct, ticks)) => (Some(ep), pct, ticks),
            None => (None, RESUME_OVERRIDE_PCT, RESUME_OVERRIDE_TICKS),
        }
    };
    let items: Vec<Value> = episode
        .map(|ep| {
            let mut obj = episode_json(dataset, ep);
            obj["UserData"] = json!({
                "PlayedPercentage": pct,
                "PlaybackPositionTicks": ticks,
            });
            obj
        })
        .into_iter()
        .collect();
    json!({"Items": items})
}

fn playback_info_json() -> Value {
    json!({
        "MediaSources": [
            {
                "Id": "ms-remux-4k",
                "Name": "Versione 4K Remux (inventata)",
                "Container": "mkv",
                "Size": 21_474_836_480u64,
                "DirectStreamUrl": "/media/sample.mp4",
                "MediaStreams": [
                    {"Type": "Video", "Codec": "hevc", "Width": 3840, "Height": 2160, "VideoRange": "HDR", "VideoRangeType": "DOVIWithHDR10"},
                    {"Type": "Audio", "Codec": "aac", "Language": "eng", "Channels": 2, "IsDefault": false},
                    {"Type": "Audio", "Codec": "truehd", "Language": "ita", "Channels": 8, "IsDefault": true, "AudioSpatialFormat": "DolbyAtmos", "DisplayTitle": "Italiano TrueHD 7.1 Atmos"},
                    {"Type": "Subtitle", "Language": "eng"},
                    {"Type": "Subtitle", "Language": "ita"}
                ]
            },
            {
                "Id": "ms-1080p",
                "Name": "Versione 1080p (inventata)",
                "Container": "mkv",
                "Size": 3_221_225_472u64,
                "DirectStreamUrl": "/media/sample.mp4",
                "MediaStreams": [
                    {"Type": "Video", "Codec": "h264", "Width": 1920, "Height": 1080, "VideoRange": "SDR", "VideoRangeType": "SDR"},
                    {"Type": "Audio", "Codec": "eac3", "Language": "eng", "Channels": 6}
                ]
            },
            {
                "Id": "ms-probe",
                "Name": "Versione Probe 4K (inventata)",
                "Container": "mkv",
                "Size": 17_179_869_184u64,
                "DirectStreamUrl": "/media/sample.mp4",
                "MediaStreams": [
                    {"Type": "Video", "Codec": "hevc", "Width": 3840, "Height": 2160, "VideoRange": "HDR", "VideoRangeType": "DOVIWithHDR10"},
                    {"Type": "Audio", "Codec": "truehd", "Language": "ita", "Channels": 8, "IsDefault": true},
                    {"Type": "Audio", "Codec": "eac3", "Language": "eng", "Channels": 6},
                    {"Type": "Audio", "Codec": "eac3", "Language": "jpn", "Channels": 6},
                    {"Type": "Subtitle", "Language": "ita"},
                    {"Type": "Subtitle", "Language": "eng"},
                    {"Type": "Subtitle", "Language": "spa"},
                    {"Type": "Subtitle", "Language": "fra"}
                ],
                "aiostreams": {
                    "id": "aio-ms-probe",
                    "release": "Film.2024.2160p.BluRay.REMUX.DV.HDR10.IMAX.HEVC.TrueHD.Atmos-ITA.ENG.JPN",
                    "mediaInfoQuality": "probe",
                    "quality": "BluRay REMUX",
                    "editions": ["Extended"],
                    "service": "torbox",
                    "cached": true,
                    "resolution": "2160p",
                    "encode": "HEVC",
                    "visualTags": ["DV", "HDR10", "IMAX"],
                    "audioTags": ["Atmos", "TrueHD"],
                    "audioChannels": ["7.1"],
                    "languages": ["Italian", "English", "Japanese"]
                }
            },
            {
                "Id": "ms-indexer",
                "Name": "Versione Indexer 1080p (inventata)",
                "Container": "mkv",
                "Size": 8_589_934_592u64,
                "DirectStreamUrl": "/media/sample.mp4",
                "MediaStreams": [
                    {"Type": "Video", "Codec": "h264", "Width": 1920, "Height": 1080, "VideoRange": "SDR", "VideoRangeType": "SDR"}
                ],
                "aiostreams": {
                    "id": "aio-ms-indexer",
                    "release": "Film.2024.1080p.WEB-DL.AVC.DD+5.1-MULTI",
                    "mediaInfoQuality": "indexer",
                    "quality": "WEB-DL",
                    "service": "torbox",
                    "cached": false,
                    "resolution": "1080p",
                    "encode": "AVC",
                    "audioTags": ["DD+"],
                    "audioChannels": ["5.1"],
                    "languages": ["Italian", "Portuguese (Brazil)", "Latino", "Multi"]
                }
            },
            {
                "Id": "ms-addon",
                "Name": "Versione Addon 1080p (inventata)",
                "Container": "mkv",
                "Size": 6_442_450_944u64,
                "DirectStreamUrl": "/media/sample.mp4",
                "MediaStreams": [
                    {"Type": "Video", "Codec": "hevc", "Width": 1920, "Height": 1080, "VideoRange": "HDR", "VideoRangeType": "HDR10"}
                ],
                "aiostreams": {
                    "id": "aio-ms-addon",
                    "release": "Film.2024.1080p.WEBRip.HDR10.10bit.HEVC.DTS-HD.MA-ENG.DEU",
                    "mediaInfoQuality": "addon",
                    "quality": "WEBRip",
                    "service": "realdebrid",
                    "cached": true,
                    "resolution": "1080p",
                    "encode": "HEVC",
                    "visualTags": ["HDR10", "10bit"],
                    "audioTags": ["DTS-HD MA"],
                    "audioChannels": ["5.1"],
                    "languages": ["English", "German", "Dual Audio"]
                }
            },
            {
                "Id": "ms-senza-qualita",
                "Name": "Versione Senza Qualità 720p (inventata)",
                "Container": "mkv",
                "Size": 2_147_483_648u64,
                "DirectStreamUrl": "/media/sample.mp4",
                "MediaStreams": [
                    {"Type": "Video", "Codec": "h264", "Width": 1280, "Height": 720, "VideoRange": "SDR", "VideoRangeType": "SDR"}
                ],
                "aiostreams": {
                    "id": "aio-ms-senza-qualita",
                    "release": "Film.2024.720p.HDTV.AVC.AAC-ITA",
                    "quality": "HDTV",
                    "resolution": "720p",
                    "encode": "AVC",
                    "audioTags": ["AAC"],
                    "audioChannels": ["2.0"],
                    "languages": ["Italian"]
                }
            }
        ]
    })
}

fn item_image_file(dataset: &Dataset, item_id: &str, img_type: &str) -> Option<(String, &'static str)> {
    let lower = img_type.to_ascii_lowercase();
    if let Some(item) = dataset.resolve_item(item_id) {
        if item.always_404 {
            return None;
        }
        return match lower.as_str() {
            "primary" if item.has.primary => Some((poster_file(item.seed), "w300")),
            "logo" if item.has.logo => Some((logo_file(item), "w500")),
            "thumb" if item.has.thumb => Some((thumb_file(item.seed), "w560")),
            "backdrop" if item.has.backdrop => Some((backdrop_file(item.seed), "w960")),
            _ => None,
        };
    }
    if let Some(ep) = dataset.episodes.get(item_id) {
        if lower == "primary" && ep.own_image {
            return Some((still_file_for_id(&ep.id), "w360"));
        }
    }
    None
}

struct LogoSpec {
    iso: Option<&'static str>,
    file: String,
}

fn tmdb_logo_specs(item: &ItemInfo) -> Vec<LogoSpec> {
    match item.id.as_str() {
        MOVIE_NO_LOGO => vec![
            LogoSpec {
                iso: Some("it"),
                file: "logo_00.png".to_string(),
            },
            LogoSpec {
                iso: Some("en"),
                file: "logo_01.png".to_string(),
            },
            LogoSpec {
                iso: None,
                file: "logo_02.png".to_string(),
            },
        ],
        MOVIE_ONLY_BACKDROP => vec![LogoSpec {
            iso: Some("en"),
            file: "logo_03.png".to_string(),
        }],
        SERIES_NO_LOGO => vec![LogoSpec {
            iso: Some("it"),
            file: "logo_04.png".to_string(),
        }],
        _ if item.has.logo => vec![LogoSpec {
            iso: Some("it"),
            file: logo_file(item),
        }],
        _ => Vec::new(),
    }
}

fn language_allowed(iso: Option<&str>, filter: Option<&str>) -> bool {
    let Some(filter) = filter else {
        return true;
    };
    if filter.trim().is_empty() {
        return true;
    }
    filter.split(',').map(str::trim).any(|tok| {
        if tok == "null" {
            iso.is_none()
        } else {
            iso == Some(tok)
        }
    })
}

fn vote_average(seed: usize) -> f64 {
    5.0 + ((seed % 45) as f64) / 10.0
}

fn tmdb_element(
    assets: &'static Assets,
    file: &str,
    iso: Option<&'static str>,
    vote: f64,
) -> Value {
    let (width, height) = assets
        .images
        .get(file)
        .map(|a| (a.width, a.height))
        .unwrap_or((0, 0));
    json!({
        "file_path": format!("/{file}"),
        "iso_639_1": iso,
        "width": width,
        "height": height,
        "vote_average": vote,
    })
}

fn tmdb_id_value(tmdb_id: &str) -> Value {
    match tmdb_id.parse::<u64>() {
        Ok(n) => Value::from(n),
        Err(_) => Value::String(tmdb_id.to_string()),
    }
}

fn tmdb_item_images_json(
    assets: &'static Assets,
    item: &ItemInfo,
    filter: Option<&str>,
) -> Value {
    let logos: Vec<Value> = tmdb_logo_specs(item)
        .into_iter()
        .filter(|s| language_allowed(s.iso, filter))
        .map(|s| tmdb_element(assets, &s.file, s.iso, vote_average(item.seed)))
        .collect();
    let mut backdrops = Vec::new();
    if item.has.backdrop && language_allowed(None, filter) {
        backdrops.push(tmdb_element(
            assets,
            &backdrop_file(item.seed),
            None,
            vote_average(item.seed + 7),
        ));
    }
    let mut posters = Vec::new();
    if item.has.primary && language_allowed(Some("it"), filter) {
        posters.push(tmdb_element(
            assets,
            &poster_file(item.seed),
            Some("it"),
            vote_average(item.seed + 13),
        ));
    }
    json!({
        "id": tmdb_id_value(&item.tmdb_id),
        "logos": logos,
        "backdrops": backdrops,
        "posters": posters,
    })
}

fn counts_as_open_image(host: MockHost, method: &str, path: &str) -> bool {
    if method != "GET" && method != "HEAD" {
        return false;
    }
    match host {
        MockHost::Instance => {
            let Some(rest) = path.strip_prefix("/jellyfin") else {
                return false;
            };
            let Some(segs) = path_segments(rest) else {
                return false;
            };
            parse_item_image_from_segs(&segs).is_some()
        }
        MockHost::Images => {
            let Some(rest) = path.strip_prefix("/t/p/") else {
                return false;
            };
            match rest.split_once('/') {
                Some((size, file)) => !size.is_empty() && !file.is_empty() && !file.contains('/'),
                None => false,
            }
        }
    }
}

fn read_request(
    stream: &TcpStream,
    state: &ServerState,
    host: MockHost,
) -> Option<(String, String, Vec<(String, String)>, Vec<u8>, usize)> {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
        return None;
    }
    let line = request_line.trim_end_matches(['\r', '\n']);
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    if method.is_empty() {
        return None;
    }
    let mut headers: Vec<(String, String)> = Vec::new();
    for _ in 0..200 {
        let mut header_line = String::new();
        match reader.read_line(&mut header_line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let trimmed = header_line.trim_end_matches(['\r', '\n']);
                if trimmed.is_empty() {
                    break;
                }
                if let Some((k, v)) = trimmed.split_once(':') {
                    headers.push((k.trim().to_string(), v.trim().to_string()));
                }
            }
        }
    }
    let received_at = Instant::now();
    let record_index = state.record(RecordedRequest {
        host,
        method: method.clone(),
        target: target.clone(),
        headers: headers.clone(),
        received_at,
        answered_at: None,
    });
    let content_length = header_value(&headers, "Content-Length")
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(0)
        .min(16 * 1024 * 1024);
    let mut body = vec![0u8; content_length];
    if !body.is_empty() && reader.read_exact(&mut body).is_err() {
        return None;
    }
    Some((method, target, headers, body, record_index))
}

fn handle_connection(stream: TcpStream, state: Arc<ServerState>, host: MockHost) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let Some((method, target, headers, body, record_index)) =
        read_request(&stream, &state, host)
    else {
        return;
    };
    {
        let mut held = state.hold_answers.lock().unwrap();
        while *held && !state.stopped.load(Ordering::Acquire) {
            held = state.hold_cv.wait(held).unwrap();
        }
    }
    if state.close_connections.load(Ordering::Acquire) {
        state.mark_answered(record_index);
        return;
    }
    let path = target.split('?').next().unwrap_or("/").to_string();
    let is_head = method == "HEAD";
    let counted_image = counts_as_open_image(host, &method, &path);
    if counted_image {
        let open = state.open_image_requests.fetch_add(1, Ordering::SeqCst) + 1;
        state.max_open_image_requests.fetch_max(open, Ordering::SeqCst);
    }
    let action = match host {
        MockHost::Instance => dispatch_instance(&state, &method, &target, &path, &headers, &body),
        MockHost::Images => dispatch_images(&state, &method, &target, &path, &headers),
    };
    state.mark_answered(record_index);
    if counted_image {
        state.open_image_requests.fetch_sub(1, Ordering::SeqCst);
    }
    let mut stream = stream;
    match action {
        Action::Response(resp) => {
            let extra: Vec<(&str, &str)> = resp
                .headers
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            write_response(
                &mut stream,
                resp.status,
                resp.content_type,
                resp.body.as_slice(),
                is_head,
                &extra,
            );
        }
        Action::Mp4 { range } => {
            serve_ranged_mp4(
                &mut stream,
                &state.assets.sample_mp4,
                range.as_deref(),
                is_head,
            );
        }
    }
}

fn dispatch_instance(
    state: &ServerState,
    method: &str,
    target: &str,
    path: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Action {
    if state.refuse_unauthorized.load(Ordering::Acquire) {
        return Action::Response(unauthorized());
    }
    let is_head = method == "HEAD";
    let is_get = method == "GET" || is_head;

    if path == "/api/v1/user" {
        if !is_get {
            return Action::Response(not_found());
        }
        return match basic_auth_user(headers) {
            Some(user) => Action::Response(HttpResponse::json(
                "200 OK",
                api_user_json(state, user),
            )),
            None => Action::Response(HttpResponse::json(
                "401 Unauthorized",
                json!({"success": false, "detail": "Unauthorized", "data": null}),
            )),
        };
    }

    let Some(rest) = path.strip_prefix("/jellyfin") else {
        return Action::Response(not_found());
    };
    let Some(segs) = path_segments(rest) else {
        return Action::Response(not_found());
    };

    if method == "POST" && segs.len() == 2 && segs[0] == "Users" && segs[1] == "AuthenticateByName"
    {
        let parsed = serde_json::from_slice::<Value>(body).ok();
        let username = parsed
            .as_ref()
            .and_then(|v| v.get("Username"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let pw = parsed
            .as_ref()
            .and_then(|v| v.get("Pw"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if let Some(user) = USERS
            .iter()
            .find(|u| u.uuid == username && u.pass == pw)
        {
            let token = if state.rotate_tokens.load(Ordering::Acquire) {
                let n = state.login_seq.fetch_add(1, Ordering::Relaxed) + 1;
                let token = format!("{}-{n}", user.auth_token);
                state
                    .issued_tokens
                    .lock()
                    .unwrap()
                    .insert(token.clone(), user.id.to_string());
                token
            } else {
                user.auth_token.to_string()
            };
            return Action::Response(HttpResponse::json(
                "200 OK",
                auth_response(user, &token),
            ));
        }
        return Action::Response(HttpResponse::json(
            "401 Unauthorized",
            json!({"success": false, "error": "Unauthorized"}),
        ));
    }

    if is_get {
        if let Some((item_id, img_type)) = parse_item_image_from_segs(&segs) {
            if let Some((file, size)) = item_image_file(&state.assets.dataset, &item_id, &img_type)
            {
                let delay = state.image_delay();
                if !delay.is_zero() {
                    thread::sleep(delay);
                }
                let poster_segment = if img_type.eq_ignore_ascii_case("primary")
                    && state.assets.dataset.resolve_item(&item_id).is_some()
                {
                    state.poster_segment()
                } else {
                    None
                };
                let size = poster_segment.unwrap_or_else(|| size.to_string());
                let location = format!("{}/t/p/{}/{}", state.images_origin, size, file);
                return Action::Response(
                    HttpResponse::empty("302 Found", "text/plain")
                        .with_header("Location", location),
                );
            }
            return Action::Response(HttpResponse::empty("404 Not Found", "text/plain"));
        }
        if let Some(uid) = user_avatar_id(&segs) {
            if let Some(idx) = USERS.iter().position(|u| u.id == uid) {
                let name = format!("avatar_{}.png", idx + 1);
                if let Some(asset) = state.assets.images.get(&name) {
                    return Action::Response(HttpResponse::static_bytes(
                        "200 OK",
                        "image/png",
                        asset.bytes.as_slice(),
                    ));
                }
            }
            return Action::Response(HttpResponse::empty("404 Not Found", "text/plain"));
        }
        if segs.len() == 2 && segs[0] == "media" && segs[1] == "sample.mp4" {
            return Action::Mp4 {
                range: header_value(headers, "Range").map(str::to_string),
            };
        }
    }

    if method == "POST" && segs.len() == 2 && segs[0] == "AIOStreams" && segs[1] == "Token" {
        if !is_authorized(state, target, headers) {
            return Action::Response(unauthorized());
        }
        let parsed = serde_json::from_slice::<Value>(body).ok();
        let user_id = parsed
            .as_ref()
            .and_then(|v| v.get("UserId"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if let Some(user) = USERS.iter().find(|u| u.id == user_id) {
            return Action::Response(HttpResponse::json(
                "200 OK",
                auth_response(user, user.profile_token),
            ));
        }
        return Action::Response(HttpResponse::empty("404 Not Found", "text/plain"));
    }

    if is_get {
        if segs.len() == 3 && segs[0] == "UserItems" && segs[2] == "UserData" {
            if !is_authorized(state, target, headers) {
                return Action::Response(unauthorized());
            }
            let dataset = &state.assets.dataset;
            let item_id = &segs[1];
            if dataset.resolve_item(item_id).is_none()
                && !dataset.episodes.contains_key(item_id)
            {
                return Action::Response(HttpResponse::empty("404 Not Found", "text/plain"));
            }
            let owner = request_owner(state, target, headers);
            let marks = state
                .item_marks
                .lock()
                .unwrap()
                .get(&(owner, item_id.clone()))
                .copied()
                .unwrap_or_default();
            let mut payload = serde_json::Map::new();
            payload.insert("IsFavorite".to_string(), json!(marks.favorite));
            if let Some(likes) = marks.likes {
                payload.insert("Likes".to_string(), json!(likes));
            }
            if let Some(rating) = marks.rating {
                payload.insert("Rating".to_string(), json!(rating));
            }
            return Action::Response(HttpResponse::json(
                "200 OK",
                Value::Object(payload),
            ));
        }
        if segs.len() == 1 && segs[0] == "Users" {
            if !is_authorized(state, target, headers) {
                return Action::Response(unauthorized());
            }
            return Action::Response(HttpResponse::json("200 OK", users_json()));
        }
        if segs.len() == 3 && segs[0] == "Users" && segs[2] == "Views" {
            if !is_authorized(state, target, headers) {
                return Action::Response(unauthorized());
            }
            if !user_exists(&segs[1]) {
                return Action::Response(HttpResponse::empty("404 Not Found", "text/plain"));
            }
            return Action::Response(HttpResponse::json(
                "200 OK",
                views_json(&state.assets.dataset),
            ));
        }
        if segs.len() == 4
            && segs[0] == "Users"
            && segs[2] == "Items"
            && segs[3] == "Resume"
        {
            if !is_authorized(state, target, headers) {
                return Action::Response(unauthorized());
            }
            if !user_exists(&segs[1]) {
                return Action::Response(HttpResponse::empty("404 Not Found", "text/plain"));
            }
            let override_ids = state.profile_resume.lock().unwrap().get(&segs[1]).cloned();
            return Action::Response(HttpResponse::json(
                "200 OK",
                resume_json(&state.assets.dataset, override_ids.as_deref()),
            ));
        }
        if segs.len() == 4 && segs[0] == "Users" && segs[2] == "Items" {
            if !is_authorized(state, target, headers) {
                return Action::Response(unauthorized());
            }
            if !user_exists(&segs[1]) {
                return Action::Response(HttpResponse::empty("404 Not Found", "text/plain"));
            }
            let dataset = &state.assets.dataset;
            if let Some(item) = item_json_for_id(dataset, &segs[3]) {
                return Action::Response(HttpResponse::json("200 OK", item));
            }
            if let Some(ep) = dataset.episodes.get(&segs[3]) {
                return Action::Response(HttpResponse::json(
                    "200 OK",
                    episode_json(dataset, ep),
                ));
            }
            return Action::Response(HttpResponse::empty("404 Not Found", "text/plain"));
        }
        if segs.len() == 3 && segs[0] == "Users" && segs[2] == "Items" {
            if !is_authorized(state, target, headers) {
                return Action::Response(unauthorized());
            }
            if !user_exists(&segs[1]) {
                return Action::Response(HttpResponse::empty("404 Not Found", "text/plain"));
            }
            return handle_items_query(
                state,
                target,
                &segs[1],
                &request_owner(state, target, headers),
            );
        }
        if segs.len() == 3 && segs[0] == "Shows" && segs[2] == "Seasons" {
            if !is_authorized(state, target, headers) {
                return Action::Response(unauthorized());
            }
            let dataset = &state.assets.dataset;
            if let Some(series) = dataset
                .resolve_item(&segs[1])
                .filter(|it| it.kind == ItemKind::Series)
            {
                let items = [1u32, 2u32]
                    .iter()
                    .map(|&n| {
                        json!({
                            "Id": season_id(&series.id, n),
                            "Name": format!("Stagione {n}"),
                            "Type": "Season",
                            "IndexNumber": n,
                        })
                    })
                    .collect::<Vec<_>>();
                return Action::Response(HttpResponse::json(
                    "200 OK",
                    json!({"Items": items}),
                ));
            }
            return Action::Response(HttpResponse::empty("404 Not Found", "text/plain"));
        }
        if segs.len() == 3 && segs[0] == "Shows" && segs[2] == "Episodes" {
            if !is_authorized(state, target, headers) {
                return Action::Response(unauthorized());
            }
            let dataset = &state.assets.dataset;
            let Some(series) = dataset
                .resolve_item(&segs[1])
                .filter(|it| it.kind == ItemKind::Series)
            else {
                return Action::Response(HttpResponse::empty("404 Not Found", "text/plain"));
            };
            let season_param = query_param(target, "SeasonId").unwrap_or_default();
            let Some(season_num) = [1u32, 2u32]
                .into_iter()
                .find(|&n| season_id(&series.id, n) == season_param)
            else {
                return Action::Response(HttpResponse::empty("404 Not Found", "text/plain"));
            };
            let mut items = Vec::with_capacity(8);
            let changed = state.episodes_changed.load(Ordering::Acquire);
            for ep in 1..=8u32 {
                if let Some(ep_id) = dataset
                    .episode_index
                    .get(&(series.id.clone(), season_num, ep))
                    .and_then(|id| dataset.episodes.get(id))
                {
                    let mut obj = episode_json(dataset, ep_id);
                    if changed {
                        if let Some(name) = obj["Name"].as_str() {
                            obj["Name"] = json!(format!("{name} - Nuovo"));
                        }
                    }
                    items.push(obj);
                }
            }
            return Action::Response(HttpResponse::json("200 OK", json!({"Items": items})));
        }
        if segs.len() == 2 && segs[0] == "Shows" && segs[1] == "NextUp" {
            if !is_authorized(state, target, headers) {
                return Action::Response(unauthorized());
            }
            let delay = state.next_up_delay();
            if !delay.is_zero() {
                thread::sleep(delay);
            }
            if state.take_next_up_failure() {
                return Action::Response(HttpResponse::json(
                    "500 Internal Server Error",
                    json!({"error": "mock next up failure"}),
                ));
            }
            let dataset = &state.assets.dataset;
            let series_id = query_param(target, "SeriesId").unwrap_or_default();
            let chosen = state.series_next_up.lock().unwrap().get(&series_id).cloned();
            let override_ids = if chosen.is_some() {
                None
            } else {
                let user_id = query_param(target, "UserId").unwrap_or_default();
                state.profile_resume.lock().unwrap().get(&user_id).cloned()
            };
            let mut payload = next_up_json(
                dataset,
                &series_id,
                override_ids.as_deref(),
                chosen.as_deref(),
            );
            if state.next_up_unstarted.load(Ordering::Acquire) {
                if let Some(items) = payload["Items"].as_array_mut() {
                    for item in items {
                        item["UserData"] = json!({
                            "PlayedPercentage": 0.0,
                            "PlaybackPositionTicks": 0,
                        });
                    }
                }
            }
            return Action::Response(HttpResponse::json("200 OK", payload));
        }
    }

    if method == "POST" && segs.len() == 3 && segs[0] == "Items" && segs[2] == "PlaybackInfo" {
        if !is_authorized(state, target, headers) {
            return Action::Response(unauthorized());
        }
        let dataset = &state.assets.dataset;
        if dataset.resolve_item(&segs[1]).is_some() || dataset.episodes.contains_key(&segs[1]) {
            return Action::Response(HttpResponse::json("200 OK", playback_info_json()));
        }
        return Action::Response(HttpResponse::empty("404 Not Found", "text/plain"));
    }

    if method == "POST"
        && segs.len() >= 2
        && segs[0] == "Sessions"
        && segs[1] == "Playing"
        && (segs.len() == 2 || (segs.len() == 3 && (segs[2] == "Progress" || segs[2] == "Stopped")))
    {
        if !is_authorized(state, target, headers) {
            return Action::Response(unauthorized());
        }
        return Action::Response(HttpResponse::empty("204 No Content", "text/plain"));
    }

    if method == "POST" || method == "DELETE" {
        if segs.len() == 2 && segs[0] == "UserFavoriteItems" {
            if !is_authorized(state, target, headers) {
                return Action::Response(unauthorized());
            }
            let owner = request_owner(state, target, headers);
            let mut marks = state.item_marks.lock().unwrap();
            marks
                .entry((owner, segs[1].clone()))
                .or_default()
                .favorite = method == "POST";
            return Action::Response(HttpResponse::empty("204 No Content", "text/plain"));
        }
        if segs.len() == 3 && segs[0] == "UserItems" && segs[2] == "Rating" {
            if !is_authorized(state, target, headers) {
                return Action::Response(unauthorized());
            }
            let owner = request_owner(state, target, headers);
            let mut marks = state.item_marks.lock().unwrap();
            let entry = marks.entry((owner, segs[1].clone())).or_default();
            if method == "POST" {
                match query_param(target, "Likes").as_deref() {
                    Some("true") => {
                        entry.likes = Some(true);
                        entry.rating = None;
                    }
                    Some("false") => {
                        entry.likes = Some(false);
                        entry.rating = None;
                    }
                    _ => {}
                }
            } else {
                entry.likes = None;
                entry.rating = None;
            }
            return Action::Response(HttpResponse::empty("204 No Content", "text/plain"));
        }
        let matches_action = (segs.len() == 2
            && (segs[0] == "UserFavoriteItems" || segs[0] == "UserPlayedItems"))
            || (segs.len() == 3
                && segs[0] == "UserItems"
                && (segs[2] == "Rating" || segs[2] == "UserData"));
        if matches_action {
            if !is_authorized(state, target, headers) {
                return Action::Response(unauthorized());
            }
            return Action::Response(HttpResponse::empty("204 No Content", "text/plain"));
        }
    }

    Action::Response(HttpResponse::empty("404 Not Found", "text/plain"))
}

fn handle_items_query(
    state: &ServerState,
    target: &str,
    user_id: &str,
    owner: &str,
) -> Action {
    if query_param(target, "Filters").as_deref() == Some("IsPlayed") {
        return handle_watched_query(state, target, user_id, owner);
    }
    let dataset = &state.assets.dataset;
    let limit = query_param(target, "Limit").and_then(|v| v.parse::<usize>().ok());
    let parent = query_param(target, "ParentId");
    if parent.is_some() {
        let delay = state.catalog_delay();
        if !delay.is_zero() {
            thread::sleep(delay);
        }
        if state.take_catalog_failure() {
            return Action::Response(HttpResponse::json(
                "500 Internal Server Error",
                json!({"error": "mock catalog failure"}),
            ));
        }
    }
    let mut ids: Vec<String> = if let Some(term) = query_param(target, "SearchTerm") {
        let needle = term.to_lowercase();
        dataset
            .all_title_ids
            .iter()
            .filter(|id| {
                dataset
                    .items
                    .get(*id)
                    .map(|it| it.name.to_lowercase().contains(&needle))
                    .unwrap_or(false)
            })
            .cloned()
            .collect()
    } else if let Some(parent) = parent {
        match dataset.catalogs.iter().find(|c| c.id == parent) {
            Some(catalog) => {
                let base = &catalog.item_ids;
                let size = state.catalog_size();
                let count = if size == 0 { base.len() } else { size };
                let mut all = Vec::with_capacity(count);
                for i in 0..count {
                    let base_id = &base[i % base.len()];
                    if i < base.len() {
                        all.push(base_id.clone());
                    } else {
                        all.push(made_item_id(base_id, i / base.len()));
                    }
                }
                let start = if state.ignores_start_index() {
                    0
                } else {
                    query_param(target, "StartIndex")
                        .and_then(|v| v.parse::<usize>().ok())
                        .unwrap_or(0)
                };
                let changed = state.catalog_changed.load(Ordering::Acquire);
                if state.catalog_reversed.load(Ordering::Acquire) {
                    all.reverse();
                }
                all.into_iter()
                    .map(|id| {
                        if changed && made_item_origin(&id).is_none() {
                            made_item_id(&id, 1)
                        } else {
                            id
                        }
                    })
                    .skip(start)
                    .collect()
            }
            None => Vec::new(),
        }
    } else {
        dataset.all_title_ids.clone()
    };
    let max_page = state.max_page();
    let limit = match (limit, max_page) {
        (Some(limit), 0) => Some(limit),
        (Some(limit), max_page) => Some(limit.min(max_page)),
        (None, 0) => None,
        (None, max_page) => Some(max_page),
    };
    if let Some(limit) = limit {
        ids.truncate(limit);
    }
    let items: Vec<Value> = ids
        .iter()
        .filter_map(|id| item_json_for_id(dataset, id))
        .collect();
    Action::Response(HttpResponse::json("200 OK", json!({"Items": items})))
}

/// Played films of the user in the path, in the configured order, each marked played.
/// Like the real server the token decides whose data this is: another user's token is refused.
fn handle_watched_query(
    state: &ServerState,
    target: &str,
    user_id: &str,
    owner: &str,
) -> Action {
    if owner != user_id {
        return Action::Response(HttpResponse::empty("403 Forbidden", "text/plain"));
    }
    let delay = state.watched_delay();
    if !delay.is_zero() {
        thread::sleep(delay);
    }
    if state.take_watched_failure() {
        return Action::Response(HttpResponse::json(
            "500 Internal Server Error",
            json!({"error": "mock watched failure"}),
        ));
    }
    let dataset = &state.assets.dataset;
    let ids = state
        .profile_watched
        .lock()
        .unwrap()
        .get(user_id)
        .cloned()
        .unwrap_or_default();
    let limit = query_param(target, "Limit").and_then(|v| v.parse::<usize>().ok());
    let items: Vec<Value> = ids
        .iter()
        .take(limit.unwrap_or(usize::MAX))
        .filter_map(|id| {
            let mut obj = if let Some(item) = dataset.items.get(id) {
                movie_series_json(item)
            } else if let Some(ep) = dataset.episodes.get(id) {
                episode_json(dataset, ep)
            } else {
                let (base, copy) = dataset.resolve_item_with_copy(id)?;
                movie_series_json_as(base, id, &made_item_name(base, copy?))
            };
            obj["UserData"] = json!({"Played": true});
            Some(obj)
        })
        .collect();
    Action::Response(HttpResponse::json("200 OK", json!({"Items": items})))
}

/// Nominal bytes a `/t/p/<segment>/<file>` download occupies on the shared image link.
/// 237, 189 and 73 KB come from pictures of a real cache; the others are estimates.
fn nominal_image_bytes(segment: &str) -> u64 {
    const KB: u64 = 1024;
    if segment.starts_with("w1000_and_h1500_") || segment == "original" {
        237 * KB
    } else {
        match segment {
            "w780" => 140 * KB,
            "w500" => 73 * KB,
            "w342" => 35 * KB,
            "w1280" => 189 * KB,
            _ => 40 * KB,
        }
    }
}

fn dispatch_images(
    state: &ServerState,
    method: &str,
    target: &str,
    path: &str,
    headers: &[(String, String)],
) -> Action {
    let is_get = method == "GET" || method == "HEAD";
    if is_get {
        if let Some(rest) = path.strip_prefix("/t/p/") {
            if let Some((segment, file)) = rest.split_once('/') {
                if !file.contains('/') {
                    if segment == "w500"
                        && state.fail_w500_images.load(Ordering::Acquire)
                    {
                        return Action::Response(HttpResponse::empty(
                            "404 Not Found",
                            "text/plain",
                        ));
                    }
                    if let Some(asset) = state.assets.images.get(file) {
                        let delay = state.image_delay();
                        if !delay.is_zero() {
                            thread::sleep(delay);
                        }
                        let bandwidth = state.image_bandwidth();
                        if bandwidth > 0 {
                            let _link = state.image_link.lock().unwrap();
                            let seconds = nominal_image_bytes(segment) as f64 / bandwidth as f64;
                            if seconds > 0.0 {
                                thread::sleep(Duration::from_secs_f64(seconds));
                            }
                        }
                        return Action::Response(HttpResponse::static_bytes(
                            "200 OK",
                            "image/png",
                            asset.bytes.as_slice(),
                        ));
                    }
                    return Action::Response(HttpResponse::empty("404 Not Found", "text/plain"));
                }
            }
            return Action::Response(HttpResponse::empty("404 Not Found", "text/plain"));
        }
    }
    if path.starts_with("/3/") {
        if state.tmdb_limited.load(Ordering::Acquire) {
            return Action::Response(
                HttpResponse::json(
                    "429 Too Many Requests",
                    json!({"success": false, "status_code": 25, "status_message": "Too many requests."}),
                )
                .with_header("Retry-After", "7".to_string()),
            );
        }
        if state.tmdb_rejects.load(Ordering::Acquire) {
            return Action::Response(tmdb_unauthorized());
        }
        if !is_get {
            return Action::Response(tmdb_not_found());
        }
        if !tmdb_authorized(target, headers) {
            return Action::Response(tmdb_unauthorized());
        }
        return dispatch_tmdb(state, target, path);
    }
    Action::Response(HttpResponse::empty("404 Not Found", "text/plain"))
}

fn dispatch_tmdb(state: &ServerState, target: &str, path: &str) -> Action {
    let dataset = &state.assets.dataset;
    let assets = state.assets;
    let filter = query_param(target, "include_image_language");
    let Some(segs) = path_segments(path) else {
        return Action::Response(tmdb_not_found());
    };
    let parts: Vec<&str> = segs.iter().map(String::as_str).collect();

    if parts.len() == 4
        && parts[0] == "3"
        && parts[3] == "images"
        && (parts[1] == "movie" || parts[1] == "tv")
    {
        let wanted = if parts[1] == "movie" {
            ItemKind::Movie
        } else {
            ItemKind::Series
        };
        let id = parts[2];
        return match dataset
            .by_tmdb
            .get(id)
            .and_then(|item_id| dataset.items.get(item_id))
            .filter(|it| it.kind == wanted)
        {
            Some(item) => Action::Response(HttpResponse::json(
                "200 OK",
                tmdb_item_images_json(assets, item, filter.as_deref()),
            )),
            None => Action::Response(tmdb_not_found()),
        };
    }

    if parts.len() == 3 && parts[0] == "3" && (parts[1] == "movie" || parts[1] == "tv") {
        let series = parts[1] == "tv";
        let open = state.open_tmdb_facts.fetch_add(1, Ordering::SeqCst) + 1;
        state.max_open_tmdb_facts.fetch_max(open, Ordering::SeqCst);
        let action = tmdb_title_facts(state, target, series, parts[2]);
        state.open_tmdb_facts.fetch_sub(1, Ordering::SeqCst);
        return action;
    }

    if parts.len() == 4
        && parts[0] == "3"
        && parts[1] == "trending"
        && parts[3] == "week"
        && (parts[2] == "movie" || parts[2] == "tv")
    {
        let series = parts[2] == "tv";
        let open = state.open_tmdb_facts.fetch_add(1, Ordering::SeqCst) + 1;
        state.max_open_tmdb_facts.fetch_max(open, Ordering::SeqCst);
        let action = tmdb_trending(state, series);
        state.open_tmdb_facts.fetch_sub(1, Ordering::SeqCst);
        return action;
    }

    if parts.len() == 8
        && parts[0] == "3"
        && parts[1] == "tv"
        && parts[3] == "season"
        && parts[5] == "episode"
        && parts[7] == "images"
    {
        let Some(series) = dataset
            .by_tmdb
            .get(parts[2])
            .and_then(|item_id| dataset.items.get(item_id))
            .filter(|it| it.kind == ItemKind::Series)
        else {
            return Action::Response(tmdb_not_found());
        };
        let (Ok(season), Ok(episode)) = (parts[4].parse::<u32>(), parts[6].parse::<u32>())
        else {
            return Action::Response(tmdb_not_found());
        };
        if !(1..=2).contains(&season) || !(1..=8).contains(&episode) {
            return Action::Response(tmdb_not_found());
        }
        let Some(ep) = dataset
            .episode_index
            .get(&(series.id.clone(), season, episode))
            .and_then(|id| dataset.episodes.get(id))
        else {
            return Action::Response(tmdb_not_found());
        };
        let mut stills = Vec::new();
        if !ep.own_image && language_allowed(None, filter.as_deref()) {
            let file = still_file_for_id(&ep.id);
            stills.push(tmdb_element(
                assets,
                &file,
                None,
                vote_average(series.seed + episode as usize),
            ));
        }
        return Action::Response(HttpResponse::json(
            "200 OK",
            json!({
                "id": tmdb_id_value(&series.tmdb_id),
                "stills": stills,
            }),
        ));
    }

    if parts.len() == 3 && parts[0] == "3" && parts[1] == "find" {
        if let Some(item) = dataset
            .by_imdb
            .get(parts[2])
            .and_then(|item_id| dataset.items.get(item_id))
        {
            let id_value = tmdb_id_value(&item.tmdb_id);
            let body = match item.kind {
                ItemKind::Movie => json!({
                    "movie_results": [{"id": id_value}],
                    "tv_results": [],
                }),
                ItemKind::Series => json!({
                    "movie_results": [],
                    "tv_results": [{"id": id_value}],
                }),
            };
            return Action::Response(HttpResponse::json("200 OK", body));
        }
        let found = state.tmdb_found.lock().unwrap();
        let movie_entry = found.get(&(false, parts[2].to_string()));
        let tv_entry = found.get(&(true, parts[2].to_string()));
        if movie_entry.is_some() || tv_entry.is_some() {
            let results = |entry: Option<&Option<String>>| -> Value {
                match entry {
                    Some(Some(id)) => json!([{"id": tmdb_id_value(id)}]),
                    _ => json!([]),
                }
            };
            let body = json!({
                "movie_results": results(movie_entry),
                "tv_results": results(tv_entry),
            });
            return Action::Response(HttpResponse::json("200 OK", body));
        }
        return Action::Response(tmdb_not_found());
    }

    Action::Response(tmdb_not_found())
}

fn tmdb_trending(state: &ServerState, series: bool) -> Action {
    let delay = state.tmdb_facts_delay();
    if !delay.is_zero() {
        thread::sleep(delay);
    }
    if state.take_tmdb_facts_failure() {
        return Action::Response(HttpResponse::json(
            "500 Internal Server Error",
            json!({"error": "mock tmdb facts failure"}),
        ));
    }
    let body = state
        .tmdb_trending
        .lock()
        .unwrap()
        .get(&series)
        .cloned()
        .unwrap_or_else(|| json!({"results": []}));
    Action::Response(HttpResponse::json("200 OK", body))
}

fn tmdb_title_facts(state: &ServerState, target: &str, series: bool, tmdb_id: &str) -> Action {
    let delay = state.tmdb_facts_delay();
    if !delay.is_zero() {
        thread::sleep(delay);
    }
    if state.take_tmdb_facts_failure() {
        return Action::Response(HttpResponse::json(
            "500 Internal Server Error",
            json!({"error": "mock tmdb facts failure"}),
        ));
    }
    let wants_credits =
        query_param(target, "append_to_response").is_some_and(|v| v.contains("credits"));
    let override_body = state
        .tmdb_titles
        .lock()
        .unwrap()
        .get(&(series, tmdb_id.to_string()))
        .cloned();
    if let Some(mut body) = override_body {
        if !series && !wants_credits {
            if let Value::Object(map) = &mut body {
                map.remove("credits");
            }
        }
        return Action::Response(HttpResponse::json("200 OK", body));
    }
    let dataset = &state.assets.dataset;
    let wanted = if series {
        ItemKind::Series
    } else {
        ItemKind::Movie
    };
    let Some(item) = dataset
        .by_tmdb
        .get(tmdb_id)
        .and_then(|item_id| dataset.items.get(item_id))
        .filter(|it| it.kind == wanted)
    else {
        return Action::Response(tmdb_not_found());
    };
    let body = if series {
        if item.id == SERIES_WITH_LOGO {
            let first_air_date = item
                .premiere_date
                .as_deref()
                .and_then(|date| date.get(..10))
                .unwrap_or("");
            let last_episode = crate::tmdb_titles::date_from_days(utc_today_days() - 3);
            json!({
                "id": tmdb_id_value(&item.tmdb_id),
                "first_air_date": first_air_date,
                "last_episode_to_air": {"air_date": last_episode},
            })
        } else {
            json!({
                "id": tmdb_id_value(&item.tmdb_id),
                "first_air_date": "",
                "last_episode_to_air": null,
            })
        }
    } else {
        let mut body = json!({
            "id": tmdb_id_value(&item.tmdb_id),
            "release_date": "",
        });
        if wants_credits {
            body["credits"] = json!({"cast": [], "crew": []});
        }
        body
    };
    Action::Response(HttpResponse::json("200 OK", body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use crate::aiostreams::{AioStreamsClient, ItemMarks};
    use crate::types::ImageRgba;
    use std::io::Write;
    use std::sync::Barrier;

    fn authority(url: &str) -> &str {
        url.strip_prefix("http://").unwrap_or(url)
    }

    static CACHE_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

    fn cache_temp_dir(name: &str) -> std::path::PathBuf {
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let d = base.join(format!(
            "sf_mock_image_cache_{name}_{}_{}",
            std::process::id(),
            CACHE_TMP_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn image_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        let Ok(entries) = std::fs::read_dir(dir.join("images")) else {
            return Vec::new();
        };
        entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("img"))
            .collect()
    }

    fn raw_http(
        authority: &str,
        method: &str,
        target: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> (u16, HashMap<String, String>, Vec<u8>) {
        let mut stream = TcpStream::connect(authority).expect("connect mock server");
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
        let mut req = format!("{method} {target} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n");
        for (k, v) in headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        if !body.is_empty() || method == "POST" || method == "DELETE" || method == "PUT" {
            req.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        req.push_str("\r\n");
        stream.write_all(req.as_bytes()).expect("write request");
        if !body.is_empty() {
            stream.write_all(body).expect("write body");
        }
        stream.flush().expect("flush request");
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).expect("read response");
        let head_end = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("response header terminator");
        let head = String::from_utf8_lossy(&raw[..head_end]);
        let body_bytes = raw[head_end + 4..].to_vec();
        let mut lines = head.split("\r\n");
        let status_line = lines.next().unwrap_or("");
        let status = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        let mut hdr_map = HashMap::new();
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                hdr_map.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }
        (status, hdr_map, body_bytes)
    }

    fn login_token(server: &MockJellyfinServer) -> String {
        let cfg = server.default_config();
        let payload = json!({"Username": cfg.uuid, "Pw": cfg.password}).to_string();
        let (status, _headers, body) = raw_http(
            authority(server.origin()),
            "POST",
            "/jellyfin/Users/AuthenticateByName",
            &[],
            payload.as_bytes(),
        );
        assert_eq!(status, 200);
        let v: Value = serde_json::from_slice(&body).expect("auth json");
        v["AccessToken"].as_str().expect("token").to_string()
    }

    fn item_for(id: &str) -> &'static ItemInfo {
        assets().dataset.items.get(id).expect("known mock item")
    }

    fn pixel(img: &ImageRgba, x: u32, y: u32) -> [u8; 4] {
        let idx = ((y * img.width + x) * 4) as usize;
        [
            img.pixels[idx],
            img.pixels[idx + 1],
            img.pixels[idx + 2],
            img.pixels[idx + 3],
        ]
    }

    fn opaque_count(img: &ImageRgba) -> usize {
        img.pixels.chunks_exact(4).filter(|p| p[3] > 0).count()
    }

    fn fetch_item_image(
        server: &MockJellyfinServer,
        client: &AioStreamsClient,
        id: &str,
        img_type: &str,
    ) -> ImageRgba {
        let url = format!(
            "{}/Items/{}/Images/{}?maxWidth=500&quality=78",
            server.base_url(),
            id,
            img_type
        );
        client.fetch_image(&url).expect("image fetch")
    }

    #[test]
    fn client_gets_36_catalogs_hero_resume_episodes_and_two_stream_versions() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let client = AioStreamsClient::new(server.default_config());

        let manifest = client.fetch_manifest().expect("manifest");
        assert_eq!(manifest.catalogs.len(), 36);
        assert_eq!(manifest.catalogs[0].media_type, "movie");
        assert_eq!(manifest.catalogs[1].media_type, "series");
        assert!(manifest
            .catalogs
            .iter()
            .all(|c| c.name != "Genere Obbligatorio" && c.name != "Canali TV in Diretta"));

        let first = &manifest.catalogs[0];
        let hero_items = client
            .fetch_catalog(&first.media_type, &first.id)
            .expect("first catalog");
        assert_eq!(hero_items.len(), 24);
        assert_eq!(hero_items[0].id, MOVIE_LOGO_WIDE);
        let hero_ids: Vec<&str> = hero_items[..9].iter().map(|i| i.id.as_str()).collect();
        assert_eq!(hero_ids, SPECIAL_MOVIE_IDS.to_vec());
        assert!(hero_items[0].poster.is_some() && hero_items[0].backdrop.is_some());

        let second = &manifest.catalogs[1];
        let series_items = client
            .fetch_catalog(&second.media_type, &second.id)
            .expect("second catalog");
        assert_eq!(series_items.len(), 24);
        assert_eq!(series_items[0].id, SERIES_WITH_LOGO);
        assert_eq!(series_items[1].id, SERIES_NO_LOGO);

        let resume = client.fetch_resume_list(None).expect("resume list");
        let resume_ids: Vec<&str> = resume.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(
            resume_ids,
            vec![
                EPISODE_WITH_IMAGE,
                MOVIE_WITH_THUMB,
                EPISODE_WITHOUT_IMAGE,
                MOVIE_ONLY_BACKDROP,
                MOVIE_NO_IMAGES
            ]
        );
        let pos = resume
            .positions
            .get(EPISODE_WITH_IMAGE)
            .copied()
            .unwrap_or(0.0);
        assert!((pos - 1200.0).abs() < 1.0);

        let seasons = client.fetch_seasons(SERIES_WITH_LOGO).expect("seasons");
        assert_eq!(
            seasons.iter().map(|s| s.number).collect::<Vec<_>>(),
            vec![1, 2]
        );
        let eps_s1 = client
            .fetch_episodes(SERIES_WITH_LOGO, &seasons[0])
            .expect("episodes");
        assert_eq!(eps_s1.len(), 8);
        assert_eq!(eps_s1[2].id, EPISODE_WITH_IMAGE);
        assert_eq!(eps_s1[2].season_number, 1);
        assert_eq!(eps_s1[2].episode_number, 3);
        assert!(eps_s1[2]
            .description
            .as_deref()
            .is_some_and(|d| !d.is_empty()));
        assert!(eps_s1[2].runtime_minutes.is_some());
        assert!(eps_s1[2].premiere_date.is_some());
        let seasons_no_logo = client.fetch_seasons(SERIES_NO_LOGO).expect("seasons 2");
        let eps_no_logo = client
            .fetch_episodes(SERIES_NO_LOGO, &seasons_no_logo[0])
            .expect("episodes 2");
        assert_eq!(eps_no_logo.len(), 8);
        assert_eq!(eps_no_logo[2].id, EPISODE_WITHOUT_IMAGE);

        let streams = client
            .fetch_streams("movie", MOVIE_LOGO_WIDE)
            .expect("streams");
        assert_eq!(streams.len(), 6);
        for s in &streams {
            assert_eq!(s.url, format!("{}/media/sample.mp4", server.base_url()));
        }

        let auth = authority(server.origin());
        let (status, headers, body) = raw_http(
            auth,
            "GET",
            "/jellyfin/media/sample.mp4",
            &[("Range", "bytes=0-99")],
            b"",
        );
        assert_eq!(status, 206);
        assert_eq!(body.len(), 100);
        let cr = headers.get("content-range").cloned().unwrap_or_default();
        assert!(cr.starts_with("bytes 0-99/"));
        let (full_status, _headers, full_body) =
            raw_http(auth, "GET", "/jellyfin/media/sample.mp4", &[], b"");
        assert_eq!(full_status, 200);
        assert!(full_body.len() > 100);
    }

    #[test]
    fn catalog_items_carry_directors_release_dates_and_series_status() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let client = AioStreamsClient::new(server.default_config());
        let manifest = client.fetch_manifest().expect("manifest");

        let first = &manifest.catalogs[0];
        let films = client
            .fetch_catalog(&first.media_type, &first.id)
            .expect("first catalog");
        let find = |id: &str| {
            films
                .iter()
                .find(|item| item.id == id)
                .expect("film in first catalog")
        };

        let wide = find(MOVIE_LOGO_WIDE);
        let today = crate::tmdb_titles::today();
        let release = wide.release_date.as_deref().expect("wide release date");
        assert!(!release.ends_with("-01-01"), "release {release}");
        let delta = crate::tmdb_titles::days_between(release, &today).expect("valid dates");
        assert!(
            (0..=45).contains(&delta),
            "release {release} today {today} delta {delta}"
        );

        let no_logo = find(MOVIE_NO_LOGO);
        assert!(no_logo
            .release_date
            .as_deref()
            .is_some_and(|d| d.ends_with("-01-01")));

        let no_images = find(MOVIE_NO_IMAGES);
        assert_eq!(no_images.release_date, None);
        assert!(no_images.directors.is_empty());

        let wide_info = item_for(MOVIE_LOGO_WIDE);
        assert_eq!(wide.directors, wide_info.directors);
        assert_eq!(wide.directors.len(), 1);
        assert!(DIRECTORS.contains(&wide.directors[0].as_str()));
        assert_eq!(wide.cast, wide_info.people);
        assert!(wide.directors.iter().all(|d| !wide.cast.contains(d)));

        let second = &manifest.catalogs[1];
        let series = client
            .fetch_catalog(&second.media_type, &second.id)
            .expect("second catalog");
        let series_item = |id: &str| {
            series
                .iter()
                .find(|item| item.id == id)
                .expect("series in second catalog")
        };
        assert!(series_item(SERIES_NO_LOGO).series_ended);
        assert!(!series_item(SERIES_WITH_LOGO).series_ended);
    }

    #[test]
    fn recent_release_date_steps_ten_days_back_and_skips_new_years_day() {
        // 2024-01-12 is day 19734 since 1970-01-01.
        assert_eq!(recent_release_date(19_734), "2024-01-02");
        // Today 2024-01-11 (day 19733): 10 days back lands on 1 January.
        assert_eq!(recent_release_date(19_733), "2023-12-31");
    }

    #[test]
    fn no_director_is_also_an_actor() {
        for director in DIRECTORS {
            assert!(
                !ACTORS.contains(&director),
                "director {director} is an actor"
            );
        }
    }

    #[test]
    fn client_gets_six_stream_versions_with_aiostreams_metadata() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let client = AioStreamsClient::new(server.default_config());
        let streams = client
            .fetch_streams("movie", MOVIE_LOGO_WIDE)
            .expect("streams");
        assert_eq!(streams.len(), 6);
        let qualities: Vec<Option<&str>> = streams
            .iter()
            .map(|s| s.media_info_quality.as_deref())
            .collect();
        assert_eq!(
            qualities,
            vec![None, None, Some("probe"), Some("indexer"), Some("addon"), None]
        );
        let was_read: Vec<bool> = streams.iter().map(|s| s.file_was_read()).collect();
        assert_eq!(was_read, vec![true, true, true, false, false, false]);
        assert_eq!(streams[0].name, "Versione 4K Remux (inventata)");
        for s in &streams {
            assert!(s.name.ends_with("(inventata)"), "nome: {:?}", s.name);
        }
        let probe = &streams[2];
        assert!(probe.visual_tags.iter().any(|t| t == "DV"));
        assert!(probe.visual_tags.iter().any(|t| t == "HDR10"));
        assert_eq!(probe.probed_audio_langs, vec!["IT", "EN", "JA"]);
        let indexer = &streams[3];
        assert_eq!(
            indexer.probed_audio_langs,
            vec!["IT", "PT-BR", "ES-419", "MULTI"]
        );
    }

    #[test]
    fn item_image_redirects_to_images_origin_and_fetch_image_decodes() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        server.clear_requests();
        let auth = authority(server.origin());
        let target = format!(
            "/jellyfin/Items/{}/Images/Primary?tag=abc&maxWidth=500&quality=78&api_key=secret-key",
            MOVIE_LOGO_WIDE
        );
        let (status, headers, body) = raw_http(auth, "GET", &target, &[], b"");
        assert_eq!(status, 302);
        let location = headers.get("location").cloned().expect("location header");
        assert!(location.starts_with(&format!("{}/t/p/", server.images_origin())));
        assert!(!location.contains("api_key"));
        assert!(!location.contains("tag="));
        assert!(!location.contains("maxWidth"));
        assert!(!location.contains("quality"));
        assert!(body.is_empty());
        let records = server.requests();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].host, MockHost::Instance);
        assert_eq!(records[0].method, "GET");
        assert!(records[0]
            .target
            .starts_with(&format!("/jellyfin/Items/{MOVIE_LOGO_WIDE}/Images/Primary?")));
        assert_eq!(records[0].header("x-emby-token"), None);
        assert!(records[0].answered_at.is_some());

        server.clear_requests();
        let client = AioStreamsClient::new(server.default_config());
        let url = format!(
            "{}/Items/{}/Images/Primary?maxWidth=500&quality=78&api_key=ignored",
            server.base_url(),
            MOVIE_LOGO_WIDE
        );
        let img = client
            .fetch_image(&url)
            .expect("image decodes through redirect");
        assert!(img.width > 0 && img.height > 0);
        assert_eq!(img.pixels.len(), (img.width * img.height * 4) as usize);
        let records = server.requests();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].host, MockHost::Instance);
        assert_eq!(records[1].host, MockHost::Images);
        assert_eq!(records[0].method, "GET");
        assert_eq!(records[1].method, "GET");
        assert!(records[0]
            .target
            .starts_with(&format!("/jellyfin/Items/{MOVIE_LOGO_WIDE}/Images/Primary")));
        assert!(!records[0].target.contains("api_key"));
        assert!(records[1].target.starts_with("/t/p/"));
        assert!(records[0].header("Authorization").is_some());
        assert!(!records[1].headers.is_empty());
        assert!(records[0].answered_at.is_some() && records[1].answered_at.is_some());
    }

    #[test]
    fn client_token_reaches_only_the_instance_origin() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let client = AioStreamsClient::new(server.default_config());
        let manifest = client.fetch_manifest().expect("manifest");
        let catalog = client
            .fetch_catalog(&manifest.catalogs[0].media_type, &manifest.catalogs[0].id)
            .expect("catalog");
        let poster = catalog
            .iter()
            .find_map(|item| item.poster.clone())
            .expect("catalog poster");
        server.clear_requests();
        client.fetch_image(&poster).expect("poster image");

        let records = server.requests();
        assert_eq!(records.len(), 2, "image fetch must be instance then images");
        assert_eq!(records[0].host, MockHost::Instance);
        assert_eq!(records[1].host, MockHost::Images);
        let token = records[0]
            .header("X-Emby-Token")
            .expect("instance hop carries the token");
        assert!(!token.is_empty());
        for name in ["X-Emby-Token", "X-Emby-Authorization", "Authorization"] {
            assert_eq!(
                records[1].header(name),
                None,
                "images hop must not carry {name}"
            );
        }
        for req in &records {
            assert!(
                !req.target.contains("api_key"),
                "image request target carries api_key: {}",
                req.target
            );
        }
    }

    #[test]
    fn catalog_search_and_resume_each_make_one_non_image_request_after_login() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let client = AioStreamsClient::new(server.default_config());
        let manifest = client.fetch_manifest().expect("manifest");
        assert_eq!(manifest.catalogs.len(), 36);

        server.clear_requests();
        client
            .fetch_catalog(&manifest.catalogs[0].media_type, &manifest.catalogs[0].id)
            .expect("catalog");
        let reqs = server.requests();
        assert_eq!(
            reqs.len(),
            1,
            "catalog requests: {:?}",
            reqs.iter().map(|r| &r.target).collect::<Vec<_>>()
        );
        assert_eq!(reqs[0].host, MockHost::Instance);
        assert!(!reqs[0].target.contains("/Images/"), "catalog fetched an image: {}", reqs[0].target);

        server.clear_requests();
        client.search("a", &manifest.catalogs).expect("search");
        let reqs = server.requests();
        assert_eq!(
            reqs.len(),
            1,
            "search requests: {:?}",
            reqs.iter().map(|r| &r.target).collect::<Vec<_>>()
        );
        assert_eq!(reqs[0].host, MockHost::Instance);
        assert!(!reqs[0].target.contains("/Images/"), "search fetched an image: {}", reqs[0].target);

        server.clear_requests();
        client.fetch_resume_list(None).expect("resume");
        let reqs = server.requests();
        assert_eq!(
            reqs.len(),
            1,
            "resume requests: {:?}",
            reqs.iter().map(|r| &r.target).collect::<Vec<_>>()
        );
        assert_eq!(reqs[0].host, MockHost::Instance);
        assert!(!reqs[0].target.contains("/Images/"), "resume fetched an image: {}", reqs[0].target);
    }

    #[test]
    fn resume_item_landscapes_follow_episode_and_movie_rules() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let client = AioStreamsClient::new(server.default_config());
        let resume = client.fetch_resume_list(None).expect("resume");
        let base = server.base_url();
        let addr = |id: &str, kind: &str, tag: Option<&str>, w: u32, q: u32| match tag {
            Some(tag) => format!("{base}/Items/{id}/Images/{kind}?tag={tag}&maxWidth={w}&quality={q}"),
            None => format!("{base}/Items/{id}/Images/{kind}?maxWidth={w}&quality={q}"),
        };
        let ids: Vec<&str> = resume.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                EPISODE_WITH_IMAGE,
                MOVIE_WITH_THUMB,
                EPISODE_WITHOUT_IMAGE,
                MOVIE_ONLY_BACKDROP,
                MOVIE_NO_IMAGES
            ]
        );
        let by_id = |id: &str| {
            resume
                .items
                .iter()
                .find(|i| i.id == id)
                .expect("resume item")
        };

        let ep_with = by_id(EPISODE_WITH_IMAGE);
        assert_eq!(
            ep_with.landscape,
            vec![
                addr(EPISODE_WITH_IMAGE, "Primary", Some(&primary_tag(EPISODE_WITH_IMAGE)), 560, 85),
                addr(SERIES_WITH_LOGO, "Thumb", Some(&thumb_tag(SERIES_WITH_LOGO)), 560, 85),
                addr(SERIES_WITH_LOGO, "Backdrop/0", Some(&backdrop_tag(SERIES_WITH_LOGO)), 560, 85),
            ]
        );
        assert_eq!(
            ep_with.poster.as_deref(),
            Some(addr(EPISODE_WITH_IMAGE, "Primary", Some(&primary_tag(EPISODE_WITH_IMAGE)), 560, 85).as_str())
        );
        assert_eq!(
            ep_with.logo.as_deref(),
            Some(addr(SERIES_WITH_LOGO, "Logo", Some(&logo_tag(SERIES_WITH_LOGO)), 500, 90).as_str())
        );

        let movie_thumb = by_id(MOVIE_WITH_THUMB);
        assert_eq!(
            movie_thumb.landscape,
            vec![
                addr(MOVIE_WITH_THUMB, "Thumb", Some(&thumb_tag(MOVIE_WITH_THUMB)), 560, 85),
                addr(MOVIE_WITH_THUMB, "Backdrop/0", Some(&backdrop_tag(MOVIE_WITH_THUMB)), 560, 85),
            ]
        );
        assert_eq!(
            movie_thumb.logo.as_deref(),
            Some(addr(MOVIE_WITH_THUMB, "Logo", Some(&logo_tag(MOVIE_WITH_THUMB)), 500, 90).as_str())
        );

        let ep_without = by_id(EPISODE_WITHOUT_IMAGE);
        assert_eq!(
            ep_without.landscape,
            vec![
                addr(EPISODE_WITHOUT_IMAGE, "Primary", None, 560, 85),
                addr(SERIES_NO_LOGO, "Backdrop/0", Some(&backdrop_tag(SERIES_NO_LOGO)), 560, 85),
            ]
        );
        assert_eq!(ep_without.logo, None);
        assert_eq!(
            ep_without.backdrop.as_deref(),
            Some(addr(SERIES_NO_LOGO, "Backdrop/0", Some(&backdrop_tag(SERIES_NO_LOGO)), 1280, 78).as_str())
        );

        let only_backdrop = by_id(MOVIE_ONLY_BACKDROP);
        assert_eq!(
            only_backdrop.landscape,
            vec![addr(MOVIE_ONLY_BACKDROP, "Backdrop/0", Some(&backdrop_tag(MOVIE_ONLY_BACKDROP)), 560, 85)]
        );
        assert_eq!(only_backdrop.logo, None);

        let no_images = by_id(MOVIE_NO_IMAGES);
        assert!(no_images.landscape.is_empty());
        assert_eq!(no_images.logo, None);
        assert_eq!(no_images.backdrop, None);
        assert_eq!(
            no_images.poster.as_deref(),
            Some(addr(MOVIE_NO_IMAGES, "Primary", None, 560, 85).as_str())
        );

        let img = client
            .fetch_image(&movie_thumb.landscape[0])
            .expect("first landscape address downloads");
        assert!(img.width > 0 && img.height > 0);
    }

    #[test]
    fn client_image_addresses_carry_no_api_key() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let client = AioStreamsClient::new(server.default_config());

        let profiles = client.fetch_profiles().expect("profiles");
        let manifest = client.fetch_manifest().expect("manifest");
        let catalog = client
            .fetch_catalog(&manifest.catalogs[0].media_type, &manifest.catalogs[0].id)
            .expect("catalog");
        let search = client.search("a", &manifest.catalogs).expect("search");
        let resume = client.fetch_resume_list(None).expect("resume");
        let seasons = client.fetch_seasons(SERIES_WITH_LOGO).expect("seasons");
        let episodes = client
            .fetch_episodes(SERIES_WITH_LOGO, &seasons[0])
            .expect("episodes");

        for profile in &profiles {
            if let Some(url) = &profile.avatar_url {
                assert!(!url.contains("api_key"), "avatar url carries api_key: {url}");
            }
        }
        for item in catalog
            .iter()
            .chain(search.iter())
            .chain(resume.items.iter())
        {
            if let Some(url) = &item.poster {
                assert!(!url.contains("api_key"), "poster url carries api_key: {url}");
            }
            if let Some(url) = &item.backdrop {
                assert!(!url.contains("api_key"), "backdrop url carries api_key: {url}");
            }
            if let Some(url) = &item.logo {
                assert!(!url.contains("api_key"), "logo url carries api_key: {url}");
            }
            for url in &item.landscape {
                assert!(!url.contains("api_key"), "landscape url carries api_key: {url}");
            }
        }
        for item in &resume.items {
            let poster = item.poster.as_deref().expect("resume poster");
            assert!(
                poster.contains("maxWidth=560&quality=85"),
                "resume poster resize lost: {poster}"
            );
        }
        for ep in &episodes {
            if let Some(url) = &ep.image_url {
                assert!(
                    !url.contains("api_key"),
                    "episode image url carries api_key: {url}"
                );
            }
        }
        for req in server.requests() {
            assert!(
                !req.target.contains("api_key"),
                "request target carries api_key: {}",
                req.target
            );
        }
    }

    #[test]
    fn missing_and_failing_item_images_answer_404_with_empty_body() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let auth = authority(server.origin());
        for id in [MOVIE_IMAGES_404, MOVIE_NO_IMAGES] {
            for img_type in ["Primary", "Backdrop", "Logo", "Thumb"] {
                let (status, _headers, body) = raw_http(
                    auth,
                    "GET",
                    &format!("/jellyfin/Items/{id}/Images/{img_type}"),
                    &[],
                    b"",
                );
                assert_eq!(status, 404, "expected 404 for {id} {img_type}");
                assert!(body.is_empty(), "expected empty 404 body for {id} {img_type}");
            }
        }
        let client = AioStreamsClient::new(server.default_config());
        assert!(client
            .fetch_image(&format!(
                "{}/Items/{}/Images/Primary",
                server.base_url(),
                MOVIE_IMAGES_404
            ))
            .is_err());
        assert!(client
            .fetch_image(&format!(
                "{}/Items/{}/Images/Primary",
                server.base_url(),
                MOVIE_NO_IMAGES
            ))
            .is_err());
    }

    #[test]
    fn episode_json_reports_own_image_and_parent_fields() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let auth = authority(server.origin());
        let token = login_token(&server);
        let uid = USERS[0].id;

        let (status, _h, seasons_body) = raw_http(
            auth,
            "GET",
            &format!("/jellyfin/Shows/{SERIES_WITH_LOGO}/Seasons?UserId={uid}"),
            &[("X-Emby-Token", &token)],
            b"",
        );
        assert_eq!(status, 200);
        let seasons: Value = serde_json::from_slice(&seasons_body).expect("seasons json");
        let slist = seasons["Items"].as_array().expect("seasons items");
        assert_eq!(slist.len(), 2);
        let season1 = slist[0]["Id"].as_str().expect("season id").to_string();

        let (status, _h, body) = raw_http(
            auth,
            "GET",
            &format!(
                "/jellyfin/Shows/{SERIES_WITH_LOGO}/Episodes?SeasonId={season1}&UserId={uid}"
            ),
            &[("X-Emby-Token", &token)],
            b"",
        );
        assert_eq!(status, 200);
        let eps: Value = serde_json::from_slice(&body).expect("episodes json");
        let list = eps["Items"].as_array().expect("episode items");
        assert_eq!(list.len(), 8);
        let ep3 = list
            .iter()
            .find(|e| e["IndexNumber"].as_u64() == Some(3))
            .expect("episode 3");
        assert_eq!(ep3["Id"].as_str(), Some(EPISODE_WITH_IMAGE));
        let tags = ep3["ImageTags"].as_object().expect("image tags");
        assert!(tags.contains_key("Primary"));
        assert!(!tags.contains_key("Logo"));
        assert!(!tags.contains_key("Thumb"));
        assert_eq!(ep3["SeriesId"].as_str(), Some(SERIES_WITH_LOGO));
        assert_eq!(ep3["ParentIndexNumber"].as_u64(), Some(1));
        assert_eq!(ep3["ParentLogoItemId"].as_str(), Some(SERIES_WITH_LOGO));
        assert!(ep3["ParentLogoImageTag"].as_str().is_some());
        assert_eq!(ep3["ParentThumbItemId"].as_str(), Some(SERIES_WITH_LOGO));
        assert!(ep3["ParentThumbImageTag"].as_str().is_some());
        assert_eq!(
            ep3["ParentBackdropItemId"].as_str(),
            Some(SERIES_WITH_LOGO)
        );
        assert!(ep3["ParentBackdropImageTags"]
            .as_array()
            .is_some_and(|a| a.len() == 1));
        assert!(ep3["SeriesPrimaryImageTag"].as_str().is_some());
        assert!(ep3["SeriesName"].as_str().is_some_and(|s| !s.is_empty()));
        assert!(ep3["Overview"].as_str().is_some_and(|s| !s.is_empty()));
        assert!(ep3["RunTimeTicks"].as_u64().is_some_and(|t| t > 0));
        assert!(ep3["PremiereDate"].as_str().is_some_and(|d| d.len() >= 10));
        let own_presence: Vec<bool> = list
            .iter()
            .map(|e| e["ImageTags"].get("Primary").is_some())
            .collect();
        assert!(own_presence.iter().any(|&b| b));
        assert!(own_presence.iter().any(|&b| !b));

        let (status, _h, seasons2_body) = raw_http(
            auth,
            "GET",
            &format!("/jellyfin/Shows/{SERIES_NO_LOGO}/Seasons?UserId={uid}"),
            &[("X-Emby-Token", &token)],
            b"",
        );
        assert_eq!(status, 200);
        let s2: Value = serde_json::from_slice(&seasons2_body).expect("seasons json 2");
        let season1_no_logo = s2["Items"][0]["Id"]
            .as_str()
            .expect("season id 2")
            .to_string();
        let (status, _h, body2) = raw_http(
            auth,
            "GET",
            &format!(
                "/jellyfin/Shows/{SERIES_NO_LOGO}/Episodes?SeasonId={season1_no_logo}&UserId={uid}"
            ),
            &[("X-Emby-Token", &token)],
            b"",
        );
        assert_eq!(status, 200);
        let eps2: Value = serde_json::from_slice(&body2).expect("episodes json 2");
        let list2 = eps2["Items"].as_array().expect("episode items 2");
        let ep3b = list2
            .iter()
            .find(|e| e["IndexNumber"].as_u64() == Some(3))
            .expect("episode 3 no logo");
        assert_eq!(ep3b["Id"].as_str(), Some(EPISODE_WITHOUT_IMAGE));
        assert!(ep3b["ImageTags"].get("Primary").is_none());
        assert!(ep3b["ParentLogoItemId"].is_null());
        assert!(ep3b["ParentThumbItemId"].is_null());
        assert_eq!(ep3b["ParentBackdropItemId"].as_str(), Some(SERIES_NO_LOGO));
        assert!(ep3b["ParentBackdropImageTags"]
            .as_array()
            .is_some_and(|a| a.len() == 1));
        assert!(ep3b["SeriesPrimaryImageTag"].as_str().is_some());
        let own2: Vec<bool> = list2
            .iter()
            .map(|e| e["ImageTags"].get("Primary").is_some())
            .collect();
        assert!(own2.iter().any(|&b| b));
        assert!(own2.iter().any(|&b| !b));

        let (status, _h, resume_body) = raw_http(
            auth,
            "GET",
            &format!("/jellyfin/Users/{uid}/Items/Resume"),
            &[("X-Emby-Token", &token)],
            b"",
        );
        assert_eq!(status, 200);
        let resume: Value = serde_json::from_slice(&resume_body).expect("resume json");
        let ritems = resume["Items"].as_array().expect("resume items");
        assert_eq!(ritems.len(), 5);
        assert_eq!(ritems[0]["Id"].as_str(), Some(EPISODE_WITH_IMAGE));
        assert_eq!(
            ritems[0]["ParentLogoItemId"].as_str(),
            Some(SERIES_WITH_LOGO)
        );
        assert!(ritems[0]["UserData"]["PlayedPercentage"].is_number());
        assert!(ritems[0]["UserData"]["PlaybackPositionTicks"].is_number());
        assert_eq!(ritems[2]["Id"].as_str(), Some(EPISODE_WITHOUT_IMAGE));
        assert!(ritems[2]["ImageTags"].get("Primary").is_none());
        assert_eq!(
            ritems[2]["ParentBackdropItemId"].as_str(),
            Some(SERIES_NO_LOGO)
        );
    }

    #[test]
    fn image_delay_applies_to_each_hop_and_max_open_counts_barrier_clients() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        server.set_image_delay(DEMO_IMAGE_DELAY);
        let client = AioStreamsClient::new(server.default_config());
        let url = format!(
            "{}/Items/{}/Images/Primary?maxWidth=500&quality=78",
            server.base_url(),
            MOVIE_LOGO_WIDE
        );
        let started = Instant::now();
        let img = client.fetch_image(&url).expect("delayed image");
        let elapsed = started.elapsed();
        assert!(img.width > 0);
        assert!(
            elapsed >= DEMO_IMAGE_DELAY * 2,
            "expected both hops to sleep, took {elapsed:?}"
        );
        let records = server.requests();
        assert_eq!(records.len(), 2);
        for record in &records {
            let duration = record.answered_at.expect("answered_at") - record.received_at;
            assert!(
                duration >= DEMO_IMAGE_DELAY,
                "hop slept too little: {duration:?}"
            );
        }

        let n = 3usize;
        server.clear_requests();
        let barrier = Barrier::new(n);
        thread::scope(|scope| {
            let mut handles = Vec::new();
            for _ in 0..n {
                let cfg = server.default_config();
                let url = url.clone();
                let barrier = &barrier;
                handles.push(scope.spawn(move || {
                    let client = AioStreamsClient::new(cfg);
                    barrier.wait();
                    client.fetch_image(&url).expect("parallel image")
                }));
            }
            for handle in handles {
                let img = handle.join().expect("thread");
                assert!(img.width > 0);
            }
        });
        assert_eq!(server.max_open_image_requests(), n);
    }

    #[test]
    fn api_user_returns_tmdb_keys_per_setting_and_rejects_bad_credentials() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let auth = authority(server.origin());
        let cfg = server.default_config();
        let good = format!(
            "Basic {}",
            base64_encode(format!("{}:{}", cfg.uuid, cfg.password).as_bytes())
        );
        let cases = [
            (TmdbKeys::None, false, false),
            (TmdbKeys::ApiKey, true, false),
            (TmdbKeys::AccessToken, false, true),
            (TmdbKeys::Both, true, true),
        ];
        for (keys, has_key, has_token) in cases {
            server.set_tmdb_keys(keys);
            let (status, headers, body) =
                raw_http(auth, "GET", "/api/v1/user", &[("Authorization", &good)], b"");
            assert_eq!(status, 200, "keys {keys:?}");
            assert!(headers
                .get("content-type")
                .is_some_and(|v| v.contains("application/json")));
            let v: Value = serde_json::from_slice(&body).expect("api user json");
            assert_eq!(v["success"].as_bool(), Some(true));
            assert!(v["detail"].is_null());
            let data = v["data"].as_object().expect("data object");
            assert!(data
                .get("encryptedPassword")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty()));
            let user_data = data
                .get("userData")
                .and_then(Value::as_object)
                .expect("userData object");
            assert_eq!(
                user_data.get("tmdbApiKey").and_then(Value::as_str),
                if has_key { Some(MOCK_TMDB_API_KEY) } else { None }
            );
            assert_eq!(
                user_data.get("tmdbAccessToken").and_then(Value::as_str),
                if has_token {
                    Some(MOCK_TMDB_ACCESS_TOKEN)
                } else {
                    None
                }
            );
            if !has_key {
                assert!(!user_data.contains_key("tmdbApiKey"));
            }
            if !has_token {
                assert!(!user_data.contains_key("tmdbAccessToken"));
            }
        }
        let (status, _h, _b) = raw_http(auth, "GET", "/api/v1/user", &[], b"");
        assert_eq!(status, 401);
        let bad = format!(
            "Basic {}",
            base64_encode(format!("{}:wrong", cfg.uuid).as_bytes())
        );
        let (status, _h, _b) =
            raw_http(auth, "GET", "/api/v1/user", &[("Authorization", &bad)], b"");
        assert_eq!(status, 401);
        let user2_auth = format!(
            "Basic {}",
            base64_encode(format!("{}:{}", USERS[1].uuid, USERS[1].pass).as_bytes())
        );
        let (status, _h, _b) = raw_http(
            auth,
            "GET",
            "/api/v1/user",
            &[("Authorization", &user2_auth)],
            b"",
        );
        assert_eq!(status, 200);
    }

    #[test]
    fn tmdb_routes_filter_logos_by_language_find_stills_and_require_key() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let auth = authority(server.images_origin());
        let movie = item_for(MOVIE_NO_LOGO);
        let movie_key = format!("/3/movie/{}/images", movie.tmdb_id);

        let (status, _h, _b) = raw_http(auth, "GET", &movie_key, &[], b"");
        assert_eq!(status, 401);
        let (status, _h, _b) =
            raw_http(auth, "GET", &format!("{movie_key}?api_key=wrong"), &[], b"");
        assert_eq!(status, 401);
        let (status, _h, _b) = raw_http(
            auth,
            "GET",
            &movie_key,
            &[("Authorization", "Bearer wrong")],
            b"",
        );
        assert_eq!(status, 401);

        let (status, _h, body) = raw_http(
            auth,
            "GET",
            &format!("{movie_key}?api_key={MOCK_TMDB_API_KEY}"),
            &[],
            b"",
        );
        assert_eq!(status, 200);
        let v: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["id"].as_u64(), movie.tmdb_id.parse::<u64>().ok());
        let logos = v["logos"].as_array().unwrap();
        assert_eq!(logos.len(), 3);
        let languages: Vec<Option<&str>> = logos
            .iter()
            .map(|l| l["iso_639_1"].as_str())
            .collect();
        assert!(languages.contains(&Some("it")));
        assert!(languages.contains(&Some("en")));
        assert!(languages.contains(&None));
        for logo in logos {
            assert!(logo["file_path"]
                .as_str()
                .is_some_and(|p| p.starts_with('/')));
            assert!(logo["width"].as_u64().is_some());
            assert!(logo["height"].as_u64().is_some());
            assert!(logo["vote_average"].is_number());
        }
        let file_path = logos[0]["file_path"].as_str().unwrap();
        let (status, headers, png) =
            raw_http(auth, "GET", &format!("/t/p/w500{file_path}"), &[], b"");
        assert_eq!(status, 200);
        assert!(headers
            .get("content-type")
            .is_some_and(|v| v == "image/png"));
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));

        let (status, _h, body) = raw_http(
            auth,
            "GET",
            &format!("{movie_key}?api_key={MOCK_TMDB_API_KEY}&include_image_language=it"),
            &[],
            b"",
        );
        assert_eq!(status, 200);
        let v: Value = serde_json::from_slice(&body).unwrap();
        let logos = v["logos"].as_array().unwrap();
        assert_eq!(logos.len(), 1);
        assert_eq!(logos[0]["iso_639_1"].as_str(), Some("it"));

        let (status, _h, body) = raw_http(
            auth,
            "GET",
            &format!("{movie_key}?api_key={MOCK_TMDB_API_KEY}&include_image_language=en,null"),
            &[],
            b"",
        );
        assert_eq!(status, 200);
        let v: Value = serde_json::from_slice(&body).unwrap();
        let logos = v["logos"].as_array().unwrap();
        assert_eq!(logos.len(), 2);
        assert!(logos.iter().any(|l| l["iso_639_1"].as_str() == Some("en")));
        assert!(logos.iter().any(|l| l["iso_639_1"].is_null()));

        let (status, _h, body) = raw_http(
            auth,
            "GET",
            &format!("{movie_key}?api_key={MOCK_TMDB_API_KEY}&include_image_language=null"),
            &[],
            b"",
        );
        assert_eq!(status, 200);
        let v: Value = serde_json::from_slice(&body).unwrap();
        let logos = v["logos"].as_array().unwrap();
        assert_eq!(logos.len(), 1);
        assert!(logos[0]["iso_639_1"].is_null());

        let (status, _h, body) = raw_http(
            auth,
            "GET",
            &format!(
                "/3/movie/{}/images?api_key={MOCK_TMDB_API_KEY}",
                item_for(MOVIE_ONLY_BACKDROP).tmdb_id
            ),
            &[],
            b"",
        );
        assert_eq!(status, 200);
        let v: Value = serde_json::from_slice(&body).unwrap();
        let logos = v["logos"].as_array().unwrap();
        assert_eq!(logos.len(), 1);
        assert_eq!(logos[0]["iso_639_1"].as_str(), Some("en"));

        let series_no_logo = item_for(SERIES_NO_LOGO);
        let (status, _h, body) = raw_http(
            auth,
            "GET",
            &format!(
                "/3/tv/{}/images?api_key={MOCK_TMDB_API_KEY}",
                series_no_logo.tmdb_id
            ),
            &[],
            b"",
        );
        assert_eq!(status, 200);
        let v: Value = serde_json::from_slice(&body).unwrap();
        let logos = v["logos"].as_array().unwrap();
        assert_eq!(logos.len(), 1);
        assert_eq!(logos[0]["iso_639_1"].as_str(), Some("it"));

        let no_images = item_for(MOVIE_NO_IMAGES);
        let (status, _h, body) = raw_http(
            auth,
            "GET",
            &format!(
                "/3/movie/{}/images?api_key={MOCK_TMDB_API_KEY}",
                no_images.tmdb_id
            ),
            &[],
            b"",
        );
        assert_eq!(status, 200);
        let v: Value = serde_json::from_slice(&body).unwrap();
        assert!(v["logos"].as_array().unwrap().is_empty());
        assert!(v["backdrops"].as_array().unwrap().is_empty());
        assert!(v["posters"].as_array().unwrap().is_empty());

        let (status, headers, body) = raw_http(
            auth,
            "GET",
            &format!("/3/movie/999999999/images?api_key={MOCK_TMDB_API_KEY}"),
            &[],
            b"",
        );
        assert_eq!(status, 404);
        assert!(headers
            .get("content-type")
            .is_some_and(|v| v.contains("application/json")));
        let _unknown: Value = serde_json::from_slice(&body).expect("404 body is JSON");

        let movie_wide = item_for(MOVIE_LOGO_WIDE);
        let (status, _h, body) = raw_http(
            auth,
            "GET",
            &format!(
                "/3/find/{}?external_source=imdb_id&api_key={MOCK_TMDB_API_KEY}",
                movie_wide.imdb_id
            ),
            &[],
            b"",
        );
        assert_eq!(status, 200);
        let v: Value = serde_json::from_slice(&body).unwrap();
        let results = v["movie_results"].as_array().unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["id"].as_u64(), movie_wide.tmdb_id.parse::<u64>().ok());
        assert!(v["tv_results"].as_array().unwrap().is_empty());

        let series_with_logo = item_for(SERIES_WITH_LOGO);
        let (status, _h, body) = raw_http(
            auth,
            "GET",
            &format!(
                "/3/find/{}?external_source=imdb_id&api_key={MOCK_TMDB_API_KEY}",
                series_with_logo.imdb_id
            ),
            &[],
            b"",
        );
        assert_eq!(status, 200);
        let v: Value = serde_json::from_slice(&body).unwrap();
        assert!(v["movie_results"].as_array().unwrap().is_empty());
        let results = v["tv_results"].as_array().unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(
            results[0]["id"].as_u64(),
            series_with_logo.tmdb_id.parse::<u64>().ok()
        );

        let (status, _h, body) = raw_http(
            auth,
            "GET",
            &format!(
                "/3/tv/{}/season/1/episode/3/images?api_key={MOCK_TMDB_API_KEY}",
                series_no_logo.tmdb_id
            ),
            &[],
            b"",
        );
        assert_eq!(status, 200);
        let v: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            v["id"].as_u64(),
            series_no_logo.tmdb_id.parse::<u64>().ok()
        );
        let stills = v["stills"].as_array().unwrap();
        assert_eq!(stills.len(), 1);
        let still_path = stills[0]["file_path"].as_str().unwrap();
        let (status, headers, png) =
            raw_http(auth, "GET", &format!("/t/p/w360{still_path}"), &[], b"");
        assert_eq!(status, 200);
        assert!(headers
            .get("content-type")
            .is_some_and(|v| v == "image/png"));
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));

        let (status, _h, body) = raw_http(
            auth,
            "GET",
            &format!(
                "/3/tv/{}/season/1/episode/1/images?api_key={MOCK_TMDB_API_KEY}",
                series_no_logo.tmdb_id
            ),
            &[],
            b"",
        );
        assert_eq!(status, 200);
        let v: Value = serde_json::from_slice(&body).unwrap();
        assert!(v["stills"].as_array().unwrap().is_empty());

        let bearer = format!("Bearer {MOCK_TMDB_ACCESS_TOKEN}");
        let (status, _h, _b) = raw_http(
            auth,
            "GET",
            &format!("{movie_key}?api_key={MOCK_TMDB_API_KEY}"),
            &[("Authorization", &bearer)],
            b"",
        );
        assert_eq!(status, 200);
    }

    #[test]
    fn logo_pictures_are_wide_tall_dark_and_padded() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let client = AioStreamsClient::new(server.default_config());

        let wide = fetch_item_image(&server, &client, MOVIE_LOGO_WIDE, "Logo");
        assert!(
            wide.width >= wide.height * 4,
            "wide logo should be about 5:1: {}x{}",
            wide.width,
            wide.height
        );
        assert_eq!(pixel(&wide, 0, 0)[3], 0);
        assert_eq!(pixel(&wide, wide.width - 1, wide.height - 1)[3], 0);
        assert!(opaque_count(&wide) > 0);

        let tall = fetch_item_image(&server, &client, MOVIE_LOGO_TALL, "Logo");
        assert!(tall.height > tall.width, "tall logo: {}x{}", tall.width, tall.height);
        assert_eq!(pixel(&tall, 0, 0)[3], 0);
        assert!(opaque_count(&tall) > 0);

        let dark = fetch_item_image(&server, &client, MOVIE_LOGO_DARK, "Logo");
        assert!(dark.width > 0 && dark.height > 0);
        assert_eq!(pixel(&dark, 0, 0)[3], 0);
        let mut dark_opaque = 0usize;
        for chunk in dark.pixels.chunks_exact(4) {
            if chunk[3] > 0 {
                dark_opaque += 1;
                assert!(
                    chunk[0] < 40 && chunk[1] < 40 && chunk[2] < 40,
                    "dark logo pixel too bright: {:?}",
                    &chunk[..3]
                );
            }
        }
        assert!(dark_opaque > 0);

        let padded = fetch_item_image(&server, &client, MOVIE_LOGO_PADDED, "Logo");
        assert_eq!(pixel(&padded, 0, 0)[3], 0);
        assert_eq!(
            pixel(&padded, padded.width - 1, padded.height - 1)[3],
            0
        );
        let mut min_x = padded.width;
        let mut max_x = 0u32;
        let mut min_y = padded.height;
        let mut max_y = 0u32;
        let mut op = 0usize;
        for y in 0..padded.height {
            for x in 0..padded.width {
                if pixel(&padded, x, y)[3] > 0 {
                    op += 1;
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }
        assert!(op > 0);
        assert!(
            min_x >= padded.width / 5,
            "left margin too small: {min_x}"
        );
        assert!(
            padded.width - 1 - max_x >= padded.width / 5,
            "right margin too small: {}",
            padded.width - 1 - max_x
        );
        assert!(
            min_y >= padded.height / 5,
            "top margin too small: {min_y}"
        );
        assert!(
            padded.height - 1 - max_y >= padded.height / 5,
            "bottom margin too small: {}",
            padded.height - 1 - max_y
        );
    }

    #[test]
    fn users_profiles_tokens_and_action_routes_work() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let client = AioStreamsClient::new(server.default_config());
        let profiles = client.fetch_profiles().expect("profiles");
        assert_eq!(profiles.len(), 2);
        assert_eq!(profiles[0].id, USERS[0].id);
        assert_eq!(profiles[1].id, USERS[1].id);
        for profile in &profiles {
            let avatar = profile.avatar_rgba.as_ref().expect("avatar decoded");
            assert_eq!(avatar.width, 48);
            assert_eq!(avatar.height, 48);
        }
        assert!(client
            .report_playback_started(MOVIE_LOGO_WIDE, 120.0, 7200.0)
            .is_ok());
        assert!(client
            .report_playback_progress(MOVIE_LOGO_WIDE, 130.0, 7200.0, false)
            .is_ok());
        assert!(client
            .report_playback_stopped(MOVIE_LOGO_WIDE, 135.0, 7200.0)
            .is_ok());
        assert!(client
            .set_favorite(None, MOVIE_LOGO_WIDE, true)
            .is_ok());
        assert!(client
            .set_favorite(None, MOVIE_LOGO_WIDE, false)
            .is_ok());
        assert!(client.set_played(None, MOVIE_LOGO_WIDE, true).is_ok());
        assert!(client.set_played(None, MOVIE_LOGO_WIDE, false).is_ok());
        assert!(client
            .set_rating_likes(None, MOVIE_LOGO_WIDE, Some(true))
            .is_ok());
        assert!(client
            .set_rating_likes(None, MOVIE_LOGO_WIDE, None)
            .is_ok());
        assert!(client
            .remove_from_continue_watching(None, MOVIE_LOGO_WIDE)
            .is_ok());

        let auth = authority(server.origin());
        let token = login_token(&server);
        let (status, _h, _b) = raw_http(auth, "GET", "/jellyfin/Users", &[], b"");
        assert_eq!(status, 401);
        let (status, _h, body) = raw_http(
            auth,
            "GET",
            &format!("/jellyfin/Users?api_key={token}"),
            &[],
            b"",
        );
        assert_eq!(status, 200);
        let users: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(users.as_array().unwrap().len(), 2);
        let (status, _h, _b) = raw_http(
            auth,
            "GET",
            "/jellyfin/Users",
            &[("X-Emby-Token", "wrong-token")],
            b"",
        );
        assert_eq!(status, 401);

        let payload = json!({"UserId": USERS[1].id, "Pw": ""}).to_string();
        let (status, _h, _b) = raw_http(
            auth,
            "POST",
            "/jellyfin/AIOStreams/Token",
            &[],
            payload.as_bytes(),
        );
        assert_eq!(status, 401);
        let (status, _h, body) = raw_http(
            auth,
            "POST",
            "/jellyfin/AIOStreams/Token",
            &[("X-Emby-Token", &token)],
            payload.as_bytes(),
        );
        assert_eq!(status, 200);
        let v: Value = serde_json::from_slice(&body).unwrap();
        let switched = v["AccessToken"].as_str().unwrap();
        assert_ne!(switched, token);
        assert_eq!(v["User"]["Id"].as_str(), Some(USERS[1].id));
        let switched_resume = client
            .fetch_resume_list(Some(USERS[1].id))
            .expect("profile resume");
        assert_eq!(switched_resume.items.len(), 5);

        let (status, _h, _b) = raw_http(auth, "GET", "/jellyfin/Unknown/Path", &[], b"");
        assert_eq!(status, 404);
    }

    #[test]
    fn image_cache_serves_second_client_logged_in_with_different_token() {
        use crate::image_cache::ImageCache;

        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        server.set_rotate_tokens(true);
        let dir = cache_temp_dir("second_client");
        let cache = Arc::new(ImageCache::new(dir.clone()));
        let c1 = AioStreamsClient::new(server.default_config())
            .with_image_cache(Some(Arc::clone(&cache)));
        let c2 = AioStreamsClient::new(server.default_config())
            .with_image_cache(Some(Arc::clone(&cache)));

        c1.fetch_manifest().expect("manifest client 1");
        c2.fetch_manifest().expect("manifest client 2");
        let mut tokens: Vec<String> = server
            .requests()
            .iter()
            .filter_map(|r| r.header("x-emby-token").map(str::to_string))
            .collect();
        tokens.sort();
        tokens.dedup();
        assert_eq!(tokens.len(), 2, "clients must hold different tokens: {tokens:?}");
        assert_ne!(tokens[0], tokens[1]);

        server.clear_requests();
        let url = format!(
            "{}/Items/{}/Images/Primary?maxWidth=500&quality=78",
            server.base_url(),
            MOVIE_LOGO_WIDE
        );
        c1.fetch_image(&url).expect("first image fetch");
        assert_eq!(server.requests().len(), 2, "first client fetches instance then image");

        server.clear_requests();
        c2.fetch_image(&url).expect("second image fetch from cache");
        assert!(
            server.requests().is_empty(),
            "second client must make no image request"
        );
        assert_eq!(image_files(&dir).len(), 1, "images/ must hold exactly one .img");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn damaged_cached_picture_is_requested_again_and_replaced() {
        use crate::image_cache::ImageCache;

        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let dir = cache_temp_dir("damaged");
        let cache = Arc::new(ImageCache::new(dir.clone()));
        let client = AioStreamsClient::new(server.default_config())
            .with_image_cache(Some(Arc::clone(&cache)));
        let url = format!(
            "{}/Items/{}/Images/Primary?maxWidth=500&quality=78",
            server.base_url(),
            MOVIE_LOGO_WIDE
        );
        let first = client.fetch_image(&url).expect("first image fetch");
        assert_eq!(image_files(&dir).len(), 1);

        let corrupt = b"not an image".to_vec();
        cache.save(&url, &corrupt, cache.ticket());
        server.clear_requests();

        let second = client
            .fetch_image(&url)
            .expect("damaged cache must be refetched");
        assert_eq!(first.pixels, second.pixels);
        assert_eq!(
            server.requests().len(),
            2,
            "damaged cached picture must be requested again"
        );
        assert_eq!(image_files(&dir).len(), 1);
        let replaced = cache.load(&url).expect("replacement on disk");
        assert_ne!(replaced, corrupt);
        assert!(replaced.starts_with(b"\x89PNG"), "replacement is the real picture");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn non_picture_200_response_leaves_no_cache_file() {
        use crate::image_cache::ImageCache;
        use crate::types::AioConfig;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind garbage server");
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_c = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !stop_c.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let mut buf = [0u8; 1024];
                        let _ = stream.read(&mut buf);
                        let body = b"not an image";
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(head.as_bytes());
                        let _ = stream.write_all(body);
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        let dir = cache_temp_dir("non_picture");
        let cache = Arc::new(ImageCache::new(dir.clone()));
        let cfg = AioConfig {
            base_url: format!("http://127.0.0.1:{port}/jellyfin"),
            uuid: "u".into(),
            password: "p".into(),
            active_profile_id: None,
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
        };
        let client = AioStreamsClient::new(cfg).with_image_cache(Some(Arc::clone(&cache)));
        let url = format!(
            "http://127.0.0.1:{port}/jellyfin/Items/x/Images/Primary"
        );
        assert!(client.fetch_image(&url).is_err());
        assert!(
            image_files(&dir).is_empty(),
            "non-picture bytes must not be saved"
        );

        stop.store(true, Ordering::Relaxed);
        handle.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn catalog_query(server: &MockJellyfinServer, query: &str) -> (u16, Value) {
        let target = format!("/jellyfin/Users/{}/Items?{query}", USERS[0].id);
        let (status, _headers, body) = raw_http(
            authority(server.origin()),
            "GET",
            &target,
            &[("X-Emby-Token", USERS[0].auth_token)],
            b"",
        );
        let value = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap_or(Value::Null)
        };
        (status, value)
    }

    fn item_ids(value: &Value) -> Vec<String> {
        value["Items"]
            .as_array()
            .expect("Items array")
            .iter()
            .map(|v| v["Id"].as_str().expect("item id").to_string())
            .collect()
    }

    #[test]
    fn catalog_paging_uses_start_index_before_limit_and_ends_empty() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        server.set_catalog_size(200);
        let catalog_id = "catalogo-film-01";
        let base_ids = assets()
            .dataset
            .catalogs
            .iter()
            .find(|c| c.id == catalog_id)
            .expect("catalog")
            .item_ids
            .clone();

        let (status, first) =
            catalog_query(&server, &format!("ParentId={catalog_id}&Limit=60"));
        assert_eq!(status, 200);
        let first_ids = item_ids(&first);
        assert_eq!(first_ids.len(), 60);
        assert_eq!(first_ids[..base_ids.len()], base_ids[..]);

        let (_, sliced) =
            catalog_query(&server, &format!("ParentId={catalog_id}&StartIndex=10&Limit=5"));
        assert_eq!(item_ids(&sliced), first_ids[10..15].to_vec());

        let mut all = Vec::new();
        for start in [0usize, 60, 120, 180] {
            let (status, page) = catalog_query(
                &server,
                &format!("ParentId={catalog_id}&StartIndex={start}&Limit=60"),
            );
            assert_eq!(status, 200);
            all.extend(item_ids(&page));
        }
        assert_eq!(all.len(), 200);
        let unique_ids: HashSet<&String> = all.iter().collect();
        assert_eq!(unique_ids.len(), 200, "made ids must be unique across pages");

        let mut names = HashSet::new();
        let types: Vec<String> = first["Items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| {
                names.insert(v["Name"].as_str().unwrap().to_string());
                v["Type"].as_str().unwrap().to_string()
            })
            .collect();
        assert!(names.len() == 60, "made names must be unique");
        assert!(types.iter().all(|t| t == "Movie"));
        let base_names: HashSet<String> = assets()
            .dataset
            .items
            .values()
            .filter(|it| base_ids.contains(&it.id))
            .map(|it| it.name.clone())
            .collect();
        assert!(base_names.iter().all(|n| names.contains(n)));

        let (status, past) =
            catalog_query(&server, &format!("ParentId={catalog_id}&StartIndex=200&Limit=60"));
        assert_eq!(status, 200);
        assert!(item_ids(&past).is_empty(), "past the end is an empty list");
        let (status, way_past) =
            catalog_query(&server, &format!("ParentId={catalog_id}&StartIndex=9999&Limit=60"));
        assert_eq!(status, 200);
        assert!(item_ids(&way_past).is_empty());
    }

    #[test]
    fn catalog_ignored_start_index_returns_the_first_page() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        server.set_catalog_size(200);
        let catalog_id = "catalogo-film-01";
        let (_, first) =
            catalog_query(&server, &format!("ParentId={catalog_id}&StartIndex=0&Limit=10"));
        server.set_ignores_start_index(true);
        let (status, ignored) =
            catalog_query(&server, &format!("ParentId={catalog_id}&StartIndex=60&Limit=10"));
        assert_eq!(status, 200);
        assert_eq!(item_ids(&ignored), item_ids(&first));
    }

    #[test]
    fn catalog_page_cap_limits_every_answer() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        server.set_catalog_size(200);
        server.set_max_page(10);
        let catalog_id = "catalogo-film-01";
        let (_, capped) =
            catalog_query(&server, &format!("ParentId={catalog_id}&Limit=60"));
        assert_eq!(item_ids(&capped).len(), 10);
        let (_, smaller) =
            catalog_query(&server, &format!("ParentId={catalog_id}&Limit=4"));
        assert_eq!(item_ids(&smaller).len(), 4);
        let (_, no_limit) = catalog_query(&server, &format!("ParentId={catalog_id}"));
        assert_eq!(item_ids(&no_limit).len(), 10);
        server.set_max_page(0);
        let (_, uncapped) =
            catalog_query(&server, &format!("ParentId={catalog_id}&Limit=60"));
        assert_eq!(item_ids(&uncapped).len(), 60);
    }

    #[test]
    fn catalog_failures_answer_500_only_for_the_configured_count() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        server.set_catalog_size(200);
        server.fail_next_catalog_requests(2);
        let catalog_id = "catalogo-film-01";
        let query = format!("ParentId={catalog_id}&Limit=5");
        let (status, _) = catalog_query(&server, &query);
        assert_eq!(status, 500);
        let (status, _) = catalog_query(&server, &query);
        assert_eq!(status, 500);
        let (status, ok) = catalog_query(&server, &query);
        assert_eq!(status, 200);
        assert_eq!(item_ids(&ok).len(), 5);
        let (status, _ok) = catalog_query(&server, &query);
        assert_eq!(status, 200);
    }

    #[test]
    fn made_catalog_ids_resolve_to_the_base_item_image_and_detail() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        server.set_catalog_size(200);
        server.set_poster_segment("w1000_and_h1500_face");
        let catalog_id = "catalogo-film-01";
        let (_, page) = catalog_query(&server, &format!("ParentId={catalog_id}&Limit=60"));
        let items = page["Items"].as_array().expect("Items");
        let made = &items[24];
        let made_id = made["Id"].as_str().unwrap();
        assert_eq!(made_id, format!("{MOVIE_LOGO_WIDE}-copy1"));
        let base = item_for(MOVIE_LOGO_WIDE);
        assert_eq!(
            made["Name"].as_str().unwrap(),
            format!("{} 1", base.name)
        );
        assert_eq!(made["Type"].as_str(), Some("Movie"));

        let expected_file = poster_file(base.seed);
        let (status, _detail_headers, _) = raw_http(
            authority(server.origin()),
            "GET",
            &format!("/jellyfin/Users/{}/Items/{made_id}", USERS[0].id),
            &[("X-Emby-Token", USERS[0].auth_token)],
            b"",
        );
        assert_eq!(status, 200);

        let (status, headers, _) = raw_http(
            authority(server.origin()),
            "GET",
            &format!("/jellyfin/Items/{made_id}/Images/Primary?maxWidth=500&quality=78"),
            &[],
            b"",
        );
        assert_eq!(status, 302);
        let expected = format!(
            "{}/t/p/w1000_and_h1500_face/{expected_file}",
            server.images_origin()
        );
        assert_eq!(headers.get("location").map(String::as_str), Some(expected.as_str()));

        let client = AioStreamsClient::new(server.default_config());
        let made_image = client
            .fetch_image(&format!(
                "{}/Items/{made_id}/Images/Primary?maxWidth=500&quality=78",
                server.base_url()
            ))
            .expect("made item image");
        let base_image = client
            .fetch_image(&format!(
                "{}/Items/{}/Images/Primary?maxWidth=500&quality=78",
                server.base_url(),
                MOVIE_LOGO_WIDE
            ))
            .expect("base item image");
        assert_eq!(made_image.pixels, base_image.pixels);
    }

    #[test]
    fn shows_next_up_answers_resume_episode_chosen_episode_and_failures() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let client = AioStreamsClient::new(server.default_config());

        let first = client
            .fetch_next_up(SERIES_WITH_LOGO, None)
            .expect("next up")
            .expect("series with logo has a resume episode");
        assert_eq!(first.episode_id, EPISODE_WITH_IMAGE);
        assert_eq!((first.season, first.number), (1, 3));
        assert!(first.started);
        let target = server
            .requests()
            .into_iter()
            .map(|r| r.target)
            .find(|t| t.contains("/Shows/NextUp?"))
            .expect("next up request");
        assert!(target.contains(&format!("SeriesId={SERIES_WITH_LOGO}")), "{target}");
        assert!(target.contains(&format!("UserId={}", USERS[0].id)), "{target}");
        assert!(target.ends_with("&Limit=1"), "{target}");

        let second = client
            .fetch_next_up(SERIES_NO_LOGO, None)
            .expect("next up 2")
            .expect("series without logo has a resume episode");
        assert_eq!(second.episode_id, EPISODE_WITHOUT_IMAGE);
        assert_eq!((second.season, second.number), (1, 3));
        assert!(second.started);

        // Chosen episode overrides the resume default; removing it restores it.
        let seasons = client.fetch_seasons(SERIES_NO_LOGO).expect("seasons");
        let eps = client
            .fetch_episodes(SERIES_NO_LOGO, &seasons[0])
            .expect("episodes");
        let chosen_id = eps[0].id.clone();
        assert_ne!(chosen_id, EPISODE_WITHOUT_IMAGE);
        server.set_series_next_up(SERIES_NO_LOGO, Some(&chosen_id));
        let chosen = client
            .fetch_next_up(SERIES_NO_LOGO, None)
            .expect("chosen next up")
            .expect("chosen episode");
        assert_eq!(chosen.episode_id, chosen_id);
        assert_eq!((chosen.season, chosen.number), (1, 1));
        server.set_series_next_up(SERIES_NO_LOGO, None);
        assert_eq!(
            client
                .fetch_next_up(SERIES_NO_LOGO, None)
                .expect("restored next up")
                .map(|n| n.episode_id),
            Some(EPISODE_WITHOUT_IMAGE.to_string())
        );

        // No episode among the resume entries: empty Items.
        server.set_profile_resume(USERS[0].id, &[MOVIE_WITH_THUMB]);
        assert_eq!(
            client.fetch_next_up(SERIES_WITH_LOGO, None).expect("empty next up"),
            None
        );
        server.set_profile_resume(USERS[0].id, &[]);
        assert_eq!(
            client.fetch_next_up(SERIES_WITH_LOGO, None).expect("override empty"),
            None
        );

        // Failures and delay only hit this route's configured count.
        server.fail_next_up_requests(1);
        assert!(client.fetch_next_up(SERIES_WITH_LOGO, None).is_err());
        assert!(client.fetch_next_up(SERIES_WITH_LOGO, None).is_ok());
        server.set_next_up_delay(std::time::Duration::from_millis(60));
        let started = std::time::Instant::now();
        assert!(client.fetch_next_up(SERIES_WITH_LOGO, None).is_ok());
        assert!(started.elapsed() >= std::time::Duration::from_millis(50));
        server.set_next_up_delay(std::time::Duration::from_millis(0));
    }

    fn fetch_marks_from_local(
        body: &'static str,
        status: &'static str,
        profile_id: Option<&str>,
        item_id: &str,
    ) -> (Result<ItemMarks, String>, Vec<(String, String)>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind item data server");
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let mut seen = Vec::new();
            loop {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                let head_end = loop {
                    let n = stream.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break None;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break Some(pos + 4);
                    }
                };
                let Some(head_end) = head_end else {
                    continue;
                };
                let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                let content_length = head
                    .lines()
                    .find_map(|line| {
                        let (k, v) = line.split_once(':')?;
                        if k.eq_ignore_ascii_case("content-length") {
                            v.trim().parse::<usize>().ok()
                        } else {
                            None
                        }
                    })
                    .unwrap_or(0);
                while buf.len() < head_end + content_length {
                    let n = stream.read(&mut chunk).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                }
                let request_line = head.lines().next().unwrap_or("").to_string();
                let token = head
                    .lines()
                    .find_map(|line| {
                        let (k, v) = line.split_once(':')?;
                        if k.eq_ignore_ascii_case("x-emby-token") {
                            Some(v.trim().to_string())
                        } else {
                            None
                        }
                    })
                    .unwrap_or_default();
                seen.push((request_line.clone(), token));
                let (status_line, resp_body) = if request_line.contains("AuthenticateByName") {
                    (
                        "HTTP/1.1 200 OK".to_string(),
                        r#"{"AccessToken":"tok-u1","User":{"Id":"u1","Name":"Uno"}}"#
                            .to_string(),
                    )
                } else if request_line.contains("AIOStreams/Token") {
                    (
                        "HTTP/1.1 200 OK".to_string(),
                        r#"{"AccessToken":"tok-profile","User":{"Id":"p2","Name":"Due"}}"#
                            .to_string(),
                    )
                } else {
                    (format!("HTTP/1.1 {status}"), body.to_string())
                };
                let response = format!(
                    "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    resp_body.len(),
                    resp_body
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
                if request_line.starts_with("GET ") {
                    break;
                }
            }
            seen
        });
        let config = AioConfig {
            base_url: format!("http://{addr}/jellyfin"),
            uuid: "u1".into(),
            password: "p1".into(),
            active_profile_id: profile_id.map(str::to_string),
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
        };
        let client = AioStreamsClient::new(config);
        let res = client.fetch_item_marks(profile_id, item_id);
        (res, handle.join().expect("join item data server"))
    }

    #[test]
    fn fetch_item_marks_requests_path_with_profile_token_and_reads_favourite() {
        let (res, seen) = fetch_marks_from_local(
            r#"{"IsFavorite":true}"#,
            "200 OK",
            Some("p2"),
            "a b/c",
        );
        assert_eq!(
            res,
            Ok(ItemMarks {
                favorite: true,
                voted: false
            })
        );
        let (line, token) = seen
            .iter()
            .rev()
            .find(|(line, _)| line.starts_with("GET "))
            .expect("item data request");
        assert!(
            line.starts_with("GET /jellyfin/UserItems/a%20b%2Fc/UserData HTTP/1.1"),
            "request line was {line:?}"
        );
        assert_eq!(token, "tok-profile");
    }

    #[test]
    fn fetch_item_marks_reads_likes_true_and_false_as_voted() {
        for body in [
            r#"{"IsFavorite":false,"Likes":true}"#,
            r#"{"Likes":false}"#,
        ] {
            let (res, _) = fetch_marks_from_local(body, "200 OK", None, "m1");
            assert_eq!(
                res,
                Ok(ItemMarks {
                    favorite: false,
                    voted: true
                }),
                "body={body}"
            );
        }
    }

    #[test]
    fn fetch_item_marks_reads_only_rating_as_voted() {
        let (res, _) =
            fetch_marks_from_local(r#"{"Rating":7.5}"#, "200 OK", None, "m1");
        assert_eq!(
            res,
            Ok(ItemMarks {
                favorite: false,
                voted: true
            })
        );
    }

    #[test]
    fn fetch_item_marks_treats_nulls_and_empty_body_as_default() {
        for body in [
            r#"{"IsFavorite":null,"Likes":null,"Rating":null}"#,
            "{}",
        ] {
            let (res, _) = fetch_marks_from_local(body, "200 OK", None, "m1");
            assert_eq!(res, Ok(ItemMarks::default()), "body={body}");
        }
    }

    #[test]
    fn fetch_item_marks_unknown_item_is_error() {
        let (res, _) = fetch_marks_from_local("{}", "404 Not Found", None, "missing");
        assert!(res.is_err(), "404 must be an error: {res:?}");
    }

    #[test]
    fn fetch_item_marks_not_jellyfin_is_default_without_request() {
        let client = AioStreamsClient::new(AioConfig {
            base_url: "http://127.0.0.1:9".into(),
            uuid: String::new(),
            password: String::new(),
            active_profile_id: None,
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
        });
        assert_eq!(
            client.fetch_item_marks(None, "m1"),
            Ok(ItemMarks::default())
        );
    }

    #[test]
    fn mock_jellyfin_keeps_favourite_and_vote_per_user() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let client = AioStreamsClient::new(server.default_config());
        server.set_item_marks(USERS[1].id, MOVIE_LOGO_WIDE, true, Some(false), Some(7.0));
        assert_eq!(
            client
                .fetch_item_marks(Some(USERS[0].id), MOVIE_LOGO_WIDE)
                .expect("user1 marks"),
            ItemMarks::default()
        );
        assert_eq!(
            client
                .fetch_item_marks(Some(USERS[1].id), MOVIE_LOGO_WIDE)
                .expect("user2 marks"),
            ItemMarks {
                favorite: true,
                voted: true
            }
        );

        let pid = Some(USERS[0].id);
        client
            .set_favorite(pid, MOVIE_LOGO_WIDE, true)
            .expect("favorite");
        assert_eq!(
            client
                .fetch_item_marks(pid, MOVIE_LOGO_WIDE)
                .expect("marks"),
            ItemMarks {
                favorite: true,
                voted: false
            }
        );
        client
            .set_rating_likes(pid, MOVIE_LOGO_WIDE, Some(true))
            .expect("like");
        assert_eq!(
            client
                .fetch_item_marks(pid, MOVIE_LOGO_WIDE)
                .expect("marks"),
            ItemMarks {
                favorite: true,
                voted: true
            }
        );
        client
            .set_rating_likes(pid, MOVIE_LOGO_WIDE, Some(false))
            .expect("dislike");
        assert_eq!(
            client
                .fetch_item_marks(pid, MOVIE_LOGO_WIDE)
                .expect("marks"),
            ItemMarks {
                favorite: true,
                voted: true
            }
        );
        client
            .set_rating_likes(pid, MOVIE_LOGO_WIDE, None)
            .expect("remove vote");
        assert_eq!(
            client
                .fetch_item_marks(pid, MOVIE_LOGO_WIDE)
                .expect("marks"),
            ItemMarks {
                favorite: true,
                voted: false
            }
        );
        client
            .set_favorite(pid, MOVIE_LOGO_WIDE, false)
            .expect("unfavorite");
        assert_eq!(
            client
                .fetch_item_marks(pid, MOVIE_LOGO_WIDE)
                .expect("marks"),
            ItemMarks::default()
        );
        assert_eq!(
            client
                .fetch_item_marks(Some(USERS[1].id), MOVIE_LOGO_WIDE)
                .expect("user2 untouched"),
            ItemMarks {
                favorite: true,
                voted: true
            }
        );
        assert!(client
            .fetch_item_marks(None, "no-such-item")
            .is_err());
    }

    #[test]
    fn fetch_watched_movies_returns_each_profiles_films_in_order_with_people() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let client = AioStreamsClient::new(server.default_config());
        // A user with no watched list set has watched nothing.
        assert!(client
            .fetch_watched_movies(Some(USERS[1].id))
            .expect("unset user watched")
            .is_empty());

        server.set_profile_watched(USERS[0].id, &[MOVIE_LOGO_WIDE, MOVIE_WITH_THUMB]);
        server.set_profile_watched(USERS[1].id, &[MOVIE_LOGO_DARK, MOVIE_LOGO_WIDE]);
        server.clear_requests();
        let main = client
            .fetch_watched_movies(Some(USERS[0].id))
            .expect("user1 watched");
        assert_eq!(
            main.iter().map(|it| it.id.as_str()).collect::<Vec<_>>(),
            vec![MOVIE_LOGO_WIDE, MOVIE_WITH_THUMB]
        );
        for got in &main {
            let expected = item_for(&got.id);
            assert_eq!(got.media_type, "movie");
            assert_eq!(got.directors, expected.directors);
            assert_eq!(got.cast, expected.people);
        }
        let gets: Vec<String> = server
            .requests()
            .into_iter()
            .filter(|r| r.method == "GET")
            .map(|r| r.target)
            .collect();
        assert_eq!(
            gets,
            vec![format!(
                "/jellyfin/Users/{}/Items?Filters=IsPlayed&SortBy=DatePlayed&SortOrder=Descending&Recursive=true&IncludeItemTypes=Movie&Fields=People,ProviderIds&Limit=100",
                USERS[0].id
            )]
        );

        let other = client
            .fetch_watched_movies(Some(USERS[1].id))
            .expect("user2 watched");
        assert_eq!(
            other.iter().map(|it| it.id.as_str()).collect::<Vec<_>>(),
            vec![MOVIE_LOGO_DARK, MOVIE_LOGO_WIDE]
        );
        for got in &other {
            let expected = item_for(&got.id);
            assert_eq!(got.directors, expected.directors);
            assert_eq!(got.cast, expected.people);
        }
    }

    #[test]
    fn watched_query_with_another_users_token_is_forbidden() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        server.set_profile_watched(USERS[1].id, &[MOVIE_LOGO_WIDE]);
        let target = format!("/jellyfin/Users/{}/Items?Filters=IsPlayed", USERS[1].id);
        let (status, _headers, body) = raw_http(
            authority(server.origin()),
            "GET",
            &target,
            &[("X-Emby-Token", USERS[0].auth_token)],
            b"",
        );
        assert_eq!(status, 403);
        assert!(!String::from_utf8_lossy(&body).contains(MOVIE_LOGO_WIDE));
        let (status, _headers, body) = raw_http(
            authority(server.origin()),
            "GET",
            &target,
            &[("X-Emby-Token", USERS[1].auth_token)],
            b"",
        );
        assert_eq!(status, 200);
        let value: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["Items"][0]["Id"].as_str(), Some(MOVIE_LOGO_WIDE));
    }

    #[test]
    fn watched_query_cuts_at_limit_and_marks_played() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        server.set_profile_watched(USERS[0].id, &[MOVIE_LOGO_DARK, MOVIE_LOGO_WIDE]);
        let target = format!(
            "/jellyfin/Users/{}/Items?Filters=IsPlayed&SortBy=DatePlayed&SortOrder=Descending&Recursive=true&IncludeItemTypes=Movie&Fields=People,ProviderIds&Limit=1",
            USERS[0].id
        );
        let (status, _headers, body) = raw_http(
            authority(server.origin()),
            "GET",
            &target,
            &[("X-Emby-Token", USERS[0].auth_token)],
            b"",
        );
        assert_eq!(status, 200);
        let value: Value = serde_json::from_slice(&body).unwrap();
        let items = value["Items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["Id"].as_str(), Some(MOVIE_LOGO_DARK));
        assert_eq!(items[0]["UserData"]["Played"].as_bool(), Some(true));
    }

    #[test]
    fn watched_failures_and_delay_apply_to_watched_queries() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let client = AioStreamsClient::new(server.default_config());
        server.set_profile_watched(USERS[0].id, &[MOVIE_LOGO_WIDE]);
        server.fail_next_watched_requests(1);
        assert!(client.fetch_watched_movies(Some(USERS[0].id)).is_err());
        assert_eq!(
            client
                .fetch_watched_movies(Some(USERS[0].id))
                .expect("after failure")
                .iter()
                .map(|it| it.id.as_str())
                .collect::<Vec<_>>(),
            vec![MOVIE_LOGO_WIDE]
        );
        server.set_watched_delay(Duration::from_millis(60));
        let started = Instant::now();
        assert!(client.fetch_watched_movies(Some(USERS[0].id)).is_ok());
        assert!(started.elapsed() >= Duration::from_millis(50));
        server.set_watched_delay(Duration::from_millis(0));
    }

    #[test]
    fn tmdb_facts_routes_fail_delay_and_keep_key_checks_in_front() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let auth = authority(server.images_origin());
        let movie = format!(
            "/3/movie/{}?append_to_response=credits&api_key={MOCK_TMDB_API_KEY}",
            item_for(MOVIE_LOGO_WIDE).tmdb_id
        );
        let series = format!(
            "/3/tv/{}?api_key={MOCK_TMDB_API_KEY}",
            item_for(SERIES_WITH_LOGO).tmdb_id
        );
        let find =
            format!("/3/find/tt12345678?external_source=imdb_id&api_key={MOCK_TMDB_API_KEY}");

        // The key check stays in front and does not consume a pending failure.
        server.fail_next_tmdb_facts(1);
        let no_key = format!(
            "/3/movie/{}?append_to_response=credits",
            item_for(MOVIE_LOGO_WIDE).tmdb_id
        );
        let (status, _h, _b) = raw_http(auth, "GET", &no_key, &[], b"");
        assert_eq!(status, 401);
        let (status, _h, _b) = raw_http(auth, "GET", &movie, &[], b"");
        assert_eq!(status, 500);
        let (status, _h, _b) = raw_http(auth, "GET", &movie, &[], b"");
        assert_eq!(status, 200);

        // Find is not one of the two title routes: failures do not touch it.
        server.fail_next_tmdb_facts(1);
        let (status, _h, _b) = raw_http(auth, "GET", &find, &[], b"");
        assert_eq!(status, 404);
        let (status, _h, _b) = raw_http(auth, "GET", &series, &[], b"");
        assert_eq!(status, 500);

        // 429 and 401 stay in front too.
        server.set_tmdb_limited(true);
        let (status, _h, _b) = raw_http(auth, "GET", &series, &[], b"");
        assert_eq!(status, 429);
        server.set_tmdb_limited(false);
        server.set_tmdb_rejects(true);
        let (status, _h, _b) = raw_http(auth, "GET", &series, &[], b"");
        assert_eq!(status, 401);
        server.set_tmdb_rejects(false);

        // Delay applies to the title routes only.
        server.set_tmdb_facts_delay(Duration::from_millis(250));
        let started = Instant::now();
        let (status, _h, _b) = raw_http(auth, "GET", &find, &[], b"");
        assert_eq!(status, 404);
        assert!(started.elapsed() < Duration::from_millis(200));
        let started = Instant::now();
        let (status, _h, _b) = raw_http(auth, "GET", &movie, &[], b"");
        assert_eq!(status, 200);
        assert!(started.elapsed() >= Duration::from_millis(220));
        server.set_tmdb_facts_delay(Duration::from_millis(0));
    }

    #[test]
    fn tmdb_title_body_overrides_exclude_credits_when_not_requested() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let auth = authority(server.images_origin());
        server.set_tmdb_title(
            false,
            "990001",
            json!({
                "id": 990001,
                "release_date": "2022-03-04",
                "credits": {"cast": [{"name": "Jane", "order": 0}], "crew": []}
            }),
        );
        let (status, _h, body) = raw_http(
            auth,
            "GET",
            &format!("/3/movie/990001?append_to_response=credits&api_key={MOCK_TMDB_API_KEY}"),
            &[],
            b"",
        );
        assert_eq!(status, 200);
        let v: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["release_date"].as_str(), Some("2022-03-04"));
        assert_eq!(v["credits"]["cast"][0]["name"].as_str(), Some("Jane"));

        let (status, _h, body) = raw_http(
            auth,
            "GET",
            &format!("/3/movie/990001?api_key={MOCK_TMDB_API_KEY}"),
            &[],
            b"",
        );
        assert_eq!(status, 200);
        let v: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["release_date"].as_str(), Some("2022-03-04"));
        assert!(v.get("credits").is_none());
    }

    #[test]
    fn tmdb_facts_max_open_counts_concurrent_title_requests() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let auth = authority(server.images_origin()).to_string();
        let movie = format!(
            "/3/movie/{}?append_to_response=credits&api_key={MOCK_TMDB_API_KEY}",
            item_for(MOVIE_LOGO_WIDE).tmdb_id
        );
        server.set_tmdb_facts_delay(Duration::from_millis(120));
        let n = 3usize;
        let barrier = Barrier::new(n);
        thread::scope(|scope| {
            let mut handles = Vec::new();
            for _ in 0..n {
                let auth = auth.clone();
                let movie = movie.clone();
                let barrier = &barrier;
                handles.push(scope.spawn(move || {
                    barrier.wait();
                    let (status, _h, _b) = raw_http(&auth, "GET", &movie, &[], b"");
                    assert_eq!(status, 200);
                }));
            }
            for handle in handles {
                handle.join().expect("thread");
            }
        });
        assert_eq!(server.max_open_tmdb_facts(), n);
        server.clear_requests();
        assert_eq!(server.max_open_tmdb_facts(), 0);
        server.set_tmdb_facts_delay(Duration::from_millis(0));
    }

    fn read_full_request(stream: &mut TcpStream) -> String {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        let head_end = loop {
            let n = stream.read(&mut chunk).unwrap_or(0);
            if n == 0 {
                return String::new();
            }
            buf.extend_from_slice(&chunk[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break pos + 4;
            }
        };
        let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
        let content_length = head
            .lines()
            .find_map(|line| {
                let (k, v) = line.split_once(':')?;
                if k.eq_ignore_ascii_case("content-length") {
                    v.trim().parse::<usize>().ok()
                } else {
                    None
                }
            })
            .unwrap_or(0);
        while buf.len() < head_end + content_length {
            let n = stream.read(&mut chunk).unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        head
    }

    #[test]
    fn watched_refused_profile_token_is_error_and_never_reads_main_account() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind refused server");
        let addr = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_worker = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            listener.set_nonblocking(true).unwrap();
            let mut seen: Vec<String> = Vec::new();
            while !stop_worker.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let head = read_full_request(&mut stream);
                        let line = head.lines().next().unwrap_or("").to_string();
                        seen.push(line.clone());
                        let (status, body) = if line.contains("AuthenticateByName") {
                            (
                                "200 OK",
                                r#"{"AccessToken":"tok-main","User":{"Id":"user-main","Name":"Main"}}"#,
                            )
                        } else if line.contains("AIOStreams/Token") {
                            ("403 Forbidden", r#"{"error":"forbidden"}"#)
                        } else {
                            (
                                "200 OK",
                                r#"{"Items":[{"Id":"main-film","Name":"Film","Type":"Movie","UserData":{"Played":true}}]}"#,
                            )
                        };
                        let response = format!(
                            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        let _ = stream.write_all(response.as_bytes());
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
            seen
        });
        let config = AioConfig {
            base_url: format!("http://{addr}/jellyfin"),
            uuid: "u1".to_string(),
            password: "p1".to_string(),
            active_profile_id: None,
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
        };
        let client = AioStreamsClient::new(config);
        let res = client.fetch_watched_movies(Some("user-other"));
        assert!(
            res.is_err(),
            "refused profile token must be an error: {res:?}"
        );
        stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(addr);
        let seen = handle.join().expect("join refused server");
        assert!(
            seen.iter().all(|line| !line.starts_with("GET ")),
            "main account films must never be requested: {seen:?}"
        );
        assert!(
            seen.iter().any(|line| line.contains("AIOStreams/Token")),
            "profile token was requested: {seen:?}"
        );
    }
}
