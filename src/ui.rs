use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::scroll_area::ScrollBarVisibility;
use eframe::egui::{
    self, Align, ColorImage, CursorIcon, FontId, Layout, Margin, Pos2, Rect, RichText,
    TextureHandle, TextureOptions, Vec2,
};

use crate::aiostreams;
use crate::aiostreams::AioStreamsClient;
use crate::aiostreams::ItemMarks;
use crate::cache;
use crate::catalog_pages::CatalogPages;
use crate::config;
use crate::image_cache::ImageCache;
use crate::load_queue::LoadQueue;
use crate::mock_jellyfin::{MockJellyfinServer, DEMO_IMAGE_DELAY};
use crate::mock_server::MockAioStreamsServer;
use crate::page_titles::PageTitles;
use crate::player::{create_player, MediaPlayer};
use crate::image_fit::shrink_to_fit;
use crate::posters::{ImageJob, ImageKey, ImageKind, ImageShelf, Priority};
use crate::saved_home;
use crate::saved_series::{Reached, Target};
use crate::server_reports::{Report, ReportSchedule};
use crate::start_screen::StartScreen;
use crate::start_timing as timing_log;
use crate::stream_prep::StreamPrep;
use crate::home_view::{
    draw_banner, draw_catalog_row, draw_continue_row, draw_poster_grid, page_message, page_title,
    BannerClick, PageMessage, catalog_row_h, NEAR_CARDS_W,
};
use crate::theme;
use crate::widgets::{
    button_width, menu_item, menu_separator, notice, overlay_button, overlay_icon_button,
    overlay_loading, overlay_select, paint_seek_bar, paint_steady_time, paint_vertical_gradient,
    player_message, primary_button, secondary_button, slider, top_bar, Icon, NoticeKind, TopBar,
    TopBarProfile, TopBarUpdate,
};
use crate::title_logo::TitleLogoWaits;
use crate::title_index::{self, TitleIndex};
use crate::types::{
    AioConfig, AudioCodec, CatalogItem, DynamicRange, Episode, ImageRgba, LastVersion, Manifest,
    NextUp, PlaybackState, PlayerStatus, Profile, SearchSource, Season, StreamVersion, TmdbFilters,
    VideoCodec,
};
use crate::tmdb::{TmdbKeyState, MISSING_NOTICE};
use crate::tmdb_search::{
    valid_imdb_id, valid_tmdb_id, Answer, Outcome, Query, Resolved, Subject, TmdbClient, TmdbHosts,
    TmdbSearches, Want,
};
use crate::tmdb_titles::{same_title, today, SearchEnd, TitleSearch};
use crate::updater::{self, UpdateInfo};
use crate::resume_recovery::load_resume;
use crate::watch_positions::{
    is_finished, UseGuard, WatchStep, WatchStore, WatchTracker, SAVE_INTERVAL,
};

#[cfg(feature = "screens")]
mod screens;
#[cfg(feature = "screens")]
pub use screens::run as run_screens;

mod detail_view;
mod prepare_ahead;
mod series_open;
mod settings_view;
mod tmdb_filters_view;
mod versions_view;
mod catalog_view;
mod login_view;
mod profiles_view;
#[cfg(test)]
use versions_view::draw_aiostreams_badges;

const MAX_OPEN_CATALOGS: usize = 4;
const FIRST_CATALOGS: usize = 4;
const LOCAL_RESULTS: usize = 120;
const UPDATE_CHECK_INTERVAL: Duration = Duration::from_secs(90);
const NOTICE_DURATION: Duration = Duration::from_secs(6);
const TMDB_FAILED_MSG: &str = "TMDB non risponde. Riprova tra poco.";
const TMDB_LIMITED_MSG: &str = "TMDB ha ricevuto troppe richieste. Riprova tra poco.";
const TMDB_CANNOT_OPEN_MSG: &str = "I titoli di TMDB non si possono ancora aprire: StreamFast aspetta i primi titoli dei tuoi cataloghi. Per cercare subito scegli Entrambi in Impostazioni, Esplorazione.";
const TMDB_SHORT_MSG: &str = "Scrivi almeno due lettere per cercare su TMDB.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SearchRoute {
    Both,
    Instance,
    Tmdb,
    WaitKey,
    CannotOpen,
}

fn note_earliest_retry(slot: &mut Option<Instant>, at: Option<Instant>, now: Instant) {
    if let Some(at) = at {
        if at > now {
            *slot = Some(slot.map_or(at, |cur| cur.min(at)));
        }
    }
}

fn same_item_ids(old: &[CatalogItem], new: &[CatalogItem]) -> bool {
    old.len() == new.len() && old.iter().zip(new.iter()).all(|(a, b)| a.id == b.id)
}

fn same_catalog_ids(old: &Manifest, new: &Manifest) -> bool {
    old.catalogs.len() == new.catalogs.len()
        && old
            .catalogs
            .iter()
            .zip(new.catalogs.iter())
            .all(|(a, b)| a.id == b.id)
}

fn same_profile_list(old: &[Profile], new: &[Profile]) -> bool {
    old.len() == new.len()
        && old
            .iter()
            .zip(new.iter())
            .all(|(a, b)| a.id == b.id && a.name == b.name)
}

const PUBLIC_INSTANCES: &[(&str, &str)] = &[
    ("Personalizzato...", ""),
    (
        "MidnightIgnite ForTheWeebs Stable (Jellyfin)",
        "https://aiostreamsfortheweebsstable.midnightignite.me/jellyfin",
    ),
    (
        "MidnightIgnite (Jellyfin)",
        "https://aiostreams.midnightignite.me/jellyfin",
    ),
    ("MidnightIgnite (Standard)", "https://aiostreams.midnightignite.me"),
    ("ElfHosted Stable (Standard)", "https://aiostreams.elfhosted.com"),
    (
        "ElfHosted Stable (Jellyfin)",
        "https://aiostreams.elfhosted.com/jellyfin",
    ),
    ("Viren070 Nightly (Standard)", "https://aiostreams.viren070.me"),
    (
        "Viren070 Nightly (Jellyfin)",
        "https://aiostreams.viren070.me/jellyfin",
    ),
];

const AUDIO_LANG_OPTIONS: &[&str] = &[
    "Default", "IT", "EN", "ES", "FR", "DE", "PT", "JA", "KO", "ZH", "RU", "NL", "PL", "SV", "DA",
    "FI", "NO", "TR", "AR", "HI", "EL", "HE", "UK", "CS", "RO", "HU",
];
const SUB_LANG_OPTIONS: &[&str] = &[
    "Nessuno", "IT", "EN", "ES", "FR", "DE", "PT", "JA", "KO", "ZH", "RU", "NL", "PL", "SV", "DA",
    "FI", "NO", "TR", "AR", "HI", "EL", "HE", "UK", "CS", "RO", "HU",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    Normal,
    MockDemo,
    SmokeTest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum NavFilter {
    Home,
    Movies,
    Series,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum View {
    Login,
    Profiles,
    Browse,
    Player,
}

fn timing_log_path() -> Option<PathBuf> {
    cache::cache_dir()
        .and_then(|dir| dir.parent().map(|parent| parent.to_path_buf()))
        .map(|dir| dir.join("tempi-avvio.log"))
}

fn build_start_timing(mode: AppMode, prepare_ahead: bool) -> timing_log::StartTiming {
    if cfg!(feature = "timing-log") && mode == AppMode::Normal {
        if let Some(path) = timing_log_path() {
            return timing_log::StartTiming::to_file(path, prepare_ahead);
        }
    }
    timing_log::StartTiming::off()
}

fn timing_address_class(base_url: &str, url: &str) -> timing_log::AddressClass {
    match aiostreams::address_kind(base_url, url) {
        Some(aiostreams::AddressKind::Playback) => timing_log::AddressClass::Playback,
        Some(aiostreams::AddressKind::Proxy) => timing_log::AddressClass::Proxy,
        Some(aiostreams::AddressKind::Server) => timing_log::AddressClass::Server,
        Some(aiostreams::AddressKind::Other) => timing_log::AddressClass::External,
        None => timing_log::AddressClass::Other,
    }
}

/// One block of the Home whose position under the mouse must stay put while answers arrive.
#[derive(Debug, Clone, PartialEq, Eq)]
enum HomeBlock {
    Banner,
    Resume,
    Row(String),
}

/// A Home block drawn in the last frame: top relative to the scroll content and height with
/// the gap below included.
#[derive(Debug, Clone)]
struct HomeBlockBox {
    block: HomeBlock,
    top: f32,
    height: f32,
}

enum DemoServer {
    Aio(MockAioStreamsServer),
    Jellyfin(MockJellyfinServer),
}

impl DemoServer {
    fn default_config(&self) -> AioConfig {
        match self {
            DemoServer::Aio(s) => s.default_config(),
            DemoServer::Jellyfin(s) => s.default_config(),
        }
    }
}

enum WorkerMsg {
    ProfilesLoaded {
        gen: u64,
        res: Result<Vec<Profile>, String>,
    },
    ManifestLoaded {
        gen: u64,
        res: Result<Manifest, String>,
    },
    CatalogLoaded {
        gen: u64,
        catalog_id: String,
        res: Result<Vec<CatalogItem>, String>,
    },
    CatalogPageLoaded {
        gen: u64,
        catalog_id: String,
        start: usize,
        res: Result<Vec<CatalogItem>, String>,
    },
    ResumeLoaded {
        gen: u64,
        profile_id: Option<String>,
        res: Result<Vec<CatalogItem>, String>,
    },
    // No gen: the saved cache matters even after a reconnection.
    CatalogsSaved,
    // No gen: the answer matters even after a reconnection.
    ItemActionDone {
        profile_id: Option<String>,
        item_id: String,
        action: ItemAction,
        res: Result<(), String>,
    },
    ItemMarksLoaded {
        gen: u64,
        profile_id: Option<String>,
        item_id: String,
        asked_actions: u64,
        res: Result<ItemMarks, String>,
    },
    SearchLoaded {
        conn: u64,
        gen: u64,
        owner: Option<String>,
        query: String,
        res: Result<Vec<CatalogItem>, String>,
    },
    SearchPart {
        conn: u64,
        gen: u64,
        owner: Option<String>,
        items: Vec<CatalogItem>,
    },
    // No gen: the saved title index matters even after a reconnection.
    TitlesSaved,
    ImageLoaded {
        gen: u64,
        key: ImageKey,
        image: ImageRgba,
    },
    // The error text is not sent: it may hold an address.
    ImageFailed {
        gen: u64,
        key: ImageKey,
        cache_only: bool,
    },
    SeasonsLoaded {
        gen: u64,
        series_id: String,
        res: Result<Vec<Season>, String>,
        prefetch: Vec<String>,
    },
    EpisodesLoaded {
        gen: u64,
        series_id: String,
        season_id: String,
        res: Result<Vec<Episode>, String>,
    },
    NextUpLoaded {
        gen: u64,
        profile_id: Option<String>,
        series_id: String,
        open_id: u64,
        res: Result<Option<NextUp>, String>,
    },
    SeriesSaved {
        series_id: String,
    },
    ReachedSaved,
    StreamsLoaded {
        gen: u64,
        item_id: String,
        res: Result<Vec<StreamVersion>, String>,
    },
    // Carries only the open id and its outcome, never an address.
    StreamPrepared {
        id: u64,
        outcome: aiostreams::PrepareOutcome,
    },
    TmdbKeyRead {
        read: u64,
        state: TmdbKeyState,
    },
    TmdbAnswer {
        gen: u64,
        read: u64,
        query: Query,
        outcome: Outcome,
    },
    TmdbTitle {
        conn: u64,
        gen: u64,
        owner: Option<String>,
        read: u64,
        filters: TmdbFilters,
        item: CatalogItem,
    },
    TmdbTitlesEnd {
        conn: u64,
        gen: u64,
        owner: Option<String>,
        read: u64,
        filters: TmdbFilters,
        query: String,
        ids: Vec<String>,
        end: SearchEnd,
    },
    UpdateChecked(Option<UpdateInfo>),
    UpdateFinished(Result<String, String>),
    LibmpvInstalled(Result<String, String>),
}

struct SmokeState {
    started_at: Instant,
    triggered_connect: bool,
    triggered_streams: bool,
    triggered_play: bool,
    outcome: Arc<Mutex<Option<Result<String, String>>>>,
}

pub struct StreamFastApp {
    mode: AppMode,
    view: View,
    nav: NavFilter,
    style_applied: bool,
    startup_done: bool,

    // Search state (remote via AIOStreams)
    search_query: String,
    search_submitted: String,
    search_last_change: Option<Instant>,
    search_loading: bool,
    search_results: Vec<CatalogItem>,
    search_error: Option<String>,
    search_gen: u64,
    search_route: SearchRoute,
    latest_search: Arc<AtomicU64>,
    title_index: TitleIndex,
    tmdb_index: TitleIndex,
    tmdb_titles: Arc<TitleSearch>,
    tmdb_searching: bool,
    title_owner: Option<String>,
    titles_saver: Option<thread::JoinHandle<()>>,
    titles_discard: bool,
    titles_saved_at: Option<Instant>,
    search_scroll_top: bool,

    // Overlays
    show_profile_menu: bool,
    show_settings_modal: bool,
    show_detail_modal: bool,
    show_versions_modal: bool,
    versions_modal_title: String,
    versions_modal_year: String,
    versions_filter: String,

    // User preferences (persisted in config.json)
    default_audio_lang: String,
    default_sub_lang: String,
    auto_play_first_stream: bool,
    top10_mode: String,
    top10_catalog_ids: Vec<String>,
    default_volume: u8,
    poster_labels_enabled: bool,
    prepare_ahead: bool,
    tmdb_filters: TmdbFilters,
    search_source: SearchSource,
    tmdb_languages_open: bool,
    tmdb_genres_open: bool,
    settings_tab: usize,
    catalog_modal: Option<(String, String)>,

    // Auth / instance state
    selected_instance_idx: usize,
    base_url: String,
    uuid: String,
    password: String,
    active_profile_id: Option<String>,
    profile_picked: bool,
    auto_login_pending: bool,
    status_text: String,
    error_text: Option<String>,
    manifest_loading: bool,
    catalog_queue: LoadQueue<String>,
    // When the manifest request may be asked again after a connection failure (saved Home shown).
    server_retry_at: Option<Instant>,

    // Updater state
    available_update: Option<UpdateInfo>,
    update_in_progress: bool,
    update_status: Option<String>,
    last_update_check: Instant,
    libmpv_installing: bool,
    libmpv_status: Option<String>,

    client: Option<Arc<AioStreamsClient>>,
    tmdb_key: TmdbKeyState,
    tmdb_read: u64,
    tmdb_notice_shown: bool,
    tmdb_logo: Option<TextureHandle>,
    tmdb_hosts: Option<TmdbHosts>,
    tmdb_client: Option<Arc<TmdbClient>>,
    tmdb_searches: TmdbSearches,
    mock_server: Option<DemoServer>,
    profiles: Vec<Profile>,
    profile_textures: HashMap<String, TextureHandle>,
    // The profiles in memory were read from disk and not confirmed by the server yet.
    profiles_from_disk: bool,
    // Account key the profiles in memory belong to.
    profiles_account: Option<String>,
    // Profile chosen while the list still came from disk (waits for the fresh list).
    pending_profile_choice: Option<String>,
    manifest: Option<Manifest>,
    resume_items: Vec<CatalogItem>,
    resume_error: Option<String>, // why "Continua a guardare" could not be loaded
    resume_positions: HashMap<String, f64>, // item id -> resume position in seconds
    resume_removing: HashSet<(Option<String>, String)>, // (profile id, item id) of cards hidden while removal is asked
    item_marks: HashMap<(Option<String>, String), ItemMarks>, // known favourite/vote per (profile id, item id)
    item_action_seq: HashMap<(Option<String>, String), u64>, // finished actions per (profile id, item id)
    item_menu_open: Option<String>, // title whose menu was open in the previous frame
    item_menu_published: Option<ItemMenuState>, // state last published to the open menu
    notice: Option<(String, Instant)>, // failed-action message and when it goes away
    info_notice: Option<(String, Instant)>, // neutral information message and when it goes away
    catalog_rows: HashMap<String, Vec<CatalogItem>>,
    page_titles: PageTitles,
    catalog_pages: CatalogPages,
    page_errors_h: HashMap<NavFilter, f32>,
    home_loading_h: f32, // last height of the Home "Caricamento cataloghi..." block
    // Where the saved Home is written; None outside Normal mode and in tests.
    catalogs_dir: Option<PathBuf>,
    // Bounded image cache; Some only where catalogs_dir is Some, or injected by a test.
    image_cache: Option<Arc<ImageCache>>,
    catalogs_dirty: bool, // rows arrived since the last save started
    catalogs_saver: Option<thread::JoinHandle<()>>,
    catalogs_discard: bool, // the file must be deleted when the save in progress ends
    // The shown manifest and rows come from disk and were not confirmed by the server yet.
    home_from_disk: bool,
    // The shown manifest came from disk and was not replaced by a server answer yet.
    manifest_from_disk: bool,
    // This connection started with a banner from disk: only then the scroll follows the mouse.
    // A cold load starts from empty rows, and following them would push the banner out of view.
    home_opened_from_disk: bool,
    // Catalogs whose row came from disk and was not refreshed yet.
    saved_rows: HashSet<String>,
    // "Continua a guardare" shown comes from disk and was not replaced by a server answer yet.
    resume_from_disk: bool,
    // The block under the mouse in the last Home frame, its relative top, the Home clip,
    // the content top on screen, the page layer, the window size and the scroll offset.
    home_hover: Option<HomeBlock>,
    home_hover_top: Option<f32>,
    home_hover_pos: Option<Pos2>,
    home_blocks: Vec<HomeBlockBox>,
    home_clip: Option<Rect>,
    home_content_top: f32,
    home_layer: Option<egui::LayerId>,
    home_frame_size: Option<Vec2>,
    home_scroll: f32,
    // The mouse is on a profile tile of the profile page in the last frame.
    profile_tile_hover: bool,
    profile_hover_pos: Option<Pos2>,
    profile_tiles: Vec<Rect>,
    profile_clip: Option<Rect>,
    profile_layer: Option<egui::LayerId>,
    // Server answers that replace something shown from disk and wait for the mouse.
    held_rows: HashMap<String, Vec<CatalogItem>>,
    held_resume: Option<Vec<CatalogItem>>,
    held_manifest: Option<Manifest>,
    held_profiles: Option<Vec<Profile>>,
    resume_dirty: bool, // "Continua a guardare" changed since the last save started
    catalog_errors: HashMap<String, String>, // why a catalog is missing, by catalog id
    row_scroll_offsets: HashMap<String, f32>,
    items_by_id: HashMap<String, CatalogItem>,
    images: ImageShelf,
    title_logos: TitleLogoWaits,

    // Series seasons & episodes state (cached in memory for instant reopening)
    seasons: Vec<Season>,
    seasons_cache: HashMap<String, Vec<Season>>,
    episodes_cache: HashMap<String, Vec<Episode>>,
    seasons_series_id: Option<String>,
    selected_season_idx: usize,
    selected_season_id: Option<String>,
    episodes: Vec<Episode>,
    episodes_loading: bool,
    // Why the seasons or the selected season's episodes are missing.
    episodes_error: Option<String>,
    expanded_seasons: HashSet<String>,
    selected_episode_id: Option<String>,
    selected_episode_label: Option<String>,
    // Point reached per series of the active profile, and series recorded in this run.
    reached: HashMap<String, Reached>,
    reached_owner: Option<String>,
    reached_now: HashSet<String>,
    reached_dirty: bool,
    reached_saver: Option<thread::JoinHandle<()>>,
    reached_discard: bool,
    // Series sheet opening: target, place, saved data and background refresh.
    reached_episode_id: Option<String>,
    series_target: Option<Target>,
    series_next_up: Option<NextUp>,
    season_by_hand: bool,
    open_id: u64,
    series_settle_waits: bool,
    series_list_engaged: bool,
    series_last_pointer: Option<Pos2>,
    series_episode_list_rect: Option<Rect>,
    series_user_scrolled: bool,
    series_scrolled_for: Option<String>,
    series_account: Option<String>,
    series_fresh: HashSet<String>,
    episodes_fetching: HashSet<String>,
    episodes_from_disk: HashSet<String>,
    series_dirty: HashSet<String>,
    series_savers: HashMap<String, thread::JoinHandle<()>>,
    series_discard: bool,

    selected_item_id: Option<String>,
    streams: Vec<StreamVersion>,
    // The title (movie or episode) that `streams` belongs to or is being loaded for;
    // always changed together with `streams`.
    versions_item_id: Option<String>,
    // Media type of versions_item_id, needed to load its list again.
    versions_media_type: String,
    // The versions list was just opened and has not been positioned on the remembered row yet.
    versions_scroll_pending: bool,
    streams_loading: bool,
    // Why the list of versions for versions_item_id is missing.
    streams_error: Option<String>,
    streams_cache: HashMap<String, Vec<StreamVersion>>,
    last_versions: cache::LastVersions,
    streams_fetching_id: Option<String>,
    pending_auto_play_item_id: Option<String>,
    // Asking versions ahead and preparing one stream; never changes what is shown.
    prep: StreamPrep,
    // Timing log from the title sheet to the first picture; off unless enabled.
    start_timing: timing_log::StartTiming,
    prep_list_asked: Option<String>,
    prep_next: Option<(String, String)>,
    prep_next_loaded_for: Option<String>,
    // Title clicked in "Continua a guardare": shows the start screen while the list
    // loads and until the first video frame (or until it is cancelled).
    start_screen: Option<StartScreen>,
    active_stream_idx: Option<usize>,

    player: Box<dyn MediaPlayer>,
    video_texture: Option<TextureHandle>,
    active_stream_url: Option<String>,
    active_stream_title: Option<String>,
    active_playback_item_id: Option<String>,
    pending_start_secs: Option<f64>,
    watch_store: Option<WatchStore>,
    watch_tracker: Option<WatchTracker>,
    watch_use: Option<UseGuard>,
    play_reports: Option<ReportSchedule>,
    // Result of the last report that left; true when the server accepted it.
    report_lane: Option<Receiver<bool>>,
    // Finish signals of stop reports still in flight, awaited briefly on exit.
    stop_reports: Vec<Receiver<()>>,
    video_frames_received: usize,
    player_error: Option<String>,
    seek_drag_secs: Option<f64>,
    selected_audio: String,
    selected_sub: String,
    applied_default_tracks: bool,
    volume: f32,
    muted: bool,
    is_fullscreen: bool,
    last_pointer_pos: Option<Pos2>,
    last_mouse_move: Instant,

    tx: Sender<WorkerMsg>,
    rx: Receiver<WorkerMsg>,
    generation: u64,
    smoke: Option<SmokeState>,
}

impl StreamFastApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        Self::build(AppMode::Normal, None, None)
    }

    pub fn new_mock_demo(
        _cc: &eframe::CreationContext<'_>,
        server: MockAioStreamsServer,
    ) -> Self {
        // Demo keeps the failing catalog on; the smoke test must not (an error closes it as failed).
        server.set_failing_catalog(true);
        Self::build(AppMode::MockDemo, Some(DemoServer::Aio(server)), None)
    }

    pub fn new_mock_demo_jellyfin(
        _cc: &eframe::CreationContext<'_>,
        server: MockJellyfinServer,
    ) -> Self {
        server.set_image_delay(DEMO_IMAGE_DELAY);
        Self::build(AppMode::MockDemo, Some(DemoServer::Jellyfin(server)), None)
    }

    pub fn new_smoke_test(
        _cc: &eframe::CreationContext<'_>,
        server: MockAioStreamsServer,
        outcome: Arc<Mutex<Option<Result<String, String>>>>,
    ) -> Self {
        Self::build(AppMode::SmokeTest, Some(DemoServer::Aio(server)), Some(outcome))
    }

    fn build(
        mode: AppMode,
        mock_server: Option<DemoServer>,
        smoke_outcome: Option<Arc<Mutex<Option<Result<String, String>>>>>,
    ) -> Self {
        let mut selected_instance_idx = 0usize;
        let mut auto_login_pending = false;
        let mut default_audio_lang = "IT".to_string();
        let mut default_sub_lang = "Nessuno".to_string();
        let mut auto_play_first_stream = false;
        let mut top10_mode = "off".to_string();
        let mut top10_catalog_ids = Vec::new();
        let mut default_volume = 100u8;
        let mut poster_labels_enabled = true;
        let mut prepare_ahead = true;
        let mut tmdb_filters = TmdbFilters::default();
        let mut search_source = SearchSource::default();

        let (base_url, uuid, password, active_profile_id) = if let Some(ref srv) = mock_server {
            let cfg = srv.default_config();
            (cfg.base_url, cfg.uuid, cfg.password, cfg.active_profile_id)
        } else if mode == AppMode::Normal {
            if let Some(saved) = config::load_config() {
                if let Some((idx, _)) = PUBLIC_INSTANCES.iter().enumerate().find(|(_, (_, url))| {
                    !url.is_empty()
                        && url.eq_ignore_ascii_case(saved.base_url.trim().trim_end_matches('/'))
                }) {
                    selected_instance_idx = idx;
                }
                if let Some(a) = saved.default_audio_lang {
                    default_audio_lang = a;
                }
                if let Some(s) = saved.default_sub_lang {
                    default_sub_lang = s;
                }
                auto_play_first_stream = saved.auto_play_first_stream;
                if let Some(m) = saved
                    .top10_mode
                    .filter(|m| m == "off" || m == "auto" || m == "manual")
                {
                    top10_mode = m;
                }
                top10_catalog_ids = saved.top10_catalog_ids;
                if let Some(v) = saved.default_volume {
                    default_volume = v.min(100);
                }
                if let Some(p) = saved.poster_labels_enabled {
                    poster_labels_enabled = p;
                }
                if let Some(p) = saved.prepare_ahead {
                    prepare_ahead = p;
                }
                tmdb_filters = saved.tmdb_filters;
                search_source = saved.search_source;
                auto_login_pending = true;
                (saved.base_url, saved.uuid, saved.password, saved.active_profile_id)
            } else {
                (String::new(), String::new(), String::new(), None)
            }
        } else {
            (String::new(), String::new(), String::new(), None)
        };

        let start_timing = build_start_timing(mode, prepare_ahead);
        let catalogs_dir = if mode == AppMode::Normal {
            cache::cache_dir()
        } else {
            None
        };
        let image_cache = catalogs_dir
            .as_ref()
            .map(|dir| Arc::new(ImageCache::new(dir.clone())));
        if let Some(cache) = &image_cache {
            cache.trim_in_background();
        }
        let watch_store = catalogs_dir.clone().map(WatchStore::open);
        let (tx, rx) = mpsc::channel();
        let smoke = smoke_outcome.map(|outcome| SmokeState {
            started_at: Instant::now(),
            triggered_connect: false,
            triggered_streams: false,
            triggered_play: false,
            outcome,
        });

        // Show Profiles immediately on restart when credentials are already saved!
        let initial_view = if matches!(mode, AppMode::MockDemo | AppMode::SmokeTest) {
            View::Browse
        } else if auto_login_pending {
            View::Profiles
        } else {
            View::Login
        };

        let loaded_profiles = if auto_login_pending {
            match &catalogs_dir {
                Some(dir) => cache::load_profiles_in(dir),
                None => cache::load_profiles(),
            }
        } else {
            Vec::new()
        };
        let profiles_from_disk = auto_login_pending && !loaded_profiles.is_empty();
        let profiles_account = if auto_login_pending {
            Some(saved_home::account_key(&base_url, &uuid))
        } else {
            None
        };
        let tmdb_hosts = if mode == AppMode::Normal {
            Some(TmdbHosts::real())
        } else if let Some(DemoServer::Jellyfin(ref s)) = mock_server {
            let origin = s.images_origin().to_string();
            Some(TmdbHosts {
                api: origin.clone(),
                images: origin,
            })
        } else {
            None
        };

        let mut app = Self {
            mode,
            view: initial_view,
            nav: NavFilter::Home,
            style_applied: false,
            startup_done: false,
            search_query: String::new(),
            search_submitted: String::new(),
            search_last_change: None,
            search_loading: false,
            search_results: Vec::new(),
            search_error: None,
            search_gen: 0,
            search_route: SearchRoute::Both,
            latest_search: Arc::new(AtomicU64::new(0)),
            title_index: TitleIndex::default(),
            tmdb_index: TitleIndex::default(),
            tmdb_titles: Arc::new(TitleSearch::new()),
            tmdb_searching: false,
            title_owner: None,
            titles_saver: None,
            titles_discard: false,
            titles_saved_at: None,
            search_scroll_top: false,
            show_profile_menu: false,
            show_settings_modal: false,
            show_detail_modal: false,
            show_versions_modal: false,
            versions_modal_title: String::new(),
            versions_modal_year: String::new(),
            versions_filter: String::new(),
            default_audio_lang: default_audio_lang.clone(),
            default_sub_lang: default_sub_lang.clone(),
            auto_play_first_stream,
            top10_mode,
            top10_catalog_ids,
            default_volume,
            poster_labels_enabled,
            prepare_ahead,
            tmdb_filters,
            search_source,
            tmdb_languages_open: false,
            tmdb_genres_open: false,
            settings_tab: 0,
            catalog_modal: None,
            selected_instance_idx,
            base_url,
            uuid,
            password,
            active_profile_id,
            profile_picked: mode == AppMode::SmokeTest,
            auto_login_pending,
            status_text: String::new(),
            error_text: None,
            manifest_loading: false,
            catalog_queue: LoadQueue::new(MAX_OPEN_CATALOGS),
            server_retry_at: None,
            available_update: None,
            update_in_progress: false,
            update_status: None,
            last_update_check: Instant::now(),
            libmpv_installing: false,
            libmpv_status: None,
            client: None,
            tmdb_key: TmdbKeyState::NotRead,
            tmdb_read: 0,
            tmdb_notice_shown: false,
            tmdb_logo: None,
            tmdb_hosts,
            tmdb_client: None,
            tmdb_searches: TmdbSearches::new(),
            mock_server,
            profiles: loaded_profiles,
            profile_textures: HashMap::new(),
            profiles_from_disk,
            profiles_account,
            pending_profile_choice: None,
            manifest: None,
            resume_items: Vec::new(),
            resume_error: None,
            resume_positions: HashMap::new(),
            resume_removing: HashSet::new(),
            item_marks: HashMap::new(),
            item_action_seq: HashMap::new(),
            item_menu_open: None,
            item_menu_published: None,
            notice: None,
            info_notice: None,
            catalog_rows: HashMap::new(),
            page_titles: PageTitles::default(),
            catalog_pages: CatalogPages::new(),
            page_errors_h: HashMap::new(),
            home_loading_h: 0.0,
            catalogs_dir,
            image_cache,
            catalogs_dirty: false,
            catalogs_saver: None,
            catalogs_discard: false,
            home_from_disk: false,
            manifest_from_disk: false,
            home_opened_from_disk: false,
            saved_rows: HashSet::new(),
            resume_from_disk: false,
            home_hover: None,
            home_hover_top: None,
            home_hover_pos: None,
            home_blocks: Vec::new(),
            home_clip: None,
            home_content_top: 0.0,
            home_layer: None,
            home_frame_size: None,
            home_scroll: 0.0,
            profile_tile_hover: false,
            profile_hover_pos: None,
            profile_tiles: Vec::new(),
            profile_clip: None,
            profile_layer: None,
            held_rows: HashMap::new(),
            held_resume: None,
            held_manifest: None,
            held_profiles: None,
            resume_dirty: false,
            catalog_errors: HashMap::new(),
            row_scroll_offsets: HashMap::new(),
            items_by_id: HashMap::new(),
            images: ImageShelf::new(),
            title_logos: TitleLogoWaits::new(),
            seasons: Vec::new(),
            seasons_cache: HashMap::new(),
            episodes_cache: HashMap::new(),
            seasons_series_id: None,
            selected_season_idx: 0,
            selected_season_id: None,
            episodes: Vec::new(),
            episodes_loading: false,
            episodes_error: None,
            expanded_seasons: HashSet::new(),
            selected_episode_id: None,
            selected_episode_label: None,
            reached: HashMap::new(),
            reached_owner: None,
            reached_now: HashSet::new(),
            reached_dirty: false,
            reached_saver: None,
            reached_discard: false,
            reached_episode_id: None,
            series_target: None,
            series_next_up: None,
            season_by_hand: false,
            open_id: 0,
            series_settle_waits: false,
            series_list_engaged: false,
            series_last_pointer: None,
            series_episode_list_rect: None,
            series_user_scrolled: false,
            series_scrolled_for: None,
            series_account: None,
            series_fresh: HashSet::new(),
            episodes_fetching: HashSet::new(),
            episodes_from_disk: HashSet::new(),
            series_dirty: HashSet::new(),
            series_savers: HashMap::new(),
            series_discard: false,
            selected_item_id: None,
            streams: Vec::new(),
            versions_item_id: None,
            versions_media_type: String::new(),
            versions_scroll_pending: true,
            streams_loading: false,
            streams_error: None,
            streams_cache: HashMap::new(),
            last_versions: if mode == AppMode::Normal {
                cache::load_last_versions()
            } else {
                cache::LastVersions::new()
            },
            streams_fetching_id: None,
            pending_auto_play_item_id: None,
            prep: StreamPrep::new(),
            start_timing,
            prep_list_asked: None,
            prep_next: None,
            prep_next_loaded_for: None,
            start_screen: None,
            active_stream_idx: None,
            player: create_player(),
            video_texture: None,
            active_stream_url: None,
            active_stream_title: None,
            active_playback_item_id: None,
            pending_start_secs: None,
            watch_store,
            watch_tracker: None,
            watch_use: None,
            play_reports: None,
            report_lane: None,
            stop_reports: Vec::new(),
            video_frames_received: 0,
            player_error: None,
            seek_drag_secs: None,
            selected_audio: default_audio_lang,
            selected_sub: default_sub_lang,
            applied_default_tracks: false,
            volume: f32::from(default_volume),
            muted: false,
            is_fullscreen: false,
            last_pointer_pos: None,
            last_mouse_move: Instant::now(),
            tx,
            rx,
            generation: 0,
            smoke,
        };
        app.open_title_index();
        app
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        if self.style_applied {
            return;
        }
        theme::load_fonts(ctx);
        theme::apply_theme(ctx);
        self.style_applied = true;
    }

    fn current_config(&self) -> AioConfig {
        AioConfig {
            base_url: self.base_url.trim().to_string(),
            uuid: self.uuid.trim().to_string(),
            password: self.password.clone(),
            active_profile_id: self.active_profile_id.clone(),
            default_audio_lang: Some(self.default_audio_lang.clone()),
            default_sub_lang: Some(self.default_sub_lang.clone()),
            auto_play_first_stream: self.auto_play_first_stream,
            top10_mode: Some(self.top10_mode.clone()),
            top10_catalog_ids: self.top10_catalog_ids.clone(),
            default_volume: Some(self.default_volume),
            poster_labels_enabled: Some(self.poster_labels_enabled),
            prepare_ahead: Some(self.prepare_ahead),
            tmdb_filters: self.tmdb_filters.clone(),
            search_source: self.search_source,
        }
    }

    fn watch_target(&self) -> Option<(WatchStore, String)> {
        let store = self.watch_store.as_ref()?;
        let profile = self.active_profile_id.as_ref()?;
        let client = self.client.as_ref()?;
        if !client.is_jellyfin() {
            return None;
        }
        Some((store.clone(), profile.clone()))
    }

    fn save_preferences(&self) {
        if self.mode == AppMode::Normal && !self.base_url.trim().is_empty() {
            let _ = config::save_config(&self.current_config());
        }
    }

    fn check_update_async(&self, ctx: &egui::Context) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            if let Ok(opt) = updater::check_for_update() {
                let _ = tx.send(WorkerMsg::UpdateChecked(opt));
                ctx.request_repaint();
            }
        });
    }

    fn install_update_async(&mut self, info: UpdateInfo, ctx: &egui::Context) {
        self.update_in_progress = true;
        self.update_status = Some(format!("Scaricamento v{}...", info.version));
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let res = updater::download_and_install(&info);
            let _ = tx.send(WorkerMsg::UpdateFinished(res));
            ctx.request_repaint();
        });
    }

    fn install_libmpv_async(&mut self, ctx: &egui::Context) {
        if self.libmpv_installing {
            return;
        }
        self.libmpv_installing = true;
        self.libmpv_status = Some("Scaricamento libmpv...".to_string());
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let res = updater::download_libmpv();
            let _ = tx.send(WorkerMsg::LibmpvInstalled(res));
            ctx.request_repaint();
        });
    }

    fn start_mock_and_connect(&mut self, ctx: &egui::Context) {
        if self.mock_server.is_none() {
            match MockAioStreamsServer::start() {
                Ok(srv) => self.mock_server = Some(DemoServer::Aio(srv)),
                Err(e) => {
                    self.error_text = Some(format!("Errore avvio mock: {e}"));
                    return;
                }
            }
        }
        if let Some(ref srv) = self.mock_server {
            let cfg = srv.default_config();
            self.base_url = cfg.base_url;
            self.uuid = cfg.uuid;
            self.password = cfg.password;
            self.active_profile_id = cfg.active_profile_id;
        }
        self.profile_picked = false;
        self.connect(ctx);
    }

    fn connect(&mut self, ctx: &egui::Context) {
        let cfg = self.current_config();
        if cfg.base_url.is_empty() {
            self.error_text = Some("Inserisci o scegli l'URL dell'istanza AIOStreams.".to_string());
            self.view = View::Login;
            return;
        }
        let account = saved_home::account_key(&cfg.base_url, &cfg.uuid);
        if self.series_account.as_deref() != Some(account.as_str()) {
            self.seasons_cache.clear();
            self.episodes_cache.clear();
            self.episodes_fetching.clear();
            self.episodes_from_disk.clear();
            self.series_fresh.clear();
            self.series_dirty.clear();
            self.series_account = Some(account.clone());
        }
        let from_login = self.view == View::Login;
        self.episodes_fetching.clear();
        self.generation += 1;
        self.prep.reset();
        self.prep_list_asked = None;
        self.prep_next = None;
        self.prep_next_loaded_for = None;
        self.streams_cache.clear();
        self.tmdb_searches.new_connection();
        self.manifest_loading = true;
        self.catalog_queue.clear();
        self.error_text = None;
        self.status_text = "Connessione...".to_string();
        self.server_retry_at = None;
        if self.catalogs_dir.is_none() {
            self.profiles.clear();
            self.profile_textures.clear();
            self.profiles_from_disk = false;
            self.profiles_account = None;
        } else if from_login && self.profiles_account.as_deref() != Some(account.as_str()) {
            self.profiles.clear();
            self.profile_textures.clear();
            self.profiles_from_disk = false;
            self.profiles_account = None;
            if let Some(dir) = self.catalogs_dir.as_deref() {
                cache::clear_profiles_in(dir);
            }
        }
        self.manifest = None;
        self.flush_reached(true);
        self.reached.clear();
        self.reached_now.clear();
        self.reached_owner = None;
        self.resume_items.clear();
        self.resume_positions.clear();
        self.catalog_rows.clear();
        self.page_titles.clear();
        self.items_by_id.clear();
        self.item_marks.clear();
        self.item_action_seq.clear();
        self.home_from_disk = false;
        self.manifest_from_disk = false;
        self.home_opened_from_disk = false;
        self.resume_from_disk = false;
        self.held_rows.clear();
        self.held_resume = None;
        self.held_manifest = None;
        self.held_profiles = None;
        self.home_hover = None;
        self.home_hover_top = None;
        self.home_hover_pos = None;
        self.home_blocks.clear();
        self.home_clip = None;
        self.home_content_top = 0.0;
        self.home_layer = None;
        self.home_frame_size = None;
        self.home_scroll = 0.0;
        self.profile_tile_hover = false;
        self.profile_hover_pos = None;
        self.profile_tiles.clear();
        self.profile_clip = None;
        self.profile_layer = None;
        self.saved_rows.clear();
        self.catalog_pages.clear();
        self.page_errors_h.clear();
        self.home_loading_h = 0.0;
        self.catalogs_dirty = false;
        self.resume_dirty = false;
        self.resume_error = None;
        self.catalog_errors.clear();
        self.images.clear();
        self.title_logos.clear();
        self.search_results.clear();
        self.search_submitted.clear();
        self.search_error = None;
        self.search_loading = false;
        self.tmdb_searching = false;
        self.tmdb_index = TitleIndex::default();
        self.search_last_change = None;
        self.search_gen += 1;
        self.latest_search.store(self.search_gen, Ordering::Relaxed);
        self.clear_series_state();
        self.selected_item_id = None;
        self.streams.clear();
        self.versions_item_id = None;
        self.streams_error = None;
        self.show_detail_modal = false;
        self.show_versions_modal = false;
        self.start_screen = None;
        self.streams_fetching_id = None;
        self.streams_loading = false;
        self.pending_auto_play_item_id = None;

        let can_load_saved = self.catalogs_dir.is_some() && !from_login;
        if can_load_saved {
            if let Some(dir) = self.catalogs_dir.clone() {
                let _ = std::fs::remove_file(dir.join("catalogs.json"));
                if let Some(saved) = saved_home::load_catalogs_in(&dir, &account) {
                    self.manifest = Some(saved.manifest);
                    self.catalog_rows = saved.rows;
                    let mut page_titles = PageTitles::default();
                    if let Some(manifest) = self.manifest.as_ref() {
                        for cat in &manifest.catalogs {
                            if let Some(items) = self.catalog_rows.get(&cat.id) {
                                page_titles.add(items);
                            }
                        }
                    }
                    self.page_titles = page_titles;
                    for items in self.catalog_rows.values() {
                        for it in items {
                            self.items_by_id.insert(it.id.clone(), it.clone());
                        }
                    }
                    self.saved_rows = self.catalog_rows.keys().cloned().collect();
                    self.home_from_disk = true;
                    self.manifest_from_disk = true;
                    self.home_opened_from_disk = self.hero_item().is_some();
                    self.manifest_loading = false;
                }
                self.load_saved_resume();
            }
        }
        self.open_title_index();

        let client = Arc::new(
            AioStreamsClient::new(cfg).with_image_cache(self.image_cache.clone()),
        );
        self.client = Some(Arc::clone(&client));
        self.read_tmdb_key(ctx);
        let watch = self.watch_target();
        if let Some((store, profile)) = watch.as_ref() {
            for (title, pos) in store.local_points(profile) {
                if pos.is_finite() && pos >= 1.0 {
                    self.resume_positions.insert(title, pos);
                }
            }
        }
        self.ask_server(ctx);
    }

    fn ask_server(&mut self, ctx: &egui::Context) {
        let Some(client) = self.client.clone() else {
            return;
        };
        // A new attempt replaces the error of the previous list load, not of this one.
        self.resume_error = None;
        let gen = self.generation;
        let active_pid = self.active_profile_id.clone();
        let watch = self.watch_target();
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        // Launch Profiles, Manifest, and Continue Watching ALL in parallel!
        {
            let c = Arc::clone(&client);
            let tx_p = tx.clone();
            let ctx_p = ctx.clone();
            thread::spawn(move || {
                let profiles_res = c.fetch_profiles();
                let _ = tx_p.send(WorkerMsg::ProfilesLoaded {
                    gen,
                    res: profiles_res,
                });
                ctx_p.request_repaint();
            });
        }
        {
            let c = Arc::clone(&client);
            let tx_r = tx.clone();
            let ctx_r = ctx.clone();
            thread::spawn(move || {
                load_resume(&c, watch.as_ref(), active_pid.as_deref(), |res| {
                    let _ = tx_r.send(WorkerMsg::ResumeLoaded {
                        gen,
                        profile_id: active_pid.clone(),
                        res,
                    });
                    ctx_r.request_repaint();
                });
            });
        }
        {
            let c = Arc::clone(&client);
            let tx_m = tx.clone();
            let ctx_m = ctx.clone();
            thread::spawn(move || {
                let manifest_res = c.fetch_manifest();
                let _ = tx_m.send(WorkerMsg::ManifestLoaded {
                    gen,
                    res: manifest_res,
                });
                ctx_m.request_repaint();
            });
        }
    }

    fn load_saved_resume(&mut self) {
        self.flush_reached(true);
        let Some(dir) = self.catalogs_dir.clone() else {
            self.reached.clear();
            self.reached_now.clear();
            self.reached_owner = None;
            return;
        };
        let Some(profile) = self.active_profile_id.clone() else {
            self.reached.clear();
            self.reached_now.clear();
            self.reached_owner = None;
            return;
        };
        let owner = title_index::owner_key(&self.base_url, &self.uuid, &profile);
        self.reached = crate::saved_series::load_reached_in(&dir, &owner);
        self.reached_owner = Some(owner.clone());
        self.reached_now.clear();
        self.reached_dirty = false;
        let items = saved_home::load_resume_in(&dir, &owner);
        self.resume_positions.clear();
        for it in &items {
            if let Some(pos) = it.resume_position_secs {
                self.resume_positions.insert(it.id.clone(), pos);
            }
            self.items_by_id.insert(it.id.clone(), it.clone());
        }
        self.resume_items = items;
        self.resume_from_disk = true;
        self.held_resume = None;
    }

    fn is_loading(&self) -> bool {
        self.manifest_loading || self.catalog_queue.is_busy()
    }

    fn read_tmdb_key(&mut self, ctx: &egui::Context) {
        self.tmdb_read += 1;
        let read = self.tmdb_read;
        self.tmdb_key = TmdbKeyState::NotRead;
        self.tmdb_client = None;
        self.update_search_ready();
        let Some(client) = self.client.as_ref().cloned() else {
            return;
        };
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let state = client.fetch_tmdb_key();
            let _ = tx.send(WorkerMsg::TmdbKeyRead { read, state });
            ctx.request_repaint();
        });
    }

    fn forget_tmdb_key(&mut self) {
        self.tmdb_read += 1;
        self.tmdb_key = TmdbKeyState::NotRead;
        self.tmdb_client = None;
        self.info_notice = None;
        self.update_search_ready();
    }

    fn update_search_ready(&mut self) {
        let ready = self.tmdb_client.is_some()
            && matches!(self.tmdb_key, TmdbKeyState::Present(_))
            && self.tmdb_searches.paused_for(Instant::now()).is_none()
            && self.client.is_some();
        self.images.set_search_ready(ready);
    }

    /// Decodes the TMDB logo on the first draw of the Informazioni tab and keeps its texture.
    fn tmdb_logo_texture(&mut self, ctx: &egui::Context) -> Option<TextureHandle> {
        if self.tmdb_logo.is_none() {
            if let Ok(img) = image::load_from_memory(include_bytes!("../assets/tmdb.png")) {
                let rgba = img.to_rgba8();
                let (w, h) = rgba.dimensions();
                let color = ColorImage::from_rgba_unmultiplied(
                    [w as usize, h as usize],
                    rgba.as_raw(),
                );
                self.tmdb_logo =
                    Some(ctx.load_texture("tmdb_logo", color, TextureOptions::LINEAR));
            }
        }
        self.tmdb_logo.clone()
    }

    fn start_catalogs(&mut self, ctx: &egui::Context) {
        if self.home_from_disk || self.client.is_none() || self.manifest.is_none() {
            return;
        }
        while let Some(id) = self.catalog_queue.next() {
            let Some(media_type) = self.manifest.as_ref().and_then(|m| {
                m.catalogs
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.media_type.clone())
            }) else {
                self.catalog_queue.finish(&id);
                continue;
            };
            let Some(ref client) = self.client else {
                return;
            };
            let start = self.catalog_pages.next_start(&id);
            let gen = self.generation;
            let cc = Arc::clone(client);
            let tx_c = self.tx.clone();
            let ctx_c = ctx.clone();
            thread::spawn(move || {
                let res = cc.fetch_catalog_page(&media_type, &id, start);
                let msg = if start == 0 {
                    WorkerMsg::CatalogLoaded {
                        gen,
                        catalog_id: id,
                        res,
                    }
                } else {
                    WorkerMsg::CatalogPageLoaded {
                        gen,
                        catalog_id: id,
                        start,
                        res,
                    }
                };
                let _ = tx_c.send(msg);
                ctx_c.request_repaint();
            });
        }
    }

    fn save_catalogs_if_idle(&mut self, ctx: &egui::Context) {
        if self.catalogs_saver.is_some() {
            return;
        }
        let Some(dir) = self.catalogs_dir.clone() else {
            return;
        };
        let save_catalogs =
            self.catalogs_dirty && !self.is_loading() && self.manifest.is_some();
        let owner = self.active_profile_id.clone();
        let save_resume = self.resume_dirty && owner.is_some();
        if !save_catalogs && !save_resume {
            return;
        }
        let manifest = if save_catalogs {
            self.held_manifest
                .clone()
                .or_else(|| self.manifest.clone())
        } else {
            None
        };
        let rows = if save_catalogs {
            let mut rows = self.catalog_rows.clone();
            for (id, items) in &self.held_rows {
                rows.insert(id.clone(), items.clone());
            }
            rows
        } else {
            HashMap::new()
        };
        let account = saved_home::account_key(&self.base_url, &self.uuid);
        let secrets = vec![self.password.clone()];
        let resume = if save_resume {
            let owner = title_index::owner_key(
                &self.base_url,
                &self.uuid,
                owner.as_deref().unwrap_or(""),
            );
            let items = self
                .held_resume
                .clone()
                .unwrap_or_else(|| self.resume_items.clone());
            Some((owner, items))
        } else {
            None
        };
        if save_catalogs {
            self.catalogs_dirty = false;
        }
        if resume.is_some() {
            self.resume_dirty = false;
        }
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.catalogs_saver = Some(thread::spawn(move || {
            if let Some(manifest) = manifest {
                saved_home::save_catalogs_in(&dir, &account, &manifest, &rows, &secrets);
            }
            if let Some((owner, items)) = resume {
                saved_home::save_resume_in(&dir, &owner, &items, &secrets);
            }
            let _ = tx.send(WorkerMsg::CatalogsSaved);
            ctx.request_repaint();
        }));
    }

    /// The saved Home shown so far leaves memory (refused credentials, logout).
    fn clear_saved_home(&mut self) {
        self.manifest = None;
        self.catalog_rows.clear();
        self.page_titles.clear();
        self.items_by_id.clear();
        self.item_marks.clear();
        self.item_action_seq.clear();
        self.resume_items.clear();
        self.resume_positions.clear();
        self.resume_error = None;
        self.saved_rows.clear();
        self.home_from_disk = false;
        self.manifest_from_disk = false;
        self.resume_from_disk = false;
        self.held_rows.clear();
        self.held_resume = None;
        self.held_manifest = None;
        self.held_profiles = None;
        self.resume_dirty = false;
        self.profiles_from_disk = false;
        self.pending_profile_choice = None;
        self.title_index = TitleIndex::default();
        self.title_owner = None;
        self.reached.clear();
        self.reached_now.clear();
        self.reached_owner = None;
        self.forget_series_disk_state();
        self.forget_series_memory();
    }

    fn retry_changed_picture(&mut self, kind: ImageKind, id: &str) {
        if self.images.has_failed(kind, id) {
            self.images.retry_key(&ImageKey::new(kind, id));
        }
    }

    /// A title whose picture failed can be asked again when a new copy carries another address.
    fn retry_changed_pictures(&mut self, old_items: &[CatalogItem], new_items: &[CatalogItem]) {
        for new in new_items {
            let old = old_items
                .iter()
                .find(|it| it.id == new.id)
                .cloned()
                .or_else(|| self.items_by_id.get(&new.id).cloned());
            let Some(old) = old else {
                continue;
            };
            if old.poster != new.poster {
                self.retry_changed_picture(ImageKind::Poster, &new.id);
            }
            if old.backdrop != new.backdrop {
                self.retry_changed_picture(ImageKind::Backdrop, &new.id);
            }
            if old.logo != new.logo {
                self.retry_changed_picture(ImageKind::Logo, &new.id);
            }
            if old.landscape != new.landscape {
                self.retry_changed_picture(ImageKind::Landscape, &new.id);
            }
        }
    }

    fn forget_saved_catalogs(&mut self) {
        self.catalogs_dirty = false;
        self.resume_dirty = false;
        if let Some(dir) = self.catalogs_dir.as_deref() {
            saved_home::clear_in(dir);
            title_index::clear_in(dir);
            crate::saved_series::clear_in(dir);
        }
        self.forget_series_disk_state();
        if self.catalogs_saver.is_some() {
            // The save still in progress would bring back the file once it ends.
            self.catalogs_discard = true;
        }
        if self.titles_saver.is_some() {
            // The save still in progress would bring back the titles file once it ends.
            self.titles_discard = true;
        }
        self.title_index = TitleIndex::default();
    }

    fn save_title_index_if_idle(&mut self, ctx: &egui::Context) {
        if !self.title_index.is_dirty()
            || self.is_loading()
            || self.search_loading
            || self.titles_saver.is_some()
        {
            return;
        }
        let Some(dir) = self.catalogs_dir.clone() else {
            return;
        };
        let Some(owner) = self.title_owner.clone() else {
            return;
        };
        if let Some(at) = self.titles_saved_at {
            let wait = Duration::from_secs(5);
            let elapsed = at.elapsed();
            if elapsed < wait {
                ctx.request_repaint_after(wait - elapsed);
                return;
            }
        }
        let snapshot = self.title_index.snapshot();
        self.titles_saved_at = Some(Instant::now());
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.titles_saver = Some(thread::spawn(move || {
            snapshot.save_in(&dir, &owner);
            let _ = tx.send(WorkerMsg::TitlesSaved);
            ctx.request_repaint();
        }));
    }

    /// Drops the title index and its saved files; a save in progress is discarded.
    fn forget_title_index(&mut self) {
        self.title_index = TitleIndex::default();
        self.tmdb_index = TitleIndex::default();
        self.tmdb_searching = false;
        self.title_owner = None;
        if let Some(dir) = self.catalogs_dir.as_deref() {
            title_index::clear_in(dir);
        }
        if self.titles_saver.is_some() {
            self.titles_discard = true;
        }
    }

    fn open_title_index(&mut self) {
        let owner = self
            .active_profile_id
            .as_ref()
            .map(|p| title_index::owner_key(&self.base_url, &self.uuid, p));
        let same_owner = owner == self.title_owner && owner.is_some();
        if !same_owner {
            let old_owner = self.title_owner.clone();
            let old_was_some = old_owner.is_some();
            if let Some(handle) = self.titles_saver.take() {
                let _ = handle.join();
            }
            if self.titles_discard {
                self.titles_discard = false;
                if let Some(dir) = self.catalogs_dir.as_deref() {
                    title_index::clear_in(dir);
                }
            } else if self.title_index.is_dirty() {
                if let (Some(old), Some(dir)) =
                    (old_owner.as_deref(), self.catalogs_dir.clone())
                {
                    let snapshot = self.title_index.snapshot();
                    snapshot.save_in(&dir, old);
                }
            }
            let mut loaded = match (&self.catalogs_dir, owner.as_deref()) {
                (Some(dir), Some(key)) => title_index::load_in(dir, key),
                _ => TitleIndex::default(),
            };
            if old_owner.is_none() && owner.is_some() {
                loaded.absorb(std::mem::take(&mut self.title_index));
            }
            self.title_index = loaded;
            self.title_owner = owner;
            if old_was_some {
                self.reset_search_for_profile();
            }
        }
        for items in self.catalog_rows.values() {
            self.title_index.add(items);
        }
        self.title_index.add(self.page_titles.titles(false));
        self.title_index.add(self.page_titles.titles(true));
    }

    fn reset_search_for_profile(&mut self) {
        self.search_query.clear();
        self.search_submitted.clear();
        self.search_results.clear();
        self.search_error = None;
        self.search_last_change = None;
        self.search_loading = false;
        self.tmdb_searching = false;
        self.tmdb_index = TitleIndex::default();
        self.search_gen += 1;
        self.latest_search.store(self.search_gen, Ordering::Relaxed);
    }

    fn forget_saved_images(&mut self) {
        if let Some(cache) = &self.image_cache {
            let _ = cache.clear_in_background();
        }
    }

    fn load_continue_watching(&mut self, ctx: &egui::Context) {
        self.resume_error = None;
        let Some(ref client) = self.client else {
            return;
        };
        let gen = self.generation;
        let client = Arc::clone(client);
        let pid = self.active_profile_id.clone();
        let watch = self.watch_target();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            load_resume(&client, watch.as_ref(), pid.as_deref(), |res| {
                let _ = tx.send(WorkerMsg::ResumeLoaded {
                    gen,
                    profile_id: pid.clone(),
                    res,
                });
                ctx.request_repaint();
            });
        });
    }

    fn search_route(&self) -> SearchRoute {
        match self.search_source {
            SearchSource::Both => SearchRoute::Both,
            SearchSource::AioStreams => SearchRoute::Instance,
            SearchSource::Tmdb => match &self.tmdb_key {
                TmdbKeyState::Missing | TmdbKeyState::Unreadable | TmdbKeyState::Rejected => {
                    SearchRoute::Instance
                }
                TmdbKeyState::NotRead => {
                    if self.client.is_some() {
                        SearchRoute::WaitKey
                    } else {
                        SearchRoute::Tmdb
                    }
                }
                TmdbKeyState::Present(_) => {
                    let jellyfin = self.client.as_ref().is_some_and(|c| c.is_jellyfin());
                    if jellyfin && !self.title_index.has_packed_id() {
                        SearchRoute::CannotOpen
                    } else {
                        SearchRoute::Tmdb
                    }
                }
            },
        }
    }

    fn show_local_results(&mut self, q: &str) {
        self.search_submitted = q.trim().to_string();
        self.search_error = None;
        let route = self.search_route();
        let mut results = if matches!(route, SearchRoute::Both | SearchRoute::Instance) {
            let mut results = self.title_index.matches(q, LOCAL_RESULTS);
            let mut seen: HashSet<String> = results.iter().map(|it| it.id.clone()).collect();
            if let Some(past) = self.title_index.past(q) {
                for item in past {
                    if seen.insert(item.id.clone()) {
                        results.push(item);
                    }
                }
            }
            results
        } else {
            Vec::new()
        };
        let add_known = |items: Vec<CatalogItem>, results: &mut Vec<CatalogItem>| {
            for item in items {
                if results.iter().any(|r| same_title(r, &item)) {
                    continue;
                }
                results.push(item);
            }
        };
        if matches!(route, SearchRoute::Both | SearchRoute::Tmdb) {
            add_known(self.tmdb_index.matches(q, LOCAL_RESULTS), &mut results);
            if let Some(past) = self.tmdb_index.past(q) {
                add_known(past, &mut results);
            }
        }
        for it in &results {
            self.items_by_id
                .entry(it.id.clone())
                .or_insert_with(|| it.clone());
        }
        self.search_results = results;
    }

    fn merge_search_page(&mut self, items: &[CatalogItem]) {
        for it in items {
            self.items_by_id.insert(it.id.clone(), it.clone());
            let pos = self
                .search_results
                .iter()
                .position(|r| r.id == it.id)
                .or_else(|| {
                    self.search_results.iter().position(|r| {
                        same_title(r, it)
                            && self.tmdb_index.contains_id(&r.id)
                            && !self.title_index.contains_id(&r.id)
                    })
                });
            if let Some(pos) = pos {
                let old_poster = self.search_results[pos].poster.clone();
                self.search_results[pos] = it.clone();
                if self.search_results[pos].poster.is_none() {
                    self.search_results[pos].poster = old_poster;
                }
            } else {
                self.search_results.push(it.clone());
            }
        }
    }

    /// Entry point for the user's own typing or Enter: open sheets close and the
    /// search page opens. A route change calls `refresh_open_search` instead.
    fn trigger_search(&mut self, ctx: &egui::Context, force: bool) {
        // Known text searched again after the typing pause must not close a sheet opened meanwhile.
        let known = !force && self.title_index.is_fresh(self.search_query.trim(), Instant::now());
        if !self.search_query.trim().is_empty() && !known {
            self.show_detail_modal = false;
            self.show_versions_modal = false;
            if self.view != View::Browse {
                self.view = View::Browse;
            }
        }
        let q = self.search_query.trim().to_string();
        self.run_search(ctx, &q, force);
    }

    fn refresh_open_search(&mut self, ctx: &egui::Context) {
        if self.search_submitted.is_empty() {
            return;
        }
        let q = self.search_submitted.clone();
        self.show_local_results(&q);
        self.run_search(ctx, &q, false);
    }

    fn run_search(&mut self, ctx: &egui::Context, q: &str, force: bool) {
        let q = q.trim().to_string();
        if q.is_empty() {
            self.search_submitted.clear();
            self.search_results.clear();
            self.search_loading = false;
            self.tmdb_searching = false;
            self.search_error = None;
            self.search_gen += 1;
            self.latest_search.store(self.search_gen, Ordering::Relaxed);
            return;
        }
        let route = self.search_route();
        self.search_route = route;
        if self.search_submitted != q {
            self.show_local_results(&q);
        }
        self.search_gen += 1;
        let sgen = self.search_gen;
        self.latest_search.store(sgen, Ordering::Relaxed);
        self.tmdb_searching = false;
        match route {
            SearchRoute::Both => {
                if !force && self.title_index.is_fresh(&q, Instant::now()) {
                    self.search_loading = false;
                    self.search_tmdb_titles(&q, sgen, ctx);
                    return;
                }
                let Some(client) = self.client.clone() else {
                    self.search_tmdb_titles(&q, sgen, ctx);
                    return;
                };
                let catalogs = self
                    .manifest
                    .as_ref()
                    .map(|m| m.search_catalogs.clone())
                    .unwrap_or_default();
                self.search_submitted = q.clone();
                self.search_loading = true;
                self.search_error = None;
                self.search_tmdb_titles(&q, sgen, ctx);
                self.spawn_instance_search(ctx, client, q, sgen, catalogs);
            }
            SearchRoute::Instance => {
                if !force && self.title_index.is_fresh(&q, Instant::now()) {
                    self.search_loading = false;
                    return;
                }
                let Some(client) = self.client.clone() else {
                    return;
                };
                let catalogs = self
                    .manifest
                    .as_ref()
                    .map(|m| m.search_catalogs.clone())
                    .unwrap_or_default();
                self.search_submitted = q.clone();
                self.search_loading = true;
                self.search_error = None;
                self.spawn_instance_search(ctx, client, q, sgen, catalogs);
            }
            SearchRoute::Tmdb => {
                self.search_submitted = q.clone();
                self.search_loading = false;
                self.search_error = None;
                let now = Instant::now();
                // Known results come before a pause: a refused start must not hide them.
                if self.tmdb_index.is_fresh(&q, now) {
                    return;
                }
                if q.chars().count() < 2 {
                    return;
                }
                if self.tmdb_searches.paused_for(now).is_some() {
                    self.search_error = Some(TMDB_LIMITED_MSG.to_string());
                    return;
                }
                self.search_tmdb_titles(&q, sgen, ctx);
            }
            SearchRoute::WaitKey => {
                self.search_submitted = q.clone();
                self.search_loading = false;
                self.search_error = None;
            }
            SearchRoute::CannotOpen => {
                self.search_submitted = q.clone();
                self.search_loading = false;
                self.search_error = Some(TMDB_CANNOT_OPEN_MSG.to_string());
            }
        }
    }

    fn spawn_instance_search(
        &mut self,
        ctx: &egui::Context,
        client: Arc<AioStreamsClient>,
        q: String,
        sgen: u64,
        catalogs: Vec<crate::types::CatalogRef>,
    ) {
        let tx = self.tx.clone();
        let thread_ctx = ctx.clone();
        let latest = Arc::clone(&self.latest_search);
        let conn = self.generation;
        let owner = self.title_owner.clone();
        let owner_part = owner.clone();
        let tx_part = tx.clone();
        let ctx_part = thread_ctx.clone();
        thread::spawn(move || {
            // Typing starts a new search after every 180 ms pause, and a replaced
            // search must stop asking catalogs.
            let res = client.search_each(
                &q,
                &catalogs,
                &|| latest.load(Ordering::Relaxed) == sgen,
                &|items: &[CatalogItem]| {
                    let _ = tx_part.send(WorkerMsg::SearchPart {
                        conn,
                        gen: sgen,
                        owner: owner_part.clone(),
                        items: items.to_vec(),
                    });
                    ctx_part.request_repaint();
                },
            );
            let _ = tx.send(WorkerMsg::SearchLoaded {
                conn,
                gen: sgen,
                owner,
                query: q,
                res,
            });
            thread_ctx.request_repaint();
        });
    }

    fn search_tmdb_titles(&mut self, q: &str, sgen: u64, ctx: &egui::Context) {
        let Some(tmdb_client) = self.tmdb_client.clone() else {
            return;
        };
        if !matches!(self.tmdb_key, TmdbKeyState::Present(_)) {
            return;
        }
        let q = q.trim();
        if q.chars().count() < 2 {
            return;
        }
        let now = Instant::now();
        if self.tmdb_searches.paused_for(now).is_some() {
            return;
        }
        if self.tmdb_index.is_fresh(q, now) {
            return;
        }
        let jellyfin = self.client.as_ref().is_some_and(|c| c.is_jellyfin());
        // A Jellyfin instance that never gives a packed id could not open our titles.
        if jellyfin && !self.title_index.has_packed_id() {
            return;
        }
        let query = q.to_string();
        let filters = self.tmdb_filters.clone();
        let day = today();
        let latest = Arc::clone(&self.latest_search);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let conn = self.generation;
        let owner = self.title_owner.clone();
        let read = self.tmdb_read;
        let search = Arc::clone(&self.tmdb_titles);
        self.tmdb_searching = true;
        thread::spawn(move || {
            let wanted = || latest.load(Ordering::Relaxed) == sgen;
            let ids = Mutex::new(Vec::new());
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                search.find_each(
                    &tmdb_client,
                    &query,
                    jellyfin,
                    &filters,
                    &day,
                    &wanted,
                    &|item| {
                        ids.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(item.id.clone());
                        let _ = tx.send(WorkerMsg::TmdbTitle {
                            conn,
                            gen: sgen,
                            owner: owner.clone(),
                            read,
                            filters: filters.clone(),
                            item,
                        });
                        ctx.request_repaint();
                    },
                )
            }));
            let end = result.unwrap_or(SearchEnd::Failed);
            let ids = ids.into_inner().unwrap_or_default();
            let _ = tx.send(WorkerMsg::TmdbTitlesEnd {
                conn,
                gen: sgen,
                owner,
                read,
                filters,
                query,
                ids,
                end,
            });
            ctx.request_repaint();
        });
    }

    fn open_detail(&mut self, item_id: String, ctx: &egui::Context) {
        self.open_id = self.open_id.wrapping_add(1);
        self.selected_item_id = Some(item_id.clone());
        self.show_detail_modal = true;
        self.show_versions_modal = false;
        self.pending_auto_play_item_id = None;
        self.streams.clear();
        self.streams_error = None;
        self.versions_item_id = None;
        self.active_stream_idx = None;
        self.clear_series_state();
        self.series_last_pointer = ctx.input(|i| i.pointer.hover_pos());

        let timing_now = Instant::now();
        if let Some(item) = self.items_by_id.get(&item_id).cloned() {
            if is_series(&item.media_type) {
                self.start_timing.series_sheet_opened();
                self.open_series(&item.id, ctx);
                if !self.start_timing.is_off() {
                    if let Some(episode) = self.reached_episode_id.clone() {
                        self.start_timing.target_became(&episode, Instant::now());
                    }
                }
            } else {
                self.start_timing.sheet_opened(&item_id, timing_now);
            }
        } else {
            self.start_timing.sheet_opened(&item_id, timing_now);
        }
        ctx.request_repaint();
    }

    fn reload_for_profile(&mut self, mut profile: Profile, ctx: &egui::Context) {
        if let Some(held) = self.held_profiles.take() {
            self.apply_profiles_list(held);
            if let Some(fresh) = self.profiles.iter().find(|p| p.id == profile.id).cloned() {
                profile = fresh;
            }
        }
        if self.profiles_from_disk && !profile.uuid.is_empty() && profile.uuid != self.uuid {
            self.pending_profile_choice = Some(profile.id);
            return;
        }
        let account_changed = (!profile.uuid.is_empty() && profile.uuid != self.uuid)
            || matches!(profile.password.as_deref(), Some(pw) if pw != self.password);
        self.active_profile_id = Some(profile.id);
        self.prep.reset();
        self.prep_list_asked = None;
        self.prep_next = None;
        self.prep_next_loaded_for = None;
        self.streams_cache.clear();
        if !profile.uuid.is_empty() {
            self.uuid = profile.uuid;
        }
        if let Some(pw) = profile.password {
            self.password = pw;
        }
        self.profile_picked = true;
        self.pending_profile_choice = None;
        self.show_profile_menu = false;
        self.save_preferences();
        self.resume_dirty = false;
        self.held_resume = None;
        self.resume_from_disk = false;
        if self.manifest.is_some() {
            if account_changed {
                self.connect(ctx);
                if self.home_from_disk {
                    self.view = View::Browse;
                }
                return;
            }
            self.open_title_index();
            if self.client.is_some() {
                let client = AioStreamsClient::new(self.current_config())
                    .with_image_cache(self.image_cache.clone());
                self.client = Some(Arc::new(client));
            }
            self.resume_items.clear();
            self.resume_positions.clear();
            self.load_saved_resume();
            if let Some((store, profile)) = self.watch_target() {
                for (title, pos) in store.local_points(&profile) {
                    if pos.is_finite() && pos >= 1.0 {
                        self.resume_positions.insert(title, pos);
                    }
                }
            }
            self.load_continue_watching(ctx);
            self.view = View::Browse;
        } else {
            self.connect(ctx);
            if self.home_from_disk {
                self.view = View::Browse;
            }
        }
    }

    fn search_subject(&self, key: &ImageKey) -> Option<(Subject, Want)> {
        let want = match key.kind {
            ImageKind::Logo => Want::Logo,
            ImageKind::Backdrop => Want::Wide,
            ImageKind::Landscape | ImageKind::Episode => Want::Still,
            ImageKind::Poster => return None,
        };
        if key.kind == ImageKind::Episode {
            let ep = self.episodes.iter().find(|e| e.id == key.id)?;
            let series = self
                .items_by_id
                .get(self.selected_item_id.as_deref()?)?;
            let (tmdb_id, imdb_id) = item_ids(series);
            return Some((
                Subject::Episode {
                    series_id: series.id.clone(),
                    known: Some((tmdb_id, imdb_id)),
                    season: Some(ep.season_number),
                    episode: Some(ep.episode_number),
                },
                Want::Still,
            ));
        }
        let hero = self.hero_item();
        let item = self
            .items_by_id
            .get(&key.id)
            .or_else(|| self.resume_items.iter().find(|it| it.id == key.id))
            .or_else(|| hero.as_ref().filter(|it| it.id == key.id))?;
        if let Some(ep_of) = &item.episode_of {
            let known = self.items_by_id.get(&ep_of.series_id).and_then(|series| {
                let (tmdb_id, imdb_id) = item_ids(series);
                (tmdb_id.is_some() || imdb_id.is_some()).then_some((tmdb_id, imdb_id))
            });
            return Some((
                Subject::Episode {
                    series_id: ep_of.series_id.clone(),
                    known,
                    season: ep_of.season,
                    episode: ep_of.number,
                },
                want,
            ));
        }
        let (tmdb_id, imdb_id) = item_ids(item);
        Some((
            Subject::Title {
                series: is_series(&item.media_type),
                tmdb_id,
                imdb_id,
            },
            want,
        ))
    }

    fn search_missing_pictures(&mut self, ctx: &egui::Context) {
        let missing = self.images.take_missing();
        if missing.is_empty() {
            return;
        }
        let now = Instant::now();
        let can_search = self.tmdb_client.is_some()
            && matches!(self.tmdb_key, TmdbKeyState::Present(_))
            && self.client.is_some();
        let pause = self.tmdb_searches.paused_for(now);
        if !can_search || pause.is_some() {
            if can_search {
                if let Some(remaining) = pause {
                    ctx.request_repaint_after(remaining);
                }
            }
            return;
        }
        for key in missing {
            let resolved = match self.search_subject(&key) {
                Some((subject, want)) => self.tmdb_searches.resolve(&subject, want),
                None => Resolved::Nothing,
            };
            match resolved {
                Resolved::Address(address) => {
                    self.images.set_tmdb(key, Some(address));
                    ctx.request_repaint();
                }
                Resolved::Nothing => {
                    self.images.set_tmdb(key, None);
                    ctx.request_repaint();
                }
                Resolved::Ask(query) => {
                    if !self.tmdb_searches.start(&query, now) {
                        continue;
                    }
                    let gen = self.generation;
                    let read = self.tmdb_read;
                    let tx = self.tx.clone();
                    let thread_ctx = ctx.clone();
                    match &query {
                        Query::SeriesIds { series_id } => {
                            let Some(client) = self.client.clone() else {
                                continue;
                            };
                            let series_id = series_id.clone();
                            let query = query.clone();
                            thread::spawn(move || {
                                let result =
                                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                        let (tmdb_id, imdb_id) =
                                            client.fetch_provider_ids(&series_id);
                                        Outcome::Answer(Answer::SeriesIds { tmdb_id, imdb_id })
                                    }));
                                let outcome = result.unwrap_or(Outcome::Answer(
                                    Answer::SeriesIds {
                                        tmdb_id: None,
                                        imdb_id: None,
                                    },
                                ));
                                let _ = tx.send(WorkerMsg::TmdbAnswer {
                                    gen,
                                    read,
                                    query,
                                    outcome,
                                });
                                thread_ctx.request_repaint();
                            });
                        }
                        _ => {
                            let Some(client) = self.tmdb_client.clone() else {
                                continue;
                            };
                            let query = query.clone();
                            thread::spawn(move || {
                                let result = std::panic::catch_unwind(
                                    std::panic::AssertUnwindSafe(|| client.ask(&query)),
                                );
                                let outcome = match result {
                                    Ok(outcome) => outcome,
                                    Err(_) => Outcome::Answer(nothing_answer(&query)),
                                };
                                let _ = tx.send(WorkerMsg::TmdbAnswer {
                                    gen,
                                    read,
                                    query,
                                    outcome,
                                });
                                thread_ctx.request_repaint();
                            });
                        }
                    }
                }
            }
        }
    }

    fn load_wanted_images(&mut self, ctx: &egui::Context) {
        let jobs = self.images.end_frame(self.client.is_some());
        let Some(ref client) = self.client else {
            return;
        };
        let gen = self.generation;
        let cache_only = self.home_from_disk;
        for job in jobs {
            let client = Arc::clone(client);
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            thread::spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if cache_only {
                        fetch_first_cached_image(&client, &job)
                    } else {
                        fetch_first_image(&client, &job)
                    }
                }));
                match result {
                    Ok(Some(image)) => {
                        let _ = tx.send(WorkerMsg::ImageLoaded {
                            gen,
                            key: job.key,
                            image,
                        });
                    }
                    _ => {
                        let _ = tx.send(WorkerMsg::ImageFailed {
                            gen,
                            key: job.key,
                            cache_only,
                        });
                    }
                }
                ctx.request_repaint();
            });
        }
    }

    fn load_streams(
        &mut self,
        media_type: &str,
        item_id: &str,
        label: &str,
        year: &str,
        ctx: &egui::Context,
    ) {
        self.load_streams_from(media_type, item_id, label, year, false, ctx);
    }

    fn load_streams_from(
        &mut self,
        media_type: &str,
        item_id: &str,
        label: &str,
        year: &str,
        from_resume: bool,
        ctx: &egui::Context,
    ) {
        if !self.start_timing.is_off() {
            let state = if self.streams_cache.contains_key(item_id) {
                timing_log::RiproduciState::AlreadyArrived
            } else if self.streams_fetching_id.as_deref() == Some(item_id)
                || self.prep.list_in_flight(item_id)
            {
                timing_log::RiproduciState::InArrival
            } else {
                timing_log::RiproduciState::ToAsk
            };
            self.start_timing
                .riproduci_pressed(item_id, state, Instant::now());
        }
        self.streams_error = None;
        self.start_screen = None;
        self.versions_modal_title = label.to_string();
        self.versions_modal_year = year.to_string();
        self.versions_media_type = media_type.to_string();
        self.versions_filter.clear();

        if let Some(cached) = self.streams_cache.get(item_id).cloned() {
            self.streams_loading = false;
            self.status_text = format!("{} versioni", cached.len());
            self.pending_auto_play_item_id = None;
            if let Some(idx) = start_index(
                &cached,
                self.last_version_for(item_id),
                self.auto_play_first_stream,
                from_resume,
            ) {
                let chosen = cached[idx].clone();
                self.streams = cached;
                self.versions_item_id = Some(item_id.to_string());
                self.open_and_play(&chosen, Some(idx));
                if from_resume {
                    let mut ss = StartScreen::new(item_id.to_string(), label.to_string());
                    ss.mark_opened(self.pending_start_secs);
                    self.start_screen = Some(ss);
                }
                return;
            }
            self.streams = cached;
            self.versions_item_id = Some(item_id.to_string());
            self.show_versions_modal = true;
            return;
        }

        let Some(ref client) = self.client else {
            if from_resume {
                self.streams.clear();
                self.versions_item_id = Some(item_id.to_string());
                self.streams_loading = false;
                self.streams_error = Some(
                    "Impossibile caricare le versioni. Non sei connesso al server.".to_string(),
                );
                self.show_versions_modal = true;
            }
            return;
        };
        self.streams.clear();
        self.versions_item_id = Some(item_id.to_string());
        self.streams_loading = true;
        if from_resume {
            self.pending_auto_play_item_id = None;
            self.show_versions_modal = false;
            self.start_screen = Some(StartScreen::new(item_id.to_string(), label.to_string()));
        } else if self.auto_play_first_stream {
            self.pending_auto_play_item_id = Some(item_id.to_string());
            self.show_versions_modal = false;
        } else {
            self.pending_auto_play_item_id = None;
            self.show_versions_modal = true;
        }
        self.status_text = format!("Caricamento versioni: {label}...");

        if self.streams_fetching_id.as_deref() == Some(item_id)
            || self.prep.list_in_flight(item_id)
        {
            return;
        }
        self.streams_fetching_id = Some(item_id.to_string());
        self.prep.note_user_list(Instant::now());
        self.start_timing
            .list_asked(item_id, timing_log::ListSource::FromPlay, Instant::now());

        let gen = self.generation;
        let client = Arc::clone(client);
        let media_type = media_type.to_string();
        let item_id = item_id.to_string();
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        thread::spawn(move || {
            let res = client.fetch_streams(&media_type, &item_id);
            let _ = tx.send(WorkerMsg::StreamsLoaded {
                gen,
                item_id,
                res,
            });
            ctx.request_repaint();
        });
    }

    /// Asks the server again for the versions of the open list, skipping the cache.
    fn refresh_versions(&mut self, ctx: &egui::Context) {
        let Some(item_id) = self.versions_item_id.clone() else {
            return;
        };
        if self.client.is_none() {
            return;
        }
        self.streams_cache.remove(&item_id);
        let media_type = self.versions_media_type.clone();
        let title = self.versions_modal_title.clone();
        let year = self.versions_modal_year.clone();
        self.load_streams_from(&media_type, &item_id, &title, &year, false, ctx);
        // Even with auto-play on, a refresh keeps the list open and starts nothing.
        self.pending_auto_play_item_id = None;
        self.show_versions_modal = true;
    }

    fn open_and_play(&mut self, stream: &StreamVersion, idx: Option<usize>) {
        // Work out where this playback starts before the active item changes.
        let item_id = self.versions_item_id.clone();
        let switching_version = self.view == View::Player
            && self.active_playback_item_id == self.versions_item_id;
        let resume_pos = item_id
            .as_deref()
            .and_then(|id| self.resume_positions.get(id).copied());
        let start = if switching_version {
            let current = match self.pending_start_secs {
                Some(p) => p,
                None => {
                    let position = self.player.status().position_secs;
                    self.watch_tracker
                        .as_ref()
                        .map(|t| t.point(position))
                        .unwrap_or(position)
                }
            };
            if current.is_finite() && current >= 1.0 {
                Some(current)
            } else {
                resume_pos
            }
        } else {
            resume_pos
        };
        self.pending_start_secs = start.filter(|p| p.is_finite() && *p >= 1.0);
        self.player_error = None;
        self.video_frames_received = 0;
        self.video_texture = None;
        self.seek_drag_secs = None;
        self.show_versions_modal = false;
        self.show_detail_modal = false;
        self.applied_default_tracks = false;
        self.active_stream_idx = idx;
        self.active_stream_url = Some(stream.url.clone());
        self.active_playback_item_id = self.versions_item_id.clone();
        self.last_mouse_move = Instant::now();
        let raw_title = if stream.title.is_empty() {
            stream.name.clone()
        } else {
            stream.title.clone()
        };
        self.active_stream_title = Some(clean_display_text(&raw_title));
        self.selected_audio = self.default_audio_lang.clone();
        self.selected_sub = self.default_sub_lang.clone();
        self.view = View::Player;
        self.watch_tracker = Some(WatchTracker::new(Instant::now()));
        let new_use = self.watch_target().and_then(|(store, profile)| {
            self.active_playback_item_id
                .as_deref()
                .map(|title| store.begin_use(&profile, title))
        });
        self.watch_use = new_use;
        if !switching_version || self.play_reports.is_none() {
            self.play_reports = Some(ReportSchedule::new());
        }
        if !self.start_timing.is_off() {
            if let Some(item_id) = self.versions_item_id.as_deref() {
                let version_no = idx
                    .map(|i| i as u32 + 1)
                    .or_else(|| {
                        self.streams
                            .iter()
                            .position(|s| s.url == stream.url)
                            .map(|i| i as u32 + 1)
                    })
                    .unwrap_or(0);
                let address = timing_address_class(&self.base_url, &stream.url);
                let resumed = self.pending_start_secs.is_some();
                self.start_timing.video_started(
                    item_id,
                    version_no,
                    address,
                    self.prepare_ahead,
                    resumed,
                    Instant::now(),
                );
            }
        }

        if let Err(e) = self.player.open(&stream.url) {
            self.player_error = Some(e.clone());
            self.status_text = format!("Errore apertura: {e}");
            return;
        }
        self.remember_version(stream);
        self.player.set_volume(self.volume as f64);
        self.player.set_muted(self.muted);
        if let Err(e) = self.player.play() {
            self.player_error = Some(e.clone());
            self.status_text = format!("Errore riproduzione: {e}");
        }
    }

    fn remember_version(&mut self, stream: &StreamVersion) {
        let Some(profile_id) = self.active_profile_id.clone() else {
            return;
        };
        let Some(title_id) = self.versions_item_id.clone() else {
            return;
        };
        if stream.version_id.is_none() && stream.release.is_none() {
            return;
        }
        self.last_versions.entry(profile_id).or_default().insert(
            title_id,
            LastVersion {
                version_id: stream.version_id.clone(),
                release: stream.release.clone(),
            },
        );
        if self.mode == AppMode::Normal {
            cache::save_last_versions(&self.last_versions);
        }
    }

    fn last_version_for(&self, item_id: &str) -> Option<&LastVersion> {
        let profile_id = self.active_profile_id.as_deref()?;
        self.last_versions.get(profile_id)?.get(item_id)
    }

    fn try_apply_default_tracks(&mut self) {
        if self.applied_default_tracks {
            return;
        }
        let audio_tracks = self.player.audio_tracks();
        let sub_tracks = self.player.sub_tracks();
        if audio_tracks.is_empty() && sub_tracks.is_empty() {
            return;
        }
        self.applied_default_tracks = true;

        if self.selected_audio != "Default" {
            if let Some(id) = find_matching_track_id(&audio_tracks, &self.selected_audio) {
                if let Some(t) = audio_tracks.iter().find(|t| t.id == id) {
                    self.player.set_audio_track(t.id);
                    self.selected_audio = t.label.clone();
                }
            }
        }
        if self.selected_sub == "Nessuno" {
            self.player.set_sub_track(0);
            self.selected_sub = "Nessuno".to_string();
        } else if let Some(id) = find_matching_track_id(&sub_tracks, &self.selected_sub) {
            if let Some(t) = sub_tracks.iter().find(|t| t.id == id) {
                self.player.set_sub_track(t.id);
                self.selected_sub = t.label.clone();
            }
        }
    }

    fn process_messages(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                WorkerMsg::UpdateChecked(info) => {
                    self.available_update = info;
                }
                WorkerMsg::UpdateFinished(res) => {
                    self.update_in_progress = false;
                    match res {
                        Ok(msg) => self.update_status = Some(msg),
                        Err(err) => self.update_status = Some(format!("Errore update: {err}")),
                    }
                }
                WorkerMsg::LibmpvInstalled(res) => {
                    self.libmpv_installing = false;
                    match res {
                        Ok(msg) => {
                            self.libmpv_status = Some(msg);
                            // Hot-reload player backend to pick up libmpv immediately
                            self.player.stop();
                            self.player = create_player();
                        }
                        Err(err) => {
                            self.libmpv_status = Some(err);
                        }
                    }
                }
                WorkerMsg::ProfilesLoaded { gen, res } if gen == self.generation => match res {
                    Ok(profiles) => {
                        if let Some(dir) = self.catalogs_dir.clone() {
                            cache::save_profiles_in(&dir, &profiles);
                        }
                        self.profiles_account =
                            Some(saved_home::account_key(&self.base_url, &self.uuid));
                        for p in &profiles {
                            if let Some(ref img) = p.avatar_rgba {
                                let tex =
                                    texture_from_rgba(ctx, &format!("avatar_{}", p.id), img);
                                self.profile_textures.insert(p.id.clone(), tex);
                            }
                        }
                        let from_disk = self.profiles_from_disk;
                        let same = !from_disk || same_profile_list(&self.profiles, &profiles);
                        let wait = from_disk
                            && !same
                            && self.pending_profile_choice.is_none()
                            && (self.show_profile_menu
                                || self.profile_tile_under_pointer(ctx));
                        if wait {
                            self.held_profiles = Some(profiles);
                        } else {
                            self.apply_profiles_list(profiles);
                            self.resolve_pending_profile_choice(ctx);
                        }
                    }
                    Err(e) => {
                        self.pending_profile_choice = None;
                        if self.profiles_from_disk && self.view != View::Login {
                            if aiostreams::is_refused(&e) {
                                self.clear_saved_home();
                                self.error_text = Some(e.clone());
                                self.manifest_loading = false;
                                self.view = View::Login;
                                self.fail_smoke(format!("Profiles error: {e}"), ctx);
                            } else {
                                self.server_retry_at =
                                    Some(Instant::now() + Duration::from_secs(15));
                                self.manifest_loading = false;
                            }
                        } else {
                            if self.home_from_disk {
                                self.clear_saved_home();
                            }
                            self.error_text = Some(e.clone());
                            self.manifest_loading = false;
                            self.view = View::Login;
                            self.fail_smoke(format!("Profiles error: {e}"), ctx);
                        }
                    }
                },
                WorkerMsg::ManifestLoaded { gen, res } if gen == self.generation => match res {
                    Ok(manifest) => {
                        let had_manifest = self.manifest.is_some();
                        self.error_text = None;
                        self.status_text = format!("{} cataloghi", manifest.catalogs.len());
                        self.save_preferences();
                        self.manifest_loading = false;
                        let was_from_disk = self.manifest_from_disk;
                        let same_list = !was_from_disk
                            || self
                                .manifest
                                .as_ref()
                                .is_some_and(|old| same_catalog_ids(old, &manifest));
                        let hover = self.home_hover_now(ctx);
                        let wait = was_from_disk
                            && !same_list
                            && self.manifest_change_waits(&manifest, hover.as_ref(), ctx.screen_rect().size());
                        if was_from_disk {
                            self.home_from_disk = false;
                            self.images.retry_failed();
                        }
                        if wait {
                            self.held_manifest = Some(manifest);
                            self.catalogs_dirty = true;
                            if let Some(shown) = self.manifest.as_ref() {
                                let first_ids: Vec<String> = shown
                                    .catalogs
                                    .iter()
                                    .take(FIRST_CATALOGS)
                                    .map(|c| c.id.clone())
                                    .collect();
                                for id in first_ids {
                                    self.catalog_queue.request(id);
                                }
                            }
                        } else {
                            let first_ids: Vec<String> = manifest
                                .catalogs
                                .iter()
                                .take(FIRST_CATALOGS)
                                .map(|c| c.id.clone())
                                .collect();
                            self.held_manifest = None;
                            self.apply_manifest(manifest, was_from_disk, was_from_disk);
                            for id in first_ids {
                                self.catalog_queue.request(id);
                            }
                            if !had_manifest && self.view != View::Player {
                                if self.mode == AppMode::SmokeTest || self.profile_picked {
                                    self.view = View::Browse;
                                } else if !self.profiles.is_empty() {
                                    self.view = View::Profiles;
                                }
                            }
                        }
                        self.start_catalogs(ctx);
                    }
                    Err(e) => {
                        if self.manifest.is_some() {
                            if aiostreams::is_refused(&e) {
                                self.clear_saved_home();
                                self.manifest_loading = false;
                                self.catalog_queue.clear();
                                self.error_text = Some(format!("Errore connessione: {e}"));
                                self.status_text = format!("Errore: {e}");
                                self.view = View::Login;
                                self.fail_smoke(format!("Manifest error: {e}"), ctx);
                            } else {
                                self.manifest_loading = false;
                                self.notice = Some((
                                    format!("Errore connessione: {e}"),
                                    Instant::now() + NOTICE_DURATION,
                                ));
                                self.server_retry_at =
                                    Some(Instant::now() + Duration::from_secs(15));
                            }
                        } else {
                            self.manifest_loading = false;
                            self.catalog_queue.clear();
                            self.error_text = Some(format!("Errore connessione: {e}"));
                            self.status_text = format!("Errore: {e}");
                            self.view = View::Login;
                            self.fail_smoke(format!("Manifest error: {e}"), ctx);
                        }
                    }
                },
                WorkerMsg::ResumeLoaded {
                    gen,
                    profile_id,
                    res,
                } if gen == self.generation && profile_id == self.active_profile_id => {
                    match res {
                        Ok(items) => {
                            let old_resume = self.resume_items.clone();
                            self.retry_changed_pictures(&old_resume, &items);
                            self.resume_positions.clear();
                            let mut server_points = HashMap::new();
                            for it in &items {
                                if let Some(pos) = it.resume_position_secs {
                                    self.resume_positions.insert(it.id.clone(), pos);
                                    server_points.insert(it.id.clone(), pos);
                                }
                                self.items_by_id.insert(it.id.clone(), it.clone());
                            }
                            if let (Some(store), Some(profile)) =
                                (self.watch_store.as_ref(), profile_id.as_deref())
                            {
                                for (title, pos) in store.local_points(profile) {
                                    if pos.is_finite() && pos >= 1.0 {
                                        self.resume_positions.insert(title, pos);
                                    }
                                }
                                store.set_server_points(profile, server_points);
                            }
                            self.resume_error = None;
                            self.resume_dirty = true;
                            if self.resume_from_disk {
                                let same = same_item_ids(&self.resume_items, &items);
                                let hover = self.home_hover_now(ctx);
                                let wait = !same
                                    && self.resume_change_waits(&items, hover.as_ref());
                                if wait {
                                    self.held_resume = Some(items);
                                } else {
                                    self.held_resume = None;
                                    self.resume_items = items;
                                    self.resume_from_disk = false;
                                }
                            } else {
                                self.held_resume = None;
                                self.resume_items = items;
                            }
                        }
                        Err(e) => {
                            self.resume_error = Some(format!(
                                "Impossibile caricare Continua a guardare. {e}"
                            ));
                        }
                    }
                }
                WorkerMsg::CatalogLoaded {
                    gen,
                    catalog_id,
                    res,
                } if gen == self.generation => {
                    self.catalog_queue.finish(&catalog_id);
                    let now = Instant::now();
                    let was_saved = self.saved_rows.contains(&catalog_id);
                    match res {
                        Ok(items) => {
                            if was_saved {
                                self.saved_rows.remove(&catalog_id);
                            }
                            let old_row = self
                                .catalog_rows
                                .get(&catalog_id)
                                .cloned()
                                .unwrap_or_default();
                            self.retry_changed_pictures(&old_row, &items);
                            let ids: Vec<String> =
                                items.iter().map(|it| it.id.clone()).collect();
                            self.catalog_pages.on_success(&catalog_id, 0, &ids, now);
                            if was_saved {
                                self.page_titles.refresh(&items);
                            } else {
                                self.page_titles.add(&items);
                            }
                            self.title_index.add(&items);
                            self.catalog_errors.remove(&catalog_id);
                            for it in &items {
                                self.items_by_id.insert(it.id.clone(), it.clone());
                            }
                            if was_saved {
                                let same = same_item_ids(&old_row, &items);
                                let hover = self.home_hover_now(ctx);
                                let wait = !same
                                    && self.row_change_waits(
                                        &catalog_id,
                                        &items,
                                        hover.as_ref(),
                                    );
                                if wait {
                                    self.held_rows.insert(catalog_id, items);
                                } else {
                                    self.held_rows.remove(&catalog_id);
                                    self.catalog_rows.insert(catalog_id, items);
                                }
                            } else {
                                self.held_rows.remove(&catalog_id);
                                self.catalog_rows.insert(catalog_id, items);
                            }
                            self.catalogs_dirty = true;
                        }
                        Err(e) => {
                            self.catalog_pages.on_failure(&catalog_id, now);
                            if !was_saved {
                                self.fail_smoke(format!("Catalog error: {e}"), ctx);
                                self.catalog_errors.insert(catalog_id, e);
                            }
                        }
                    }
                    self.start_catalogs(ctx);
                    self.save_catalogs_if_idle(ctx);
                }
                WorkerMsg::CatalogPageLoaded {
                    gen,
                    catalog_id,
                    start,
                    res,
                } if gen == self.generation => {
                    self.catalog_queue.finish(&catalog_id);
                    let now = Instant::now();
                    match res {
                        Ok(items) => {
                            let ids: Vec<String> =
                                items.iter().map(|it| it.id.clone()).collect();
                            self.catalog_pages
                                .on_success(&catalog_id, start, &ids, now);
                            self.page_titles.add(&items);
                            self.title_index.add(&items);
                            for it in &items {
                                self.items_by_id
                                    .entry(it.id.clone())
                                    .or_insert_with(|| it.clone());
                            }
                        }
                        Err(_) => {
                            self.catalog_pages.on_failure(&catalog_id, now);
                        }
                    }
                    self.start_catalogs(ctx);
                    self.save_catalogs_if_idle(ctx);
                }
                WorkerMsg::CatalogsSaved => {
                    self.catalogs_saver = None;
                    if self.catalogs_discard {
                        self.catalogs_discard = false;
                        if let Some(dir) = self.catalogs_dir.as_deref() {
                            saved_home::clear_in(dir);
                        }
                    }
                    self.save_catalogs_if_idle(ctx);
                }
                WorkerMsg::TitlesSaved => {
                    self.titles_saver = None;
                    if self.titles_discard {
                        self.titles_discard = false;
                        if let Some(dir) = self.catalogs_dir.as_deref() {
                            title_index::clear_in(dir);
                        }
                    }
                }
                WorkerMsg::ReachedSaved => {
                    self.on_reached_saved(ctx);
                }
                WorkerMsg::SeriesSaved { series_id } => {
                    self.on_series_saved(&series_id, ctx);
                }
                WorkerMsg::SearchPart {
                    conn,
                    gen,
                    owner,
                    items,
                } => {
                    if conn == self.generation && owner == self.title_owner {
                        self.title_index.add(&items);
                        if gen == self.search_gen {
                            self.merge_search_page(&items);
                        }
                    }
                }
                WorkerMsg::SearchLoaded {
                    conn,
                    gen,
                    owner,
                    query,
                    res,
                } => {
                    let live = conn == self.generation && owner == self.title_owner;
                    let current = gen == self.search_gen;
                    if current {
                        self.search_loading = false;
                    }
                    match res {
                        Ok(items) => {
                            if live {
                                self.title_index.add(&items);
                            }
                            if current {
                                if live {
                                    self.merge_search_page(&items);
                                    let ids: Vec<String> =
                                        items.iter().map(|it| it.id.clone()).collect();
                                    self.title_index.remember(&query, ids, Instant::now());
                                }
                                self.search_error = None;
                            }
                        }
                        Err(e) => {
                            if current {
                                self.search_error = Some(format!("Errore ricerca '{query}': {e}"));
                            }
                        }
                    }
                }
                WorkerMsg::ImageLoaded { gen, key, image } => {
                    if gen == self.generation {
                        let tex = texture_from_rgba(ctx, &key.texture_name(), &image);
                        self.images.arrived(key, tex);
                    } else {
                        self.images.ended_for_old_connection();
                    }
                }
                WorkerMsg::ImageFailed {
                    gen,
                    key,
                    cache_only,
                } => {
                    if gen == self.generation {
                        self.images.failed(&key);
                        if cache_only && !self.home_from_disk {
                            self.images.retry_key(&key);
                        }
                    } else {
                        self.images.ended_for_old_connection();
                    }
                }
                WorkerMsg::SeasonsLoaded {
                    gen,
                    series_id,
                    res,
                    prefetch,
                } if gen == self.generation => {
                    self.series_seasons_loaded(series_id, res, prefetch, ctx);
                }
                WorkerMsg::EpisodesLoaded {
                    gen,
                    series_id,
                    season_id,
                    res,
                } if gen == self.generation => {
                    self.series_episodes_loaded(series_id, season_id, res, ctx);
                }
                WorkerMsg::NextUpLoaded {
                    gen,
                    profile_id,
                    series_id,
                    open_id,
                    res,
                } if gen == self.generation
                    && open_id == self.open_id
                    && profile_id == self.active_profile_id
                    && self.seasons_series_id.as_deref() == Some(&series_id) =>
                {
                    self.series_next_up_loaded(&series_id, res, ctx);
                }
                WorkerMsg::StreamPrepared { id, outcome } => {
                    let now = Instant::now();
                    self.prep.open_finished(id, outcome, now);
                    let result = match outcome {
                        aiostreams::PrepareOutcome::Ready => timing_log::PrepareResult::Ready,
                        aiostreams::PrepareOutcome::Failed => timing_log::PrepareResult::Failed,
                        aiostreams::PrepareOutcome::Cancelled => {
                            timing_log::PrepareResult::Cancelled
                        }
                        aiostreams::PrepareOutcome::NotOurs => {
                            timing_log::PrepareResult::NotSuitable
                        }
                    };
                    self.start_timing.preparation_finished(id, result, now);
                }
                WorkerMsg::StreamsLoaded { gen, item_id, res } if gen == self.generation => {
                    let now = Instant::now();
                    self.prep.list_finished(&item_id, res.is_ok(), now);
                    if self.streams_fetching_id.as_deref() == Some(&item_id) {
                        self.streams_fetching_id = None;
                    }
                    let is_resume_start = self
                        .start_screen
                        .as_ref()
                        .is_some_and(|s| !s.opened && s.item_id == item_id)
                        && self.versions_item_id.as_deref() == Some(&item_id)
                        && self.view == View::Browse;
                    let is_auto_play = self.pending_auto_play_item_id.as_deref() == Some(&item_id);
                    let is_selected = if self.show_versions_modal {
                        self.versions_item_id.as_deref() == Some(&item_id)
                    } else {
                        self.versions_item_id.as_deref() == Some(&item_id)
                            || self.selected_item_id.as_deref() == Some(&item_id)
                            || self.selected_episode_id.as_deref() == Some(&item_id)
                    };
                    if is_selected || is_auto_play {
                        self.streams_loading = false;
                    }
                    match res {
                        Ok(streams) => {
                            self.start_timing.list_arrived(&item_id, streams.len(), now);
                            if is_selected || is_auto_play {
                                self.streams_error = None;
                            }
                            if !streams.is_empty()
                                || is_selected
                                || is_auto_play
                                || is_resume_start
                            {
                                self.streams_cache.insert(item_id.clone(), streams.clone());
                            }
                            if is_resume_start {
                                self.status_text = format!("{} versioni", streams.len());
                                if let Some(idx) = start_index(
                                    &streams,
                                    self.last_version_for(&item_id),
                                    self.auto_play_first_stream,
                                    true,
                                ) {
                                    let chosen = streams[idx].clone();
                                    self.streams = streams;
                                    self.versions_item_id = Some(item_id.clone());
                                    self.open_and_play(&chosen, Some(idx));
                                    let start_secs = self.pending_start_secs;
                                    if let Some(ss) = self.start_screen.as_mut() {
                                        ss.mark_opened(start_secs);
                                    }
                                } else {
                                    self.streams = streams;
                                    self.versions_item_id = Some(item_id.clone());
                                    self.start_screen = None;
                                    self.show_versions_modal = true;
                                }
                            } else if is_auto_play {
                                self.pending_auto_play_item_id = None;
                                self.status_text = format!("{} versioni", streams.len());
                                if let Some(idx) = start_index(
                                    &streams,
                                    self.last_version_for(&item_id),
                                    true,
                                    false,
                                ) {
                                    let chosen = streams[idx].clone();
                                    self.streams = streams;
                                    self.versions_item_id = Some(item_id.clone());
                                    self.open_and_play(&chosen, Some(idx));
                                } else {
                                    self.streams = streams;
                                    self.versions_item_id = Some(item_id.clone());
                                    self.show_versions_modal = true;
                                }
                            } else if is_selected {
                                self.status_text = format!("{} versioni", streams.len());
                                // A refresh can change the order.
                                if self.view == View::Player {
                                    self.active_stream_idx = streams
                                        .iter()
                                        .position(|s| self.active_stream_url.as_deref() == Some(s.url.as_str()));
                                }
                                self.streams = streams;
                                self.versions_item_id = Some(item_id.clone());
                            }
                        }
                        Err(e) => {
                            self.start_timing.list_failed(&item_id, now);
                            if is_resume_start {
                                self.start_screen = None;
                                self.show_versions_modal = true;
                            }
                            if is_auto_play {
                                self.pending_auto_play_item_id = None;
                                self.versions_item_id = Some(item_id.clone());
                                self.show_versions_modal = true;
                            }
                            if self.versions_item_id.as_deref() == Some(&item_id) {
                                self.streams_error =
                                    Some(format!("Impossibile caricare le versioni. {e}"));
                            }
                            if is_selected || is_auto_play {
                                self.fail_smoke(format!("Streams error: {e}"), ctx);
                            }
                        }
                    }
                }
                WorkerMsg::ItemActionDone {
                    profile_id,
                    item_id,
                    action,
                    res,
                } => {
                    self.finish_item_action(profile_id, item_id, action, res);
                }
                WorkerMsg::ItemMarksLoaded {
                    gen,
                    profile_id,
                    item_id,
                    asked_actions,
                    res,
                } => {
                    if gen == self.generation {
                        if let Ok(marks) = res {
                            let key = (profile_id, item_id);
                            let now =
                                self.item_action_seq.get(&key).copied().unwrap_or(0);
                            if now == asked_actions {
                                self.item_marks.insert(key, marks);
                            }
                        }
                    }
                }
                WorkerMsg::TmdbKeyRead { read, state } => {
                    if read == self.tmdb_read {
                        self.tmdb_client = None;
                        if let TmdbKeyState::Present(ref key) = state {
                            if let Some(hosts) = self.tmdb_hosts.clone() {
                                self.tmdb_client =
                                    Some(Arc::new(TmdbClient::new(hosts, key.clone())));
                                self.tmdb_searches.clear_pause();
                            }
                        }
                        self.tmdb_key = state;
                    }
                }
                WorkerMsg::TmdbAnswer {
                    gen,
                    read,
                    query,
                    outcome,
                } => {
                    if matches!(query, Query::SeriesIds { .. }) && gen != self.generation {
                        self.tmdb_searches.finish_stale(&query);
                    } else {
                        if matches!(&outcome, Outcome::Rejected) && read == self.tmdb_read {
                            self.tmdb_key = TmdbKeyState::Rejected;
                            self.tmdb_client = None;
                        }
                        self.tmdb_searches
                            .finish(&query, outcome, Instant::now());
                    }
                }
                WorkerMsg::TmdbTitle {
                    conn,
                    gen,
                    owner,
                    read,
                    filters,
                    item,
                } => {
                    // Titles asked for with other filters must not enter the memory.
                    if conn == self.generation
                        && owner == self.title_owner
                        && read == self.tmdb_read
                        && filters == self.tmdb_filters
                    {
                        self.tmdb_index.add(std::slice::from_ref(&item));
                        if gen == self.search_gen
                            && !self.search_results.iter().any(|r| same_title(r, &item))
                        {
                            self.items_by_id
                                .entry(item.id.clone())
                                .or_insert_with(|| item.clone());
                            self.search_results.push(item);
                        }
                    }
                }
                WorkerMsg::TmdbTitlesEnd {
                    conn,
                    gen,
                    owner,
                    read,
                    filters,
                    query,
                    ids,
                    end,
                } => {
                    if gen == self.search_gen {
                        self.tmdb_searching = false;
                    }
                    let live = conn == self.generation
                        && owner == self.title_owner
                        && read == self.tmdb_read
                        && filters == self.tmdb_filters;
                    match end {
                        SearchEnd::Done => {
                            if live {
                                self.tmdb_index.remember(&query, ids, Instant::now());
                            }
                        }
                        SearchEnd::Limited(d) => {
                            self.tmdb_searches.pause(d, Instant::now());
                            if self.search_route() == SearchRoute::Tmdb && gen == self.search_gen {
                                self.search_error = Some(TMDB_LIMITED_MSG.to_string());
                            }
                        }
                        SearchEnd::Rejected => {
                            if read == self.tmdb_read {
                                self.tmdb_key = TmdbKeyState::Rejected;
                                self.tmdb_client = None;
                            }
                        }
                        SearchEnd::Failed => {
                            if self.search_route() == SearchRoute::Tmdb && gen == self.search_gen {
                                self.search_error = Some(TMDB_FAILED_MSG.to_string());
                            }
                        }
                        SearchEnd::Replaced => {}
                    }
                }
                _ => {}
            }
        }
        self.save_catalogs_if_idle(ctx);
        self.save_reached_if_idle(ctx);
        self.save_series_if_idle(ctx);
        self.release_held_series_if_clear(ctx);
        self.update_search_ready();
        let route = self.search_route();
        if route != self.search_route {
            self.search_route = route;
            if !self.search_submitted.is_empty() {
                self.refresh_open_search(ctx);
            }
        }
    }

    fn poll_player(&mut self, ctx: &egui::Context) -> PlayerStatus {
        // Drain observed properties (vo-configured, dwidth/dheight, track-list, logs)
        // BEFORE polling a video frame so the renderer never sees stale state.
        let mut status = self.player.status();
        if let Some(frame) = self.player.poll_video_frame() {
            let expected_len = (frame.width as usize)
                .saturating_mul(frame.height as usize)
                .saturating_mul(4);
            if frame.width > 0
                && frame.height > 0
                && expected_len > 0
                && frame.rgba.len() == expected_len
            {
                self.video_frames_received += 1;
                let color_img = ColorImage::from_rgba_unmultiplied(
                    [frame.width as usize, frame.height as usize],
                    &frame.rgba,
                );
                match &mut self.video_texture {
                    Some(tex) => tex.set(color_img, TextureOptions::LINEAR),
                    None => {
                        self.video_texture = Some(ctx.load_texture(
                            "video_frame",
                            color_img,
                            TextureOptions::LINEAR,
                        ));
                    }
                }
            }
        }
        if status.state == PlaybackState::Playing {
            self.try_apply_default_tracks();
        }
        if let Some(pos) = self.pending_start_secs {
            if matches!(status.state, PlaybackState::Playing | PlaybackState::Paused)
                && status.duration_secs.is_finite()
                && status.duration_secs > 0.0
            {
                self.pending_start_secs = None;
                if pos.is_finite() && pos >= 1.0 && pos < status.duration_secs - 10.0 {
                    if self.player.seek(pos).is_ok() {
                        if let Some(tracker) = self.watch_tracker.as_mut() {
                            tracker.start_seek_sent(pos);
                        }
                    }
                    status = self.player.status();
                }
            }
        }
        self.save_watch_point(&status);
        self.send_server_report(&status, Instant::now(), ctx);
        if !self.start_timing.is_off() {
            let first_picture =
                self.video_frames_received > 0 || self.player.frame_shown();
            let played = matches!(
                status.state,
                PlaybackState::Playing | PlaybackState::Paused
            );
            let errored = self.player_error.is_some()
                || matches!(status.state, PlaybackState::Error(_));
            self.start_timing
                .player_progress(played, first_picture, errored, Instant::now());
        }
        if matches!(status.state, PlaybackState::Loading | PlaybackState::Playing) {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        if status.state == PlaybackState::Paused && self.watch_tracker.is_some() {
            ctx.request_repaint_after(SAVE_INTERVAL);
        }
        status
    }

    fn save_watch_point(&mut self, status: &PlayerStatus) {
        let Some(item_id) = self.active_playback_item_id.clone() else {
            return;
        };
        if self.start_screen.is_some() {
            if let Some(tracker) = self.watch_tracker.as_mut() {
                tracker.observe(status.position_secs);
            }
            return;
        }
        let Some(tracker) = self.watch_tracker.as_mut() else {
            return;
        };
        let step = tracker.step(status, Instant::now());
        match step {
            WatchStep::Save(position) => {
                if let Some((store, profile)) = self.watch_target() {
                    store.record(&profile, &item_id, position, status.duration_secs);
                }
                self.note_reached(&item_id, false);
            }
            WatchStep::Finished => {
                if let Some((store, profile)) = self.watch_target() {
                    store.remove(&profile, &item_id);
                }
                self.note_reached(&item_id, true);
            }
            WatchStep::Nothing => {}
        }
    }

    fn send_server_report(&mut self, status: &PlayerStatus, now: Instant, ctx: &egui::Context) {
        if let Some(rx) = self.report_lane.as_ref() {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Ok(ok) => {
                    self.report_lane = None;
                    if let Some(schedule) = self.play_reports.as_mut() {
                        schedule.finished(ok);
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.report_lane = None;
                    if let Some(schedule) = self.play_reports.as_mut() {
                        schedule.finished(false);
                    }
                }
            }
        }
        if self.active_playback_item_id.is_none()
            || self.start_screen.is_some()
            || self.pending_start_secs.is_some()
        {
            return;
        }
        let client = match self.client.as_ref() {
            Some(c) if c.is_jellyfin() => Arc::clone(c),
            _ => return,
        };
        let Some(item_id) = self.active_playback_item_id.clone() else {
            return;
        };
        let point = self
            .watch_tracker
            .as_ref()
            .map(|t| t.point(status.position_secs))
            .unwrap_or(status.position_secs);
        let watch_target = self.watch_target();
        if let Some((store, profile)) = watch_target.as_ref() {
            if store.is_sending(profile, &item_id) {
                return;
            }
        }
        let Some(schedule) = self.play_reports.as_mut() else {
            return;
        };
        let Some(report) = schedule.step(status, point, now) else {
            return;
        };
        let duration = status.duration_secs;
        let report_position = match &report {
            Report::Started { position } | Report::Progress { position, .. } => *position,
        };
        if let Some((store, profile)) = watch_target.as_ref() {
            store.note_sent(profile, &item_id, report_position);
        }
        let (lane_tx, lane_rx) = mpsc::channel::<bool>();
        self.report_lane = Some(lane_rx);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let ok = match report {
                Report::Started { position } => client
                    .report_playback_started(&item_id, position, duration)
                    .is_ok(),
                Report::Progress { position, paused } => client
                    .report_playback_progress(&item_id, position, duration, paused)
                    .is_ok(),
            };
            if ok {
                if let Some((store, profile)) = watch_target {
                    let position = match report {
                        Report::Started { position } | Report::Progress { position, .. } => {
                            position
                        }
                    };
                    store.confirm_progress(&profile, &item_id, position);
                }
            }
            let _ = lane_tx.send(ok);
            ctx.request_repaint();
        });
    }

    fn fail_smoke(&mut self, reason: String, ctx: &egui::Context) {
        if let Some(ref smoke) = self.smoke {
            let mut lock = smoke.outcome.lock().unwrap();
            if lock.is_none() {
                *lock = Some(Err(reason));
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn step_smoke(&mut self, status: &PlayerStatus, ctx: &egui::Context) {
        let Some(ref mut smoke) = self.smoke else {
            return;
        };
        if smoke.outcome.lock().unwrap().is_some() {
            return;
        }
        let item_count = self.items_by_id.len();
        if smoke.started_at.elapsed() > Duration::from_secs(8) {
            let err = format!(
                "Smoke test timed out after 8s (profiles={}, avatars={}, items={}, posters={}, streams={}, state={:?}, frames={})",
                self.profiles.len(),
                self.profile_textures.len(),
                item_count,
                self.images.count(ImageKind::Poster),
                self.streams.len(),
                status.state,
                self.video_frames_received,
            );
            *smoke.outcome.lock().unwrap() = Some(Err(err));
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        if let PlaybackState::Error(ref err) = status.state {
            *smoke.outcome.lock().unwrap() = Some(Err(format!("Player error: {err}")));
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        if !smoke.triggered_connect {
            smoke.triggered_connect = true;
            self.connect(ctx);
            return;
        }

        if !smoke.triggered_streams {
            if let Some(first_item) = self.items_by_id.values().next().cloned() {
                smoke.triggered_streams = true;
                let yr = first_item.release_info.as_deref().unwrap_or("");
                self.load_streams(&first_item.media_type, &first_item.id, &first_item.name, yr, ctx);
                return;
            }
        }

        if !smoke.triggered_play && !self.streams.is_empty() {
            smoke.triggered_play = true;
            let chosen = self
                .streams
                .iter()
                .enumerate()
                .find(|(_, s)| s.url.contains("sample.mp4"))
                .or_else(|| self.streams.iter().enumerate().next())
                .map(|(i, s)| (i, s.clone()));
            if let Some((idx, stream)) = chosen {
                self.open_and_play(&stream, Some(idx));
            }
            return;
        }

        let avatars_ready = self.profiles.iter().filter(|p| p.avatar_rgba.is_some()).count();
        let playback_ready = matches!(status.state, PlaybackState::Playing | PlaybackState::Ended)
            && (self.video_frames_received >= 1
                || (status.tracks.width > 0 && status.tracks.height > 0));

        if self.profiles.len() >= 2
            && avatars_ready >= 2
            && item_count > 0
            && self.images.count(ImageKind::Poster) > 0
            && !self.streams.is_empty()
            && playback_ready
        {
            let summary = format!(
                "SMOKE TEST PASSED: backend={}, profiles={} (avatars={}), items={} (posters={}), streams={}, state={:?}, frames={}, track={}x{} ({:?})",
                self.player.capabilities().backend_name,
                self.profiles.len(),
                avatars_ready,
                item_count,
                self.images.count(ImageKind::Poster),
                self.streams.len(),
                status.state,
                self.video_frames_received,
                status.tracks.width,
                status.tracks.height,
                status.tracks.dynamic_range,
            );
            *smoke.outcome.lock().unwrap() = Some(Ok(summary));
            self.player.stop();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        ctx.request_repaint_after(Duration::from_millis(25));
    }

    fn render_top_bar(&mut self, ctx: &egui::Context) {
        let mut run_update: Option<UpdateInfo> = None;
        let mut submit_search = false;

        let show_nav = self.manifest.is_some() && self.view != View::Profiles;
        let nav: &[&str] = if show_nav {
            &["Home", "Film", "Serie"]
        } else {
            &[]
        };
        let active = if self.view == View::Browse && self.search_submitted.is_empty() {
            match self.nav {
                NavFilter::Home => Some(0),
                NavFilter::Movies => Some(1),
                NavFilter::Series => Some(2),
            }
        } else {
            None
        };
        let active_profile = self
            .profiles
            .iter()
            .find(|p| self.active_profile_id.as_deref() == Some(p.id.as_str()))
            .cloned();
        let profile = match active_profile.as_ref() {
            Some(p) => match self.profile_textures.get(&p.id) {
                Some(tex) => TopBarProfile::Picture(tex, &p.name),
                None => TopBarProfile::Name(&p.name),
            },
            None if self.view != View::Login => TopBarProfile::Connect,
            None => TopBarProfile::None,
        };
        let update = match (&self.available_update, self.update_in_progress) {
            (None, _) => TopBarUpdate::None,
            (Some(_), true) => TopBarUpdate::Running,
            (Some(upd), false) => TopBarUpdate::Ready(upd.version.as_str()),
        };
        let settings = self.view != View::Login;
        let loading = self.view != View::Profiles
            && (self.is_loading()
                || self.search_loading
                || self.tmdb_searching
                || (self.search_route() == SearchRoute::WaitKey
                    && !self.search_submitted.is_empty()));
        let search = if show_nav {
            Some(&mut self.search_query)
        } else {
            None
        };

        let resp = egui::TopBottomPanel::top("navbar")
            .exact_height(theme::TOP_BAR_HEIGHT)
            .show_separator_line(false)
            .frame(egui::Frame::none().fill(theme::BG))
            .show(ctx, |ui| {
                top_bar(
                    ui,
                    TopBar {
                        nav,
                        active,
                        search,
                        update,
                        settings,
                        profile,
                        loading,
                    },
                )
            })
            .inner;

        if resp.brand && self.manifest.is_some() {
            self.search_query.clear();
            self.search_submitted.clear();
            self.search_loading = false;
            self.tmdb_searching = false;
            self.search_gen += 1;
            self.latest_search.store(self.search_gen, Ordering::Relaxed);
            self.show_detail_modal = false;
            self.show_versions_modal = false;
            self.view = View::Browse;
            self.nav = NavFilter::Home;
        }

        if let Some(idx) = resp.nav {
            let filter = match idx {
                0 => Some(NavFilter::Home),
                1 => Some(NavFilter::Movies),
                2 => Some(NavFilter::Series),
                _ => None,
            };
            if let Some(filter) = filter {
                self.nav = filter;
                self.search_query.clear();
                self.search_submitted.clear();
                self.search_results.clear();
                self.search_loading = false;
                self.tmdb_searching = false;
                self.search_gen += 1;
                self.latest_search.store(self.search_gen, Ordering::Relaxed);
                self.show_detail_modal = false;
                self.view = View::Browse;
            }
        }

        if let Some(search_resp) = resp.search {
            if search_resp.changed() {
                self.search_last_change = Some(Instant::now());
                self.search_gen += 1;
                self.latest_search.store(self.search_gen, Ordering::Relaxed);
                self.search_loading = false;
                self.tmdb_searching = false;
                self.search_scroll_top = true;
                let query = self.search_query.clone();
                if query.trim().is_empty() {
                    self.search_submitted.clear();
                    self.search_results.clear();
                    self.search_error = None;
                } else {
                    // Instant local results while the remote AIOStreams search loads
                    self.show_local_results(&query);
                    self.show_detail_modal = false;
                    self.show_versions_modal = false;
                    if self.view != View::Browse {
                        self.view = View::Browse;
                    }
                }
            }
            if search_resp.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                submit_search = true;
            }
        }

        if resp.profile.as_ref().is_some_and(|r| r.clicked()) {
            if active_profile.is_some() {
                self.show_profile_menu = !self.show_profile_menu;
            } else {
                self.view = View::Login;
            }
        }

        if resp.settings {
            self.show_detail_modal = false;
            self.show_versions_modal = false;
            self.show_settings_modal = true;
        }

        if resp.update {
            if let Some(ref upd) = self.available_update {
                run_update = Some(upd.clone());
            }
        }

        if let Some(msg) = self.update_status.clone() {
            let mut dismiss = false;
            let pad = theme::page_padding(ctx.screen_rect().width());
            egui::TopBottomPanel::top("update_banner")
                .show_separator_line(false)
                .frame(
                    egui::Frame::none()
                        .fill(theme::BG)
                        .inner_margin(Margin {
                            left: pad,
                            right: pad,
                            top: 0.0,
                            bottom: 8.0,
                        }),
                )
                .show(ctx, |ui| {
                    let kind = if msg.starts_with("Errore") {
                        NoticeKind::Error
                    } else {
                        NoticeKind::Info
                    };
                    let max_w = ui.available_width();
                    if notice(ui, kind, &msg, max_w).closed {
                        dismiss = true;
                    }
                });
            if dismiss {
                self.update_status = None;
            }
        }

        if let Some(upd) = run_update {
            self.install_update_async(upd, ctx);
        }
        if submit_search {
            self.search_last_change = None;
            self.trigger_search(ctx, true);
        } else if let Some(changed_at) = self.search_last_change {
            if changed_at.elapsed() >= Duration::from_millis(180) {
                self.search_last_change = None;
                self.trigger_search(ctx, false);
            } else {
                ctx.request_repaint_after(Duration::from_millis(60));
            }
        }

        if self.show_profile_menu {
            self.render_profile_menu(ctx);
        }
    }

    fn hero_item(&self) -> Option<CatalogItem> {
        let manifest = self.manifest.as_ref()?;
        manifest
            .catalogs
            .iter()
            .find_map(|c| self.catalog_rows.get(&c.id).and_then(|items| items.first().cloned()))
    }

    fn filtered_catalogs(&self) -> Vec<crate::types::CatalogRef> {
        let Some(ref manifest) = self.manifest else {
            return Vec::new();
        };
        manifest
            .catalogs
            .iter()
            .filter(|c| match self.nav {
                NavFilter::Home => true,
                NavFilter::Movies => c.media_type.eq_ignore_ascii_case("movie"),
                NavFilter::Series => is_series(&c.media_type),
            })
            .cloned()
            .collect()
    }

    fn page_catalogs(&self, want_series: bool) -> Vec<crate::types::CatalogRef> {
        let Some(ref manifest) = self.manifest else {
            return Vec::new();
        };
        manifest
            .catalogs
            .iter()
            .filter(|c| {
                if want_series {
                    !c.media_type.eq_ignore_ascii_case("movie")
                } else {
                    !is_series(&c.media_type)
                }
            })
            .cloned()
            .collect()
    }

    fn common_catalog_error(&self, catalogs: &[crate::types::CatalogRef]) -> Option<String> {
        if catalogs
            .iter()
            .any(|c| self.catalog_rows.contains_key(&c.id))
        {
            return None;
        }
        let failed: Vec<&crate::types::CatalogRef> = catalogs
            .iter()
            .filter(|c| self.catalog_errors.contains_key(&c.id))
            .collect();
        if failed.len() < 2 {
            return None;
        }
        let first_err = &self.catalog_errors[&failed[0].id];
        if failed
            .iter()
            .all(|c| self.catalog_errors.get(&c.id) == Some(first_err))
        {
            Some(format!("Impossibile caricare i cataloghi. {first_err}"))
        } else {
            None
        }
    }

    fn catalog_error_texts(
        &self,
        catalogs: &[crate::types::CatalogRef],
        loading: bool,
    ) -> Vec<(String, String)> {
        let none_loaded = catalogs
            .iter()
            .all(|c| !self.catalog_rows.contains_key(&c.id));
        let failed: Vec<&crate::types::CatalogRef> = catalogs
            .iter()
            .filter(|c| self.catalog_errors.contains_key(&c.id))
            .collect();
        if none_loaded && failed.len() < FIRST_CATALOGS && loading {
            // The spinner is shown while the outcome is not known yet.
            return Vec::new();
        }
        if failed.is_empty() {
            return Vec::new();
        }
        if let Some(text) = self.common_catalog_error(catalogs) {
            return vec![(failed[0].id.clone(), text)];
        }
        failed
            .into_iter()
            .map(|c| {
                (
                    c.id.clone(),
                    format!(
                        "Impossibile caricare il catalogo \"{}\". {}",
                        c.name, self.catalog_errors[&c.id]
                    ),
                )
            })
            .collect()
    }

    fn render_browse(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let page_layer = ui.layer_id();
        let prev_home_hover = self.home_hover.clone();
        let prev_home_top = self.home_hover_top;
        let prev_home_size = self.home_frame_size;
        let mut home_blocks_drawn: Vec<HomeBlockBox> = Vec::new();
        let mut home_content_top_now = 0.0_f32;
        let mut home_clip_now: Option<Rect> = None;
        let catalogs = self.filtered_catalogs();
        let search_active = !self.search_submitted.is_empty();

        let hero_item: Option<CatalogItem> = if !search_active && self.nav == NavFilter::Home {
            self.hero_item()
        } else {
            None
        };

        let mut open_detail_id: Option<String> = None;
        let mut play_item: Option<CatalogItem> = None;
        let mut play_from_resume = false;
        let mut near: Vec<String> = Vec::new();
        let now = Instant::now();
        let mut next_retry: Option<Instant> = None;
        let page_catalogs = if self.nav == NavFilter::Home {
            Vec::new()
        } else {
            self.page_catalogs(self.nav == NavFilter::Series)
        };
        let page_loading = self.manifest_loading
            || page_catalogs.iter().any(|c| {
                !self.catalog_rows.contains_key(&c.id)
                    && !self.catalog_errors.contains_key(&c.id)
            });
        let old_page_errors_h = self.page_errors_h.get(&self.nav).copied().unwrap_or(0.0);
        let mut page_errors_h_now = old_page_errors_h;
        let mut page_errors_top_rel = 0.0_f32;
        let old_home_resume_h = self
            .page_errors_h
            .get(&NavFilter::Home)
            .copied()
            .unwrap_or(0.0);
        let mut home_resume_h_now = old_home_resume_h;
        let mut home_resume_top_rel = 0.0_f32;
        let old_home_loading_h = self.home_loading_h;
        let mut home_loading_h_now = old_home_loading_h;
        let mut home_loading_top_rel = 0.0_f32;
        let mut home_blocks_rendered = false;

        let reset_scroll = std::mem::take(&mut self.search_scroll_top);
        let mut scroll_area = egui::ScrollArea::vertical()
            .id_salt(("browse_scroll", self.nav, search_active))
            .auto_shrink([false, false])
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
        if reset_scroll && search_active {
            scroll_area = scroll_area.vertical_scroll_offset(0.0);
        }
        let out = scroll_area
            .show(ui, |ui| {
                let content_top = ui.cursor().top();
                home_content_top_now = content_top;
                home_clip_now = Some(ui.clip_rect());
                if hero_item.is_none() {
                    ui.add_space(12.0);
                }

                // Remote search results
                if search_active {
                    let pad = theme::page_padding(ui.available_width());
                    page_title(
                        ui,
                        &format!("Risultati per \"{}\"", self.search_submitted),
                        pad,
                    );
                    ui.add_space(16.0);

                    if !self.search_results.is_empty() {
                        let results = self.search_results.clone();
                        if let Some(id) = draw_poster_grid(
                            ui,
                            &results,
                            &mut self.images,
                            pad,
                            false,
                        ) {
                            open_detail_id = Some(id);
                        }
                        if let Some(ref err) = self.search_error {
                            ui.add_space(16.0);
                            page_message(ui, PageMessage::Error, err, pad);
                        }
                    } else if self.search_loading
                        || self.search_last_change.is_some()
                        || self.tmdb_searching
                        || self.search_route() == SearchRoute::WaitKey
                    {
                        page_message(
                            ui,
                            PageMessage::Loading,
                            "Ricerca in corso...",
                            pad,
                        );
                    } else if let Some(ref err) = self.search_error {
                        page_message(ui, PageMessage::Error, err, pad);
                    } else {
                        let empty_text = if self.search_route() == SearchRoute::Tmdb
                            && self.search_submitted.chars().count() < 2
                        {
                            TMDB_SHORT_MSG
                        } else {
                            "Nessun risultato trovato."
                        };
                        page_message(
                            ui,
                            PageMessage::Empty,
                            empty_text,
                            pad,
                        );
                    }
                    ui.add_space(28.0);
                    return;
                }

                if self.nav == NavFilter::Home {
                    home_blocks_rendered = true;
                    let pid = self.active_profile_id.clone();
                    let resume_copy: Vec<CatalogItem> = self
                        .resume_items
                        .iter()
                        .filter(|it| !self.resume_removing.contains(&(pid.clone(), it.id.clone())))
                        .cloned()
                        .collect();
                    let mut banner_click: Option<BannerClick> = None;
                    let mut resume_click: Option<String> = None;
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        let pad = theme::page_padding(ui.available_width());
                        if let Some(ref hero) = hero_item {
                            let top_rel = ui.cursor().top() - content_top;
                            banner_click =
                                draw_banner(ui, hero, &mut self.images, &mut self.title_logos);
                            ui.add_space(theme::SECTION_GAP - 8.0);
                            home_blocks_drawn.push(HomeBlockBox {
                                block: HomeBlock::Banner,
                                top: top_rel,
                                height: ui.cursor().top() - content_top - top_rel,
                            });
                        }
                        let resume_top = ui.cursor().top();
                        home_resume_top_rel = resume_top - content_top;
                        if let Some(ref err) = self.resume_error {
                            if !self.home_from_disk {
                                page_message(ui, PageMessage::Error, err, pad);
                                ui.add_space(16.0);
                            }
                        }
                        home_resume_h_now = ui.cursor().top() - resume_top;
                        if !resume_copy.is_empty() {
                            resume_click = draw_continue_row(
                                ui,
                                &resume_copy,
                                &mut self.images,
                                &mut self.row_scroll_offsets,
                            );
                            ui.add_space(theme::SECTION_GAP);
                        }
                        let resume_height = ui.cursor().top() - resume_top;
                        if resume_height > 0.0 {
                            home_blocks_drawn.push(HomeBlockBox {
                                block: HomeBlock::Resume,
                                top: home_resume_top_rel,
                                height: resume_height,
                            });
                        }
                        let error_texts = self.catalog_error_texts(&catalogs, self.is_loading());
                        let common_error = self
                            .common_catalog_error(&catalogs)
                            .filter(|text| error_texts.iter().any(|(_, t)| t == text));
                        let loading_top = ui.cursor().top();
                        home_loading_top_rel = loading_top - content_top;
                        home_loading_h_now = 0.0;
                        if let Some(ref text) = common_error {
                            page_message(ui, PageMessage::Error, text, pad);
                            ui.add_space(16.0);
                            for cat in catalogs
                                .iter()
                                .filter(|c| {
                                    !self.catalog_rows.contains_key(&c.id)
                                        && !self.catalog_errors.contains_key(&c.id)
                                })
                                .take(FIRST_CATALOGS)
                            {
                                near.push(cat.id.clone());
                            }
                            for cat in &catalogs {
                                if near.len() >= FIRST_CATALOGS {
                                    break;
                                }
                                if near.contains(&cat.id) {
                                    continue;
                                }
                                if self.catalog_errors.contains_key(&cat.id)
                                    && self.catalog_pages.retry_due(&cat.id, now)
                                {
                                    near.push(cat.id.clone());
                                }
                            }
                            for cat in &catalogs {
                                if self.catalog_errors.contains_key(&cat.id) {
                                    note_earliest_retry(
                                        &mut next_retry,
                                        self.catalog_pages.retry_at(&cat.id),
                                        now,
                                    );
                                }
                            }
                        } else {
                            let none_loaded = catalogs
                                .iter()
                                .all(|c| !self.catalog_rows.contains_key(&c.id));
                            if none_loaded && self.is_loading() && error_texts.is_empty() {
                                page_message(
                                    ui,
                                    PageMessage::Loading,
                                    "Caricamento cataloghi...",
                                    pad,
                                );
                                ui.add_space(16.0);
                            }
                            home_loading_h_now = ui.cursor().top() - loading_top;
                            let clip = ui.clip_rect();
                            let clip_h = clip.height();
                            let near_clip = Rect::from_min_max(
                                Pos2::new(clip.min.x, clip.min.y - clip_h),
                                Pos2::new(clip.max.x, clip.max.y + clip_h * 4.0),
                            );
                            for cat in &catalogs {
                                let show_top10 = should_show_top10(
                                    &self.top10_mode,
                                    &self.top10_catalog_ids,
                                    &cat.id,
                                    &cat.name,
                                );
                                if let Some(items) = self.catalog_rows.get(&cat.id) {
                                    let is_saved = self.saved_rows.contains(&cat.id);
                                    if items.is_empty() && !is_saved {
                                        continue;
                                    }
                                    let top = ui.cursor().top();
                                    if !items.is_empty() {
                                        let mut open_catalog = false;
                                        if let Some(id) = draw_catalog_row(
                                            ui,
                                            &cat.id,
                                            &cat.name,
                                            Some(items),
                                            &mut self.images,
                                            &mut self.row_scroll_offsets,
                                            show_top10,
                                            &mut open_catalog,
                                        ) {
                                            open_detail_id = Some(id);
                                        }
                                        if open_catalog {
                                            self.catalog_modal =
                                                Some((cat.id.clone(), cat.name.clone()));
                                        }
                                        ui.add_space(theme::SECTION_GAP);
                                    }
                                    home_blocks_drawn.push(HomeBlockBox {
                                        block: HomeBlock::Row(cat.id.clone()),
                                        top: top - content_top,
                                        height: ui.cursor().top() - top,
                                    });
                                    if is_saved {
                                        let row_rect = Rect::from_min_size(
                                            Pos2::new(0.0, top),
                                            Vec2::new(1.0, catalog_row_h(ctx.screen_rect().size())),
                                        );
                                        if row_rect.intersects(near_clip) {
                                            let failed =
                                                self.catalog_pages.retry_at(&cat.id).is_some();
                                            if !failed
                                                || self.catalog_pages.retry_due(&cat.id, now)
                                            {
                                                near.push(cat.id.clone());
                                            }
                                            if failed {
                                                note_earliest_retry(
                                                    &mut next_retry,
                                                    self.catalog_pages.retry_at(&cat.id),
                                                    now,
                                                );
                                            }
                                        }
                                    }
                                } else if let Some((_, text)) =
                                    error_texts.iter().find(|(id, _)| id == &cat.id)
                                {
                                    let top = ui.cursor().top();
                                    if self.catalog_errors.contains_key(&cat.id)
                                        && top >= clip.min.y
                                        && top <= near_clip.max.y
                                    {
                                        if self.catalog_pages.retry_due(&cat.id, now) {
                                            near.push(cat.id.clone());
                                        }
                                        note_earliest_retry(
                                            &mut next_retry,
                                            self.catalog_pages.retry_at(&cat.id),
                                            now,
                                        );
                                    }
                                    page_message(ui, PageMessage::Error, text, pad);
                                    ui.add_space(theme::SECTION_GAP);
                                    home_blocks_drawn.push(HomeBlockBox {
                                        block: HomeBlock::Row(cat.id.clone()),
                                        top: top - content_top,
                                        height: ui.cursor().top() - top,
                                    });
                                } else {
                                    let top = ui.cursor().top();
                                    if !self.catalog_errors.contains_key(&cat.id) {
                                        let row_rect = Rect::from_min_size(
                                            Pos2::new(0.0, top),
                                            Vec2::new(1.0, catalog_row_h(ctx.screen_rect().size())),
                                        );
                                        if row_rect.intersects(near_clip) {
                                            near.push(cat.id.clone());
                                        }
                                    } else if top >= clip.min.y && top <= near_clip.max.y {
                                        if self.catalog_pages.retry_due(&cat.id, now) {
                                            near.push(cat.id.clone());
                                        }
                                        note_earliest_retry(
                                            &mut next_retry,
                                            self.catalog_pages.retry_at(&cat.id),
                                            now,
                                        );
                                    }
                                    let mut open_catalog = false;
                                    let _ = draw_catalog_row(
                                        ui,
                                        &cat.id,
                                        &cat.name,
                                        None,
                                        &mut self.images,
                                        &mut self.row_scroll_offsets,
                                        show_top10,
                                        &mut open_catalog,
                                    );
                                    ui.add_space(theme::SECTION_GAP);
                                    home_blocks_drawn.push(HomeBlockBox {
                                        block: HomeBlock::Row(cat.id.clone()),
                                        top: top - content_top,
                                        height: ui.cursor().top() - top,
                                    });
                                }
                            }
                            ui.add_space(16.0);
                        }
                    });
                    match banner_click {
                        Some(BannerClick::Play) => {
                            if let Some(hero) = hero_item.as_ref() {
                                play_item = Some(hero.clone());
                            }
                        }
                        Some(BannerClick::Info) => {
                            if let Some(hero) = hero_item.as_ref() {
                                open_detail_id = Some(hero.id.clone());
                            }
                        }
                        None => {}
                    }
                    if let Some(id) = resume_click {
                        if let Some(it) = self.items_by_id.get(&id).cloned() {
                            play_item = Some(it);
                            play_from_resume = true;
                        }
                    }
                } else {
                    let pad = theme::page_padding(ui.available_width());
                    let want_series = self.nav == NavFilter::Series;
                    page_title(
                        ui,
                        if self.nav == NavFilter::Movies {
                            "Film"
                        } else {
                            "Serie TV"
                        },
                        pad,
                    );
                    ui.add_space(16.0);
                    // Do not use filtered_catalogs here: it drops catalogs of any other
                    // media type, even though they may hold titles for this page.
                    let errors_top = ui.cursor().top();
                    page_errors_top_rel = errors_top - content_top;
                    let error_texts: Vec<String> = self
                        .catalog_error_texts(&page_catalogs, page_loading)
                        .into_iter()
                        .map(|(_, text)| text)
                        .collect();
                    for (index, text) in error_texts.iter().enumerate() {
                        if index > 0 {
                            ui.add_space(8.0);
                        }
                        page_message(ui, PageMessage::Error, text, pad);
                    }
                    if !error_texts.is_empty() {
                        ui.add_space(16.0);
                    }
                    page_errors_h_now = if error_texts.is_empty() {
                        0.0
                    } else {
                        ui.cursor().top() - errors_top
                    };
                    let grid_empty = self.page_titles.titles(want_series).is_empty();
                    if !grid_empty {
                        if let Some(id) = draw_poster_grid(
                            ui,
                            self.page_titles.titles(want_series),
                            &mut self.images,
                            pad,
                            false,
                        ) {
                            open_detail_id = Some(id);
                        }
                    }
                    let clip = ui.clip_rect();
                    let end_near = grid_empty
                        || ui.cursor().top() < clip.bottom() + clip.height() * 4.0;
                    let page_ids: Vec<String> =
                        page_catalogs.iter().map(|c| c.id.clone()).collect();
                    if end_near {
                        // An id open in the queue counts toward FIRST_CATALOGS.
                        for cat in &page_catalogs {
                            if self.catalog_queue.is_open(&cat.id) {
                                near.push(cat.id.clone());
                            }
                        }
                        for cat in &page_catalogs {
                            if near.len() >= FIRST_CATALOGS {
                                break;
                            }
                            if near.contains(&cat.id) {
                                continue;
                            }
                            if !self.catalog_rows.contains_key(&cat.id)
                                || self.saved_rows.contains(&cat.id)
                            {
                                if !self.catalog_errors.contains_key(&cat.id)
                                    && (!self.saved_rows.contains(&cat.id)
                                        || self.catalog_pages.retry_at(&cat.id).is_none()
                                        || self.catalog_pages.retry_due(&cat.id, now))
                                {
                                    near.push(cat.id.clone());
                                }
                            }
                        }
                        for cat in &page_catalogs {
                            if near.len() >= FIRST_CATALOGS {
                                break;
                            }
                            if near.contains(&cat.id) {
                                continue;
                            }
                            if self.catalog_errors.contains_key(&cat.id)
                                && self.catalog_pages.retry_due(&cat.id, now)
                            {
                                near.push(cat.id.clone());
                            }
                        }
                        if near.len() < FIRST_CATALOGS {
                            for id in self.catalog_pages.next_pages(&page_ids, FIRST_CATALOGS, now) {
                                if near.len() >= FIRST_CATALOGS {
                                    break;
                                }
                                if near.contains(&id) {
                                    continue;
                                }
                                near.push(id);
                            }
                        }
                    }
                    for id in &page_ids {
                        note_earliest_retry(
                            &mut next_retry,
                            self.catalog_pages.retry_at(id),
                            now,
                        );
                    }
                    let page_in_flight =
                        page_ids.iter().any(|id| self.catalog_queue.is_open(id));
                    let page_asking = !self.home_from_disk
                        && !near.is_empty()
                        && (page_in_flight || self.client.is_some());
                    let page_waiting_after_failure = page_ids
                        .iter()
                        .any(|id| self.catalog_pages.is_waiting(id, now));
                    let page_has_left = self.catalog_pages.has_pending(&page_ids);
                    if grid_empty {
                        if page_loading {
                            page_message(
                                ui,
                                PageMessage::Loading,
                                "Caricamento cataloghi...",
                                pad,
                            );
                        } else if page_asking {
                            page_message(
                                ui,
                                PageMessage::Loading,
                                "Caricamento altri titoli...",
                                pad,
                            );
                        } else if page_waiting_after_failure {
                            page_message(
                                ui,
                                PageMessage::Empty,
                                "Impossibile caricare altri titoli. Nuovo tentativo tra poco.",
                                pad,
                            );
                        } else if error_texts.is_empty()
                            && self.manifest.is_some()
                            && !page_has_left
                        {
                            page_message(
                                ui,
                                PageMessage::Empty,
                                if want_series {
                                    "Nessuna serie disponibile nei cataloghi caricati."
                                } else {
                                    "Nessun film disponibile nei cataloghi caricati."
                                },
                                pad,
                            );
                        }
                    } else if page_asking {
                        page_message(
                            ui,
                            PageMessage::Loading,
                            "Caricamento altri titoli...",
                            pad,
                        );
                    } else if page_waiting_after_failure {
                        page_message(
                            ui,
                            PageMessage::Empty,
                            "Impossibile caricare altri titoli. Nuovo tentativo tra poco.",
                            pad,
                        );
                    } else {
                        ui.add_space(theme::PAGE_MESSAGE_H + ui.spacing().item_spacing.y);
                    }
                    ui.add_space(24.0);
                }

            });

        if self.nav != NavFilter::Home {
            if (page_errors_h_now - old_page_errors_h).abs() > 0.5
                && out.state.offset.y > page_errors_top_rel + old_page_errors_h
            {
                let delta = page_errors_h_now - old_page_errors_h;
                let mut state = out.state;
                state.offset.y = (state.offset.y + delta).max(0.0);
                state.store(ctx, out.id);
                ctx.request_discard("errors above the grid changed height");
            }
            self.page_errors_h.insert(self.nav, page_errors_h_now);
            self.clear_home_hover();
        } else if home_blocks_rendered {
            let old_offset = out.state.offset.y;
            let window_size = ctx.screen_rect().size();
            let hovered_drawn = prev_home_hover.as_ref().and_then(|prev| {
                if !self.home_opened_from_disk || prev_home_size != Some(window_size) {
                    return None;
                }
                prev_home_top.and_then(|prev_top| {
                    home_blocks_drawn
                        .iter()
                        .find(|b| &b.block == prev)
                        .map(|b| b.top - prev_top)
                })
            });
            let mut delta = 0.0;
            if let Some(d) = hovered_drawn {
                delta = d;
            } else {
                let resume_delta = home_resume_h_now - old_home_resume_h;
                let loading_delta = home_loading_h_now - old_home_loading_h;
                if resume_delta.abs() > 0.5
                    && old_offset > home_resume_top_rel + old_home_resume_h
                {
                    delta += resume_delta;
                }
                if loading_delta.abs() > 0.5
                    && old_offset > home_loading_top_rel + old_home_loading_h
                {
                    delta += loading_delta;
                }
            }
            let mut final_offset = old_offset;
            if delta.abs() > 0.5 {
                let mut state = out.state;
                state.offset.y = (state.offset.y + delta).max(0.0);
                final_offset = state.offset.y;
                state.store(ctx, out.id);
                ctx.request_discard("home block above the rows changed height");
            }
            self.page_errors_h.insert(NavFilter::Home, home_resume_h_now);
            self.home_loading_h = home_loading_h_now;
            // The blocks were painted at old_offset; the corrected scroll moves them by the offset delta.
            let content_top_after_scroll =
                home_content_top_now - (final_offset - old_offset);
            let hover_pos = ctx.pointer_hover_pos();
            let current_hover =
                if let (Some(pos), Some(clip), Some(content_top)) =
                    (hover_pos, home_clip_now, Some(content_top_after_scroll))
                {
                    let layer_ok = ctx.layer_id_at(pos) == Some(page_layer);
                    if clip.contains(pos) && layer_ok && !content_top.is_nan() {
                        let rel_y = pos.y - content_top;
                        home_blocks_drawn
                            .iter()
                            .find(|b| {
                                b.height > 0.0
                                    && rel_y >= b.top
                                    && rel_y < b.top + b.height
                            })
                            .map(|b| b.block.clone())
                    } else {
                        None
                    }
                } else {
                    None
                };
            let hover_top = current_hover.as_ref().and_then(|hovered| {
                home_blocks_drawn
                    .iter()
                    .find(|b| &b.block == hovered)
                    .map(|b| b.top)
            });
            self.home_blocks = home_blocks_drawn;
            self.home_clip = home_clip_now;
            self.home_content_top = content_top_after_scroll;
            self.home_layer = Some(page_layer);
            self.home_frame_size = Some(window_size);
            self.home_scroll = final_offset;
            self.home_hover_pos = hover_pos;
            self.home_hover = current_hover;
            self.home_hover_top = hover_top;
        } else {
            self.clear_home_hover();
        }

        if !search_active
            && self.client.is_some()
            && self.manifest.is_some()
            && !self.home_from_disk
        {
            self.catalog_queue.keep_waiting(|id| near.contains(id));
            for id in &near {
                if self.catalog_queue.is_open(id) || self.catalog_queue.is_waiting(id) {
                    continue;
                }
                self.catalog_queue.forget(id);
                self.catalog_queue.request(id.clone());
            }
            self.start_catalogs(ctx);
            self.save_catalogs_if_idle(ctx);
        }
        if let Some(at) = next_retry {
            let now = Instant::now();
            if at > now {
                ctx.request_repaint_after(at - now);
            }
        }

        if let Some(id) = open_detail_id {
            self.open_detail(id, ctx);
        }
        if let Some(item) = play_item {
            // Direct versions modal (works for Movies AND Continue Watching items without opening Series detail;
            // Continue Watching starts the remembered version)
            let yr = item.release_info.as_deref().unwrap_or("");
            self.selected_item_id = Some(item.id.clone());
            self.selected_episode_id = None;
            self.selected_episode_label = None;
            self.load_streams_from(
                &item.media_type,
                &item.id,
                &item.name,
                yr,
                play_from_resume,
                ctx,
            );
        }
    }

    fn render_player(&mut self, ctx: &egui::Context, status: &PlayerStatus) {
        let mut exit_player = false;
        let mut seek_delta: Option<f64> = None;
        let mut trigger_install_mpv = false;
        let mut toggle_fullscreen = false;

        // Track mouse activity & clicks for 3s auto-hide
        let (pointer_pos, any_pressed) =
            ctx.input(|i| (i.pointer.hover_pos(), i.pointer.any_pressed()));
        if pointer_pos != self.last_pointer_pos || any_pressed {
            self.last_pointer_pos = pointer_pos;
            self.last_mouse_move = Instant::now();
        }
        let popup_open = ctx.memory(|m| m.any_popup_open());
        if !self.show_versions_modal
            && !self.show_settings_modal
            && !popup_open
            && !ctx.wants_keyboard_input()
        {
            let (space, esc, left, right, key_f, key_m) = ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::Space),
                    i.key_pressed(egui::Key::Escape),
                    i.key_pressed(egui::Key::ArrowLeft),
                    i.key_pressed(egui::Key::ArrowRight),
                    i.key_pressed(egui::Key::F),
                    i.key_pressed(egui::Key::M),
                )
            });
            if space || esc || left || right || key_f || key_m {
                self.last_mouse_move = Instant::now();
            }
            if space {
                let res = if status.state == PlaybackState::Playing {
                    self.player.pause()
                } else {
                    if status.state == PlaybackState::Ended {
                        self.pending_start_secs = None;
                        if let Some(tracker) = self.watch_tracker.as_mut() {
                            tracker.user_moved(Instant::now());
                        }
                        let _ = self.player.seek(0.0);
                    }
                    self.player.play()
                };
                if let Err(e) = res {
                    self.player_error = Some(e);
                }
            }
            if esc {
                if self.is_fullscreen {
                    toggle_fullscreen = true;
                } else {
                    exit_player = true;
                }
            }
            if left {
                seek_delta = Some(-10.0);
            } else if right {
                seek_delta = Some(10.0);
            }
            if key_f {
                toggle_fullscreen = true;
            }
            if key_m {
                self.muted = !self.muted;
                if !self.muted && self.volume <= 0.1 {
                    self.volume = 80.0;
                    self.player.set_volume(self.volume as f64);
                }
                self.player.set_muted(self.muted);
            }
        }
        let show_controls = status.state != PlaybackState::Playing
            || self.player_error.is_some()
            || self.show_versions_modal
            || popup_open
            || self.last_mouse_move.elapsed() < Duration::from_secs(3);
        if show_controls && status.state == PlaybackState::Playing {
            ctx.request_repaint_after(Duration::from_millis(250));
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(theme::VIDEO_BG))
            .show(ctx, |ui| {
                let outer = ui.max_rect();

                let err_msg = self.player_error.as_deref().or(match &status.state {
                    PlaybackState::Error(e) => Some(e.as_str()),
                    _ => None,
                });

                let gl_cb = self.player.gl_paint_callback(outer);
                let has_gl = gl_cb.is_some();
                if let Some(cb) = gl_cb {
                    ui.painter().add(cb);
                }

                // Video frame filling the entire window
                if let (false, Some(ref tex)) = (has_gl, &self.video_texture) {
                    let tex_size = tex.size_vec2();
                    let aspect = if tex_size.y > 0.0 {
                        tex_size.x / tex_size.y
                    } else {
                        16.0 / 9.0
                    };
                    let mut draw_w = outer.width();
                    let mut draw_h = draw_w / aspect;
                    if draw_h > outer.height() {
                        draw_h = outer.height();
                        draw_w = draw_h * aspect;
                    }
                    let vid_rect = Rect::from_center_size(outer.center(), Vec2::new(draw_w, draw_h));
                    ui.painter().image(
                        tex.id(),
                        vid_rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        theme::IMAGE_TINT,
                    );
                    if let Some(e) = err_msg {
                        let bounds = Rect::from_min_max(
                            Pos2::new(outer.left(), outer.top() + theme::PLAYER_MSG_BOUNDS_TOP),
                            Pos2::new(
                                outer.right(),
                                outer.bottom() - theme::PLAYER_MSG_BOUNDS_BOTTOM,
                            ),
                        );
                        player_message(
                            ui,
                            bounds,
                            Some(outer.top() + theme::PLAYER_MSG_TOP),
                            e,
                            0.0,
                            0.0,
                            |_ui| {},
                        );
                    }
                } else if !has_gl || err_msg.is_some() || status.state == PlaybackState::Loading {
                    if let Some(e) = err_msg {
                        let bounds = Rect::from_min_max(
                            Pos2::new(outer.left(), outer.top() + theme::PLAYER_MSG_BOUNDS_TOP),
                            Pos2::new(
                                outer.right(),
                                outer.bottom() - theme::PLAYER_MSG_BOUNDS_BOTTOM,
                            ),
                        );
                        let has_streams = !self.streams.is_empty();
                        let can_install = self.player.capabilities().backend_name != "libmpv"
                            && !self.libmpv_installing;
                        let actions_h = if has_streams { theme::BUTTON_HEIGHT } else { 0.0 };
                        let actions_w = if has_streams {
                            button_width(ui, "Scegli un'altra versione")
                                + if can_install {
                                    theme::PLAYER_MSG_BUTTON_GAP
                                        + button_width(ui, "Installa libmpv")
                                } else {
                                    0.0
                                }
                        } else {
                            0.0
                        };
                        let mut choose_versions = false;
                        let mut install_mpv = false;
                        player_message(
                            ui,
                            bounds,
                            None,
                            e,
                            actions_h,
                            actions_w,
                            |ui| {
                                if !has_streams {
                                    return;
                                }
                                if primary_button(ui, "Scegli un'altra versione", None).clicked() {
                                    choose_versions = true;
                                }
                                if can_install
                                    && secondary_button(ui, "Installa libmpv", None).clicked()
                                {
                                    install_mpv = true;
                                }
                            },
                        );
                        if choose_versions {
                            self.show_versions_modal = true;
                        }
                        if install_mpv {
                            trigger_install_mpv = true;
                        }
                    } else {
                        overlay_loading(ui, outer.center(), "Caricamento video...");
                    }
                }

                // Floating top & bottom overlays (auto-hide after 3s during playback)
                if show_controls {
                let top_grad = Rect::from_min_max(
                    outer.min,
                    Pos2::new(outer.right(), outer.top() + theme::PLAYER_TOP_SHADE_H),
                );
                paint_vertical_gradient(
                    ui.painter(),
                    top_grad,
                    theme::PLAYER_SHADE_TOP,
                    theme::SHADE_CLEAR,
                );
                let back_rect = Rect::from_center_size(
                    Pos2::new(
                        outer.left() + theme::PLAYER_BACK_CENTER_X,
                        outer.top() + theme::PLAYER_BACK_CENTER_Y,
                    ),
                    Vec2::splat(theme::MIN_HIT),
                );
                let back_clicked = ui
                    .scope_builder(
                        egui::UiBuilder::new()
                            .id_salt("player_back")
                            .max_rect(back_rect),
                        |ui| overlay_icon_button(ui, Icon::Back),
                    )
                    .inner
                    .clicked();
                if back_clicked {
                    exit_player = true;
                }

                // Floating bottom gradient overlay
                let bot_rect = Rect::from_min_max(
                    Pos2::new(outer.left(), outer.bottom() - theme::PLAYER_BOTTOM_SHADE_H),
                    outer.right_bottom(),
                );
                paint_vertical_gradient(
                    ui.painter(),
                    bot_rect,
                    theme::SHADE_CLEAR,
                    theme::PLAYER_SHADE_BOTTOM,
                );

                // Red progress bar with knob + time remaining on the right
                let dur = if status.duration_secs.is_finite() {
                    status.duration_secs.max(0.0)
                } else {
                    0.0
                };
                let cur_pos = if status.position_secs.is_finite() {
                    status.position_secs.max(0.0)
                } else {
                    0.0
                };
                let mut pos = self
                    .seek_drag_secs
                    .unwrap_or(cur_pos)
                    .clamp(0.0, dur.max(0.01));
                let bar_y = outer.bottom() - 58.0;
                let bar_rect = Rect::from_min_max(
                    Pos2::new(outer.left() + 24.0, bar_y - 3.0),
                    Pos2::new((outer.right() - 94.0).max(outer.left() + 80.0), bar_y + 3.0),
                );
                let bar_resp = ui.interact(
                    bar_rect.expand2(Vec2::new(0.0, 10.0)),
                    egui::Id::new("player_seek_bar"),
                    egui::Sense::click_and_drag(),
                );
                if (bar_resp.clicked() || bar_resp.dragged()) && dur > 0.0 {
                    if let Some(pointer) = bar_resp.interact_pointer_pos() {
                        let frac = ((pointer.x - bar_rect.left()) / bar_rect.width().max(1.0))
                            .clamp(0.0, 1.0);
                        pos = frac as f64 * dur;
                        self.seek_drag_secs = Some(pos);
                        self.pending_start_secs = None;
                        if bar_resp.clicked() {
                            if let Some(tracker) = self.watch_tracker.as_mut() {
                                tracker.user_moved(Instant::now());
                            }
                            let _ = self.player.seek(pos);
                            self.seek_drag_secs = None;
                        }
                    }
                }
                if bar_resp.drag_stopped() && dur > 0.0 && self.seek_drag_secs.is_some() {
                    if let Some(target) = self.seek_drag_secs.take() {
                        self.pending_start_secs = None;
                        if let Some(tracker) = self.watch_tracker.as_mut() {
                            tracker.user_moved(Instant::now());
                        }
                        if let Err(e) = self.player.seek(target.clamp(0.0, dur)) {
                            self.player_error = Some(e);
                        }
                    }
                } else if bar_resp.drag_stopped() {
                    self.seek_drag_secs = None;
                }
                let bar_active = bar_resp.hovered() || bar_resp.dragged();
                let _ = bar_resp.on_hover_cursor(CursorIcon::PointingHand);

                let progress = if dur > 0.0 {
                    (pos / dur).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };
                paint_seek_bar(ui.painter(), bar_rect, progress, bar_active);
                let remaining_label = if dur.is_finite() && dur > 0.0 {
                    let remaining = (dur - pos).max(0.0);
                    format!("-{}", format_time(remaining))
                } else {
                    "--:--".to_string()
                };
                paint_steady_time(
                    ui.painter(),
                    Pos2::new(outer.right() - theme::PLAYER_TIME_RIGHT, bar_rect.center().y),
                    &remaining_label,
                    theme::TEXT_PRIMARY,
                );

                // Bottom control row
                let ctrl_rect = Rect::from_min_max(
                    Pos2::new(
                        outer.left() + theme::PLAYER_CTRL_INSET_X,
                        outer.bottom()
                            - theme::PLAYER_CTRL_INSET_BOTTOM
                            - theme::PLAYER_CTRL_H,
                    ),
                    Pos2::new(
                        outer.right() - theme::PLAYER_CTRL_INSET_X,
                        outer.bottom() - theme::PLAYER_CTRL_INSET_BOTTOM,
                    ),
                );
                let mut row_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("player_ctrl_row")
                        .max_rect(ctrl_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                row_ui.spacing_mut().item_spacing.x = 0.0;

                let is_playing = status.state == PlaybackState::Playing;
                let pp_icon = if is_playing { Icon::Pause } else { Icon::Play };
                if overlay_icon_button(&mut row_ui, pp_icon).clicked() {
                    let res = if is_playing {
                        self.player.pause()
                    } else {
                        if status.state == PlaybackState::Ended {
                            self.pending_start_secs = None;
                            if let Some(tracker) = self.watch_tracker.as_mut() {
                                tracker.user_moved(Instant::now());
                            }
                            let _ = self.player.seek(0.0);
                        }
                        self.player.play()
                    };
                    if let Err(e) = res {
                        self.player_error = Some(e);
                    }
                }
                row_ui.add_space(theme::PLAYER_CTRL_GAP);
                if overlay_button(&mut row_ui, "-10s", false, false).clicked() {
                    seek_delta = Some(-10.0);
                }
                if overlay_button(&mut row_ui, "+10s", false, false).clicked() {
                    seek_delta = Some(10.0);
                }
                row_ui.add_space(theme::PLAYER_GROUP_GAP);
                let vol_icon = if self.muted || self.volume <= 0.1 {
                    Icon::VolumeMuted
                } else {
                    Icon::Volume
                };
                if overlay_icon_button(&mut row_ui, vol_icon).clicked() {
                    self.muted = !self.muted;
                    if !self.muted && self.volume <= 0.1 {
                        self.volume = 80.0;
                        self.player.set_volume(self.volume as f64);
                    }
                    self.player.set_muted(self.muted);
                }
                row_ui.add_space(theme::PLAYER_VOLUME_GAP);
                let slider_x = row_ui.cursor().left();
                let slider_rect = Rect::from_center_size(
                    Pos2::new(
                        slider_x + theme::PLAYER_SLIDER_W * 0.5,
                        ctrl_rect.center().y,
                    ),
                    Vec2::new(theme::PLAYER_SLIDER_W, theme::SLIDER_HEIGHT),
                );
                let mut slider_ui = row_ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("player_volume_slider")
                        .max_rect(slider_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                if slider(
                    &mut slider_ui,
                    &mut self.volume,
                    0.0..=100.0,
                    theme::PLAYER_SLIDER_W,
                    false,
                )
                .changed()
                {
                    self.muted = self.volume <= 0.1;
                    self.player.set_volume(self.volume as f64);
                    self.player.set_muted(self.muted);
                }
                row_ui.advance_cursor_after_rect(slider_rect);
                let left_end = row_ui.cursor().left() + theme::PLAYER_TITLE_GAP;

                let right_area = Rect::from_min_max(
                    Pos2::new(row_ui.cursor().left(), ctrl_rect.top()),
                    ctrl_rect.right_bottom(),
                );
                let mut right_ui = row_ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("player_ctrl_right")
                        .max_rect(right_area)
                        .layout(Layout::right_to_left(Align::Center)),
                );
                right_ui.spacing_mut().item_spacing.x = 0.0;
                if overlay_icon_button(&mut right_ui, Icon::Fullscreen).clicked() {
                    toggle_fullscreen = true;
                }
                right_ui.add_space(theme::PLAYER_GROUP_GAP);
                if !self.streams.is_empty() {
                    if overlay_button(
                        &mut right_ui,
                        "Versioni",
                        true,
                        self.show_versions_modal,
                    )
                    .clicked()
                    {
                        self.show_versions_modal = !self.show_versions_modal;
                    }
                    right_ui.add_space(theme::PLAYER_GROUP_GAP);
                }

                let sub_tracks = self.player.sub_tracks();
                let active_sub_label = sub_tracks
                    .iter()
                    .find(|t| t.selected)
                    .map(|t| truncate_text(&t.label, 12))
                    .unwrap_or_else(|| truncate_text(&self.selected_sub, 12));
                let mut pick_sub: Option<i64> = None;
                let (sub_options, sub_selected) = if sub_tracks.is_empty() {
                    let selected = SUB_LANG_OPTIONS
                        .iter()
                        .position(|l| *l == self.selected_sub);
                    (SUB_LANG_OPTIONS.to_vec(), selected)
                } else {
                    let none_sel = !sub_tracks.iter().any(|t| t.selected);
                    let mut opts: Vec<&str> = Vec::with_capacity(sub_tracks.len() + 1);
                    opts.push("Nessuno");
                    for t in &sub_tracks {
                        opts.push(&t.label);
                    }
                    let selected = if none_sel {
                        Some(0)
                    } else {
                        sub_tracks
                            .iter()
                            .position(|t| t.selected)
                            .map(|i| i + 1)
                    };
                    (opts, selected)
                };
                let sub_resp = overlay_select(
                    &mut right_ui,
                    "player_sub_lang",
                    &format!("Sub: {active_sub_label}"),
                    &sub_options,
                    sub_selected,
                );
                if let Some(idx) = sub_resp.picked {
                    if sub_tracks.is_empty() {
                        let lang = SUB_LANG_OPTIONS[idx];
                        self.selected_sub = lang.to_string();
                        if lang == "Nessuno" {
                            pick_sub = Some(0);
                        }
                    } else if idx == 0 {
                        pick_sub = Some(0);
                        self.selected_sub = "Nessuno".to_string();
                    } else {
                        let t = &sub_tracks[idx - 1];
                        pick_sub = Some(t.id);
                        self.selected_sub = t.label.clone();
                    }
                }
                if let Some(id) = pick_sub {
                    self.player.set_sub_track(id);
                }

                right_ui.add_space(theme::PLAYER_GROUP_GAP);
                let audio_tracks = self.player.audio_tracks();
                let active_audio_label = audio_tracks
                    .iter()
                    .find(|t| t.selected)
                    .map(|t| truncate_text(&t.label, 12))
                    .unwrap_or_else(|| truncate_text(&self.selected_audio, 12));
                let mut pick_audio: Option<i64> = None;
                let (audio_options, audio_selected) = if audio_tracks.is_empty() {
                    let selected = AUDIO_LANG_OPTIONS
                        .iter()
                        .position(|l| *l == self.selected_audio);
                    (AUDIO_LANG_OPTIONS.to_vec(), selected)
                } else {
                    let opts: Vec<&str> = audio_tracks.iter().map(|t| t.label.as_str()).collect();
                    let selected = audio_tracks.iter().position(|t| t.selected);
                    (opts, selected)
                };
                let audio_resp = overlay_select(
                    &mut right_ui,
                    "player_audio_lang",
                    &format!("Audio: {active_audio_label}"),
                    &audio_options,
                    audio_selected,
                );
                if let Some(idx) = audio_resp.picked {
                    if audio_tracks.is_empty() {
                        self.selected_audio = AUDIO_LANG_OPTIONS[idx].to_string();
                    } else {
                        let t = &audio_tracks[idx];
                        pick_audio = Some(t.id);
                        self.selected_audio = t.label.clone();
                    }
                }
                if let Some(id) = pick_audio {
                    self.player.set_audio_track(id);
                }
                let right_start = audio_resp.response.rect.left();

                let title_right = (right_start - theme::PLAYER_TITLE_GAP).max(left_end);
                let max_title_px = (title_right - left_end).max(0.0);
                if let Some(ref title) = self.active_stream_title {
                    if max_title_px >= theme::PLAYER_TITLE_MIN_W {
                        let title_rect = Rect::from_min_max(
                            Pos2::new(left_end, ctrl_rect.top()),
                            Pos2::new(title_right, ctrl_rect.bottom()),
                        );
                        let mut title_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .id_salt("player_title")
                                .max_rect(title_rect)
                                .layout(Layout::left_to_right(Align::Center)),
                        );
                        title_ui.set_max_width(max_title_px);
                        title_ui.set_clip_rect(title_rect);
                        let max_chars =
                            (max_title_px / 7.5).floor().clamp(8.0, 44.0) as usize;
                        title_ui.add(
                            egui::Label::new(
                                RichText::new(truncate_text(title, max_chars))
                                    .font(FontId::new(
                                        theme::FONT_META,
                                        theme::semi_family(ui.ctx()),
                                    ))
                                    .color(theme::TEXT_PRIMARY),
                            )
                            .truncate(),
                        );
                    }
                }
                }
            });

        if trigger_install_mpv {
            self.install_libmpv_async(ctx);
        }
        if toggle_fullscreen {
            self.is_fullscreen = !self.is_fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.is_fullscreen));
        }
        if let Some(delta) = seek_delta {
            let base = if let Some(p) = self.pending_start_secs {
                p
            } else {
                let position = if status.position_secs.is_finite() {
                    status.position_secs.max(0.0)
                } else {
                    0.0
                };
                self.watch_tracker
                    .as_ref()
                    .map(|t| t.point(position))
                    .unwrap_or(position)
            };
            let duration_known =
                status.duration_secs.is_finite() && status.duration_secs > 0.0;
            let target = if duration_known {
                (base + delta).clamp(0.0, status.duration_secs)
            } else {
                (base + delta).max(0.0)
            };
            if self.pending_start_secs.is_some() && !duration_known {
                self.pending_start_secs = Some(target);
            } else {
                self.pending_start_secs = None;
                if let Some(tracker) = self.watch_tracker.as_mut() {
                    tracker.user_moved(Instant::now());
                }
                let _ = self.player.seek(target);
            }
        }

        if exit_player {
            self.leave_player(status, ctx);
        }
    }

    fn leave_player(&mut self, status: &PlayerStatus, ctx: &egui::Context) {
        self.close_playback_and_report(status, true, Some(ctx));
        if self.is_fullscreen {
            self.is_fullscreen = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        self.start_timing.player_left(Instant::now());
        self.player.stop();
        self.video_texture = None;
        self.seek_drag_secs = None;
        self.active_stream_url = None;
        self.active_stream_title = None;
        self.video_frames_received = 0;
        self.player_error = None;
        self.show_versions_modal = false;
        self.view = View::Browse;
    }

    fn close_playback_and_report(
        &mut self,
        status: &PlayerStatus,
        refresh_resume_row: bool,
        ctx: Option<&egui::Context>,
    ) {
        let watch_use = self.watch_use.take();
        let pending = self.pending_start_secs.take();
        self.pending_start_secs = None;
        let mut tracker = self.watch_tracker.take();
        self.play_reports = None;
        let Some(item_id) = self.active_playback_item_id.take() else {
            return;
        };
        if let Some(tracker) = tracker.as_mut() {
            tracker.observe(status.position_secs);
        }
        let position = pending
            .or_else(|| tracker.as_ref().map(|t| t.point(status.position_secs)))
            .unwrap_or(status.position_secs);
        let finished = is_finished(status);
        if finished {
            self.resume_positions.remove(&item_id);
        } else if position.is_finite() && position >= 1.0 {
            self.resume_positions.insert(item_id.clone(), position);
        }
        if finished || (position.is_finite() && position >= 1.0) {
            self.note_reached(&item_id, finished);
        }
        let mut keep = Vec::new();
        for rx in self.stop_reports.drain(..) {
            match rx.try_recv() {
                Ok(()) | Err(mpsc::TryRecvError::Disconnected) => {}
                Err(mpsc::TryRecvError::Empty) => keep.push(rx),
            }
        }
        self.stop_reports = keep;
        let watch_target = self.watch_target();
        if let Some((store, profile)) = watch_target.as_ref() {
            if finished {
                store.remove(profile, &item_id);
            } else {
                if position.is_finite() && position >= 1.0 {
                    store.note_sent(profile, &item_id, position);
                }
                store.record(profile, &item_id, position, status.duration_secs);
            }
        }
        let Some(client) = self.client.as_ref().map(Arc::clone) else {
            return;
        };
        let duration = status.duration_secs;
        let gen = self.generation;
        let profile_id = self.active_profile_id.clone();
        let tx = self.tx.clone();
        let ctx = ctx.cloned();
        let (done_tx, done_rx) = mpsc::channel::<()>();
        self.stop_reports.push(done_rx);
        let previous = self.report_lane.take();
        let (lane_tx, lane_rx) = mpsc::channel::<bool>();
        self.report_lane = Some(lane_rx);
        thread::spawn(move || {
            // The stop waits for the open report: a shared lock would not keep the order.
            if let Some(previous) = previous {
                let _ = previous.recv();
            }
            if let Some((store, profile)) = watch_target.as_ref() {
                store.wait_not_sending(profile, &item_id, Duration::from_secs(20));
            }
            let res = client.report_playback_stopped(&item_id, position, duration);
            let _ = lane_tx.send(res.is_ok());
            if let Some((store, profile)) = watch_target.as_ref() {
                if res.is_ok() && position.is_finite() && position >= 1.0 && !finished {
                    store.confirm_stopped(profile, &item_id, position);
                }
                store.flush(Duration::from_secs(2));
            }
            drop(watch_use);
            let _ = done_tx.send(());
            if refresh_resume_row && res.is_ok() {
                load_resume(&client, watch_target.as_ref(), profile_id.as_deref(), |res| {
                    let _ = tx.send(WorkerMsg::ResumeLoaded {
                        gen,
                        profile_id: profile_id.clone(),
                        res,
                    });
                    if let Some(ctx) = ctx.as_ref() {
                        ctx.request_repaint();
                    }
                });
            }
        });
    }

    fn render_notice(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        if matches!(self.notice, Some((_, until)) if now >= until) {
            self.notice = None;
        }
        if matches!(self.info_notice, Some((_, until)) if now >= until) {
            self.info_notice = None;
        }
        // The failed-action notice wins over the neutral one.
        if let Some((text, until)) = &self.notice {
            let closed = show_notice(ctx, NoticeKind::Error, text, *until);
            if closed {
                self.notice = None;
            }
        } else if let Some((text, until)) = &self.info_notice {
            let closed = show_notice(ctx, NoticeKind::Info, text, *until);
            if closed {
                self.info_notice = None;
            }
        }
    }

    fn run_pending_item_action(&mut self, ctx: &egui::Context) {
        let pending_action = ctx.data_mut(|d| {
            let id = egui::Id::new("pending_item_action");
            let val = d.get_temp::<(String, ItemAction)>(id);
            if val.is_some() {
                d.remove::<(String, ItemAction)>(id);
            }
            val
        });
        if let Some((item_id, action)) = pending_action {
            if matches!(action, ItemAction::RemoveResume) {
                // Only hide the card: a refusal brings it back in place with its progress.
                self.resume_removing
                    .insert((self.active_profile_id.clone(), item_id.clone()));
            }
            let pid = self.active_profile_id.clone();
            if let Some(ref client) = self.client {
                let c = Arc::clone(client);
                let tx = self.tx.clone();
                let ctx = ctx.clone();
                thread::spawn(move || {
                    let res = match &action {
                        ItemAction::Favorite(v) => {
                            c.set_favorite(pid.as_deref(), &item_id, *v)
                        }
                        ItemAction::Played(v) => c.set_played(pid.as_deref(), &item_id, *v),
                        ItemAction::Like(v) => {
                            c.set_rating_likes(pid.as_deref(), &item_id, *v)
                        }
                        ItemAction::RemoveResume => {
                            c.remove_from_continue_watching(pid.as_deref(), &item_id)
                        }
                    };
                    let _ = tx.send(WorkerMsg::ItemActionDone {
                        profile_id: pid,
                        item_id,
                        action,
                        res,
                    });
                    ctx.request_repaint();
                });
            } else {
                let _ = self.tx.send(WorkerMsg::ItemActionDone {
                    profile_id: pid,
                    item_id,
                    action,
                    res: Err("L'app non è collegata al server.".into()),
                });
                ctx.request_repaint();
            }
        }
    }

    fn sync_item_menu_marks(&mut self, ctx: &egui::Context) {
        let open = ctx.data_mut(|d| {
            let id = egui::Id::new("item_menu_open");
            let val = d.get_temp::<String>(id);
            if val.is_some() {
                d.remove::<String>(id);
            }
            val
        });
        let Some(item_id) = open else {
            self.item_menu_open = None;
            self.item_menu_published = None;
            ctx.data_mut(|d| {
                d.remove::<ItemMenuState>(egui::Id::new("item_menu_state"));
            });
            return;
        };
        let key = (self.active_profile_id.clone(), item_id.clone());
        if self.item_menu_open.as_deref() != Some(item_id.as_str()) {
            self.item_menu_open = Some(item_id.clone());
            if let Some(ref client) = self.client {
                let c = Arc::clone(client);
                let tx = self.tx.clone();
                let ctx_c = ctx.clone();
                let gen = self.generation;
                let pid = self.active_profile_id.clone();
                let asked_id = item_id.clone();
                let asked_actions =
                    self.item_action_seq.get(&key).copied().unwrap_or(0);
                thread::spawn(move || {
                    let res = c.fetch_item_marks(pid.as_deref(), &asked_id);
                    let _ = tx.send(WorkerMsg::ItemMarksLoaded {
                        gen,
                        profile_id: pid,
                        item_id: asked_id,
                        asked_actions,
                        res,
                    });
                    ctx_c.request_repaint();
                });
            }
        }
        let marks = self.item_marks.get(&key).copied().unwrap_or_default();
        let state = ItemMenuState {
            item_id: item_id.clone(),
            favorite: marks.favorite,
            voted: marks.voted,
            in_continue: self.resume_items.iter().any(|it| it.id == item_id),
        };
        if self.item_menu_published.as_ref() != Some(&state) {
            ctx.data_mut(|d| {
                d.insert_temp(egui::Id::new("item_menu_state"), state.clone());
            });
            self.item_menu_published = Some(state);
            ctx.request_repaint();
        }
    }

    fn finish_item_action(
        &mut self,
        profile_id: Option<String>,
        item_id: String,
        action: ItemAction,
        res: Result<(), String>,
    ) {
        if matches!(action, ItemAction::RemoveResume) {
            self.resume_removing
                .remove(&(profile_id.clone(), item_id.clone()));
        }
        match res {
            Ok(()) => {
                let key = (profile_id.clone(), item_id.clone());
                match &action {
                    ItemAction::Favorite(v) => {
                        if let Some(marks) = self.item_marks.get_mut(&key) {
                            marks.favorite = *v;
                        }
                    }
                    ItemAction::Like(v) => {
                        if let Some(marks) = self.item_marks.get_mut(&key) {
                            marks.voted = v.is_some();
                        }
                    }
                    _ => {}
                }
                *self.item_action_seq.entry(key).or_insert(0) += 1;
                if matches!(action, ItemAction::RemoveResume)
                    || matches!(action, ItemAction::Played(_))
                {
                    if let (Some(store), Some(pid)) =
                        (self.watch_store.as_ref(), profile_id.as_deref())
                    {
                        store.remove(pid, &item_id);
                    }
                }
                if matches!(action, ItemAction::RemoveResume)
                    && profile_id == self.active_profile_id
                {
                    self.resume_positions.remove(&item_id);
                    self.resume_items.retain(|it| it.id != item_id);
                    if let Some(held) = self.held_resume.as_mut() {
                        held.retain(|it| it.id != item_id);
                    }
                    self.resume_dirty = true;
                    if let Some(it) = self.items_by_id.get_mut(&item_id) {
                        it.progress_percent = None;
                    }
                }
                if matches!(action, ItemAction::Played(_))
                    && profile_id == self.active_profile_id
                {
                    self.resume_positions.remove(&item_id);
                }
                if profile_id == self.active_profile_id {
                    self.apply_reached_item_action(&item_id, &action);
                }
            }
            Err(e) => {
                let name = self.items_by_id.get(&item_id).map(|it| it.name.as_str());
                let text = format!("{} {e}", failed_action_text(&action, name));
                self.notice = Some((text, Instant::now() + NOTICE_DURATION));
            }
        }
    }

    fn start_screen_picture(&mut self, item_id: &str) -> Option<TextureHandle> {
        let item = self.items_by_id.get(item_id)?.clone();
        want_wide_picture(&mut self.images, &item)
    }

    fn hero_key(&self) -> Option<(String, String)> {
        self.hero_item().map(|it| (it.id, it.name))
    }

    fn hero_key_with_row(&self, id: &str, items: &[CatalogItem]) -> Option<(String, String)> {
        let manifest = self.manifest.as_ref()?;
        manifest.catalogs.iter().find_map(|cat| {
            let item = if cat.id == id {
                items.first()
            } else {
                self.catalog_rows.get(&cat.id).and_then(|row| row.first())
            };
            item.map(|it| (it.id.clone(), it.name.clone()))
        })
    }

    fn hero_key_in_manifest(&self, manifest: &Manifest) -> Option<(String, String)> {
        manifest.catalogs.iter().find_map(|cat| {
            self.catalog_rows
                .get(&cat.id)
                .and_then(|row| row.first())
                .map(|it| (it.id.clone(), it.name.clone()))
        })
    }

    fn block_index(&self, block: &HomeBlock) -> Option<usize> {
        self.home_blocks.iter().position(|b| &b.block == block)
    }

    fn block_is_below(&self, hovered: &HomeBlock, block: &HomeBlock) -> bool {
        match (self.block_index(hovered), self.block_index(block)) {
            (Some(h), Some(b)) => h > b,
            _ => false,
        }
    }

    fn block_height(&self, block: &HomeBlock) -> Option<f32> {
        self.home_blocks
            .iter()
            .find(|b| &b.block == block)
            .map(|b| b.height)
    }

    fn row_change_waits(
        &self,
        id: &str,
        items: &[CatalogItem],
        hover: Option<&HomeBlock>,
    ) -> bool {
        if self
            .catalog_modal
            .as_ref()
            .is_some_and(|(shown, _)| shown == id)
        {
            return true;
        }
        let Some(hover) = hover else {
            return false;
        };
        if hover == &HomeBlock::Row(id.to_string()) {
            return true;
        }
        if hover == &HomeBlock::Banner && self.hero_key_with_row(id, items) != self.hero_key() {
            return true;
        }
        if items.is_empty() {
            let row = HomeBlock::Row(id.to_string());
            if self.block_is_below(hover, &row) {
                let lost = self.block_height(&row).unwrap_or(0.0);
                if self.home_scroll + 0.5 < lost {
                    return true;
                }
            }
        }
        false
    }

    fn resume_change_waits(&self, items: &[CatalogItem], hover: Option<&HomeBlock>) -> bool {
        if hover == Some(&HomeBlock::Resume) {
            return true;
        }
        if items.is_empty() {
            if let Some(hover) = hover {
                if matches!(hover, HomeBlock::Row(_))
                    && self.block_is_below(hover, &HomeBlock::Resume)
                {
                    let lost = self.block_height(&HomeBlock::Resume).unwrap_or(0.0);
                    if self.home_scroll + 0.5 < lost {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn predicted_row_height(&self, id: &str, screen: Vec2) -> f32 {
        if let Some(height) = self.block_height(&HomeBlock::Row(id.to_string())) {
            return height;
        }
        match self.catalog_rows.get(id) {
            Some(items) if items.is_empty() => 0.0,
            Some(_) => catalog_row_h(screen) + theme::SECTION_GAP,
            None => catalog_row_h(screen) + theme::SECTION_GAP,
        }
    }

    fn predicted_top_in_manifest(
        &self,
        manifest: &Manifest,
        hover: &HomeBlock,
        screen: Vec2,
    ) -> Option<f32> {
        let HomeBlock::Row(id) = hover else {
            return self.home_hover_top;
        };
        let banner_h = if self.hero_key_in_manifest(manifest).is_some() {
            self.block_height(&HomeBlock::Banner).unwrap_or(0.0)
        } else {
            0.0
        };
        let resume_h = self.block_height(&HomeBlock::Resume).unwrap_or(0.0);
        let mut top = banner_h + resume_h;
        for cat in &manifest.catalogs {
            if &cat.id == id {
                return Some(top);
            }
            top += self.predicted_row_height(&cat.id, screen);
        }
        None
    }

    fn manifest_change_waits(
        &self,
        manifest: &Manifest,
        hover: Option<&HomeBlock>,
        screen: Vec2,
    ) -> bool {
        let Some(hover) = hover else {
            return false;
        };
        let new_ids: HashSet<&str> = manifest.catalogs.iter().map(|c| c.id.as_str()).collect();
        if let HomeBlock::Row(id) = hover {
            if !new_ids.contains(id.as_str()) {
                return true;
            }
        }
        if hover == &HomeBlock::Banner
            && self.hero_key_in_manifest(manifest) != self.hero_key()
        {
            return true;
        }
        if matches!(hover, HomeBlock::Row(_)) {
            if let (Some(old_top), Some(new_top)) = (
                self.home_hover_top,
                self.predicted_top_in_manifest(manifest, hover, screen),
            ) {
                if old_top - new_top > self.home_scroll + 0.5 {
                    return true;
                }
            }
        }
        false
    }

    fn home_hover_now(&self, ctx: &egui::Context) -> Option<HomeBlock> {
        let pos = ctx.pointer_hover_pos()?;
        if self.home_hover_pos == Some(pos) {
            return self.home_hover.clone();
        }
        let clip = self.home_clip?;
        if !clip.contains(pos) {
            return None;
        }
        if let (Some(page), Some(under)) = (self.home_layer, ctx.layer_id_at(pos)) {
            if under != page {
                return None;
            }
        }
        let rel_y = pos.y - self.home_content_top;
        self.home_blocks
            .iter()
            .find(|b| b.height > 0.0 && rel_y >= b.top && rel_y < b.top + b.height)
            .map(|b| b.block.clone())
    }

    fn profile_tile_under_pointer(&self, ctx: &egui::Context) -> bool {
        let Some(pos) = ctx.pointer_hover_pos() else {
            return false;
        };
        if self.profile_hover_pos == Some(pos) {
            return self.profile_tile_hover;
        }
        let Some(clip) = self.profile_clip else {
            return false;
        };
        if !clip.contains(pos) {
            return false;
        }
        if let (Some(page), Some(under)) = (self.profile_layer, ctx.layer_id_at(pos)) {
            if under != page {
                return false;
            }
        }
        self.profile_tiles.iter().any(|r| r.contains(pos))
    }

    fn apply_manifest(&mut self, manifest: Manifest, drop_gone: bool, dirty: bool) {
        if drop_gone {
            let valid: HashSet<String> =
                manifest.catalogs.iter().map(|c| c.id.clone()).collect();
            let gone: Vec<String> = self
                .catalog_rows
                .keys()
                .filter(|id| !valid.contains(*id))
                .cloned()
                .collect();
            for id in &gone {
                self.saved_rows.remove(id);
                self.catalog_rows.remove(id);
                self.held_rows.remove(id);
            }
            if dirty {
                self.catalogs_dirty = true;
            }
            if !gone.is_empty() && self.nav == NavFilter::Home {
                let mut page_titles = PageTitles::default();
                for cat in &manifest.catalogs {
                    if let Some(items) = self.catalog_rows.get(&cat.id) {
                        page_titles.add(items);
                    }
                }
                self.page_titles = page_titles;
            }
        }
        self.manifest_from_disk = false;
        self.manifest = Some(manifest);
    }

    fn apply_profiles_list(&mut self, profiles: Vec<Profile>) {
        self.profiles_from_disk = false;
        let had_no_profile = self.active_profile_id.is_none();
        if self.active_profile_id.is_none() {
            self.active_profile_id = profiles.first().map(|p| p.id.clone());
        }
        if had_no_profile && self.active_profile_id.is_some() {
            self.open_title_index();
        }
        self.profiles = profiles;
        if self.mode != AppMode::SmokeTest
            && !self.profile_picked
            && !self.profiles.is_empty()
        {
            self.view = View::Profiles;
        }
    }

    fn resolve_pending_profile_choice(&mut self, ctx: &egui::Context) {
        if let Some(id) = self.pending_profile_choice.take() {
            if let Some(p) = self.profiles.iter().find(|p| p.id == id).cloned() {
                self.reload_for_profile(p, ctx);
            }
        }
    }

    fn apply_held(&mut self, ctx: &egui::Context) {
        let hover = self.home_hover_now(ctx);
        if let Some(manifest) = self.held_manifest.take() {
            if self.manifest_change_waits(&manifest, hover.as_ref(), ctx.screen_rect().size()) {
                self.held_manifest = Some(manifest);
            } else {
                self.apply_manifest(manifest, true, false);
            }
        }
        let row_ids: Vec<String> = self.held_rows.keys().cloned().collect();
        for id in row_ids {
            let Some(items) = self.held_rows.get(&id).cloned() else {
                continue;
            };
            if !self.catalog_rows.contains_key(&id) {
                self.held_rows.remove(&id);
                continue;
            }
            if self.row_change_waits(&id, &items, hover.as_ref()) {
                continue;
            }
            self.held_rows.remove(&id);
            self.catalog_rows.insert(id, items);
        }
        if let Some(items) = self.held_resume.take() {
            if self.resume_change_waits(&items, hover.as_ref()) {
                self.held_resume = Some(items);
            } else {
                self.resume_items = items;
                self.resume_from_disk = false;
            }
        }
        if let Some(profiles) = self.held_profiles.take() {
            let wait = self.pending_profile_choice.is_none()
                && (self.show_profile_menu || self.profile_tile_under_pointer(ctx));
            if wait {
                self.held_profiles = Some(profiles);
            } else {
                self.apply_profiles_list(profiles);
                self.resolve_pending_profile_choice(ctx);
            }
        }
    }

    fn held_any(&self) -> bool {
        !self.held_rows.is_empty()
            || self.held_resume.is_some()
            || self.held_manifest.is_some()
            || self.held_profiles.is_some()
    }

    fn clear_home_hover(&mut self) {
        self.home_hover = None;
        self.home_hover_top = None;
        self.home_hover_pos = None;
        self.home_blocks.clear();
        self.home_clip = None;
        self.home_content_top = 0.0;
        self.home_layer = None;
        self.home_frame_size = None;
    }

    fn clear_profile_hover(&mut self) {
        self.profile_tile_hover = false;
        self.profile_hover_pos = None;
        self.profile_tiles.clear();
        self.profile_clip = None;
        self.profile_layer = None;
    }

    fn held_ready_exists(&self, ctx: &egui::Context) -> bool {
        let hover = self.home_hover_now(ctx);
        if let Some(manifest) = self.held_manifest.as_ref() {
            if !self.manifest_change_waits(manifest, hover.as_ref(), ctx.screen_rect().size()) {
                return true;
            }
        }
        for (id, items) in &self.held_rows {
            if self.catalog_rows.contains_key(id)
                && !self.row_change_waits(id, items, hover.as_ref())
            {
                return true;
            }
        }
        if let Some(items) = self.held_resume.as_ref() {
            if !self.resume_change_waits(items, hover.as_ref()) {
                return true;
            }
        }
        if self.held_profiles.is_some() {
            let wait = self.pending_profile_choice.is_none()
                && (self.show_profile_menu || self.profile_tile_under_pointer(ctx));
            if !wait {
                return true;
            }
        }
        false
    }

    fn draw_frame(&mut self, ctx: &egui::Context) {
        self.process_messages(ctx);
        self.apply_held(ctx);
        if let Some(at) = self.server_retry_at {
            let now = Instant::now();
            if now >= at {
                self.server_retry_at = None;
                self.ask_server(ctx);
            } else {
                ctx.request_repaint_after(at - now);
            }
        }
        self.save_title_index_if_idle(ctx);
        let status = self.poll_player(ctx);
        if self.mode == AppMode::SmokeTest {
            self.step_smoke(&status, ctx);
        }

        if let Some(ss) = self.start_screen.as_ref() {
            let stale = if ss.opened {
                self.view != View::Player
            } else {
                self.view != View::Browse
            };
            if stale {
                self.start_screen = None;
            }
        }
        if self.start_screen.is_some() {
            let frame_shown = self.video_frames_received > 0 || self.player.frame_shown();
            let has_error = self.player_error.is_some();
            if let Some(ss) = self.start_screen.as_mut() {
                if ss.is_over(&status, has_error, frame_shown) {
                    self.start_screen = None;
                }
            }
        }

        let had_start_screen = self.start_screen.is_some();
        if had_start_screen {
            self.clear_home_hover();
            self.clear_profile_hover();
            let (item_id, title, opened) = {
                let ss = self.start_screen.as_ref().unwrap();
                (ss.item_id.clone(), ss.title.clone(), ss.opened)
            };
            let picture = self.start_screen_picture(&item_id);
            let mut annulla_clicked = false;
            {
                let player = &mut self.player;
                egui::CentralPanel::default()
                    .frame(egui::Frame::none().fill(theme::VIDEO_BG))
                    .show(ctx, |ui| {
                        let outer = ui.max_rect();
                        if opened {
                            if let Some(cb) = player.gl_paint_callback(outer) {
                                ui.painter().add(cb);
                            }
                        }
                        annulla_clicked =
                            crate::start_screen::draw(ui, &title, picture.as_ref());
                    });
            }
            let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            if annulla_clicked || esc {
                if opened {
                    let start_secs = self
                        .start_screen
                        .as_ref()
                        .and_then(|s| s.start_secs)
                        .unwrap_or(0.0);
                    self.pending_start_secs = Some(start_secs);
                    self.start_screen = None;
                    self.leave_player(&status, ctx);
                } else {
                    self.start_screen = None;
                    self.show_versions_modal = false;
                }
            }
        } else {
            if self.view == View::Player {
                self.clear_home_hover();
                self.clear_profile_hover();
                self.render_player(ctx, &status);
            } else {
                self.render_top_bar(ctx);
                let current_view = self.view.clone();
                egui::CentralPanel::default()
                    .frame(egui::Frame::none().fill(theme::BG))
                    .show(ctx, |ui| match current_view {
                        View::Login => {
                            self.clear_home_hover();
                            self.clear_profile_hover();
                            self.render_login(ui, ctx)
                        }
                        View::Profiles => {
                            self.clear_home_hover();
                            self.render_profiles(ui, ctx)
                        }
                        View::Browse => {
                            self.clear_profile_hover();
                            self.render_browse(ui, ctx)
                        }
                        View::Player => {}
                    });
            }

            self.render_catalog_modal(ctx);
            self.render_detail_modal(ctx);
            // The versions window sits on a higher layer and can open by itself, so it waits until settings close.
            if !self.show_settings_modal {
                self.render_versions_modal(ctx);
            }
            self.render_settings_modal(ctx);

            // A resume-card click can create the start screen during this frame:
            // paint it now on a foreground layer (an Area is invisible on its first frame).
            if let Some((item_id, title, opened)) = self.start_screen.as_ref().map(|ss| {
                (ss.item_id.clone(), ss.title.clone(), ss.opened)
            }) {
                let picture = self.start_screen_picture(&item_id);
                let screen = ctx.screen_rect();
                let layer = egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::new("start_screen_layer"),
                );
                let mut ui = egui::Ui::new(
                    ctx.clone(),
                    layer,
                    egui::Id::new("start_screen_ui"),
                    egui::UiBuilder::new().max_rect(screen),
                );
                if opened {
                    if let Some(cb) = self.player.gl_paint_callback(screen) {
                        ui.painter().add(cb);
                    }
                }
                let _ = crate::start_screen::draw(&mut ui, &title, picture.as_ref());
            }
        }

        self.step_prepare(&status, ctx);
        self.render_notice(ctx);
        self.run_pending_item_action(ctx);
        self.sync_item_menu_marks(ctx);
        self.search_missing_pictures(ctx);
        self.load_wanted_images(ctx);
        if self.images.had_gap()
            && self.tmdb_key == TmdbKeyState::Missing
            && !self.tmdb_notice_shown
            && !self.home_from_disk
            && self.notice.is_none()
            && self.info_notice.is_none()
            && self.start_screen.is_none()
            && self.view != View::Player
            && !self.show_settings_modal
        {
            self.info_notice =
                Some((MISSING_NOTICE.to_string(), Instant::now() + Duration::from_secs(10)));
            self.tmdb_notice_shown = true;
            ctx.request_repaint();
        }
        if self.held_any() && self.held_ready_exists(ctx) {
            ctx.request_repaint();
        }
    }
}

impl eframe::App for StreamFastApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.apply_theme(ctx);

        if !self.startup_done {
            self.startup_done = true;
            self.player.request_gl();
            // Immediately upload any disk-cached profile avatars on frame 0
            for p in &self.profiles {
                if let Some(ref img) = p.avatar_rgba {
                    let tex = texture_from_rgba(ctx, &format!("avatar_{}", p.id), img);
                    self.profile_textures.insert(p.id.clone(), tex);
                }
            }
            if self.mode == AppMode::Normal {
                self.last_update_check = Instant::now();
                self.check_update_async(ctx);
                if self.auto_login_pending {
                    self.auto_login_pending = false;
                    self.connect(ctx);
                }
            } else if self.mode == AppMode::MockDemo && self.generation == 0 {
                self.connect(ctx);
            }
        } else if self.mode == AppMode::Normal
            && !self.update_in_progress
            && self.available_update.is_none()
        {
            let elapsed = self.last_update_check.elapsed();
            if elapsed >= UPDATE_CHECK_INTERVAL {
                self.last_update_check = Instant::now();
                self.check_update_async(ctx);
            } else {
                ctx.request_repaint_after(UPDATE_CHECK_INTERVAL.saturating_sub(elapsed));
            }
        }

        self.draw_frame(ctx);
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Some(handle) = self.catalogs_saver.take() {
            let _ = handle.join();
        }
        if self.catalogs_discard {
            self.catalogs_discard = false;
            if let Some(dir) = self.catalogs_dir.as_deref() {
                saved_home::clear_in(dir);
            }
            self.resume_dirty = false;
        }
        if self.resume_dirty {
            self.resume_dirty = false;
            if let Some(dir) = self.catalogs_dir.as_deref() {
                if let Some(profile) = self.active_profile_id.as_deref() {
                    let owner =
                        title_index::owner_key(&self.base_url, &self.uuid, profile);
                    let secrets = vec![self.password.clone()];
                    let items = self
                        .held_resume
                        .clone()
                        .unwrap_or_else(|| self.resume_items.clone());
                    saved_home::save_resume_in(dir, &owner, &items, &secrets);
                }
            }
        }
        if let Some(handle) = self.titles_saver.take() {
            let _ = handle.join();
        }
        if self.titles_discard {
            self.titles_discard = false;
            if let Some(dir) = self.catalogs_dir.as_deref() {
                title_index::clear_in(dir);
            }
        } else if self.title_index.is_dirty() {
            if let (Some(dir), Some(owner)) =
                (self.catalogs_dir.clone(), self.title_owner.clone())
            {
                let snapshot = self.title_index.snapshot();
                snapshot.save_in(&dir, &owner);
            }
        }
        if self.active_playback_item_id.is_some() {
            let status = self.player.status();
            self.close_playback_and_report(&status, false, None);
        }
        self.flush_reached_on_exit();
        self.flush_series_on_exit();
        if let Some(gl) = gl {
            self.player.destroy_gl(gl);
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        for rx in self.stop_reports.drain(..) {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            let _ = rx.recv_timeout(remaining);
        }
        if let Some(ref store) = self.watch_store {
            store.flush(Duration::from_secs(1));
        }
    }
}

// The versions window and the notice are both Order::Debug areas, and a newer area takes
// clicks, so the notice is moved to the top of that order before every frame to stay
// painted and clickable above the versions window.
fn show_notice(ctx: &egui::Context, kind: NoticeKind, text: &str, until: Instant) -> bool {
    let id = egui::Id::new("action_notice");
    let layer = egui::LayerId::new(egui::Order::Debug, id);
    ctx.move_to_top(layer);
    let max_w = (ctx.screen_rect().width() - 80.0).clamp(200.0, 680.0);
    // An Area is invisible on the frame that sizes it: the notice shows from the next one.
    let mut closed = false;
    egui::Area::new(id)
        .order(egui::Order::Debug)
        .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -24.0))
        .fade_in(false)
        .show(ctx, |ui| {
            ui.set_max_width(max_w);
            closed = notice(ui, kind, text, max_w).closed;
        });
    ctx.request_repaint_after(until.saturating_duration_since(Instant::now()));
    closed
}

/// How far below the view (in view heights) near posters reach on rows and grids.
pub(crate) const NEAR_AHEAD_VIEW: f32 = 1.5;
/// How far above the view (in view heights) the near rectangle reaches.
pub(crate) const NEAR_BEHIND_VIEW: f32 = 0.5;

/// The near rectangle around `clip`: `side` points sideways, `NEAR_BEHIND_VIEW` heights above
/// and `ahead` heights below.
pub(crate) fn near_rect_for(clip: Rect, side: f32, ahead: f32) -> Rect {
    Rect::from_min_max(
        Pos2::new(
            clip.min.x - side,
            clip.min.y - clip.height() * NEAR_BEHIND_VIEW,
        ),
        Pos2::new(
            clip.max.x + side,
            clip.max.y + clip.height() * ahead,
        ),
    )
}

pub(crate) fn near_rect(ui: &egui::Ui) -> Rect {
    let clip = ui.clip_rect();
    near_rect_for(clip, NEAR_CARDS_W, NEAR_BEHIND_VIEW)
}

fn should_show_top10(
    mode: &str,
    manual_ids: &[String],
    catalog_id: &str,
    catalog_name: &str,
) -> bool {
    if mode == "off" {
        return false;
    }
    if mode == "manual" {
        return manual_ids.iter().any(|id| id == catalog_id);
    }
    let lower = catalog_name.to_ascii_lowercase();
    lower.contains("tendenza") || lower.contains("trending") || lower.contains("top 10")
}

/// The wide picture for the start screen and the detail sheet: backdrop first, then the landscape
/// picture, then the poster only when neither can come.
fn want_wide_picture(images: &mut ImageShelf, item: &CatalogItem) -> Option<TextureHandle> {
    let id = item.id.as_str();
    images.want(
        ImageKind::Backdrop,
        id,
        item.backdrop.as_slice(),
        Priority::Featured,
    );
    if let Some(tex) = images.get(ImageKind::Backdrop, id) {
        return Some(tex.clone());
    }
    let instance_no_backdrop =
        images.instance_cannot_give(ImageKind::Backdrop, id, item.backdrop.as_slice());
    let landscape_loaded = images.get(ImageKind::Landscape, id).is_some();
    if landscape_loaded || instance_no_backdrop {
        images.want(
            ImageKind::Landscape,
            id,
            item.landscape.as_slice(),
            Priority::Featured,
        );
    }
    if let Some(tex) = images.get(ImageKind::Landscape, id) {
        return Some(tex.clone());
    }
    let instance_no_landscape =
        images.instance_cannot_give(ImageKind::Landscape, id, item.landscape.as_slice());
    if instance_no_backdrop && instance_no_landscape {
        images.note_missing(ImageKind::Backdrop, id, item.backdrop.as_slice());
    }
    if images.cannot_come(ImageKind::Backdrop, id, item.backdrop.as_slice())
        && instance_no_landscape
    {
        images.want(
            ImageKind::Poster,
            id,
            item.poster.as_slice(),
            Priority::Featured,
        );
        return images.get(ImageKind::Poster, id).cloned();
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ItemMenuState {
    item_id: String,
    favorite: bool,
    voted: bool,
    in_continue: bool,
}

pub(crate) fn show_item_menu(resp: &egui::Response, item: &CatalogItem, in_continue_row: bool) {
    let item_id_ctx = item.id.clone();
    resp.context_menu(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new("item_menu_open"), item.id.clone()));
        let state = ui
            .ctx()
            .data(|d| d.get_temp::<ItemMenuState>(egui::Id::new("item_menu_state")))
            .filter(|s| s.item_id == item.id)
            .unwrap_or(ItemMenuState {
                item_id: item.id.clone(),
                favorite: false,
                voted: false,
                in_continue: false,
            });
        let mut chosen: Option<ItemAction> = None;
        if menu_item(ui, "Aggiungi ai preferiti").clicked() {
            chosen = Some(ItemAction::Favorite(true));
        }
        menu_separator(ui);
        if menu_item(ui, "Mi piace").clicked() {
            chosen = Some(ItemAction::Like(Some(true)));
        }
        if menu_item(ui, "Non mi piace").clicked() {
            chosen = Some(ItemAction::Like(Some(false)));
        }
        menu_separator(ui);
        if menu_item(ui, "Segna come visto").clicked() {
            chosen = Some(ItemAction::Played(true));
        }
        if menu_item(ui, "Segna come non visto").clicked() {
            chosen = Some(ItemAction::Played(false));
        }
        let show_continue = in_continue_row || state.in_continue;
        let show_favorite = state.favorite;
        let show_vote = state.voted;
        if show_continue || show_favorite || show_vote {
            menu_separator(ui);
            if show_continue && menu_item(ui, "Rimuovi da Continua a guardare").clicked() {
                chosen = Some(ItemAction::RemoveResume);
            }
            if show_favorite && menu_item(ui, "Rimuovi dai preferiti").clicked() {
                chosen = Some(ItemAction::Favorite(false));
            }
            if show_vote && menu_item(ui, "Rimuovi voto").clicked() {
                chosen = Some(ItemAction::Like(None));
            }
        }
        if let Some(action) = chosen {
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    egui::Id::new("pending_item_action"),
                    (item_id_ctx.clone(), action),
                );
            });
            ui.close_menu();
        }
    });
}

#[derive(Clone, Debug)]
enum ItemAction {
    Favorite(bool),
    Played(bool),
    Like(Option<bool>),
    RemoveResume,
}

fn failed_action_text(action: &ItemAction, name: Option<&str>) -> String {
    let t = match name {
        Some(n) => format!("\"{n}\""),
        None => "il titolo".to_string(),
    };
    match action {
        ItemAction::Favorite(true) => format!("Impossibile aggiungere {t} ai preferiti."),
        ItemAction::Favorite(false) => format!("Impossibile rimuovere {t} dai preferiti."),
        ItemAction::Played(true) => format!("Impossibile segnare {t} come visto."),
        ItemAction::Played(false) => format!("Impossibile segnare {t} come non visto."),
        ItemAction::Like(Some(_)) => format!("Impossibile salvare il voto per {t}."),
        ItemAction::Like(None) => format!("Impossibile rimuovere il voto per {t}."),
        ItemAction::RemoveResume => {
            format!("Impossibile rimuovere {t} da Continua a guardare.")
        }
    }
}

fn find_last_version(streams: &[StreamVersion], last: &LastVersion) -> Option<usize> {
    if let Some(vid) = last.version_id.as_deref() {
        if let Some(i) = streams
            .iter()
            .position(|s| s.version_id.as_deref() == Some(vid))
        {
            return Some(i);
        }
    }
    let rel = last.release.as_deref()?;
    let rel_lower = rel.to_lowercase();
    streams.iter().position(|s| {
        s.release
            .as_deref()
            .map(|r| r.to_lowercase())
            .as_deref()
            == Some(rel_lower.as_str())
    })
}

fn start_index(
    streams: &[StreamVersion],
    last: Option<&LastVersion>,
    auto_play_first: bool,
    from_resume: bool,
) -> Option<usize> {
    if let Some(last) = last {
        let idx = find_last_version(streams, last)?;
        return if auto_play_first || from_resume {
            Some(idx)
        } else {
            None
        };
    }
    if auto_play_first && !streams.is_empty() {
        Some(0)
    } else {
        None
    }
}

fn select_similar_movies(
    current: &CatalogItem,
    items_by_id: &HashMap<String, CatalogItem>,
    limit: usize,
) -> Vec<CatalogItem> {
    let cur_genres: HashSet<String> = current
        .genres
        .iter()
        .map(|g| g.trim().to_ascii_lowercase())
        .filter(|g| !g.is_empty())
        .collect();
    let cur_is_series = is_series(&current.media_type);
    let mut candidates: Vec<(usize, CatalogItem)> = items_by_id
        .values()
        .filter(|it| it.id != current.id && is_series(&it.media_type) == cur_is_series)
        .map(|it| {
            let shared = it
                .genres
                .iter()
                .filter(|g| cur_genres.contains(&g.trim().to_ascii_lowercase()))
                .count();
            (shared, it.clone())
        })
        .collect();
    candidates.sort_by(|(sa, a), (sb, b)| {
        sb.cmp(sa)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
    });
    candidates.into_iter().take(limit).map(|(_, it)| it).collect()
}

fn audio_channel_label(ch: u32) -> &'static str {
    match ch {
        8 => "7.1",
        7 => "6.1",
        6 => "5.1",
        5 => "5.0",
        4 => "4.0",
        3 => "2.1",
        2 => "2.0",
        1 => "1.0",
        _ => "",
    }
}

fn stream_matches_filter(stream: &StreamVersion, filter_q: &str) -> bool {
    let q = filter_q.trim().to_ascii_lowercase();
    if q.is_empty() {
        return true;
    }
    let mut hay = String::with_capacity(256);
    hay.push_str(&stream.name);
    hay.push(' ');
    hay.push_str(&stream.title);
    if let Some(ref res) = stream.resolution {
        hay.push(' ');
        hay.push_str(res);
        if res == "2160p" {
            hay.push_str(" 4k uhd");
        }
    }
    if let Some(ref vc) = stream.video_codec {
        hay.push(' ');
        hay.push_str(video_codec_label(vc));
    }
    if let Some(ref ac) = stream.audio_codec {
        hay.push(' ');
        hay.push_str(match ac {
            AudioCodec::Eac3 => "eac3 e-ac-3 ddp dd+ dolby digital+",
            AudioCodec::Ac3 => "ac3 ac-3 dd dolby digital",
            AudioCodec::TrueHd => "truehd",
            AudioCodec::Dts => "dts",
            AudioCodec::Flac => "flac",
            AudioCodec::Opus => "opus",
            AudioCodec::Aac => "aac",
            AudioCodec::Unknown(s) => s.as_str(),
        });
    }
    match stream.dynamic_range {
        DynamicRange::DolbyVision => hay.push_str(" dv dovi dolby vision"),
        DynamicRange::Hdr10Plus => hay.push_str(" hdr10+ hdr10plus hdr"),
        DynamicRange::Hdr10 => hay.push_str(" hdr10 hdr"),
        DynamicRange::Hlg => hay.push_str(" hlg"),
        DynamicRange::Sdr => hay.push_str(" sdr"),
    }
    if stream.dolby_atmos {
        hay.push_str(" dolby atmos joc");
    }
    if let Some(ch) = stream.probed_audio_channels {
        let lbl = audio_channel_label(ch);
        if !lbl.is_empty() {
            hay.push(' ');
            hay.push_str(lbl);
        }
    }
    if let Some(ref sz) = stream.size_label {
        hay.push(' ');
        hay.push_str(sz);
    }
    let push_lang_terms = |hay: &mut String, lang: &str, prefix: &str| {
        hay.push_str(prefix);
        hay.push_str(lang);
        let badge = crate::languages::badge_text(lang);
        if badge != lang {
            hay.push_str(prefix);
            hay.push_str(badge);
        }
        let norm = crate::aiostreams::normalize_lang_code(lang);
        if norm != lang {
            hay.push_str(prefix);
            hay.push_str(&norm);
        }
    };
    for l in &stream.probed_audio_langs {
        push_lang_terms(&mut hay, l, " ");
    }
    for l in &stream.probed_sub_langs {
        push_lang_terms(&mut hay, l, " sub ");
    }
    hay.to_ascii_lowercase().contains(&q)
}

fn find_matching_track_id(tracks: &[crate::player::TrackOption], target_lang: &str) -> Option<i64> {
    let target = crate::aiostreams::normalize_lang_code(target_lang);
    if target.is_empty() {
        return None;
    }
    // Primary pass: match the leading language segment (before '·'), which mpv populates from ISO 639-2 tags.
    for t in tracks {
        let lead = t.label.split('·').next().unwrap_or("").trim();
        let norm = crate::aiostreams::normalize_lang_code(lead);
        if !norm.is_empty() && norm == target {
            return Some(t.id);
        }
    }
    // Fallback pass: check explicit tokenized words against normalize_lang_code (rejecting "Subtitles" -> "IT").
    for t in tracks {
        for tok in t
            .label
            .split(|c: char| matches!(c, '·' | '-' | '_' | '/' | ' ' | '(' | ')' | '[' | ']' | ','))
        {
            let tok = tok.trim();
            if tok.is_empty() {
                continue;
            }
            let norm = crate::aiostreams::normalize_lang_code(tok);
            if norm == target {
                return Some(t.id);
            }
        }
    }
    None
}

fn prioritize_sub_langs(langs: &[String], preferred_sub: &str) -> (Vec<String>, usize) {
    let pref = crate::aiostreams::normalize_lang_code(preferred_sub);
    let mut ordered = Vec::with_capacity(langs.len());
    for wanted in [pref.as_str(), "IT", "EN"] {
        if wanted.is_empty() {
            continue;
        }
        for l in langs {
            if l.eq_ignore_ascii_case(wanted) && !ordered.iter().any(|x: &String| x == l) {
                ordered.push(l.clone());
            }
        }
        for l in langs {
            if crate::aiostreams::normalize_lang_code(l).eq_ignore_ascii_case(wanted)
                && !ordered.iter().any(|x: &String| x == l)
            {
                ordered.push(l.clone());
            }
        }
    }
    for l in langs {
        if !ordered.iter().any(|x| x == l) {
            ordered.push(l.clone());
        }
    }
    let extra = ordered.len().saturating_sub(4);
    ordered.truncate(4);
    (ordered, extra)
}

fn detect_audio_channels_from_title(raw: &str) -> Option<&'static str> {
    let upper = raw.to_ascii_uppercase();
    for (ch_str, canonical) in [("7.1", "7.1"), ("5.1", "5.1"), ("2.0", "2.0")] {
        let mut start = 0;
        while let Some(rel) = upper[start..].find(ch_str) {
            let idx = start + rel;
            let end = idx + ch_str.len();
            start = idx + 1;

            let before = &upper[..idx];
            let prev_char = before.chars().next_back();
            let left_delim = prev_char.is_none_or(|c| !c.is_ascii_alphanumeric());
            let left_codec_prefix = ["DD", "DDP", "DD+", "DTS", "AAC", "AC3", "EAC3"]
                .iter()
                .any(|pref| {
                    before.strip_suffix(pref).is_some_and(|head| {
                        head.chars().next_back().is_none_or(|c| !c.is_ascii_alphanumeric())
                    })
                });
            if !left_delim && !left_codec_prefix {
                continue;
            }

            let after = &upper[end..];
            let next_char = after.chars().next();
            if next_char.is_some_and(|c| c.is_ascii_digit() || c == '/') {
                continue;
            }
            let right_delim = next_char.is_none_or(|c| !c.is_ascii_alphanumeric());
            let right_ch = after.strip_prefix("CH").is_some_and(|tail| {
                tail.chars().next().is_none_or(|c| !c.is_ascii_alphanumeric())
            });
            if !right_delim && !right_ch {
                continue;
            }

            let after_trimmed = after
                .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '.' | '-' | '_'));
            let is_size_suffix = ["GB", "GIB", "MB", "MIB", "TB", "TIB", "KB", "KIB"]
                .iter()
                .any(|unit| {
                    after_trimmed.strip_prefix(unit).is_some_and(|tail| {
                        tail.chars().next().is_none_or(|c| !c.is_ascii_alphanumeric())
                    })
                });
            if is_size_suffix {
                continue;
            }

            let before_trimmed = before.trim_end_matches(|c: char| {
                c.is_whitespace() || matches!(c, '.' | '-' | '_' | ':' | '(' | '[')
            });
            let is_rating_prefix = ["IMDB", "RATING", "VOTO", "TMDB"].iter().any(|tag| {
                before_trimmed.strip_suffix(tag).is_some_and(|head| {
                    head.chars().next_back().is_none_or(|c| !c.is_ascii_alphanumeric())
                })
            });
            if is_rating_prefix {
                continue;
            }

            return Some(canonical);
        }
    }
    None
}

fn find_sub_section_pos(raw: &str) -> Option<usize> {
    let up = raw.to_ascii_uppercase();
    for tok in ["SUBITA", "SUBENG", "SUBSPA", "SUBESP", "SUBFRA", "SUBFRE", "SUBDEU", "SUBGER", "SUBJPN", "SUBJAP", "SUBS", "SUB"] {
        if let Some(pos) = find_word_pos(&up, tok) {
            return Some(pos);
        }
    }
    None
}

fn find_sub_section(raw: &str) -> Option<&str> {
    find_sub_section_pos(raw).map(|pos| &raw[pos..])
}

fn find_word_pos(haystack: &str, token: &str) -> Option<usize> {
    let bytes = haystack.as_bytes();
    let t_bytes = token.as_bytes();
    if t_bytes.is_empty() || bytes.len() < t_bytes.len() {
        return None;
    }
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(token) {
        let idx = start + pos;
        let left_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        let right_idx = idx + t_bytes.len();
        let right_ok = right_idx == bytes.len() || !bytes[right_idx].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return Some(idx);
        }
        start = idx + 1;
    }
    None
}

pub(crate) fn is_series(media_type: &str) -> bool {
    media_type.eq_ignore_ascii_case("series") || media_type.eq_ignore_ascii_case("tv")
}

fn item_ids(item: &CatalogItem) -> (Option<String>, Option<String>) {
    let tmdb_id = item
        .tmdb_id
        .clone()
        .filter(|s| valid_tmdb_id(s))
        .or_else(|| {
            item.id
                .strip_prefix("tmdb:")
                .filter(|rest| valid_tmdb_id(rest))
                .map(str::to_string)
        });
    let imdb_id = item
        .imdb_id
        .clone()
        .filter(|s| valid_imdb_id(s))
        .or_else(|| valid_imdb_id(&item.id).then(|| item.id.clone()));
    (tmdb_id, imdb_id)
}

fn nothing_answer(query: &Query) -> Answer {
    match query {
        Query::SeriesIds { .. } => Answer::SeriesIds {
            tmdb_id: None,
            imdb_id: None,
        },
        Query::Find { .. } => Answer::FoundTmdbId(None),
        Query::Title { .. } => Answer::Images {
            logo: None,
            backdrop: None,
        },
        Query::Still { .. } => Answer::Still(None),
    }
}

fn clean_display_text(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .filter(|c| c.is_ascii() || matches!(c, 'à'..='ÿ' | 'À'..='Ÿ' | '·' | '•' | '–' | '—'))
        .collect();
    cleaned
        .split('\n')
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("  |  ")
}

fn contains_word(haystack: &str, token: &str) -> bool {
    find_word_pos(haystack, token).is_some()
}

/// Matches a 2-letter ISO 639-1 tag only when explicitly tagged (bracketed,
/// pipe/bullet/slash/dot/hyphen/underscore-delimited uppercase token), avoiding
/// false positives on English/Romance words like "It (2017)" or "La Casa de Papel".
fn contains_explicit_lang_tag(text: &str, code2: &str) -> bool {
    let bytes = text.as_bytes();
    let c_bytes = code2.as_bytes();
    if c_bytes.len() != 2 || bytes.len() < 2 {
        return false;
    }
    let mut i = 0;
    while i + 2 <= bytes.len() {
        if bytes[i..i + 2] == *c_bytes {
            let prev = if i > 0 {
                text[..i].chars().next_back()
            } else {
                None
            };
            let next = text[i + 2..].chars().next();
            let prev_is_alnum = prev.is_some_and(|c| c.is_alphanumeric());
            let next_is_alnum = next.is_some_and(|c| c.is_alphanumeric());
            if !prev_is_alnum && !next_is_alnum {
                let is_bracketed = matches!(
                    (prev, next),
                    (Some('['), Some(']'))
                        | (Some('('), Some(')'))
                        | (Some('{'), Some('}'))
                );
                let is_delim_tag = matches!(
                    prev,
                    Some('.' | '-' | '_' | '|' | '/' | '·' | '•' | '[' | '(' | '+')
                ) || matches!(
                    next,
                    Some('.' | '-' | '_' | '|' | '/' | '·' | '•' | ']' | ')' | '+')
                );
                if is_bracketed || is_delim_tag {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

pub(crate) fn detect_languages(text: &str) -> Vec<String> {
    detect_title_languages(text, false)
}

/// Every whole-word match of `needle` in `lower` is blanked in place in both
/// strings (same byte length), so a region row (PT-BR, ES-419) consumes its
/// own phrase before the base row (PT, ES) is tested.
fn blank_word_matches(lower: &mut String, original: &mut String, needle: &str) {
    let mut from = 0;
    while from <= lower.len() {
        let Some(rel) = find_word_pos(&lower[from..], needle) else {
            break;
        };
        let idx = from + rel;
        let end = idx + needle.len();
        let spaces = " ".repeat(needle.len());
        lower.replace_range(idx..end, &spaces);
        original.replace_range(idx..end, &spaces);
        from = end;
    }
}

/// Language codes detected in a stream title, in `LANGUAGES` table order.
/// With `subs`, only spoken rows are considered and "sub<tag>" compounds match.
pub(crate) fn detect_title_languages(text: &str, subs: bool) -> Vec<String> {
    let mut original = text.to_string();
    let mut lower_bytes = text.to_ascii_lowercase().into_bytes();
    for b in &mut lower_bytes {
        if matches!(*b, b'.' | b'_' | b'-') {
            *b = b' ';
        }
    }
    let mut lower = String::from_utf8(lower_bytes).expect("ASCII replacements keep UTF-8 valid");
    let mut out = Vec::new();
    for row in crate::languages::LANGUAGES.iter() {
        if !row.in_title || (subs && !row.spoken) {
            continue;
        }
        let matched = (!subs && row.flags.iter().any(|f| original.contains(f)))
            || row.names.iter().any(|n| contains_word(&lower, n))
            || row.title_tags.iter().any(|t| contains_word(&lower, t))
            || (subs
                && row
                    .title_tags
                    .iter()
                    .any(|t| contains_word(&lower, &format!("sub{t}"))))
            || (!row.title_tags.is_empty()
                && contains_explicit_lang_tag(&original, row.code));
        if matched {
            out.push(row.code.to_string());
        }
        if row.code.contains('-') {
            for name in row.names {
                blank_word_matches(&mut lower, &mut original, name);
            }
        }
    }
    out
}

fn finish_fetched_image(job: &ImageJob, image: ImageRgba) -> Option<ImageRgba> {
    if job.key.kind == ImageKind::Landscape && image.height > image.width {
        return None;
    }
    let image = if job.key.kind == ImageKind::Logo {
        match crate::title_logo::prepare_logo(image) {
            Some(prepared) => prepared,
            None => return None,
        }
    } else {
        image
    };
    Some(shrink_to_fit(image, job.key.kind.max_size()))
}

/// Tries the addresses in order, one at a time; the first success wins, shrunk to the kind's max size.
fn fetch_first_image(client: &AioStreamsClient, job: &ImageJob) -> Option<ImageRgba> {
    for url in &job.urls {
        if let Ok(image) = client.fetch_image(url.as_str()) {
            if let Some(image) = finish_fetched_image(job, image) {
                return Some(image);
            }
        }
    }
    None
}

/// Same as `fetch_first_image`, looking only in the disk cache and never on the network.
fn fetch_first_cached_image(client: &AioStreamsClient, job: &ImageJob) -> Option<ImageRgba> {
    for url in &job.urls {
        if let Some(image) = client.cached_image(url.as_str()) {
            if let Some(image) = finish_fetched_image(job, image) {
                return Some(image);
            }
        }
    }
    None
}

fn texture_from_rgba(ctx: &egui::Context, name: &str, img: &ImageRgba) -> TextureHandle {
    let color = ColorImage::from_rgba_unmultiplied(
        [img.width as usize, img.height as usize],
        &img.pixels,
    );
    ctx.load_texture(name, color, TextureOptions::LINEAR)
}

fn truncate_text(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let out: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{out}...")
    } else {
        out
    }
}

fn format_time(secs: f64) -> String {
    if !secs.is_finite() {
        return "00:00".to_string();
    }
    let total = secs.max(0.0) as u64;
    let hours = total / 3600;
    let mins = (total % 3600) / 60;
    let s = total % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{s:02}")
    } else {
        format!("{mins:02}:{s:02}")
    }
}

fn format_duration_minutes(mins: u32) -> String {
    if mins >= 60 {
        let h = mins / 60;
        let m = mins % 60;
        if m == 0 {
            format!("{h}h")
        } else {
            format!("{h}h {m}m")
        }
    } else {
        format!("{mins} min")
    }
}

fn video_codec_label(vc: &VideoCodec) -> &str {
    match vc {
        VideoCodec::H264 => "AVC",
        VideoCodec::Hevc => "HEVC",
        VideoCodec::Av1 => "AV1",
        VideoCodec::Vp9 => "VP9",
        VideoCodec::Unknown(s) => s.as_str(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Color32, Rounding, Stroke};
    use crate::player::TrackOption;
    use crate::types::{CodecCapabilities, MediaTrackInfo, VideoFrame};

    #[derive(Clone, Default)]
    struct MockLog {
        call_order: Arc<Mutex<Vec<&'static str>>>,
        seeks: Arc<Mutex<Vec<f64>>>,
        volumes: Arc<Mutex<Vec<f64>>>,
        mutes: Arc<Mutex<Vec<bool>>>,
        audio_picks: Arc<Mutex<Vec<i64>>>,
        sub_picks: Arc<Mutex<Vec<i64>>>,
        plays: Arc<Mutex<usize>>,
        pauses: Arc<Mutex<usize>>,
        frame_shown: Arc<Mutex<bool>>,
        gl_paint_calls: Arc<Mutex<usize>>,
        seek_keeps_position: Arc<Mutex<bool>>,
    }

    struct MockPlayer {
        caps: CodecCapabilities,
        status: Arc<Mutex<PlayerStatus>>,
        next_frame: Arc<Mutex<Option<VideoFrame>>>,
        audio_tracks: Vec<TrackOption>,
        sub_tracks: Vec<TrackOption>,
        log: MockLog,
        fail_open: bool,
    }

    impl MockPlayer {
        fn new(log: MockLog, status: Arc<Mutex<PlayerStatus>>, next_frame: Arc<Mutex<Option<VideoFrame>>>) -> Self {
            Self {
                caps: CodecCapabilities {
                    backend_name: "mock",
                    ..CodecCapabilities::default()
                },
                status,
                next_frame,
                audio_tracks: Vec::new(),
                sub_tracks: Vec::new(),
                log,
                fail_open: false,
            }
        }
    }

    impl MediaPlayer for MockPlayer {
        fn capabilities(&self) -> &CodecCapabilities {
            &self.caps
        }
        fn inspect_media(&self, _url: &str) -> Result<MediaTrackInfo, String> {
            Ok(MediaTrackInfo::default())
        }
        fn open(&mut self, _url: &str) -> Result<(), String> {
            self.log.call_order.lock().unwrap().push("open");
            if self.fail_open {
                return Err("open failed".to_string());
            }
            Ok(())
        }
        fn play(&mut self) -> Result<(), String> {
            *self.log.plays.lock().unwrap() += 1;
            self.log.call_order.lock().unwrap().push("play");
            self.status.lock().unwrap().state = PlaybackState::Playing;
            Ok(())
        }
        fn pause(&mut self) -> Result<(), String> {
            *self.log.pauses.lock().unwrap() += 1;
            self.log.call_order.lock().unwrap().push("pause");
            self.status.lock().unwrap().state = PlaybackState::Paused;
            Ok(())
        }
        fn seek(&mut self, pos: f64) -> Result<(), String> {
            self.log.seeks.lock().unwrap().push(pos);
            if !*self.log.seek_keeps_position.lock().unwrap() {
                self.status.lock().unwrap().position_secs = pos;
            }
            Ok(())
        }
        fn stop(&mut self) {
            self.log.call_order.lock().unwrap().push("stop");
        }
        fn status(&mut self) -> PlayerStatus {
            self.log.call_order.lock().unwrap().push("status");
            self.status.lock().unwrap().clone()
        }
        fn poll_video_frame(&mut self) -> Option<VideoFrame> {
            self.log.call_order.lock().unwrap().push("poll_video_frame");
            self.next_frame.lock().unwrap().take()
        }
        fn audio_tracks(&mut self) -> Vec<TrackOption> {
            self.audio_tracks.clone()
        }
        fn sub_tracks(&mut self) -> Vec<TrackOption> {
            self.sub_tracks.clone()
        }
        fn set_audio_track(&mut self, id: i64) {
            self.log.audio_picks.lock().unwrap().push(id);
            for t in &mut self.audio_tracks {
                t.selected = t.id == id;
            }
        }
        fn set_sub_track(&mut self, id: i64) {
            self.log.sub_picks.lock().unwrap().push(id);
            for t in &mut self.sub_tracks {
                t.selected = id > 0 && t.id == id;
            }
        }
        fn set_volume(&mut self, v: f64) {
            self.log.volumes.lock().unwrap().push(v);
        }
        fn set_muted(&mut self, m: bool) {
            self.log.mutes.lock().unwrap().push(m);
        }
        fn gl_paint_callback(&mut self, _rect: egui::Rect) -> Option<egui::PaintCallback> {
            *self.log.gl_paint_calls.lock().unwrap() += 1;
            None
        }
        fn frame_shown(&self) -> bool {
            *self.log.frame_shown.lock().unwrap()
        }
    }

    fn make_test_app(player: Box<dyn MediaPlayer>) -> StreamFastApp {
        let (tx, rx) = mpsc::channel();
        StreamFastApp {
            mode: AppMode::MockDemo,
            view: View::Browse,
            nav: NavFilter::Home,
            style_applied: true,
            startup_done: true,
            search_query: String::new(),
            search_submitted: String::new(),
            search_last_change: None,
            search_loading: false,
            search_results: Vec::new(),
            search_error: None,
            search_gen: 0,
            search_route: SearchRoute::Both,
            latest_search: Arc::new(AtomicU64::new(0)),
            title_index: TitleIndex::default(),
            tmdb_index: TitleIndex::default(),
            tmdb_titles: Arc::new(TitleSearch::new()),
            tmdb_searching: false,
            title_owner: None,
            titles_saver: None,
            titles_discard: false,
            titles_saved_at: None,
            search_scroll_top: false,
            show_profile_menu: false,
            show_settings_modal: false,
            show_detail_modal: false,
            show_versions_modal: false,
            versions_modal_title: String::new(),
            versions_modal_year: String::new(),
            versions_filter: String::new(),
            default_audio_lang: "IT".into(),
            default_sub_lang: "IT".into(),
            auto_play_first_stream: false,
            top10_mode: "auto".into(),
            top10_catalog_ids: Vec::new(),
            default_volume: 100,
            poster_labels_enabled: true,
            prepare_ahead: true,
            tmdb_filters: TmdbFilters::default(),
            search_source: SearchSource::default(),
            tmdb_languages_open: false,
            tmdb_genres_open: false,
            settings_tab: 0,
            catalog_modal: None,
            selected_instance_idx: 0,
            base_url: String::new(),
            uuid: String::new(),
            password: String::new(),
            active_profile_id: None,
            profile_picked: true,
            auto_login_pending: false,
            status_text: String::new(),
            error_text: None,
            manifest_loading: false,
            catalog_queue: LoadQueue::new(MAX_OPEN_CATALOGS),
            server_retry_at: None,
            available_update: None,
            update_in_progress: false,
            update_status: None,
            last_update_check: Instant::now(),
            libmpv_installing: false,
            libmpv_status: None,
            client: None,
            tmdb_key: TmdbKeyState::NotRead,
            tmdb_read: 0,
            tmdb_notice_shown: false,
            tmdb_logo: None,
            tmdb_hosts: None,
            tmdb_client: None,
            tmdb_searches: TmdbSearches::new(),
            mock_server: None,
            profiles: Vec::new(),
            profile_textures: HashMap::new(),
            profiles_from_disk: false,
            profiles_account: None,
            pending_profile_choice: None,
            manifest: None,
            resume_items: Vec::new(),
            resume_error: None,
            resume_positions: HashMap::new(),
            resume_removing: HashSet::new(),
            item_marks: HashMap::new(),
            item_action_seq: HashMap::new(),
            item_menu_open: None,
            item_menu_published: None,
            notice: None,
            info_notice: None,
            catalog_rows: HashMap::new(),
            page_titles: PageTitles::default(),
            catalog_pages: CatalogPages::new(),
            page_errors_h: HashMap::new(),
            home_loading_h: 0.0,
            catalogs_dir: None,
            image_cache: None,
            catalogs_dirty: false,
            catalogs_saver: None,
            catalogs_discard: false,
            home_from_disk: false,
            manifest_from_disk: false,
            home_opened_from_disk: false,
            saved_rows: HashSet::new(),
            resume_from_disk: false,
            home_hover: None,
            home_hover_top: None,
            home_hover_pos: None,
            home_blocks: Vec::new(),
            home_clip: None,
            home_content_top: 0.0,
            home_layer: None,
            home_frame_size: None,
            home_scroll: 0.0,
            profile_tile_hover: false,
            profile_hover_pos: None,
            profile_tiles: Vec::new(),
            profile_clip: None,
            profile_layer: None,
            held_rows: HashMap::new(),
            held_resume: None,
            held_manifest: None,
            held_profiles: None,
            resume_dirty: false,
            catalog_errors: HashMap::new(),
            row_scroll_offsets: HashMap::new(),
            items_by_id: HashMap::new(),
            images: ImageShelf::new(),
            title_logos: TitleLogoWaits::new(),
            seasons: Vec::new(),
            seasons_cache: HashMap::new(),
            episodes_cache: HashMap::new(),
            seasons_series_id: None,
            selected_season_idx: 0,
            selected_season_id: None,
            episodes: Vec::new(),
            episodes_loading: false,
            episodes_error: None,
            expanded_seasons: HashSet::new(),
            selected_episode_id: None,
            selected_episode_label: None,
            reached: HashMap::new(),
            reached_owner: None,
            reached_now: HashSet::new(),
            reached_dirty: false,
            reached_saver: None,
            reached_discard: false,
            reached_episode_id: None,
            series_target: None,
            series_next_up: None,
            season_by_hand: false,
            open_id: 0,
            series_settle_waits: false,
            series_list_engaged: false,
            series_last_pointer: None,
            series_episode_list_rect: None,
            series_user_scrolled: false,
            series_scrolled_for: None,
            series_account: None,
            series_fresh: HashSet::new(),
            episodes_fetching: HashSet::new(),
            episodes_from_disk: HashSet::new(),
            series_dirty: HashSet::new(),
            series_savers: HashMap::new(),
            series_discard: false,
            selected_item_id: None,
            streams: Vec::new(),
            versions_item_id: None,
            versions_media_type: String::new(),
            versions_scroll_pending: true,
            streams_loading: false,
            streams_error: None,
            streams_cache: HashMap::new(),
            last_versions: cache::LastVersions::new(),
            streams_fetching_id: None,
            pending_auto_play_item_id: None,
            prep: StreamPrep::new(),
            start_timing: timing_log::StartTiming::off(),
            prep_list_asked: None,
            prep_next: None,
            prep_next_loaded_for: None,
            start_screen: None,
            active_stream_idx: None,
            player,
            video_texture: None,
            active_stream_url: None,
            active_stream_title: None,
            active_playback_item_id: None,
            pending_start_secs: None,
            watch_store: None,
            watch_tracker: None,
            watch_use: None,
            play_reports: None,
            report_lane: None,
            stop_reports: Vec::new(),
            video_frames_received: 0,
            player_error: None,
            seek_drag_secs: None,
            selected_audio: "IT".into(),
            selected_sub: "IT".into(),
            applied_default_tracks: false,
            volume: 100.0,
            muted: false,
            is_fullscreen: false,
            last_pointer_pos: None,
            last_mouse_move: Instant::now(),
            tx,
            rx,
            generation: 1,
            smoke: None,
        }
    }

    #[derive(Clone)]
    struct PaintedText {
        text: String,
        rows: usize,
        rect: Rect,
    }

    #[derive(Clone)]
    struct PaintedRect {
        rect: Rect,
        fill: Color32,
    }

    fn collect_shape(
        shape: &egui::epaint::Shape,
        rects: &mut Vec<PaintedRect>,
        texts: &mut Vec<PaintedText>,
    ) {
        match shape {
            egui::epaint::Shape::Rect(r) => {
                rects.push(PaintedRect {
                    rect: r.rect,
                    fill: r.fill,
                });
            }
            egui::epaint::Shape::Text(t) => {
                let rect = Rect::from_min_size(t.pos, t.galley.size());
                texts.push(PaintedText {
                    text: t.galley.job.text.clone(),
                    rows: t.galley.rows.len(),
                    rect,
                });
            }
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    collect_shape(inner, rects, texts);
                }
            }
            _ => {}
        }
    }

    fn collect_output(output: &egui::FullOutput) -> (Vec<PaintedRect>, Vec<PaintedText>) {
        let mut rects = Vec::new();
        let mut texts = Vec::new();
        for cs in &output.shapes {
            collect_shape(&cs.shape, &mut rects, &mut texts);
        }
        (rects, texts)
    }

    fn collect_clipped_rects(output: &egui::FullOutput) -> Vec<(Rect, egui::epaint::RectShape)> {
        fn walk(
            shape: &egui::epaint::Shape,
            clip: Rect,
            out: &mut Vec<(Rect, egui::epaint::RectShape)>,
        ) {
            match shape {
                egui::epaint::Shape::Rect(r) => out.push((clip, *r)),
                egui::epaint::Shape::Vec(v) => {
                    for inner in v {
                        walk(inner, clip, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for cs in &output.shapes {
            walk(&cs.shape, cs.clip_rect, &mut out);
        }
        out
    }

    fn run_frame(
        ctx: &egui::Context,
        size: Vec2,
        events: Vec<egui::Event>,
        mut f: impl FnMut(&egui::Context),
    ) -> egui::FullOutput {
        let next_t = ctx.input(|i| i.time) + 0.05;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            time: Some(next_t),
            predicted_dt: 1.0 / 60.0,
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| f(ctx))
    }

    fn run_settled_frame(
        ctx: &egui::Context,
        size: Vec2,
        mut f: impl FnMut(&egui::Context),
    ) -> egui::FullOutput {
        for _ in 0..5 {
            let _ = run_frame(ctx, size, vec![], &mut f);
        }
        run_frame(ctx, size, vec![], &mut f)
    }

    fn sample_stream(name: &str, title: &str) -> StreamVersion {
        crate::aiostreams::parse_stream_metadata(name, title, "https://example.com/v.mkv")
    }

    #[test]
    fn test_episode_row_vertical_spacing_no_overlap_and_long_title_bound() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.items_by_id.insert(
            "s1".into(),
            CatalogItem {
                id: "s1".into(),
                media_type: "series".into(),
                name: "Serie Test".into(),
                poster: None,
                backdrop: None,
                poster_shape: None,
                description: Some("Una serie di prova.".into()),
                release_info: Some("2025".into()),
                imdb_rating: Some("8.9".into()),
                progress_percent: None,
                genres: vec!["Drama".into()],
                cast: vec!["Actor A".into()],
                poster_rgba: None,
                resume_position_secs: None,
                ..Default::default()
            },
        );
        app.selected_item_id = Some("s1".into());
        app.show_detail_modal = true;
        app.seasons = vec![Season {
            id: "sea1".into(),
            number: 1,
            name: "Stagione 1".into(),
        }];
        let long_desc = "Descrizione molto lunga ".repeat(10);
        app.episodes = vec![
            Episode {
                id: "ep1".into(),
                season_number: 1,
                episode_number: 1,
                name: "Titolo lunghissimo dell'episodio uno che non deve mai debordare oltre il bordo destro della card".into(),
                description: Some(long_desc.clone()),
                runtime_minutes: Some(58),
                image_url: None,
            premiere_date: None,
            },
            Episode {
                id: "ep2".into(),
                season_number: 1,
                episode_number: 2,
                name: "Episodio due".into(),
                description: Some(long_desc.clone()),
                runtime_minutes: Some(52),
                image_url: None,
            premiere_date: None,
            },
            Episode {
                id: "ep3".into(),
                season_number: 1,
                episode_number: 3,
                name: "Episodio tre".into(),
                description: Some(long_desc),
                runtime_minutes: Some(49),
                image_url: None,
            premiere_date: None,
            },
        ];

        let ctx = egui::Context::default();
        let out = run_settled_frame(&ctx, Vec2::new(1240.0, 760.0), |ctx| {
            app.render_detail_modal(ctx);
        });
        let (rects, texts) = collect_output(&out);

        let modal_rect = rects
            .iter()
            .filter(|r| r.fill == theme::SURFACE && r.rect.width() > 500.0)
            .max_by(|a, b| a.rect.height().partial_cmp(&b.rect.height()).unwrap())
            .expect("modal surface rect")
            .rect;

        let mut pics: Vec<Rect> = rects
            .iter()
            .filter(|r| {
                (r.rect.width() - theme::EPISODE_PIC_W).abs() < 0.5
                    && (r.rect.height() - theme::EPISODE_PIC_H).abs() < 0.5
            })
            .map(|r| r.rect)
            .collect();
        pics.sort_by(|a, b| a.top().total_cmp(&b.top()));
        assert_eq!(pics.len(), 3, "expected 3 episode rows, got {}", pics.len());

        let mut ep_cards: Vec<Rect> = Vec::new();
        for (i, pic) in pics.iter().enumerate() {
            let top_bound = if i > 0 {
                (pics[i - 1].center().y + pic.center().y) * 0.5
            } else {
                f32::NEG_INFINITY
            };
            let bot_bound = if i + 1 < pics.len() {
                (pic.center().y + pics[i + 1].center().y) * 0.5
            } else {
                f32::INFINITY
            };
            let mut content = *pic;
            for t in &texts {
                let c = t.rect.center();
                if c.y > top_bound
                    && c.y < bot_bound
                    && c.x > modal_rect.left()
                    && c.x < modal_rect.right()
                {
                    content = content.union(t.rect);
                }
            }
            ep_cards.push(content.expand2(Vec2::new(0.0, theme::EPISODE_ROW_PAD_Y)));
        }

        for (i, card) in ep_cards.iter().enumerate() {
            assert!(
                card.right() <= modal_rect.right() + 0.5,
                "episode row {i} overflows modal right edge: {} > {}",
                card.right(),
                modal_rect.right()
            );
            if i > 0 {
                let gap = card.top() - ep_cards[i - 1].bottom();
                assert!(
                    gap >= theme::EPISODE_ROW_GAP - 0.01,
                    "episode vertical gap too small between {}/{i}: {gap:.2}px",
                    i - 1
                );
            }
        }
        let runtime_lbl = texts
            .iter()
            .find(|t| t.text.contains("58 min"))
            .expect("runtime label must remain visible");
        assert!(
            runtime_lbl.rect.right() <= ep_cards[0].right() + 1.0,
            "runtime label pushed outside episode row: {} > {}",
            runtime_lbl.rect.right(),
            ep_cards[0].right()
        );
        let ep1_title_lbl = texts
            .iter()
            .find(|t| t.text.contains("Titolo lunghissimo"))
            .expect("episode 1 title label must render");
        assert!(
            ep1_title_lbl.rect.right() <= runtime_lbl.rect.left() + 0.5,
            "wrapped episode title overlapped 58 min runtime: {} > {}",
            ep1_title_lbl.rect.right(),
            runtime_lbl.rect.left()
        );
    }

    #[test]
    fn test_film_modal_similar_aspect_visibility_and_deterministic_sort() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        let mk_movie = |id: &str, name: &str, genres: Vec<&str>| CatalogItem {
            id: id.into(),
            media_type: "movie".into(),
            name: name.into(),
            poster: None,
            backdrop: None,
            poster_shape: None,
            description: Some("Una sinossi di prova molto dettagliata. ".repeat(9)),
            release_info: Some("2024".into()),
            imdb_rating: Some("8.4".into()),
            progress_percent: None,
            genres: genres.into_iter().map(String::from).collect(),
            cast: vec!["Actor One".into(), "Actor Two".into(), "Actor Three".into(), "Actor Four".into(), "Actor Five".into(), "Actor Six".into()],
            poster_rgba: None,
            resume_position_secs: None,
            ..Default::default()
        };
        let cur = mk_movie("m0", "Titolo Corrente Lunghissimo Che Non Deve Debordare Dalla Banner Area", vec!["Sci-Fi", "Action"]);
        app.items_by_id.insert("m0".into(), cur.clone());
        app.items_by_id.insert("m_a".into(), mk_movie("m_a", "Zebra Drama", vec!["Drama"]));
        app.items_by_id.insert("m_b".into(), mk_movie("m_b", "Alpha Sci-Fi", vec!["Sci-Fi", "Action"]));
        app.items_by_id.insert("m_c".into(), mk_movie("m_c", "Beta Action", vec!["Action"]));
        app.items_by_id.insert("m_d".into(), mk_movie("m_d", "Gamma Sci-Fi", vec!["Sci-Fi"]));
        app.items_by_id.insert("m_e".into(), mk_movie("m_e", "Delta Comedy", vec!["Comedy"]));

        let sim = select_similar_movies(&cur, &app.items_by_id, 4);
        assert_eq!(sim[0].id, "m_b", "shared 2 genres must rank first");
        assert!(sim.iter().take(3).any(|m| m.id == "m_c"));
        assert!(sim.iter().take(3).any(|m| m.id == "m_d"));

        app.selected_item_id = Some("m0".into());
        app.show_detail_modal = true;
        let expected_aspect = theme::POSTER_W / theme::POSTER_H;

        for (w, h, _must_fit_height) in [
            (1280.0, 720.0, true),
            (1366.0, 768.0, true),
            (1920.0, 1080.0, true),
            (900.0, 560.0, false),
        ] {
            let size = Vec2::new(w, h);
            let ctx = egui::Context::default();
            let out = run_settled_frame(&ctx, size, |ctx| app.render_detail_modal(ctx));
            let (rects, _) = collect_output(&out);
            let modal = rects
                .iter()
                .filter(|r| r.fill == theme::SURFACE && r.rect.width() > 300.0)
                .max_by(|a, b| a.rect.height().partial_cmp(&b.rect.height()).unwrap())
                .expect("detail modal surface")
                .rect;
            let sim_w = ((modal.width()
                - 2.0 * theme::WINDOW_PAD
                - theme::POSTER_GAP_DESKTOP * (theme::SHEET_SIMILAR_MAX_COLS - 1.0))
                / theme::SHEET_SIMILAR_MAX_COLS)
                .floor();
            let mut seen: Vec<(String, Rect)> = Vec::new();
            let record = |out: &egui::FullOutput, seen: &mut Vec<(String, Rect)>| {
                let (rects, texts) = collect_output(out);
                for r in rects.iter().filter(|r| {
                    r.fill == theme::CONTROL
                        && r.rect.width() >= 80.0
                        && r.rect.width() <= sim_w + 0.5
                        && r.rect.height() >= 120.0
                }) {
                    let c = r.rect;
                    let aspect = c.width() / c.height();
                    assert!(
                        (aspect - expected_aspect).abs() < 0.05,
                        "similar poster aspect ratio wrong at {w}x{h}: {aspect:.3} vs {expected_aspect:.3}"
                    );
                    assert!(
                        c.right() <= modal.right() + 0.5,
                        "similar card overflows modal width at {w}x{h}"
                    );
                    if let Some(t) =
                        texts.iter().find(|t| c.contains(t.rect.center()))
                    {
                        if !seen.iter().any(|(name, _)| name == &t.text) {
                            seen.push((t.text.clone(), c));
                        }
                    }
                }
            };
            record(&out, &mut seen);
            let pointer = modal.center();
            let _ = run_frame(
                &ctx,
                size,
                vec![egui::Event::PointerMoved(pointer)],
                |ctx| app.render_detail_modal(ctx),
            );
            for _ in 0..120 {
                if seen.len() == 5 {
                    break;
                }
                let out = run_frame(
                    &ctx,
                    size,
                    vec![egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: Vec2::new(0.0, -40.0),
                        modifiers: egui::Modifiers::NONE,
                    }],
                    |ctx| app.render_detail_modal(ctx),
                );
                record(&out, &mut seen);
                for _ in 0..3 {
                    let out = run_frame(&ctx, size, vec![], |ctx| {
                        app.render_detail_modal(ctx)
                    });
                    record(&out, &mut seen);
                }
            }
            assert_eq!(
                seen.len(),
                5,
                "expected 5 similar movie cards at {w}x{h}, got {}",
                seen.len()
            );
        }
    }

    fn detail_app_with_8_similar() -> StreamFastApp {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        let mk_movie = |id: &str, name: &str, genres: Vec<&str>| CatalogItem {
            id: id.into(),
            media_type: "movie".into(),
            name: name.into(),
            poster: None,
            backdrop: None,
            poster_shape: None,
            description: Some("Una sinossi di prova molto dettagliata. ".repeat(9)),
            release_info: Some("2024".into()),
            imdb_rating: Some("8.4".into()),
            progress_percent: None,
            genres: genres.into_iter().map(String::from).collect(),
            cast: vec![
                "Actor One".into(),
                "Actor Two".into(),
                "Actor Three".into(),
                "Actor Four".into(),
                "Actor Five".into(),
                "Actor Six".into(),
            ],
            poster_rgba: None,
            resume_position_secs: None,
            ..Default::default()
        };
        let cur = mk_movie(
            "m0",
            "Titolo Corrente Lunghissimo Che Non Deve Debordare Dalla Banner Area",
            vec!["Sci-Fi", "Action"],
        );
        app.items_by_id.insert("m0".into(), cur);
        for i in 0..8 {
            let id = format!("m{}", i + 1);
            app.items_by_id.insert(
                id.clone(),
                mk_movie(&id, &format!("Simile {i}"), vec!["Sci-Fi", "Action"]),
            );
        }
        app.selected_item_id = Some("m0".into());
        app.show_detail_modal = true;
        app
    }

    fn is_poster_rect(r: &PaintedRect) -> bool {
        r.fill == theme::CONTROL
            && r.rect.width() >= 80.0
            && r.rect.width() <= 240.0
            && r.rect.height() >= 120.0
    }

    #[test]
    fn test_detail_sheet_draws_nothing_outside_its_edges_while_scrolling() {
        let mut app = detail_app_with_8_similar();
        let ctx = egui::Context::default();
        let size = Vec2::new(900.0, 560.0);
        let out = run_settled_frame(&ctx, size, |ctx| app.render_detail_modal(ctx));
        let (rects, _) = collect_output(&out);
        let modal = rects
            .iter()
            .filter(|r| r.fill == theme::SURFACE && r.rect.width() > 300.0)
            .max_by(|a, b| a.rect.height().partial_cmp(&b.rect.height()).unwrap())
            .expect("detail sheet surface")
            .rect;

        let mut saw_top_crossing = false;
        let mut saw_bottom_crossing = false;
        let check = |out: &egui::FullOutput,
                     saw_top: &mut bool,
                     saw_bottom: &mut bool| {
            for cs in &out.shapes {
                let mut leaves = Vec::new();
                clipped_leaves(&cs.shape, cs.clip_rect, &mut leaves);
                for (shape, clip) in leaves {
                    if let egui::epaint::Shape::Rect(r) = shape {
                        if r.fill == theme::SCRIM || r.fill == theme::SURFACE {
                            continue;
                        }
                        if r.fill == theme::CONTROL
                            && r.rect.width() >= 80.0
                            && r.rect.width() <= 240.0
                            && r.rect.height() >= 120.0
                        {
                            if r.rect.min.y < modal.max.y && r.rect.max.y > modal.max.y {
                                *saw_bottom = true;
                            }
                            if r.rect.min.y < modal.min.y && r.rect.max.y > modal.min.y {
                                *saw_top = true;
                            }
                        }
                    }
                    let drawn = shape.visual_bounding_rect().intersect(clip);
                    if drawn.max.x > drawn.min.x && drawn.max.y > drawn.min.y {
                        assert!(
                            drawn.min.y >= modal.min.y - 0.5,
                            "shape draws above the sheet top: drawn {:?}, sheet {:?}",
                            drawn,
                            modal
                        );
                        assert!(
                            drawn.max.y <= modal.max.y + 0.5,
                            "shape draws below the sheet bottom: drawn {:?}, sheet {:?}",
                            drawn,
                            modal
                        );
                    }
                }
            }
        };
        check(&out, &mut saw_top_crossing, &mut saw_bottom_crossing);

        let pointer = modal.center();
        let out = run_frame(
            &ctx,
            size,
            vec![egui::Event::PointerMoved(pointer)],
            |ctx| app.render_detail_modal(ctx),
        );
        check(&out, &mut saw_top_crossing, &mut saw_bottom_crossing);

        let mut last_positions: Option<Vec<(f32, f32)>> = None;
        let mut still_steps = 0;
        let mut reached_end = false;
        for _step in 0..120 {
            let out = run_frame(
                &ctx,
                size,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -40.0),
                    modifiers: egui::Modifiers::NONE,
                }],
                |ctx| app.render_detail_modal(ctx),
            );
            check(&out, &mut saw_top_crossing, &mut saw_bottom_crossing);
            let mut last_out = out;
            for _ in 0..8 {
                last_out = run_frame(&ctx, size, vec![], |ctx| app.render_detail_modal(ctx));
                check(&last_out, &mut saw_top_crossing, &mut saw_bottom_crossing);
            }
            let (rects_now, _) = collect_output(&last_out);
            let positions: Vec<(f32, f32)> = rects_now
                .iter()
                .filter(|r| is_poster_rect(r))
                .map(|r| (r.rect.min.x, r.rect.min.y))
                .collect();
            if let Some(prev) = &last_positions {
                let still = positions.len() == prev.len()
                    && positions
                        .iter()
                        .zip(prev.iter())
                        .all(|(a, b)| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01);
                if still {
                    still_steps += 1;
                    if still_steps >= 2 {
                        reached_end = true;
                        break;
                    }
                } else {
                    still_steps = 0;
                }
            }
            last_positions = Some(positions);
        }
        assert!(reached_end, "scroll never reached the end of the sheet");
        assert!(
            saw_bottom_crossing,
            "no poster crossed the sheet bottom edge during scroll"
        );
        assert!(
            saw_top_crossing,
            "no poster crossed the sheet top edge during scroll"
        );
    }

    fn poster_text_matches(p: Rect, texts: &[PaintedText]) -> Option<usize> {
        texts.iter().find_map(|t| {
            let idx = t.text.strip_prefix("Simile ")?;
            let idx: usize = idx.parse().ok()?;
            if p.contains(t.rect.center()) {
                Some(idx)
            } else {
                None
            }
        })
    }

    #[test]
    fn test_similar_posters_stay_inside_a_360_px_window() {
        let expected_aspect = theme::POSTER_W / theme::POSTER_H;
        let size = Vec2::new(360.0, 640.0);
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        let mut app = detail_app_with_8_similar();
        let ctx = egui::Context::default();
        let out = run_settled_frame(&ctx, size, |ctx| app.render_detail_modal(ctx));
        let (rects, _) = collect_output(&out);
        let modal = rects
            .iter()
            .filter(|r| r.fill == theme::SURFACE && r.rect.width() > 300.0)
            .max_by(|a, b| a.rect.height().partial_cmp(&b.rect.height()).unwrap())
            .expect("detail sheet surface")
            .rect;
        assert!(
            modal.width() <= 360.0,
            "sheet wider than 360: {}",
            modal.width()
        );
        assert!(
            modal.min.x >= screen.min.x - 0.5
                && modal.max.x <= screen.max.x + 0.5
                && modal.min.y >= screen.min.y - 0.5
                && modal.max.y <= screen.max.y + 0.5,
            "sheet outside the screen: {:?} vs {:?}",
            modal,
            screen
        );

        let mut seen = [false; 8];
        let check_frame = |out: &egui::FullOutput, seen: &mut [bool; 8]| {
            let (rects, texts) = collect_output(out);
            for r in rects.iter().filter(|r| is_poster_rect(r)) {
                let p = r.rect;
                assert!(
                    p.left() >= modal.left() - 0.5 && p.right() <= modal.right() + 0.5,
                    "poster outside the sheet horizontally: {:?} vs {:?}",
                    p,
                    modal
                );
                assert!(p.width() >= 80.0, "poster too narrow: {}", p.width());
                let aspect = p.width() / p.height();
                assert!(
                    (aspect - expected_aspect).abs() < 0.05,
                    "poster aspect wrong: {aspect:.3} vs {expected_aspect:.3}"
                );
                if let Some(idx) = poster_text_matches(p, &texts) {
                    seen[idx] = true;
                }
            }
        };
        check_frame(&out, &mut seen);

        let pointer = modal.center();
        let _ = run_frame(
            &ctx,
            size,
            vec![egui::Event::PointerMoved(pointer)],
            |ctx| app.render_detail_modal(ctx),
        );
        let mut last_positions: Option<Vec<(f32, f32)>> = None;
        let mut still_steps = 0;
        for _step in 0..120 {
            let out = run_frame(
                &ctx,
                size,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -40.0),
                    modifiers: egui::Modifiers::NONE,
                }],
                |ctx| app.render_detail_modal(ctx),
            );
            check_frame(&out, &mut seen);
            let mut last_out = out;
            for _ in 0..8 {
                last_out = run_frame(&ctx, size, vec![], |ctx| app.render_detail_modal(ctx));
                check_frame(&last_out, &mut seen);
            }
            let (rects_now, _) = collect_output(&last_out);
            let positions: Vec<(f32, f32)> = rects_now
                .iter()
                .filter(|r| is_poster_rect(r))
                .map(|r| (r.rect.min.x, r.rect.min.y))
                .collect();
            if let Some(prev) = &last_positions {
                let still = positions.len() == prev.len()
                    && positions
                        .iter()
                        .zip(prev.iter())
                        .all(|(a, b)| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01);
                if still {
                    still_steps += 1;
                    if still_steps >= 2 {
                        break;
                    }
                } else {
                    still_steps = 0;
                }
            }
            last_positions = Some(positions);
        }
        assert!(
            seen.iter().all(|&s| s),
            "not all 8 similar posters were seen at 360x640: {:?}",
            seen
        );

        let mut wide_app = detail_app_with_8_similar();
        let wide_ctx = egui::Context::default();
        let wide_out = run_settled_frame(&wide_ctx, Vec2::new(900.0, 560.0), |ctx| {
            wide_app.render_detail_modal(ctx)
        });
        let (wide_rects, _) = collect_output(&wide_out);
        let posters: Vec<Rect> = wide_rects
            .iter()
            .filter(|r| is_poster_rect(r))
            .map(|r| r.rect)
            .collect();
        assert!(!posters.is_empty(), "no similar posters drawn at 900x560");
        let top = posters
            .iter()
            .map(|p| p.top())
            .fold(f32::INFINITY, f32::min);
        let first_row = posters.iter().filter(|p| (p.top() - top).abs() < 1.0).count();
        assert_eq!(
            first_row, 4,
            "expected 4 similar posters in the first row at 900x560, got {} of {}",
            first_row,
            posters.len()
        );
    }

    #[test]
    fn test_film_grid_symmetric_margins_no_dead_band() {
        let items: Vec<CatalogItem> = (0..12)
            .map(|i| CatalogItem {
                id: format!("m{i}"),
                media_type: "movie".into(),
                name: format!("Un Titolo Di Film Abbastanza Lungo Numero {i}"),
                poster: None,
                backdrop: None,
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
            })
            .collect();
        let mut images = ImageShelf::new();

        for w in [900.0, 1240.0, 1366.0, 1920.0] {
            let ctx = egui::Context::default();
            let out = run_frame(&ctx, Vec2::new(w, 800.0), vec![], |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| {
                    let pad = theme::page_padding(w);
                    let _ = draw_poster_grid(ui, &items, &mut images, pad, false);
                });
            });
            let (rects, _) = collect_output(&out);
            let cards: Vec<Rect> = rects
                .iter()
                .filter(|r| r.fill == theme::SURFACE && r.rect.height() > 150.0)
                .map(|r| r.rect)
                .collect();
            assert!(!cards.is_empty());
            let first_top = cards.iter().map(|c| c.top()).fold(f32::INFINITY, f32::min);
            let row0: Vec<Rect> = cards
                .into_iter()
                .filter(|c| (c.top() - first_top).abs() < 2.0)
                .collect();
            let min_left = row0.iter().map(|c| c.left()).fold(f32::INFINITY, f32::min);
            let max_right = row0.iter().map(|c| c.right()).fold(0.0_f32, f32::max);
            let right_margin = w - max_right;
            let pad = theme::page_padding(w);
            assert!(
                (min_left - pad).abs() <= 1.0,
                "left margin mismatch at {w}: {min_left} vs {pad}"
            );
            assert!(
                right_margin >= 20.0 && right_margin <= 44.0,
                "asymmetric right dead band at {w}: right_margin={right_margin:.1}px"
            );
        }
    }

    #[test]
    fn test_version_badges_single_line_and_colors() {
        let mut probed = sample_stream("AIO", "Movie.2024.4K.REMUX.HEVC");
        probed.has_probed_media_streams = true;
        probed.probed_audio_langs = vec!["IT".into(), "EN".into()];
        probed.probed_sub_langs = vec![
            "FR".into(), "ES".into(), "DE".into(), "PT".into(), "RU".into(),
            "PL".into(), "NL".into(), "JA".into(), "IT".into(), "ZH".into(),
        ];
        probed.probed_audio_channels = Some(8);
        probed.video_codec = Some(VideoCodec::Unknown("H265\nMAIN10".into()));
        probed.audio_codec = Some(AudioCodec::Eac3);
        probed.dynamic_range = DynamicRange::DolbyVision;
        probed.dolby_atmos = true;

        let inferred = sample_stream("AIO", "Movie.2024.ITA.ENG.5.1.DDP.Atmos.2160p.DV [18.4 GB]");

        let probed_col = theme::BADGE_PROBED;
        let title_col = theme::BADGE_GUESSED;

        for width in [200.0, 560.0] {
            let ctx = egui::Context::default();
            let out = run_frame(&ctx, Vec2::new(width, 400.0), vec![], |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| {
                    ui.set_max_width(width);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        draw_aiostreams_badges(ui, &probed, "Movie.2024.4K.REMUX.HEVC");
                    });
                });
            });
            let (rects, texts) = collect_output(&out);
            for t in &texts {
                assert_eq!(t.rows, 1, "badge wrapped vertically at {width}px: {:?}", t.text);
                assert!(t.rect.height() <= 24.0, "badge too tall: {} for {:?}", t.rect.height(), t.text);
            }
            assert!(texts.iter().any(|t| t.text == "SUB IT"), "preferred sub IT must be prioritized");
            assert!(texts.iter().any(|t| t.text == "+6"), "expected +6 overflow sub badge");
            assert!(rects.iter().any(|r| r.fill == probed_col), "expected green probed badges");
            assert!(
                !rects.iter().any(|r| r.fill == title_col),
                "probed stream should not emit yellow title-inferred badges"
            );
            assert!(texts.iter().any(|t| t.text == "H265 MAIN10"), "newline must be sanitized to space");

            let out_inf = run_frame(&ctx, Vec2::new(width, 400.0), vec![], |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| {
                    ui.set_max_width(width);
                    ui.horizontal_wrapped(|ui| {
                        draw_aiostreams_badges(
                            ui,
                            &inferred,
                            "Movie.2024.ITA.ENG.5.1.DDP.Atmos.2160p.DV [18.4 GB]",
                        );
                    });
                });
            });
            let (inf_rects, inf_texts) = collect_output(&out_inf);
            for t in &inf_texts {
                assert_eq!(t.rows, 1);
            }
            assert!(inf_rects.iter().any(|r| r.fill == title_col), "inferred stream must use yellow badges");
            assert!(!inf_rects.iter().any(|r| r.fill == probed_col), "inferred stream must not use green");
            assert!(
                inf_texts.iter().any(|t| t.text == "5.1"),
                "expected yellow 5.1 channel badge on dot-separated title: {:?}",
                inf_texts.iter().map(|t| &t.text).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn test_version_badges_false_positives_and_probed_zero_subs() {
        let render_texts = |s: &StreamVersion, raw: &str| -> Vec<String> {
            let ctx = egui::Context::default();
            let out = run_frame(&ctx, Vec2::new(800.0, 200.0), vec![], |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| draw_aiostreams_badges(ui, s, raw));
                });
            });
            collect_output(&out).1.into_iter().map(|t| t.text).collect()
        };

        let s_dot = sample_stream("AIO", "My.Movie.2024.2160p.HEVC.ITA.5.1.mkv");
        let t_dot = render_texts(&s_dot, "My.Movie.2024.2160p.HEVC.ITA.5.1.mkv");
        assert!(t_dot.iter().any(|t| t == "5.1"), "expected 5.1 on dot-separated mkv filename: {t_dot:?}");

        let s_it = sample_stream("AIO", "It (2017) 1080p WEB-DL [15.1 GB]");
        let t_it = render_texts(&s_it, "It (2017) 1080p WEB-DL [15.1 GB]");
        assert!(!t_it.iter().any(|t| t == "IT"), "false positive IT on It (2017): {t_it:?}");
        assert!(!t_it.iter().any(|t| t == "5.1"), "false positive 5.1 on [15.1 GB]: {t_it:?}");

        let s_de = sample_stream("AIO", "La Casa de Papel 1080p [7.1 GB] [7.1GB] IMDb 7.1 7.1/10 [2.0 GB] [2.0MB]");
        let t_de = render_texts(&s_de, "La Casa de Papel 1080p [7.1 GB] [7.1GB] IMDb 7.1 7.1/10 [2.0 GB] [2.0MB]");
        assert!(!t_de.iter().any(|t| t == "DE"), "false positive DE on La Casa de Papel: {t_de:?}");
        assert!(!t_de.iter().any(|t| t == "7.1"), "false positive 7.1 on [7.1 GB]/[7.1GB]/IMDb 7.1/7.1/10: {t_de:?}");
        assert!(!t_de.iter().any(|t| t == "2.0"), "false positive 2.0 on [2.0 GB]/[2.0MB]: {t_de:?}");

        let s_anime = sample_stream("AIO", "Anime.JAP.SUB.ITA.1080p");
        let t_anime = render_texts(&s_anime, "Anime.JAP.SUB.ITA.1080p");
        assert!(t_anime.iter().any(|t| t == "JP"), "missing audio JP: {t_anime:?}");
        assert!(!t_anime.iter().any(|t| t == "IT"), "SUB.ITA must not emit audio IT: {t_anime:?}");
        assert!(t_anime.iter().any(|t| t == "SUB IT"), "missing SUB IT: {t_anime:?}");

        let mut s_probed_zero_sub = sample_stream("AIO", "Movie.2024.SUBS.1080p");
        s_probed_zero_sub.has_probed_media_streams = true;
        s_probed_zero_sub.probed_audio_langs = vec!["EN".into()];
        let t_pz = render_texts(&s_probed_zero_sub, "Movie.2024.SUBS.1080p");
        assert!(!t_pz.iter().any(|t| t.starts_with("SUB")), "must not emit yellow SUB when probed 0 subs: {t_pz:?}");

        let mut s_probed_no_ch = sample_stream("AIO", "Movie.2024.5.1.1080p");
        s_probed_no_ch.has_probed_media_streams = true;
        s_probed_no_ch.probed_audio_langs = vec!["IT".into()];
        let t_no_ch = render_texts(&s_probed_no_ch, "Movie.2024.5.1.1080p");
        assert!(
            !t_no_ch.iter().any(|t| t == "5.1"),
            "must not emit yellow channels from title when probed metadata exists: {t_no_ch:?}"
        );

        for (ch, lbl) in [(3, "2.1"), (4, "4.0"), (5, "5.0"), (7, "6.1")] {
            let mut sc = sample_stream("AIO", "Movie");
            sc.probed_audio_channels = Some(ch);
            assert!(render_texts(&sc, "Movie").iter().any(|t| t == lbl));
        }
    }

    #[test]
    fn test_title_language_table_names_match_only_their_code() {
        for row in crate::languages::LANGUAGES.iter().filter(|r| r.in_title) {
            for name in row.names {
                let title = format!("Movie.2024.{}.1080p", name.replace(' ', "."));
                let got = detect_title_languages(&title, false);
                assert_eq!(
                    got,
                    vec![row.code.to_string()],
                    "title {title} for {name} ({})",
                    row.code
                );
            }
        }
    }

    #[test]
    fn test_title_language_tags_and_false_positives() {
        for title in [
            "Per.Ben.Mar.Est.Ind.Lit.May.Pan.2024.1080p",
            "[PL] [HI] [ET] [ID]",
            "Movie.MULTI.SUBS.1080p",
            "Original.Sin.2001.1080p",
            "Unknown.2011.1080p",
        ] {
            let got = detect_title_languages(title, false);
            assert!(got.is_empty(), "{title} should match no language: {got:?}");
        }
        let cases: [(&str, &[&str]); 9] = [
            ("Movie.PT-BR.1080p", &["PT-BR"]),
            ("[PT-BR]", &["PT-BR"]),
            ("🇧🇷", &["PT-BR"]),
            ("Movie.Spanish.Latino", &["ES-419"]),
            ("Movie.LATINO", &["ES-419"]),
            ("🇲🇽", &["ES-419"]),
            ("Movie.LATINO.SPA", &["ES-419", "ES"]),
            ("Hindi.Dubbed", &["HI", "DUB"]),
            ("Dual-Audio", &["DUAL"]),
        ];
        for (title, expected) in cases {
            let got = detect_title_languages(title, false);
            let expected: Vec<String> = expected.iter().map(|s| s.to_string()).collect();
            assert_eq!(got, expected, "title {title}");
        }
    }

    #[test]
    fn test_version_badges_language_table_badges() {
        let render_texts = |s: &StreamVersion, raw: &str| -> Vec<String> {
            let ctx = egui::Context::default();
            let out = run_frame(&ctx, Vec2::new(800.0, 200.0), vec![], |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| draw_aiostreams_badges(ui, s, raw));
                });
            });
            collect_output(&out).1.into_iter().map(|t| t.text).collect()
        };

        let mut probed = sample_stream("AIO", "Movie.2024.1080p");
        probed.probed_audio_langs =
            vec!["PT-BR".into(), "ES-419".into(), "JA".into(), "MULTI".into()];
        probed.probed_sub_langs = vec!["ES-419".into()];
        let t_probed = render_texts(&probed, "Movie.2024.1080p");
        for expected in ["PT-BR", "LAT", "JP", "MULTI", "SUB LAT"] {
            assert!(
                t_probed.iter().any(|t| t == expected),
                "missing {expected}: {t_probed:?}"
            );
        }

        let s_title = sample_stream("AIO", "Movie.ENG.SUB.Polish.Latino.1080p");
        let t_title = render_texts(&s_title, "Movie.ENG.SUB.Polish.Latino.1080p");
        for expected in ["EN", "SUB PL", "SUB LAT"] {
            assert!(
                t_title.iter().any(|t| t == expected),
                "missing {expected}: {t_title:?}"
            );
        }
    }

    #[test]
    fn test_find_matching_track_id_region_codes() {
        let tracks = vec![
            TrackOption { id: 1, label: "POR · Portuguese · aac".into(), selected: false },
            TrackOption { id: 2, label: "SPA · Spanish · aac".into(), selected: false },
        ];
        assert_eq!(find_matching_track_id(&tracks, "PT-BR"), Some(1));
        assert_eq!(find_matching_track_id(&tracks, "ES-419"), Some(2));
    }

    #[test]
    fn test_stream_filter_language_badge_and_normalized_terms() {
        let mut s = sample_stream("AIO", "Movie");
        s.probed_audio_langs = vec!["ES-419".into(), "JA".into(), "PT-BR".into()];
        for q in ["lat", "es", "jp", "ja", "pt"] {
            assert!(stream_matches_filter(&s, q), "filter {q} should match");
        }
    }

    #[test]
    fn test_prioritize_sub_langs_normalizes_region_codes() {
        let langs: Vec<String> = ["FR", "DE", "PT-BR", "PT"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let (ordered, _) = prioritize_sub_langs(&langs, "PT");
        assert_eq!(&ordered[..2], &["PT".to_string(), "PT-BR".to_string()]);
    }

    #[test]
    fn test_versions_modal_copia_click_wins_and_filter_matches_probed() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log.clone(), status, nf)));

        let mut s = sample_stream("Jellyfin", "Generic Filename");
        s.has_probed_media_streams = true;
        s.resolution = Some("2160p".into());
        s.video_codec = Some(VideoCodec::Hevc);
        s.audio_codec = Some(AudioCodec::TrueHd);
        s.dynamic_range = DynamicRange::DolbyVision;
        s.dolby_atmos = true;
        s.probed_audio_langs = vec!["IT".into()];
        s.probed_sub_langs = vec!["EN".into()];
        s.probed_audio_channels = Some(8);
        assert!(stream_matches_filter(&s, "4k"));
        assert!(stream_matches_filter(&s, "it"));
        assert!(stream_matches_filter(&s, "dv"));
        assert!(stream_matches_filter(&s, "atmos"));
        assert!(stream_matches_filter(&s, "7.1"));
        assert!(stream_matches_filter(&s, "truehd"));
        assert!(stream_matches_filter(&s, "hevc"));
        assert!(!stream_matches_filter(&s, "dts"));

        app.streams = vec![s];
        app.show_versions_modal = true;
        let ctx = egui::Context::default();
        let out = run_settled_frame(&ctx, Vec2::new(1000.0, 700.0), |ctx| {
            app.render_versions_modal(ctx);
        });
        let (_, texts) = collect_output(&out);
        let copy_pos = texts
            .iter()
            .find(|t| t.text == "Copia")
            .expect("Copia button text")
            .rect
            .center();

        let _ = run_frame(
            &ctx,
            Vec2::new(1000.0, 700.0),
            vec![
                egui::Event::PointerMoved(copy_pos),
                egui::Event::PointerButton {
                    pos: copy_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            |ctx| app.render_versions_modal(ctx),
        );
        let _ = run_frame(
            &ctx,
            Vec2::new(1000.0, 700.0),
            vec![egui::Event::PointerButton {
                pos: copy_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_versions_modal(ctx),
        );

        assert_eq!(app.status_text, "Link copiato");
        assert_ne!(app.view, View::Player, "Copia click must NOT trigger playback");
        assert!(log.call_order.lock().unwrap().is_empty());
    }

    #[test]
    fn test_versions_filter_text_is_vertically_centred() {
        for (filter, wanted) in [
            ("", "Filtra versioni (es. 4K, 1080p, IT, DV, Atmos)..."),
            ("Atmos 4K", "Atmos 4K"),
        ] {
            let log = MockLog::default();
            let status = Arc::new(Mutex::new(PlayerStatus::default()));
            let nf = Arc::new(Mutex::new(None));
            let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
            let mut s = sample_stream("Jellyfin", "Generic Filename");
            s.version_id = Some("v0".into());
            s.has_probed_media_streams = true;
            app.streams = vec![s];
            app.versions_filter = filter.into();
            app.show_versions_modal = true;
            let ctx = egui::Context::default();
            let out = run_settled_frame(&ctx, Vec2::new(1000.0, 700.0), |ctx| {
                app.render_versions_modal(ctx);
            });
            let (rects, texts) = collect_output(&out);
            let text = texts
                .iter()
                .find(|t| t.text == wanted)
                .unwrap_or_else(|| panic!("filter text {wanted:?} not painted"));
            let fields: Vec<Rect> = rects
                .iter()
                .filter(|r| {
                    let h = r.rect.height();
                    h >= 30.0
                        && h <= 38.0
                        && text.rect.min.x >= r.rect.min.x - 0.5
                        && text.rect.max.x <= r.rect.max.x + 0.5
                        && text.rect.min.y >= r.rect.min.y - 0.5
                        && text.rect.max.y <= r.rect.max.y + 0.5
                })
                .map(|r| r.rect)
                .collect();
            assert_eq!(
                fields.len(),
                1,
                "expected exactly one filter field around {wanted:?}, found {}: {:?}",
                fields.len(),
                fields
            );
            let field = fields[0];
            let diff = (text.rect.center().y - field.center().y).abs();
            assert!(
                diff <= 1.0,
                "filter text {wanted:?} not vertically centred: text centre {:.2} (rect {:?}), field centre {:.2} (rect {:?}), diff {:.2}",
                text.rect.center().y,
                text.rect,
                field.center().y,
                field,
                diff
            );
        }
    }

    #[test]
    fn test_settings_modal_allows_combobox_popup_above() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.show_settings_modal = true;
        app.settings_tab = 2;

        let ctx = egui::Context::default();
        let out = run_settled_frame(&ctx, Vec2::new(1000.0, 700.0), |ctx| {
            app.render_settings_modal(ctx);
        });
        let (_, texts) = collect_output(&out);
        let combo_pos = texts
            .iter()
            .find(|t| t.text == "IT")
            .expect("audio ComboBox selected text IT")
            .rect
            .center();

        // Click to open the audio ComboBox popup.
        let _ = run_frame(
            &ctx,
            Vec2::new(1000.0, 700.0),
            vec![
                egui::Event::PointerMoved(combo_pos),
                egui::Event::PointerButton {
                    pos: combo_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            |ctx| app.render_settings_modal(ctx),
        );
        let _ = run_frame(
            &ctx,
            Vec2::new(1000.0, 700.0),
            vec![egui::Event::PointerButton {
                pos: combo_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_settings_modal(ctx),
        );
        let out_open = run_settled_frame(&ctx, Vec2::new(1000.0, 700.0), |ctx| {
            app.render_settings_modal(ctx);
        });
        assert!(ctx.memory(|m| m.any_popup_open()), "Settings ComboBox popup should open");
        let (_, open_texts) = collect_output(&out_open);
        let es_pos = open_texts
            .iter()
            .find(|t| t.text == "ES")
            .expect("ES option should be rendered visibly in ComboBox popup")
            .rect
            .center();

        // Click "ES" in the popup and confirm selection updates default_audio_lang.
        let _ = run_frame(
            &ctx,
            Vec2::new(1000.0, 700.0),
            vec![
                egui::Event::PointerMoved(es_pos),
                egui::Event::PointerButton {
                    pos: es_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            |ctx| app.render_settings_modal(ctx),
        );
        let _ = run_frame(
            &ctx,
            Vec2::new(1000.0, 700.0),
            vec![egui::Event::PointerButton {
                pos: es_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_settings_modal(ctx),
        );
        assert_eq!(app.default_audio_lang, "ES");
    }

    #[test]
    fn test_find_matching_track_id_iso_normalization() {
        let tracks = vec![
            TrackOption { id: 1, label: "ENG · Subtitles · srt".into(), selected: false },
            TrackOption { id: 2, label: "SPA · Español · aac".into(), selected: false },
            TrackOption { id: 3, label: "GER · Deutsch · eac3".into(), selected: false },
            TrackOption { id: 4, label: "JPN · Japanese · flac".into(), selected: false },
            TrackOption { id: 5, label: "FRE · Français · aac".into(), selected: false },
            TrackOption { id: 6, label: "ITA · Italiano · ac3".into(), selected: false },
        ];
        assert_eq!(find_matching_track_id(&tracks, "ES"), Some(2));
        assert_eq!(find_matching_track_id(&tracks, "DE"), Some(3));
        assert_eq!(find_matching_track_id(&tracks, "JA"), Some(4));
        assert_eq!(find_matching_track_id(&tracks, "FR"), Some(5));
        assert_eq!(find_matching_track_id(&tracks, "IT"), Some(6));
        assert_eq!(find_matching_track_id(&tracks, "EN"), Some(1));

        let no_it = vec![TrackOption {
            id: 10,
            label: "ENG · Subtitles · srt".into(),
            selected: false,
        }];
        assert_eq!(find_matching_track_id(&no_it, "IT"), None);
        let no_en = vec![TrackOption {
            id: 11,
            label: "FRE · French · ac3".into(),
            selected: false,
        }];
        assert_eq!(find_matching_track_id(&no_en, "EN"), None);
    }

    #[test]
    fn test_preferred_language_matches_three_letter_track_codes() {
        let table: [(&str, &[&str], &[&str]); 10] = [
            ("SV", &["swe"], &["swedish", "svedese"]),
            ("DA", &["dan"], &["danish", "danese"]),
            ("FI", &["fin"], &["finnish", "finlandese"]),
            ("NO", &["nor", "nob", "nno"], &["norwegian", "norvegese"]),
            ("EL", &["ell", "gre"], &["greek", "greco"]),
            ("HE", &["heb"], &["hebrew", "ebraico"]),
            ("UK", &["ukr"], &["ukrainian", "ucraino"]),
            ("CS", &["ces", "cze"], &["czech", "ceco"]),
            ("RO", &["ron", "rum"], &["romanian", "rumeno"]),
            ("HU", &["hun"], &["hungarian", "ungherese"]),
        ];
        for (option, codes, names) in table {
            assert!(
                AUDIO_LANG_OPTIONS.contains(&option),
                "audio options missing {option}"
            );
            assert!(
                SUB_LANG_OPTIONS.contains(&option),
                "subtitle options missing {option}"
            );
            assert_eq!(
                crate::aiostreams::normalize_lang_code(option),
                option,
                "option {option} must normalize to itself"
            );
            for code in codes {
                assert_eq!(
                    crate::aiostreams::normalize_lang_code(code),
                    option,
                    "code {code} must normalize to {option}"
                );
                assert_eq!(
                    crate::aiostreams::normalize_lang_code(&code.to_uppercase()),
                    option,
                    "code {} must normalize to {option}",
                    code.to_uppercase()
                );
            }
            for name in names {
                let capital = format!("{}{}", &name[..1].to_uppercase(), &name[1..]);
                for spelling in [*name, capital.as_str()] {
                    assert_eq!(
                        crate::aiostreams::normalize_lang_code(spelling),
                        option,
                        "name {spelling} must normalize to {option}"
                    );
                }
            }
            let only_english_audio = vec![TrackOption {
                id: 1,
                label: "ENG · Stereo · aac".into(),
                selected: false,
            }];
            assert_eq!(
                find_matching_track_id(&only_english_audio, option),
                None,
                "no {option} audio track must yield None"
            );
            let only_english_sub = vec![TrackOption {
                id: 1,
                label: "ENG · Forced · subrip".into(),
                selected: false,
            }];
            assert_eq!(
                find_matching_track_id(&only_english_sub, option),
                None,
                "no {option} subtitle track must yield None"
            );
            for code in codes {
                let upper = code.to_uppercase();
                let audio = vec![
                    TrackOption { id: 1, label: "ENG · Stereo · aac".into(), selected: false },
                    TrackOption {
                        id: 2,
                        label: format!("{upper} · Stereo · aac"),
                        selected: false,
                    },
                ];
                assert_eq!(
                    find_matching_track_id(&audio, option),
                    Some(2),
                    "audio code {upper} must match {option}"
                );
                let subs = vec![
                    TrackOption { id: 1, label: "ENG · Forced · subrip".into(), selected: false },
                    TrackOption {
                        id: 2,
                        label: format!("{upper} · Forced · subrip"),
                        selected: false,
                    },
                ];
                assert_eq!(
                    find_matching_track_id(&subs, option),
                    Some(2),
                    "subtitle code {upper} must match {option}"
                );
            }
        }
    }

    #[test]
    fn test_player_ui_safety_order_guard_and_shortcuts() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus {
            state: PlaybackState::Playing,
            position_secs: f64::NAN,
            duration_secs: 0.0,
            tracks: MediaTrackInfo::default(),
        }));
        let nf = Arc::new(Mutex::new(Some(VideoFrame {
            width: 10,
            height: 10,
            rgba: vec![255u8; 5], // malformed length must NOT panic!
        })));
        let mut app = make_test_app(Box::new(MockPlayer::new(log.clone(), status.clone(), nf)));
        app.view = View::Player;
        app.volume = 0.0;
        app.muted = true;
        app.active_stream_title = Some("Un titolo lunghissimo nel player a 900px".into());

        let ctx = egui::Context::default();
        let st = app.poll_player(&ctx);
        let order = log.call_order.lock().unwrap().clone();
        assert_eq!(order, vec!["status", "poll_video_frame"], "status() must run BEFORE poll_video_frame()");
        assert_eq!(app.video_frames_received, 0, "malformed RGBA frame must be dropped safely");

        // Zero-duration drag_stopped must not issue seek.
        app.seek_drag_secs = Some(5.0);
        let _ = run_frame(&ctx, Vec2::new(900.0, 560.0), vec![], |ctx| {
            app.render_player(ctx, &st);
        });

        // Keyboard shortcuts: M unmutes and restores non-zero volume; ArrowRight clamps finite pos; Space pauses.
        let _ = run_frame(
            &ctx,
            Vec2::new(900.0, 560.0),
            vec![
                egui::Event::Key {
                    key: egui::Key::M,
                    physical_key: Some(egui::Key::M),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::Key {
                    key: egui::Key::ArrowRight,
                    physical_key: Some(egui::Key::ArrowRight),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::Key {
                    key: egui::Key::Space,
                    physical_key: Some(egui::Key::Space),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            |ctx| app.render_player(ctx, &st),
        );
        assert!(!app.muted);
        assert!(app.volume >= 50.0, "unmute from 0 must restore non-zero volume");
        assert_eq!(*log.seeks.lock().unwrap(), vec![10.0]);
        assert_eq!(*log.pauses.lock().unwrap(), 1);

        // Space from Ended seeks to 0.0 and plays.
        log.seeks.lock().unwrap().clear();
        let ended_st = PlayerStatus {
            state: PlaybackState::Ended,
            position_secs: 120.0,
            duration_secs: 120.0,
            tracks: MediaTrackInfo::default(),
        };
        let _ = run_frame(
            &ctx,
            Vec2::new(900.0, 560.0),
            vec![egui::Event::Key {
                key: egui::Key::Space,
                physical_key: Some(egui::Key::Space),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_player(ctx, &ended_st),
        );
        assert_eq!(*log.seeks.lock().unwrap(), vec![0.0]);
        assert_eq!(*log.plays.lock().unwrap(), 1);
    }

    #[test]
    fn test_player_hud_title_never_overlaps_audio_combo_at_900x560() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus {
            state: PlaybackState::Paused,
            position_secs: 10.0,
            duration_secs: 120.0,
            tracks: MediaTrackInfo::default(),
        }));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.view = View::Player;
        app.streams = vec![sample_stream("AIO", "Stream")];

        let ctx = egui::Context::default();
        let st = PlayerStatus {
            state: PlaybackState::Paused,
            position_secs: 10.0,
            duration_secs: 120.0,
            tracks: MediaTrackInfo::default(),
        };

        // 1. Wide ASCII uppercase "W".repeat(50) at 900x560
        app.active_stream_title = Some("W".repeat(50));
        app.selected_audio = "ITA · Italiano".into();
        let out_ascii = run_settled_frame(&ctx, Vec2::new(900.0, 560.0), |ctx| {
            app.render_player(ctx, &st);
        });
        let (_, texts_ascii) = collect_output(&out_ascii);
        let audio_lbl = texts_ascii
            .iter()
            .find(|t| t.text.starts_with("Audio:"))
            .expect("Audio ComboBox label");
        let title_lbl = texts_ascii
            .iter()
            .find(|t| t.text.starts_with("WWW"))
            .expect("ASCII HUD title must render");
        assert!(
            title_lbl.rect.right() <= audio_lbl.rect.left() + 0.5,
            "ASCII HUD title overlapped Audio ComboBox: title_right={} > audio_left={}",
            title_lbl.rect.right(),
            audio_lbl.rect.left()
        );

        // 2. Wide CJK title + CJK audio track label at 900x560
        app.active_stream_title = Some("進撃の巨人 劇場版 完結編 4K HDR10+".into());
        app.selected_audio = "日本語・ステレオ音声".into();
        let out_cjk = run_settled_frame(&ctx, Vec2::new(900.0, 560.0), |ctx| {
            app.render_player(ctx, &st);
        });
        let (_, texts_cjk) = collect_output(&out_cjk);
        let audio_cjk = texts_cjk
            .iter()
            .find(|t| t.text.starts_with("Audio:"))
            .expect("CJK Audio ComboBox label");
        let title_cjk = texts_cjk
            .iter()
            .find(|t| t.text.contains("進撃"))
            .expect("CJK HUD title must render");
        assert!(
            title_cjk.rect.right() <= audio_cjk.rect.left() + 0.5,
            "CJK HUD title overlapped Audio ComboBox: title_right={} > audio_left={}",
            title_cjk.rect.right(),
            audio_cjk.rect.left()
        );
    }

    #[test]
    fn test_versions_modal_long_unknown_codec_keeps_copia_clickable_at_900x560() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        let mut s = sample_stream("AIO", "Movie.2024.1080p");
        s.video_codec = Some(VideoCodec::Unknown("X".repeat(120)));
        app.streams = vec![s];
        app.show_versions_modal = true;

        let ctx = egui::Context::default();
        let out = run_settled_frame(&ctx, Vec2::new(900.0, 560.0), |ctx| {
            app.render_versions_modal(ctx);
        });
        let (rects, texts) = collect_output(&out);
        let modal = rects
            .iter()
            .find(|r| r.fill == theme::SURFACE && r.rect.width() > 300.0)
            .expect("versions modal surface")
            .rect;
        assert!(
            modal.right() <= 900.0 + 1.0,
            "versions modal pushed off-screen: right={}",
            modal.right()
        );
        let copia = texts
            .iter()
            .find(|t| t.text == "Copia")
            .expect("Copia button text");
        assert!(
            copia.rect.right() <= modal.right() && copia.rect.right() <= 900.0,
            "Copia pushed off-screen: copia_right={} modal_right={}",
            copia.rect.right(),
            modal.right()
        );
        let copy_pos = copia.rect.center();
        let _ = run_frame(
            &ctx,
            Vec2::new(900.0, 560.0),
            vec![
                egui::Event::PointerMoved(copy_pos),
                egui::Event::PointerButton {
                    pos: copy_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            |ctx| app.render_versions_modal(ctx),
        );
        let _ = run_frame(
            &ctx,
            Vec2::new(900.0, 560.0),
            vec![egui::Event::PointerButton {
                pos: copy_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_versions_modal(ctx),
        );
        assert_eq!(app.status_text, "Link copiato");
    }

    #[test]
    fn test_stale_selected_episode_id_cleared_on_movie_play_and_modal_close() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.items_by_id.insert(
            "m1".into(),
            CatalogItem {
                id: "m1".into(),
                media_type: "movie".into(),
                name: "Film Hero".into(),
                poster: None,
                backdrop: None,
                poster_shape: None,
                description: Some("Descrizione".into()),
                release_info: Some("2024".into()),
                imdb_rating: None,
                progress_percent: None,
                genres: Vec::new(),
                cast: Vec::new(),
                poster_rgba: None,
                resume_position_secs: None,
                ..Default::default()
            },
        );
        app.catalog_rows.insert(
            "movies".into(),
            vec![app.items_by_id.get("m1").unwrap().clone()],
        );

        // 1. Closing detail_modal clears selected_episode_id/label when versions_modal is closed.
        app.selected_item_id = Some("m1".into());
        app.selected_episode_id = Some("ep_stale".into());
        app.selected_episode_label = Some("S01E01".into());
        app.show_detail_modal = true;
        app.show_versions_modal = false;
        let ctx = egui::Context::default();
        let _ = run_frame(
            &ctx,
            Vec2::new(1000.0, 700.0),
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: Some(egui::Key::Escape),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_detail_modal(ctx),
        );
        assert!(!app.show_detail_modal);
        assert!(app.selected_episode_id.is_none());
        assert!(app.selected_episode_label.is_none());

        // 2. Clicking Hero "Riproduci" in render_browse clears stale selected_episode_id.
        app.manifest = Some(Manifest {
            id: "m".into(),
            name: "AIO".into(),
            version: "1.0".into(),
            description: None,
            logo: None,
            types: vec!["movie".into()],
            catalogs: vec![crate::types::CatalogRef {
                media_type: "movie".into(),
                id: "movies".into(),
                name: "Film".into(),
            }],
            search_catalogs: Vec::new(),
        });
        app.view = View::Browse;
        app.selected_episode_id = Some("ep_stale".into());
        app.selected_episode_label = Some("S01E01".into());
        let out = run_settled_frame(&ctx, Vec2::new(1000.0, 700.0), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.render_browse(ui, ctx);
            });
        });
        let (_, texts) = collect_output(&out);
        let play_pos = texts
            .iter()
            .find(|t| t.text == "Riproduci")
            .expect("Hero Riproduci button")
            .rect
            .center();
        let _ = run_frame(
            &ctx,
            Vec2::new(1000.0, 700.0),
            vec![
                egui::Event::PointerMoved(play_pos),
                egui::Event::PointerButton {
                    pos: play_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.render_browse(ui, ctx);
                });
            },
        );
        let _ = run_frame(
            &ctx,
            Vec2::new(1000.0, 700.0),
            vec![egui::Event::PointerButton {
                pos: play_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.render_browse(ui, ctx);
                });
            },
        );
        assert!(
            app.selected_episode_id.is_none(),
            "Hero play_item must clear stale selected_episode_id"
        );
        assert!(app.selected_episode_label.is_none());
    }

    #[test]
    fn test_l1_episodes_loaded_season_guard_l2_video_error_banner_and_l5_logout_reset() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        let ctx = egui::Context::default();

        // L1: Stale EpisodesLoaded for season 1 caches under s1:sea1 without overwriting season 2.
        app.seasons_series_id = Some("s1".into());
        app.selected_season_id = Some("sea2".into());
        app.episodes_loading = true;
        app.episodes = vec![Episode {
            id: "ep_s2".into(),
            season_number: 2,
            episode_number: 1,
            name: "Season 2 Ep 1".into(),
            description: None,
            runtime_minutes: None,
            image_url: None,
            premiere_date: None,
        }];
        let _ = app.tx.send(WorkerMsg::EpisodesLoaded {
            gen: app.generation,
            series_id: "s1".into(),
            season_id: "sea1".into(),
            res: Ok(vec![Episode {
                id: "ep_s1".into(),
                season_number: 1,
                episode_number: 1,
                name: "Season 1 Ep 1".into(),
                description: None,
                runtime_minutes: None,
                image_url: None,
            premiere_date: None,
            }]),
        });
        app.process_messages(&ctx);
        assert_eq!(app.episodes[0].id, "ep_s2");
        assert!(app.episodes_loading);
        assert_eq!(app.episodes_cache["s1:sea1"][0].id, "ep_s1");

        // L2: player_error renders visibly even when video_texture is Some.
        app.view = View::Player;
        app.video_texture = Some(texture_from_rgba(
            &ctx,
            "vid_test",
            &ImageRgba {
                width: 2,
                height: 2,
                pixels: vec![255; 16],
            },
        ));
        app.player_error = Some("Errore seek post-frame".into());
        let st = PlayerStatus {
            state: PlaybackState::Playing,
            position_secs: 5.0,
            duration_secs: 60.0,
            tracks: MediaTrackInfo::default(),
        };
        let out_err = run_settled_frame(&ctx, Vec2::new(900.0, 560.0), |ctx| {
            app.render_player(ctx, &st);
        });
        let (_, err_texts) = collect_output(&out_err);
        assert!(
            err_texts.iter().any(|t| t.text.contains("Errore seek post-frame")),
            "expected error banner even when video_texture is Some"
        );

        // L5: Logout bumps generation and clears the catalog queue and manifest loading.
        app.view = View::Browse;
        app.profile_picked = true;
        app.show_profile_menu = true;
        app.manifest_loading = true;
        app.catalog_queue.clear();
        app.catalog_queue.request("open".to_string());
        app.catalog_queue.next();
        let gen_before = app.generation;
        let out_menu = run_settled_frame(&ctx, Vec2::new(1000.0, 700.0), |ctx| {
            app.render_top_bar(ctx);
        });
        let (_, menu_texts) = collect_output(&out_menu);
        let esci_pos = menu_texts
            .iter()
            .find(|t| t.text == "Disconnetti / Cambia istanza")
            .expect("Logout button in profile menu")
            .rect
            .center();
        let _ = run_frame(
            &ctx,
            Vec2::new(1000.0, 700.0),
            vec![
                egui::Event::PointerMoved(esci_pos),
                egui::Event::PointerButton {
                    pos: esci_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            |ctx| app.render_top_bar(ctx),
        );
        let _ = run_frame(
            &ctx,
            Vec2::new(1000.0, 700.0),
            vec![egui::Event::PointerButton {
                pos: esci_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_top_bar(ctx),
        );
        assert!(app.generation > gen_before);
        assert!(!app.is_loading());
        assert_eq!(app.catalog_queue.open_count(), 0);
        assert_eq!(app.view, View::Login);
    }

    #[test]
    fn test_starting_a_version_remembers_it_for_profile_and_title() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.active_profile_id = Some("p1".into());
        app.versions_item_id = Some("m1".into());

        let mut v1 = sample_stream("Jellyfin", "Movie");
        v1.version_id = Some("v1".into());
        v1.release = Some("r1".into());
        let mut v2 = sample_stream("Torrentio", "Movie");
        v2.version_id = Some("v2".into());
        v2.release = Some("r2".into());
        app.streams = vec![v1.clone(), v2.clone()];

        app.open_and_play(&v2, Some(1));
        assert_eq!(
            app.last_versions["p1"]["m1"],
            LastVersion {
                version_id: Some("v2".into()),
                release: Some("r2".into()),
            }
        );

        app.active_profile_id = Some("p2".into());
        app.open_and_play(&v1, Some(0));

        let mut expected = cache::LastVersions::new();
        expected.entry("p1".into()).or_default().insert(
            "m1".into(),
            LastVersion {
                version_id: Some("v2".into()),
                release: Some("r2".into()),
            },
        );
        expected.entry("p2".into()).or_default().insert(
            "m1".into(),
            LastVersion {
                version_id: Some("v1".into()),
                release: Some("r1".into()),
            },
        );
        assert_eq!(app.last_versions, expected);
    }

    #[test]
    fn test_version_without_identifiers_is_not_remembered() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.active_profile_id = Some("p1".into());
        app.versions_item_id = Some("m1".into());

        let s = sample_stream("Jellyfin", "Movie");
        assert!(s.version_id.is_none() && s.release.is_none());
        app.open_and_play(&s, Some(0));
        assert!(app.last_versions.is_empty());

        let existing = LastVersion {
            version_id: Some("old_v".into()),
            release: Some("old_r".into()),
        };
        app.last_versions
            .entry("p1".into())
            .or_default()
            .insert("m1".into(), existing.clone());
        let s2 = sample_stream("Torrentio", "Movie");
        app.open_and_play(&s2, Some(0));
        assert_eq!(app.last_versions.len(), 1);
        assert_eq!(app.last_versions["p1"].len(), 1);
        assert_eq!(app.last_versions["p1"]["m1"], existing);
    }

    #[test]
    fn test_failed_open_is_not_remembered() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut mp = MockPlayer::new(log, status, nf);
        mp.fail_open = true;
        let mut app = make_test_app(Box::new(mp));
        app.active_profile_id = Some("p1".into());
        app.versions_item_id = Some("m1".into());
        let mut s = sample_stream("Jellyfin", "Movie");
        s.version_id = Some("v1".into());
        s.release = Some("r1".into());

        app.open_and_play(&s, Some(0));
        assert!(app.player_error.is_some());
        assert!(app.last_versions.is_empty());
    }

    #[test]
    fn test_saved_last_versions_contain_no_url_or_api_key() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.active_profile_id = Some("p1".into());
        app.versions_item_id = Some("m1".into());
        let mut s = sample_stream("Jellyfin", "Movie");
        s.url = "https://example.com/v.mkv?api_key=SECRET".into();
        s.version_id = Some("vid-123".into());
        s.release = Some("rel-1".into());
        app.open_and_play(&s, Some(0));

        let dir = std::env::temp_dir().join(format!("streamfast_t3c1_save_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        cache::save_last_versions_in(&dir, &app.last_versions);
        let text = std::fs::read_to_string(dir.join("last_versions.json"))
            .expect("last_versions.json written");
        assert!(text.contains("vid-123"));
        assert!(!text.contains("http"));
        assert!(!text.contains("api_key"));
        assert!(!text.contains("SECRET"));
        assert!(!text.contains("url"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_late_streams_of_another_title_do_not_replace_the_open_list() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.active_profile_id = Some("p1".into());
        let ctx = egui::Context::default();
        app.selected_item_id = Some("B".into());
        app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
        // B is marked as already being fetched, so load_streams returns before starting a thread (no network).
        app.streams_fetching_id = Some("B".into());
        app.load_streams("movie", "B", "Film B", "2024", &ctx);
        assert!(app.show_versions_modal);
        assert!(app.streams_loading);
        assert_eq!(app.versions_item_id.as_deref(), Some("B"));

        let mut a1 = sample_stream("Jellyfin", "Movie A");
        a1.version_id = Some("va".into());
        a1.release = Some("ra".into());
        app.tx
            .send(WorkerMsg::StreamsLoaded {
                gen: app.generation,
                item_id: "A".into(),
                res: Ok(vec![a1]),
            })
            .unwrap();
        app.process_messages(&ctx);
        assert!(app.streams.is_empty());
        assert!(app.streams_loading);
        assert_eq!(app.versions_item_id.as_deref(), Some("B"));
        assert!(app.streams_cache.contains_key("A"));

        let mut b1 = sample_stream("Jellyfin", "Movie B");
        b1.version_id = Some("vb".into());
        b1.release = Some("rb".into());
        let b2 = sample_stream("Torrentio", "Movie B");
        app.tx
            .send(WorkerMsg::StreamsLoaded {
                gen: app.generation,
                item_id: "B".into(),
                res: Ok(vec![b1.clone(), b2]),
            })
            .unwrap();
        app.process_messages(&ctx);
        assert_eq!(app.streams.len(), 2);
        assert!(!app.streams_loading);
        assert_eq!(app.versions_item_id.as_deref(), Some("B"));

        app.open_and_play(&b1, Some(0));
        assert_eq!(
            app.last_versions["p1"]["B"],
            LastVersion {
                version_id: Some("vb".into()),
                release: Some("rb".into()),
            }
        );
        assert!(!app.last_versions["p1"].contains_key("A"));
    }

    #[test]
    fn test_episode_picked_after_reopening_the_list_is_remembered_for_the_episode() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.active_profile_id = Some("p1".into());
        app.selected_item_id = Some("series1".into());
        app.selected_episode_id = Some("ep1".into());

        let mut first = sample_stream("Jellyfin", "Prima versione");
        first.version_id = Some("v1".into());
        first.release = Some("r1".into());
        let mut second = sample_stream("Torrentio", "Seconda versione");
        second.version_id = Some("v2".into());
        second.release = Some("r2".into());
        app.streams_cache
            .insert("ep1".into(), vec![first.clone(), second.clone()]);

        let ctx = egui::Context::default();
        app.load_streams("series", "ep1", "S01E01 · Episodio", "2024", &ctx);
        app.open_and_play(&first, Some(0));

        // What closing the versions list does.
        app.show_versions_modal = false;
        app.selected_episode_id = None;
        app.selected_episode_label = None;

        app.show_versions_modal = true;
        let out = run_settled_frame(&ctx, Vec2::new(1000.0, 700.0), |ctx| {
            app.render_versions_modal(ctx);
        });
        let (_, texts) = collect_output(&out);
        let second_pos = texts
            .iter()
            .find(|t| t.text == "Seconda versione")
            .expect("second version headline")
            .rect
            .center();
        let _ = run_frame(
            &ctx,
            Vec2::new(1000.0, 700.0),
            vec![
                egui::Event::PointerMoved(second_pos),
                egui::Event::PointerButton {
                    pos: second_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            |ctx| app.render_versions_modal(ctx),
        );
        let _ = run_frame(
            &ctx,
            Vec2::new(1000.0, 700.0),
            vec![egui::Event::PointerButton {
                pos: second_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_versions_modal(ctx),
        );
        assert_eq!(
            app.last_versions["p1"]["ep1"],
            LastVersion {
                version_id: Some("v2".into()),
                release: Some("r2".into()),
            }
        );
        assert!(!app.last_versions["p1"].contains_key("series1"));
    }

    #[test]
    fn test_cached_list_cancels_pending_auto_play_of_another_title() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log.clone(), status, nf)));
        app.auto_play_first_stream = false;
        app.pending_auto_play_item_id = Some("A".into());

        let b1 = sample_stream("Jellyfin", "Movie B");
        app.streams_cache.insert("B".into(), vec![b1]);
        let ctx = egui::Context::default();
        app.load_streams("movie", "B", "Film B", "2024", &ctx);
        assert_eq!(app.versions_item_id.as_deref(), Some("B"));
        assert_eq!(app.streams.len(), 1);

        let a1 = sample_stream("Torrentio", "Movie A");
        app.tx
            .send(WorkerMsg::StreamsLoaded {
                gen: app.generation,
                item_id: "A".into(),
                res: Ok(vec![a1]),
            })
            .unwrap();
        app.process_messages(&ctx);

        assert!(
            log.call_order.lock().unwrap().iter().all(|c| *c != "open"),
            "pending auto-play of A must be cancelled by B's cached list"
        );
        assert_eq!(app.streams.len(), 1);
        assert_eq!(app.versions_item_id.as_deref(), Some("B"));
        assert!(app.pending_auto_play_item_id.is_none());
    }

    #[test]
    fn test_logout_from_settings_clears_last_versions() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.last_versions.entry("p1".into()).or_default().insert(
            "m1".into(),
            LastVersion {
                version_id: Some("v1".into()),
                release: Some("r1".into()),
            },
        );
        app.show_settings_modal = true;
        app.settings_tab = 5;
        let ctx = egui::Context::default();
        let out = run_settled_frame(&ctx, Vec2::new(1000.0, 700.0), |ctx| {
            app.render_settings_modal(ctx);
        });
        let (_, texts) = collect_output(&out);
        let logout_pos = texts
            .iter()
            .find(|t| t.text == "Disconnetti")
            .expect("Disconnetti button in settings tab 5")
            .rect
            .center();
        let _ = run_frame(
            &ctx,
            Vec2::new(1000.0, 700.0),
            vec![
                egui::Event::PointerMoved(logout_pos),
                egui::Event::PointerButton {
                    pos: logout_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            |ctx| app.render_settings_modal(ctx),
        );
        let _ = run_frame(
            &ctx,
            Vec2::new(1000.0, 700.0),
            vec![egui::Event::PointerButton {
                pos: logout_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_settings_modal(ctx),
        );
        assert!(app.last_versions.is_empty());
        assert_eq!(app.mode, AppMode::MockDemo);
    }

    fn image_cache_test_dir(name: &str) -> PathBuf {
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let d = base.join(format!(
            "sf_ui_image_cache_{name}_{}_{}",
            std::process::id(),
            WATCH_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn inject_image_cache(app: &mut StreamFastApp, dir: &std::path::Path) -> Arc<ImageCache> {
        let cache = Arc::new(ImageCache::new(dir.to_path_buf()));
        let ticket = cache.ticket();
        cache.save("https://example.com/poster.png", b"PNGDATA", ticket);
        assert!(
            std::fs::read_dir(dir.join("images"))
                .map(|mut it| it.next().is_some())
                .unwrap_or(false),
            "injected cache must hold an image"
        );
        app.image_cache = Some(Arc::clone(&cache));
        cache
    }

    fn wait_images_empty(dir: &std::path::Path) {
        let images = dir.join("images");
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let empty = std::fs::read_dir(&images)
                .map(|mut it| it.next().is_none())
                .unwrap_or(true);
            if empty {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("image cache folder was not emptied: {}", images.display());
    }

    #[test]
    fn test_image_cache_clear_buttons_empty_folder() {
        // Svuota cache in settings tab 6.
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        let dir = image_cache_test_dir("svuota");
        let _ = inject_image_cache(&mut app, &dir);
        app.show_settings_modal = true;
        app.settings_tab = 6;
        let ctx = egui::Context::default();
        click_button_text_pos(&ctx, Vec2::new(1000.0, 700.0), "Svuota cache", |ctx| {
            app.render_settings_modal(ctx)
        });
        wait_images_empty(&dir);
        assert_eq!(app.mode, AppMode::MockDemo);
        let _ = std::fs::remove_dir_all(&dir);

        // Disconnetti in the profile menu.
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        let dir = image_cache_test_dir("menu_logout");
        let _ = inject_image_cache(&mut app, &dir);
        app.show_profile_menu = true;
        let ctx = egui::Context::default();
        click_button_text_pos(
            &ctx,
            Vec2::new(1000.0, 700.0),
            "Disconnetti / Cambia istanza",
            |ctx| app.render_top_bar(ctx),
        );
        wait_images_empty(&dir);
        assert_eq!(app.mode, AppMode::MockDemo);
        let _ = std::fs::remove_dir_all(&dir);

        // Disconnetti in settings tab 5.
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        let dir = image_cache_test_dir("settings_logout");
        let _ = inject_image_cache(&mut app, &dir);
        app.show_settings_modal = true;
        app.settings_tab = 5;
        let ctx = egui::Context::default();
        click_button_text_pos(&ctx, Vec2::new(1000.0, 700.0), "Disconnetti", |ctx| {
            app.render_settings_modal(ctx)
        });
        wait_images_empty(&dir);
        assert_eq!(app.mode, AppMode::MockDemo);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[derive(Clone, Copy)]
    enum ListArrivalPath {
        Cache,
        Arrival,
    }

    fn make_versions(count: usize) -> Vec<StreamVersion> {
        (1..=count)
            .map(|i| {
                let mut s = sample_stream("Jellyfin", &format!("Versione {i}"));
                s.version_id = Some(format!("v{i}"));
                s.release = Some(format!("r{i}"));
                s
            })
            .collect()
    }

    fn painted_text_with_clips(output: &egui::FullOutput, wanted: &str) -> Vec<(Rect, Rect)> {
        fn walk(shape: &egui::epaint::Shape, wanted: &str, out: &mut Vec<Rect>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    if t.galley.job.text == wanted {
                        out.push(Rect::from_min_size(t.pos, t.galley.size()));
                    }
                }
                egui::epaint::Shape::Vec(v) => {
                    for inner in v {
                        walk(inner, wanted, out);
                    }
                }
                _ => {}
            }
        }
        let mut pairs = Vec::new();
        for cs in &output.shapes {
            let mut rects = Vec::new();
            walk(&cs.shape, wanted, &mut rects);
            for r in rects {
                pairs.push((r, cs.clip_rect));
            }
        }
        pairs
    }

    fn rect_inside_clip(rect: Rect, clip: Rect) -> bool {
        rect.min.x >= clip.min.x - 0.5
            && rect.min.y >= clip.min.y - 0.5
            && rect.max.x <= clip.max.x + 0.5
            && rect.max.y <= clip.max.y + 0.5
    }

    fn clipped_leaves<'a>(
        shape: &'a egui::epaint::Shape,
        clip: Rect,
        out: &mut Vec<(&'a egui::epaint::Shape, Rect)>,
    ) {
        match shape {
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    clipped_leaves(inner, clip, out);
                }
            }
            _ => out.push((shape, clip)),
        }
    }

    fn open_list_through_app(
        path: ListArrivalPath,
        auto_play: bool,
        last: Option<LastVersion>,
    ) -> (StreamFastApp, MockLog) {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log.clone(), status, nf)));
        app.active_profile_id = Some("p1".into());
        app.auto_play_first_stream = auto_play;
        if let Some(last) = last {
            app.last_versions
                .entry("p1".into())
                .or_default()
                .insert("m1".into(), last);
        }
        let versions = make_versions(3);
        let ctx = egui::Context::default();
        match path {
            ListArrivalPath::Cache => {
                app.streams_cache.insert("m1".into(), versions);
                app.load_streams("movie", "m1", "Film", "2024", &ctx);
            }
            ListArrivalPath::Arrival => {
                app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
                app.streams_fetching_id = Some("m1".into());
                app.load_streams("movie", "m1", "Film", "2024", &ctx);
                app.tx
                    .send(WorkerMsg::StreamsLoaded {
                        gen: app.generation,
                        item_id: "m1".into(),
                        res: Ok(versions),
                    })
                    .unwrap();
                app.process_messages(&ctx);
            }
        }
        (app, log)
    }

    #[test]
    fn test_find_last_version_prefers_version_id_over_earlier_release() {
        let mut earlier = sample_stream("Jellyfin", "A");
        earlier.version_id = Some("other".into());
        earlier.release = Some("Release.One".into());
        let mut later = sample_stream("Torrentio", "B");
        later.version_id = Some("wanted".into());
        later.release = Some("Release.Two".into());
        let streams = vec![earlier, later];
        let last = LastVersion {
            version_id: Some("wanted".into()),
            release: Some("Release.One".into()),
        };
        assert_eq!(find_last_version(&streams, &last), Some(1));

        // The version id changed but the release matches ignoring case.
        let mut changed = sample_stream("Torrentio", "B");
        changed.version_id = Some("new-id".into());
        changed.release = Some("Release.One".into());
        let streams = vec![changed];
        let last = LastVersion {
            version_id: Some("old-id".into()),
            release: Some("release.one".into()),
        };
        assert_eq!(find_last_version(&streams, &last), Some(0));

        let last = LastVersion {
            version_id: Some("absent".into()),
            release: Some("absent".into()),
        };
        assert_eq!(find_last_version(&streams, &last), None);

        // Both sides None never match.
        let bare = sample_stream("Jellyfin", "Bare");
        assert!(bare.version_id.is_none() && bare.release.is_none());
        let streams = vec![bare];
        let last = LastVersion {
            version_id: None,
            release: None,
        };
        assert_eq!(find_last_version(&streams, &last), None);
    }

    #[test]
    fn test_start_index_rule_for_each_combination() {
        let streams = make_versions(3);
        let remembered = LastVersion {
            version_id: Some("v2".into()),
            release: Some("r2".into()),
        };
        let missing = LastVersion {
            version_id: Some("gone".into()),
            release: Some("gone".into()),
        };
        let empty: Vec<StreamVersion> = Vec::new();

        for auto in [false, true] {
            for resume in [false, true] {
                // Remembered and still in the list.
                let expected = if auto || resume { Some(1) } else { None };
                assert_eq!(
                    start_index(&streams, Some(&remembered), auto, resume),
                    expected,
                    "remembered present auto={auto} resume={resume}"
                );
                // Remembered but gone from the list.
                assert_eq!(
                    start_index(&streams, Some(&missing), auto, resume),
                    None,
                    "remembered gone auto={auto} resume={resume}"
                );
                // Nothing remembered.
                let expected = if auto { Some(0) } else { None };
                assert_eq!(
                    start_index(&streams, None, auto, resume),
                    expected,
                    "nothing remembered auto={auto} resume={resume}"
                );
                // Empty list.
                assert_eq!(
                    start_index(&empty, None, auto, resume),
                    None,
                    "empty auto={auto} resume={resume}"
                );
                assert_eq!(
                    start_index(&empty, Some(&remembered), auto, resume),
                    None,
                    "empty remembered auto={auto} resume={resume}"
                );
            }
        }
    }

    fn assert_last_version_rule_through_app(path: ListArrivalPath) {
        let remembered = LastVersion {
            version_id: Some("v2".into()),
            release: Some("r2".into()),
        };
        let ctx = egui::Context::default();
        let size = Vec2::new(1000.0, 700.0);

        // Remembered and present, auto-play on: that version starts, list closed.
        let (app, log) = open_list_through_app(path, true, Some(remembered.clone()));
        assert_eq!(app.active_stream_idx, Some(1));
        assert!(!app.show_versions_modal);
        assert!(log.call_order.lock().unwrap().iter().any(|c| *c == "open"));

        // Remembered and present, auto-play off: nothing starts, list open, label on its row.
        let (mut app, log) = open_list_through_app(path, false, Some(remembered));
        assert!(app.active_stream_idx.is_none());
        assert!(app.show_versions_modal);
        assert!(log.call_order.lock().unwrap().iter().all(|c| *c != "open"));
        let out = run_settled_frame(&ctx, size, |ctx| app.render_versions_modal(ctx));
        let badges = painted_text_with_clips(&out, "Ultima versione");
        assert_eq!(badges.len(), 1, "exactly one Ultima versione label");
        let badge = badges[0].0;
        let head1 = painted_text_with_clips(&out, "Versione 1")[0].0;
        let head2 = painted_text_with_clips(&out, "Versione 2")[0].0;
        let head3 = painted_text_with_clips(&out, "Versione 3")[0].0;
        assert!((badge.left() - head2.left()).abs() < 16.0);
        assert!(badge.top() > head1.bottom());
        assert!(badge.top() > head2.top() && badge.bottom() < head3.top());

        // Remembered but gone, auto-play on: nothing starts, list open, no label.
        let gone = LastVersion {
            version_id: Some("missing".into()),
            release: Some("missing".into()),
        };
        let (mut app, log) = open_list_through_app(path, true, Some(gone));
        assert!(app.active_stream_idx.is_none());
        assert!(app.show_versions_modal);
        assert!(log.call_order.lock().unwrap().iter().all(|c| *c != "open"));
        let out = run_settled_frame(&ctx, size, |ctx| app.render_versions_modal(ctx));
        assert!(painted_text_with_clips(&out, "Ultima versione").is_empty());

        // Nothing remembered, auto-play on: the first starts.
        let (app, log) = open_list_through_app(path, true, None);
        assert_eq!(app.active_stream_idx, Some(0));
        assert!(!app.show_versions_modal);
        assert!(log.call_order.lock().unwrap().iter().any(|c| *c == "open"));

        // Nothing remembered, auto-play off: nothing starts, list open, no label.
        let (mut app, log) = open_list_through_app(path, false, None);
        assert!(app.active_stream_idx.is_none());
        assert!(app.show_versions_modal);
        assert!(log.call_order.lock().unwrap().iter().all(|c| *c != "open"));
        let out = run_settled_frame(&ctx, size, |ctx| app.render_versions_modal(ctx));
        assert!(painted_text_with_clips(&out, "Ultima versione").is_empty());
    }

    #[test]
    fn test_cached_list_follows_last_version_rule() {
        assert_last_version_rule_through_app(ListArrivalPath::Cache);
    }

    #[test]
    fn test_arriving_list_follows_last_version_rule() {
        assert_last_version_rule_through_app(ListArrivalPath::Arrival);
    }

    #[test]
    fn test_last_version_of_another_profile_or_title_is_not_used() {
        let ctx = egui::Context::default();
        let size = Vec2::new(1000.0, 700.0);
        let remembered_v3 = LastVersion {
            version_id: Some("v3".into()),
            release: Some("r3".into()),
        };

        // Another profile's memory for this title, and another title's memory for this
        // profile, are both ignored.
        for (profile, setting_profile) in [(Some("p1"), Some("p1")), (None, Some("p1"))] {
            let log = MockLog::default();
            let status = Arc::new(Mutex::new(PlayerStatus::default()));
            let nf = Arc::new(Mutex::new(None));
            let mut app = make_test_app(Box::new(MockPlayer::new(log.clone(), status, nf)));
            app.active_profile_id = setting_profile.map(str::to_string);
            app.auto_play_first_stream = true;
            app.last_versions
                .entry("p2".into())
                .or_default()
                .insert("m1".into(), remembered_v3.clone());
            app.last_versions
                .entry("p1".into())
                .or_default()
                .insert("m2".into(), remembered_v3.clone());
            app.streams_cache.insert("m1".into(), make_versions(3));
            app.load_streams("movie", "m1", "Film", "2024", &ctx);
            assert_eq!(
                app.active_stream_idx,
                Some(0),
                "profile {profile:?} must not use another profile's or title's memory"
            );
            assert!(log.call_order.lock().unwrap().iter().any(|c| *c == "open"));

            // With auto-play off the list opens and shows no label.
            let log = MockLog::default();
            let status = Arc::new(Mutex::new(PlayerStatus::default()));
            let nf = Arc::new(Mutex::new(None));
            let mut app = make_test_app(Box::new(MockPlayer::new(log.clone(), status, nf)));
            app.active_profile_id = setting_profile.map(str::to_string);
            app.auto_play_first_stream = false;
            app.last_versions
                .entry("p2".into())
                .or_default()
                .insert("m1".into(), remembered_v3.clone());
            app.last_versions
                .entry("p1".into())
                .or_default()
                .insert("m2".into(), remembered_v3.clone());
            app.streams_cache.insert("m1".into(), make_versions(3));
            app.load_streams("movie", "m1", "Film", "2024", &ctx);
            assert!(app.show_versions_modal);
            assert!(log.call_order.lock().unwrap().iter().all(|c| *c != "open"));
            let out = run_settled_frame(&ctx, size, |ctx| app.render_versions_modal(ctx));
            assert!(painted_text_with_clips(&out, "Ultima versione").is_empty());
        }
    }

    #[test]
    fn test_versions_list_opens_at_last_version_and_keeps_user_scroll() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.active_profile_id = Some("p1".into());
        app.auto_play_first_stream = false;
        app.last_versions.entry("p1".into()).or_default().insert(
            "m1".into(),
            LastVersion {
                version_id: Some("v30".into()),
                release: Some("r30".into()),
            },
        );
        app.streams_cache.insert("m1".into(), make_versions(30));
        let ctx = egui::Context::default();
        let size = Vec2::new(1000.0, 700.0);

        // Closed for one frame, then opened.
        let _ = run_frame(&ctx, size, vec![], |ctx| app.render_versions_modal(ctx));
        assert!(app.versions_scroll_pending);
        app.load_streams("movie", "m1", "Film", "2024", &ctx);
        assert!(app.show_versions_modal);
        let out = run_settled_frame(&ctx, size, |ctx| app.render_versions_modal(ctx));
        assert!(!app.versions_scroll_pending);

        let badges = painted_text_with_clips(&out, "Ultima versione");
        assert_eq!(badges.len(), 1, "exactly one Ultima versione label");
        let (badge, badge_clip) = badges[0];
        assert!(rect_inside_clip(badge, badge_clip));
        let headline30 = painted_text_with_clips(&out, "Versione 30");
        assert_eq!(headline30.len(), 1);
        let (h30, h30_clip) = headline30[0];
        assert!(rect_inside_clip(h30, h30_clip));
        assert!((badge.left() - h30.left()).abs() < 16.0);
        assert!(badge.top() > h30.top() && badge.top() < h30.bottom() + 80.0);

        // The user scrolls up with the wheel; the list stays where it was left.
        let list_point = Pos2::new(500.0, 350.0);
        let _ = run_frame(
            &ctx,
            size,
            vec![egui::Event::PointerMoved(list_point)],
            |ctx| app.render_versions_modal(ctx),
        );
        let _ = run_frame(
            &ctx,
            size,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, 5000.0),
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_versions_modal(ctx),
        );
        let out = run_settled_frame(&ctx, size, |ctx| app.render_versions_modal(ctx));
        let row0 = painted_text_with_clips(&out, "Versione 1");
        assert_eq!(row0.len(), 1);
        assert!(
            rect_inside_clip(row0[0].0, row0[0].1),
            "row 0 headline must be visible after scrolling up"
        );
        let out = run_settled_frame(&ctx, size, |ctx| app.render_versions_modal(ctx));
        let row0 = painted_text_with_clips(&out, "Versione 1");
        assert_eq!(row0.len(), 1);
        assert!(
            rect_inside_clip(row0[0].0, row0[0].1),
            "list must not jump back to the remembered row"
        );

        // A second title with nothing remembered opens at its first row even though
        // the previous list was scrolled to the bottom.
        let _ = run_frame(
            &ctx,
            size,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_versions_modal(ctx),
        );
        assert!(!app.show_versions_modal);
        let _ = run_frame(&ctx, size, vec![], |ctx| app.render_versions_modal(ctx));
        assert!(app.versions_scroll_pending);
        app.streams_cache.insert("m2".into(), make_versions(30));
        app.load_streams("movie", "m2", "Film 2", "2024", &ctx);
        assert!(app.show_versions_modal);
        let out = run_settled_frame(&ctx, size, |ctx| app.render_versions_modal(ctx));
        assert!(!app.versions_scroll_pending);
        assert!(painted_text_with_clips(&out, "Ultima versione").is_empty());
        let row0 = painted_text_with_clips(&out, "Versione 1");
        assert_eq!(row0.len(), 1);
        assert!(
            rect_inside_clip(row0[0].0, row0[0].1),
            "second title must open at its first row"
        );
    }

    #[test]
    fn test_loading_versions_list_scrolls_to_remembered_row_when_list_arrives() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.active_profile_id = Some("p1".into());
        app.auto_play_first_stream = false;
        app.last_versions.entry("p1".into()).or_default().insert(
            "m1".into(),
            LastVersion {
                version_id: Some("v30".into()),
                release: Some("r30".into()),
            },
        );
        app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
        // Already being fetched, so load_streams returns before spawning a thread.
        app.streams_fetching_id = Some("m1".into());
        let ctx = egui::Context::default();
        let size = Vec2::new(1000.0, 700.0);
        app.load_streams("movie", "m1", "Film", "2024", &ctx);
        assert!(app.streams_loading);
        assert!(app.show_versions_modal);

        // Let egui's Area sizing pass finish, then check a few spinner frames.
        let _ = run_frame(&ctx, size, vec![], |ctx| app.render_versions_modal(ctx));
        let _ = run_frame(&ctx, size, vec![], |ctx| app.render_versions_modal(ctx));
        for _ in 0..3 {
            let out = run_frame(&ctx, size, vec![], |ctx| app.render_versions_modal(ctx));
            let (_, texts) = collect_output(&out);
            assert!(
                texts.iter().any(|t| t.text.contains("Ricerca stream")),
                "spinner text missing: {:?}",
                texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
            );
            assert!(app.versions_scroll_pending);
        }

        app.tx
            .send(WorkerMsg::StreamsLoaded {
                gen: app.generation,
                item_id: "m1".into(),
                res: Ok(make_versions(30)),
            })
            .unwrap();
        app.process_messages(&ctx);
        assert!(!app.streams_loading);
        assert_eq!(app.streams.len(), 30);

        let out = run_settled_frame(&ctx, size, |ctx| app.render_versions_modal(ctx));
        assert!(!app.versions_scroll_pending);
        let badges = painted_text_with_clips(&out, "Ultima versione");
        assert_eq!(badges.len(), 1, "label must be visible after the list arrives");
        assert!(rect_inside_clip(badges[0].0, badges[0].1));
    }

    fn make_resume_card_item(id: &str, media_type: &str, name: &str) -> CatalogItem {
        CatalogItem {
            id: id.into(),
            media_type: media_type.into(),
            name: name.into(),
            poster: None,
            backdrop: None,
            poster_shape: None,
            description: Some("Descrizione".into()),
            release_info: Some("2024".into()),
            imdb_rating: None,
            progress_percent: None,
            genres: Vec::new(),
            cast: Vec::new(),
            poster_rgba: None,
            resume_position_secs: None,
            ..Default::default()
        }
    }

    fn add_resume_card_fixture(app: &mut StreamFastApp) {
        app.active_profile_id = Some("p1".into());
        app.nav = NavFilter::Home;
        app.view = View::Browse;
        let hero = make_resume_card_item("m1", "movie", "Film Hero");
        let resume = make_resume_card_item("m2", "movie", "Film Ripresa");
        app.items_by_id.insert("m1".into(), hero.clone());
        app.items_by_id.insert("m2".into(), resume.clone());
        app.catalog_rows.insert("movies".into(), vec![hero]);
        app.resume_items.push(resume);
        app.manifest = Some(Manifest {
            id: "m".into(),
            name: "AIO".into(),
            version: "1.0".into(),
            description: None,
            logo: None,
            types: vec!["movie".into()],
            catalogs: vec![crate::types::CatalogRef {
                media_type: "movie".into(),
                id: "movies".into(),
                name: "Film".into(),
            }],
            search_catalogs: Vec::new(),
        });
    }

    fn make_resume_card_app_full(
        auto_play: bool,
    ) -> (
        StreamFastApp,
        MockLog,
        Arc<Mutex<PlayerStatus>>,
        Arc<Mutex<Option<VideoFrame>>>,
    ) {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(
            log.clone(),
            Arc::clone(&status),
            Arc::clone(&nf),
        )));
        add_resume_card_fixture(&mut app);
        app.auto_play_first_stream = auto_play;
        (app, log, status, nf)
    }

    fn make_resume_card_app(auto_play: bool) -> (StreamFastApp, MockLog) {
        let (app, log, _, _) = make_resume_card_app_full(auto_play);
        (app, log)
    }

    fn click_text(
        ctx: &egui::Context,
        size: Vec2,
        wanted: &str,
        frame: impl FnMut(&egui::Context),
    ) {
        let _ = click_text_release(ctx, size, wanted, frame);
    }

    fn click_text_release(
        ctx: &egui::Context,
        size: Vec2,
        wanted: &str,
        mut frame: impl FnMut(&egui::Context),
    ) -> egui::FullOutput {
        let out = run_settled_frame(ctx, size, &mut frame);
        let (_, texts) = collect_output(&out);
        let pos = texts
            .iter()
            .find(|t| t.text == wanted)
            .unwrap_or_else(|| panic!("text {wanted:?} not painted"))
            .rect
            .center();
        let _ = run_frame(ctx, size, vec![egui::Event::PointerMoved(pos)], &mut frame);
        let _ = run_frame(
            ctx,
            size,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut frame,
        );
        run_frame(
            ctx,
            size,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut frame,
        )
    }

    fn click_browse_text(
        app: &mut StreamFastApp,
        ctx: &egui::Context,
        size: Vec2,
        wanted: &str,
    ) {
        click_text(ctx, size, wanted, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.render_browse(ui, ctx);
            });
        });
    }

    fn deliver_streams(
        app: &mut StreamFastApp,
        ctx: &egui::Context,
        item_id: &str,
        res: Result<Vec<StreamVersion>, String>,
    ) {
        app.tx
            .send(WorkerMsg::StreamsLoaded {
                gen: app.generation,
                item_id: item_id.to_string(),
                res,
            })
            .unwrap();
        app.process_messages(ctx);
    }

    fn mock_player_opened(log: &MockLog) -> bool {
        log.call_order.lock().unwrap().iter().any(|c| *c == "open")
    }

    fn key_event(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn is_waiting_for(app: &StreamFastApp, item_id: &str) -> bool {
        app.start_screen
            .as_ref()
            .is_some_and(|s| !s.opened && s.item_id == item_id)
    }

    fn is_opened_for(app: &StreamFastApp, item_id: &str) -> bool {
        app.start_screen
            .as_ref()
            .is_some_and(|s| s.opened && s.item_id == item_id)
    }

    fn remembered_v2() -> LastVersion {
        LastVersion {
            version_id: Some("v2".into()),
            release: Some("r2".into()),
        }
    }

    fn start_screen_app_cached(
        auto_play: bool,
        last: Option<LastVersion>,
    ) -> (
        StreamFastApp,
        MockLog,
        Arc<Mutex<PlayerStatus>>,
        Arc<Mutex<Option<VideoFrame>>>,
    ) {
        let (mut app, log, status, nf) = make_resume_card_app_full(auto_play);
        if let Some(last) = last {
            app.last_versions
                .entry("p1".into())
                .or_default()
                .insert("m2".into(), last);
        }
        app.streams_cache.insert("m2".into(), make_versions(3));
        (app, log, status, nf)
    }

    fn start_screen_app_arrival(
        auto_play: bool,
        last: Option<LastVersion>,
    ) -> (
        StreamFastApp,
        MockLog,
        Arc<Mutex<PlayerStatus>>,
        Arc<Mutex<Option<VideoFrame>>>,
    ) {
        let (mut app, log, status, nf) = make_resume_card_app_full(auto_play);
        if let Some(last) = last {
            app.last_versions
                .entry("p1".into())
                .or_default()
                .insert("m2".into(), last);
        }
        app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
        app.streams_fetching_id = Some("m2".into());
        (app, log, status, nf)
    }

    fn painted_texts(out: &egui::FullOutput) -> Vec<String> {
        let (_, texts) = collect_output(out);
        texts.into_iter().map(|t| t.text).collect()
    }

    fn assert_start_screen_painted(out: &egui::FullOutput, title: &str) {
        let texts = painted_texts(out);
        assert!(
            texts.iter().any(|t| t == "Annulla"),
            "missing Annulla: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == title),
            "missing title {title:?}: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "Avvio del video..."),
            "missing start label: {texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t == "Aggiorna"),
            "versions window was painted: {texts:?}"
        );
    }

    fn painted_texture_ids(out: &egui::FullOutput) -> Vec<egui::TextureId> {
        fn walk(shape: &egui::epaint::Shape, out: &mut Vec<egui::TextureId>) {
            match shape {
                egui::epaint::Shape::Mesh(m) => out.push(m.texture_id),
                egui::epaint::Shape::Rect(r)
                    if r.fill_texture_id != egui::TextureId::default() =>
                {
                    out.push(r.fill_texture_id)
                }
                egui::epaint::Shape::Vec(v) => {
                    for inner in v {
                        walk(inner, out);
                    }
                }
                _ => {}
            }
        }
        let mut ids = Vec::new();
        for cs in &out.shapes {
            walk(&cs.shape, &mut ids);
        }
        ids
    }

    fn player_key_state(
        app: &StreamFastApp,
        log: &MockLog,
    ) -> (usize, usize, Vec<f64>, Vec<bool>, Vec<f64>, bool, bool) {
        (
            *log.plays.lock().unwrap(),
            *log.pauses.lock().unwrap(),
            log.seeks.lock().unwrap().clone(),
            log.mutes.lock().unwrap().clone(),
            log.volumes.lock().unwrap().clone(),
            app.muted,
            app.is_fullscreen,
        )
    }

    fn open_resume_card(
        path: ListArrivalPath,
        auto_play: bool,
        last: Option<LastVersion>,
    ) -> (StreamFastApp, MockLog, egui::Context) {
        let (mut app, log) = make_resume_card_app(auto_play);
        if let Some(last) = last {
            app.last_versions
                .entry("p1".into())
                .or_default()
                .insert("m2".into(), last);
        }
        match path {
            ListArrivalPath::Cache => {
                app.streams_cache.insert("m2".into(), make_versions(3));
            }
            ListArrivalPath::Arrival => {
                app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
                app.streams_fetching_id = Some("m2".into());
            }
        }
        let ctx = egui::Context::default();
        click_browse_text(&mut app, &ctx, Vec2::new(1000.0, 1400.0), "Film Ripresa");
        (app, log, ctx)
    }

    fn assert_resume_card_start_rules(path: ListArrivalPath) {
        let remembered = LastVersion {
            version_id: Some("v2".into()),
            release: Some("r2".into()),
        };
        let gone = LastVersion {
            version_id: Some("missing".into()),
            release: Some("missing".into()),
        };

        // Remembered and present: the remembered version starts with auto-play off and on.
        for auto_play in [false, true] {
            let (mut app, log, ctx) = open_resume_card(path, auto_play, Some(remembered.clone()));
            if matches!(path, ListArrivalPath::Arrival) {
                assert!(!app.show_versions_modal);
                assert!(app.streams_loading);
                assert!(is_waiting_for(&app, "m2"));
                deliver_streams(&mut app, &ctx, "m2", Ok(make_versions(3)));
            }
            assert_eq!(app.active_stream_idx, Some(1), "auto_play={auto_play}");
            assert_eq!(app.streams[1].version_id.as_deref(), Some("v2"));
            assert!(!app.show_versions_modal);
            assert!(mock_player_opened(&log), "auto_play={auto_play}");
        }

        // Remembered but gone from the list: nothing starts, window opens on the list.
        for auto_play in [false, true] {
            let (mut app, log, ctx) = open_resume_card(path, auto_play, Some(gone.clone()));
            if matches!(path, ListArrivalPath::Arrival) {
                assert!(!app.show_versions_modal);
                assert!(app.streams_loading);
                assert!(is_waiting_for(&app, "m2"));
                deliver_streams(&mut app, &ctx, "m2", Ok(make_versions(3)));
            }
            assert!(app.active_stream_idx.is_none(), "auto_play={auto_play}");
            assert!(!mock_player_opened(&log), "auto_play={auto_play}");
            assert!(app.show_versions_modal);
            assert_eq!(app.versions_item_id.as_deref(), Some("m2"));
            assert_eq!(app.streams.len(), 3);
            assert!(!app.streams_loading);
        }

        // Never chosen, auto-play off: nothing starts, window opens on the list.
        let (mut app, log, ctx) = open_resume_card(path, false, None);
        if matches!(path, ListArrivalPath::Arrival) {
            assert!(!app.show_versions_modal);
            assert!(app.streams_loading);
            assert!(is_waiting_for(&app, "m2"));
            deliver_streams(&mut app, &ctx, "m2", Ok(make_versions(3)));
        }
        assert!(app.active_stream_idx.is_none());
        assert!(!mock_player_opened(&log));
        assert!(app.show_versions_modal);
        assert_eq!(app.streams.len(), 3);
        assert!(!app.streams_loading);

        // Never chosen, auto-play on: the first version starts.
        let (mut app, log, ctx) = open_resume_card(path, true, None);
        if matches!(path, ListArrivalPath::Arrival) {
            assert!(!app.show_versions_modal);
            assert!(app.streams_loading);
            assert!(is_waiting_for(&app, "m2"));
            deliver_streams(&mut app, &ctx, "m2", Ok(make_versions(3)));
        }
        assert_eq!(app.active_stream_idx, Some(0));
        assert_eq!(app.streams[0].version_id.as_deref(), Some("v1"));
        assert!(!app.show_versions_modal);
        assert!(mock_player_opened(&log));
    }

    #[test]
    fn test_resume_card_from_cached_list_follows_start_rules() {
        assert_resume_card_start_rules(ListArrivalPath::Cache);
    }

    #[test]
    fn test_resume_card_while_list_loads_follows_start_rules() {
        assert_resume_card_start_rules(ListArrivalPath::Arrival);
    }

    #[test]
    fn test_hero_play_ignores_remembered_version_in_both_list_paths() {
        let remembered_hero = LastVersion {
            version_id: Some("v2".into()),
            release: Some("r2".into()),
        };
        for path in [ListArrivalPath::Cache, ListArrivalPath::Arrival] {
            let (mut app, log) = make_resume_card_app(false);
            app.last_versions
                .entry("p1".into())
                .or_default()
                .insert("m1".into(), remembered_hero.clone());
            match path {
                ListArrivalPath::Cache => {
                    app.streams_cache.insert("m1".into(), make_versions(3));
                }
                ListArrivalPath::Arrival => {
                    app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
                    app.streams_fetching_id = Some("m1".into());
                }
            }
            let ctx = egui::Context::default();
            click_browse_text(&mut app, &ctx, Vec2::new(1000.0, 1400.0), "Riproduci");
            if matches!(path, ListArrivalPath::Arrival) {
                assert!(app.show_versions_modal);
                assert!(app.streams_loading);
                deliver_streams(&mut app, &ctx, "m1", Ok(make_versions(3)));
            }
            assert!(app.active_stream_idx.is_none());
            assert!(!mock_player_opened(&log));
            assert!(app.show_versions_modal);
            assert_eq!(app.versions_item_id.as_deref(), Some("m1"));
            assert_eq!(app.streams.len(), 3);
            assert!(!app.streams_loading);
        }
    }

    #[test]
    fn test_closed_versions_window_cancels_resume_start_when_list_arrives() {
        let size = Vec2::new(1000.0, 1400.0);
        let remembered = LastVersion {
            version_id: Some("v2".into()),
            release: Some("r2".into()),
        };
        for cancel_with_esc in [false, true] {
            for auto_play in [false, true] {
                let (mut app, log, _status, _nf) = make_resume_card_app_full(auto_play);
                app.last_versions
                    .entry("p1".into())
                    .or_default()
                    .insert("m2".into(), remembered.clone());
                app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
                app.streams_fetching_id = Some("m2".into());
                let ctx = egui::Context::default();
                click_text(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
                assert!(!app.show_versions_modal);
                assert!(app.streams_loading);
                assert!(is_waiting_for(&app, "m2"));
                assert_eq!(app.view, View::Browse);
                assert_eq!(app.nav, NavFilter::Home);

                if cancel_with_esc {
                    let _ = run_frame(&ctx, size, vec![key_event(egui::Key::Escape)], |ctx| {
                        app.draw_frame(ctx)
                    });
                } else {
                    click_text(&ctx, size, "Annulla", |ctx| app.draw_frame(ctx));
                }
                assert!(
                    app.start_screen.is_none(),
                    "auto_play={auto_play} esc={cancel_with_esc}"
                );
                assert!(!app.show_versions_modal);
                assert_eq!(app.view, View::Browse);
                assert_eq!(app.nav, NavFilter::Home);

                // The reply still fills the cache but starts and opens nothing.
                deliver_streams(&mut app, &ctx, "m2", Ok(make_versions(3)));
                assert!(app.start_screen.is_none());
                assert!(app.active_stream_idx.is_none(), "auto_play={auto_play}");
                assert!(!mock_player_opened(&log), "auto_play={auto_play}");
                assert!(!app.show_versions_modal);
                assert_eq!(app.streams_cache.get("m2").map(|v| v.len()), Some(3));

                // A second click starts the remembered video.
                click_text(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
                assert_eq!(app.active_stream_idx, Some(1), "auto_play={auto_play}");
                assert!(mock_player_opened(&log), "auto_play={auto_play}");
                assert!(is_opened_for(&app, "m2"));
                assert_eq!(app.versions_item_id.as_deref(), Some("m2"));
            }
        }
    }

    #[test]
    fn test_late_resume_list_keeps_window_on_another_title() {
        let remembered = LastVersion {
            version_id: Some("v2".into()),
            release: Some("r2".into()),
        };
        let (mut app, log, ctx) =
            open_resume_card(ListArrivalPath::Arrival, false, Some(remembered));
        assert!(!app.show_versions_modal);
        assert!(app.streams_loading);
        assert!(is_waiting_for(&app, "m2"));
        app.streams_cache.insert("m1".into(), make_versions(3));
        app.load_streams("movie", "m1", "Film Hero", "2024", &ctx);
        assert_eq!(app.versions_item_id.as_deref(), Some("m1"));
        assert!(app.show_versions_modal);

        deliver_streams(&mut app, &ctx, "m2", Ok(make_versions(3)));
        assert!(app.active_stream_idx.is_none());
        assert!(!mock_player_opened(&log));
        assert_eq!(app.versions_item_id.as_deref(), Some("m1"));
        assert!(app.show_versions_modal);
        assert_eq!(app.streams_cache.get("m2").map(|v| v.len()), Some(3));
    }

    #[test]
    fn test_resume_list_error_clears_pending_start_and_keeps_window_open() {
        let (mut app, log, ctx) = open_resume_card(ListArrivalPath::Arrival, false, None);
        assert!(!app.show_versions_modal);
        assert!(app.streams_loading);
        assert!(is_waiting_for(&app, "m2"));

        deliver_streams(&mut app, &ctx, "m2", Err("boom".into()));
        assert!(app.active_stream_idx.is_none());
        assert!(!mock_player_opened(&log));
        assert!(app.start_screen.is_none());
        assert!(app.show_versions_modal);
        assert!(!app.streams_loading);
    }

    #[test]
    fn test_start_screen_while_list_loads_and_until_first_frame() {
        let size = Vec2::new(1000.0, 1400.0);
        let ctx = egui::Context::default();
        let (mut app, log, _status, nf) =
            start_screen_app_arrival(false, Some(remembered_v2()));
        let release = click_text_release(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
        assert_start_screen_painted(&release, "Film Ripresa");
        assert!(!app.show_versions_modal);
        assert!(is_waiting_for(&app, "m2"));
        for _ in 0..3 {
            let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
            assert_start_screen_painted(&out, "Film Ripresa");
            assert!(!app.show_versions_modal);
        }
        assert!(!mock_player_opened(&log));

        // The list arrives: the remembered version opens, the start screen stays
        // while the player reports Playing with no frame.
        deliver_streams(&mut app, &ctx, "m2", Ok(make_versions(3)));
        assert!(mock_player_opened(&log));
        assert_eq!(app.active_stream_idx, Some(1));
        assert_eq!(app.view, View::Player);
        let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        assert_start_screen_painted(&out, "Film Ripresa");
        assert!(is_opened_for(&app, "m2"));
        assert_eq!(app.player.status().state, PlaybackState::Playing);

        // The first video frame ends it.
        *nf.lock().unwrap() = Some(VideoFrame {
            width: 2,
            height: 2,
            rgba: vec![255u8; 16],
        });
        let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        assert!(app.start_screen.is_none());
    }

    #[test]
    fn test_start_screen_ends_when_player_reports_frame_shown() {
        let size = Vec2::new(1000.0, 1400.0);
        let ctx = egui::Context::default();
        let (mut app, log, _status, _nf) =
            start_screen_app_arrival(false, Some(remembered_v2()));
        click_text(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
        deliver_streams(&mut app, &ctx, "m2", Ok(make_versions(3)));
        let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        assert_start_screen_painted(&out, "Film Ripresa");
        assert!(is_opened_for(&app, "m2"));
        *log.frame_shown.lock().unwrap() = true;
        let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        assert!(app.start_screen.is_none());
    }

    #[test]
    fn test_start_screen_from_cached_list_from_the_click_frame() {
        let size = Vec2::new(1000.0, 1400.0);
        let ctx = egui::Context::default();
        let (mut app, log, _status, _nf) =
            start_screen_app_cached(false, Some(remembered_v2()));
        let release = click_text_release(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
        assert_start_screen_painted(&release, "Film Ripresa");
        assert!(!app.show_versions_modal);
        assert!(is_opened_for(&app, "m2"));
        assert_eq!(app.view, View::Player);
        assert!(mock_player_opened(&log));
        assert_eq!(app.active_stream_idx, Some(1));
        for _ in 0..3 {
            let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
            assert_start_screen_painted(&out, "Film Ripresa");
            assert!(!app.show_versions_modal);
            assert!(is_opened_for(&app, "m2"));
        }
    }

    #[test]
    fn test_cancel_after_open_keeps_resume_point() {
        let size = Vec2::new(1000.0, 1400.0);
        for cancel_with_esc in [false, true] {
            let ctx = egui::Context::default();
            let (mut app, log, status, _nf) =
                start_screen_app_cached(false, Some(remembered_v2()));
            app.resume_positions.insert("m2".into(), 1200.0);
            status.lock().unwrap().duration_secs = 3600.0;
            click_text(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
            assert!(is_opened_for(&app, "m2"));
            assert_eq!(app.pending_start_secs, Some(1200.0));

            // The resume seek is sent and pending_start_secs cleared.
            let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
            assert_eq!(*log.seeks.lock().unwrap(), vec![1200.0]);
            assert!(app.pending_start_secs.is_none());
            assert!(is_opened_for(&app, "m2"));

            // The player still reports the old position.
            status.lock().unwrap().position_secs = 5.0;
            let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
            assert!(is_opened_for(&app, "m2"));

            if cancel_with_esc {
                let _ = run_frame(&ctx, size, vec![key_event(egui::Key::Escape)], |ctx| {
                    app.draw_frame(ctx)
                });
            } else {
                click_text(&ctx, size, "Annulla", |ctx| app.draw_frame(ctx));
            }
            assert!(app.start_screen.is_none(), "esc={cancel_with_esc}");
            assert_eq!(app.view, View::Browse);
            assert!(
                log.call_order.lock().unwrap().iter().any(|c| *c == "stop"),
                "player was not stopped"
            );
            assert_eq!(app.resume_positions.get("m2"), Some(&1200.0));
        }
    }

    #[test]
    fn test_start_screen_gone_on_no_startable_version() {
        let size = Vec2::new(1000.0, 1400.0);
        let ctx = egui::Context::default();
        let gone = LastVersion {
            version_id: Some("missing".into()),
            release: Some("missing".into()),
        };

        // Remembered version gone, arriving list.
        {
            let (mut app, log, _status, _nf) =
                start_screen_app_arrival(false, Some(gone.clone()));
            click_text(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
            assert!(is_waiting_for(&app, "m2"));
            deliver_streams(&mut app, &ctx, "m2", Ok(make_versions(3)));
            assert!(app.start_screen.is_none());
            assert!(app.show_versions_modal);
            assert!(app.active_stream_idx.is_none());
            assert!(!mock_player_opened(&log));
            assert_eq!(app.view, View::Browse);
            assert_eq!(app.nav, NavFilter::Home);
            let out = run_settled_frame(&ctx, size, |ctx| app.draw_frame(ctx));
            assert!(painted_texts(&out).iter().any(|t| t == "Aggiorna"));
        }

        // Remembered version gone, cached list.
        {
            let (mut app, log, _status, _nf) =
                start_screen_app_cached(false, Some(gone));
            click_text(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
            assert!(app.start_screen.is_none());
            assert!(app.show_versions_modal);
            assert!(app.active_stream_idx.is_none());
            assert!(!mock_player_opened(&log));
            assert_eq!(app.view, View::Browse);
            let out = run_settled_frame(&ctx, size, |ctx| app.draw_frame(ctx));
            assert!(painted_texts(&out).iter().any(|t| t == "Aggiorna"));
        }

        // Empty list.
        {
            let (mut app, log, _status, _nf) = start_screen_app_arrival(false, None);
            click_text(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
            assert!(is_waiting_for(&app, "m2"));
            deliver_streams(&mut app, &ctx, "m2", Ok(Vec::new()));
            assert!(app.start_screen.is_none());
            assert!(app.show_versions_modal);
            assert!(app.streams.is_empty());
            assert!(app.active_stream_idx.is_none());
            assert!(!mock_player_opened(&log));
            let out = run_settled_frame(&ctx, size, |ctx| app.draw_frame(ctx));
            assert!(painted_texts(&out)
                .iter()
                .any(|t| t == "Nessuna versione trovata."));
        }

        // List error.
        {
            let (mut app, log, _status, _nf) = start_screen_app_arrival(false, None);
            click_text(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
            assert!(is_waiting_for(&app, "m2"));
            deliver_streams(&mut app, &ctx, "m2", Err("boom".into()));
            assert!(app.start_screen.is_none());
            assert!(app.show_versions_modal);
            assert!(app.active_stream_idx.is_none());
            assert!(!mock_player_opened(&log));
            let out = run_settled_frame(&ctx, size, |ctx| app.draw_frame(ctx));
            let texts = painted_texts(&out);
            assert!(
                texts
                    .iter()
                    .any(|t| t == "Impossibile caricare le versioni. boom"),
                "error not painted: {texts:?}"
            );
            assert!(texts.iter().any(|t| t == "Aggiorna"));
        }
    }

    #[test]
    fn test_resume_card_without_client_opens_window_with_error() {
        let size = Vec2::new(1000.0, 1400.0);
        let ctx = egui::Context::default();
        let (mut app, log, _status, _nf) = make_resume_card_app_full(false);
        click_text(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
        assert!(app.start_screen.is_none());
        assert!(app.show_versions_modal);
        assert!(!app.streams_loading);
        assert_eq!(
            app.streams_error.as_deref(),
            Some("Impossibile caricare le versioni. Non sei connesso al server.")
        );
        assert!(!mock_player_opened(&log));
        let out = run_settled_frame(&ctx, size, |ctx| app.draw_frame(ctx));
        let texts = painted_texts(&out);
        assert!(
            texts
                .iter()
                .any(|t| t == "Impossibile caricare le versioni. Non sei connesso al server."),
            "error not painted: {texts:?}"
        );
        assert!(texts.iter().any(|t| t == "Aggiorna"));
    }

    #[test]
    fn test_reconnect_while_list_loads_clears_start_screen_and_stale_fetch() {
        let size = Vec2::new(1000.0, 1400.0);
        let ctx = egui::Context::default();
        let (mut app, log, _status, _nf) =
            start_screen_app_arrival(false, Some(remembered_v2()));
        click_text(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
        assert!(is_waiting_for(&app, "m2"));
        assert_eq!(app.streams_fetching_id.as_deref(), Some("m2"));
        let old_gen = app.generation;
        app.base_url = "http://127.0.0.1:1".into();
        app.connect(&ctx);
        assert!(app.start_screen.is_none());
        assert!(app.streams_fetching_id.is_none());

        app.tx
            .send(WorkerMsg::StreamsLoaded {
                gen: old_gen,
                item_id: "m2".into(),
                res: Ok(make_versions(3)),
            })
            .unwrap();
        app.process_messages(&ctx);
        assert!(app.start_screen.is_none());
        assert!(app.active_stream_idx.is_none());
        assert!(!mock_player_opened(&log));
        assert!(!app.show_versions_modal);
    }

    #[test]
    fn test_login_error_drops_start_screen_and_late_manifest_keeps_player_view() {
        let size = Vec2::new(1000.0, 1400.0);
        let ctx = egui::Context::default();

        // Login error while the list loads: the start screen goes and the late list starts nothing.
        {
            let (mut app, log, _status, _nf) =
                start_screen_app_arrival(false, Some(remembered_v2()));
            click_text(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
            assert!(is_waiting_for(&app, "m2"));
            app.tx
                .send(WorkerMsg::ManifestLoaded {
                    gen: app.generation,
                    // A refused login with a manifest in memory goes to Login and drops the start screen.
                    res: Err(
                        "Accesso rifiutato dal server (codice 401). Controlla UUID e password."
                            .into(),
                    ),
                })
                .unwrap();
            let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
            assert!(app.start_screen.is_none());

            deliver_streams(&mut app, &ctx, "m2", Ok(make_versions(3)));
            assert!(app.start_screen.is_none());
            assert!(app.active_stream_idx.is_none());
            assert!(!mock_player_opened(&log));
            let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
            assert!(app.start_screen.is_none());
        }

        // Late ManifestLoaded Ok while the video is open keeps the Player view.
        {
            let (mut app, _log, _status, nf) =
                start_screen_app_cached(false, Some(remembered_v2()));
            click_text(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
            assert_eq!(app.view, View::Player);
            *nf.lock().unwrap() = Some(VideoFrame {
                width: 2,
                height: 2,
                rgba: vec![255u8; 16],
            });
            let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
            assert!(app.start_screen.is_none());
            assert_eq!(app.view, View::Player);

            let manifest = app.manifest.clone().unwrap();
            app.tx
                .send(WorkerMsg::ManifestLoaded {
                    gen: app.generation,
                    res: Ok(manifest),
                })
                .unwrap();
            app.process_messages(&ctx);
            assert_eq!(app.view, View::Player);
        }
    }

    #[test]
    fn test_start_screen_blocks_player_shortcuts_in_both_phases() {
        let size = Vec2::new(1000.0, 1400.0);
        let ctx = egui::Context::default();
        let (mut app, log, _status, _nf) =
            start_screen_app_arrival(false, Some(remembered_v2()));
        click_text(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
        assert!(is_waiting_for(&app, "m2"));
        let keys = vec![
            key_event(egui::Key::Space),
            key_event(egui::Key::ArrowLeft),
            key_event(egui::Key::ArrowRight),
            key_event(egui::Key::F),
            key_event(egui::Key::M),
        ];
        let before = player_key_state(&app, &log);
        let _ = run_frame(&ctx, size, keys.clone(), |ctx| app.draw_frame(ctx));
        let after = player_key_state(&app, &log);
        assert_eq!(before, after);
        assert!(!app.is_fullscreen);
        assert!(is_waiting_for(&app, "m2"));

        deliver_streams(&mut app, &ctx, "m2", Ok(make_versions(3)));
        assert!(is_opened_for(&app, "m2"));
        let _ = run_frame(&ctx, size, keys.clone(), |ctx| app.draw_frame(ctx));
        assert!(is_opened_for(&app, "m2"));
        let before = player_key_state(&app, &log);
        let _ = run_frame(&ctx, size, keys, |ctx| app.draw_frame(ctx));
        let after = player_key_state(&app, &log);
        assert_eq!(before, after);
        assert!(!app.is_fullscreen);
        assert!(is_opened_for(&app, "m2"));
    }

    #[test]
    fn test_start_screen_asks_gl_callback_every_frame_after_open() {
        let size = Vec2::new(1000.0, 1400.0);
        let ctx = egui::Context::default();
        let (mut app, log, _status, _nf) =
            start_screen_app_cached(false, Some(remembered_v2()));
        assert_eq!(*log.gl_paint_calls.lock().unwrap(), 0);
        let release = click_text_release(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
        assert_start_screen_painted(&release, "Film Ripresa");
        assert!(is_opened_for(&app, "m2"));
        assert_eq!(*log.gl_paint_calls.lock().unwrap(), 1);
        for frame in 1..=3 {
            let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
            assert_eq!(
                *log.gl_paint_calls.lock().unwrap(),
                1 + frame,
                "frame {frame}"
            );
            assert!(is_opened_for(&app, "m2"));
        }
    }

    #[test]
    fn test_start_screen_gone_when_player_open_fails() {
        let size = Vec2::new(1000.0, 1400.0);
        let ctx = egui::Context::default();
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut mp = MockPlayer::new(log.clone(), status, nf);
        mp.fail_open = true;
        let mut app = make_test_app(Box::new(mp));
        add_resume_card_fixture(&mut app);
        app.last_versions
            .entry("p1".into())
            .or_default()
            .insert("m2".into(), remembered_v2());
        app.streams_cache.insert("m2".into(), make_versions(3));
        click_text(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
        let out = run_settled_frame(&ctx, size, |ctx| app.draw_frame(ctx));
        assert!(app.start_screen.is_none());
        assert_eq!(app.view, View::Player);
        let texts = painted_texts(&out);
        assert!(texts.iter().any(|t| t == "open failed"), "texts: {texts:?}");
        assert!(
            texts.iter().any(|t| t == "Scegli un'altra versione"),
            "texts: {texts:?}"
        );
    }

    #[test]
    fn test_start_screen_picture_prefers_backdrop_then_poster() {
        let size = Vec2::new(1000.0, 1400.0);
        let ctx = egui::Context::default();
        let img = || ColorImage::new([2, 2], Color32::WHITE);

        // Backdrop wins over the poster.
        {
            let (mut app, _log, _status, _nf) =
                start_screen_app_cached(false, Some(remembered_v2()));
            let bd = ctx.load_texture("bd_m2", img(), TextureOptions::LINEAR);
            let poster = ctx.load_texture("poster_m2", img(), TextureOptions::LINEAR);
            app.images.want(
                ImageKind::Backdrop,
                "m2",
                &["/bd/m2.png".to_string()],
                Priority::Featured,
            );
            let _ = app.images.end_frame(false);
            app.images
                .arrived(ImageKey::new(ImageKind::Backdrop, "m2"), bd.clone());
            app.images
                .arrived(ImageKey::new(ImageKind::Poster, "m2"), poster.clone());
            click_text(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
            let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
            let ids = painted_texture_ids(&out);
            assert!(ids.contains(&bd.id()), "backdrop not painted: {ids:?}");
            assert!(!ids.contains(&poster.id()), "poster painted over backdrop: {ids:?}");
            assert_start_screen_painted(&out, "Film Ripresa");
        }

        // Poster alone.
        {
            let (mut app, _log, _status, _nf) =
                start_screen_app_cached(false, Some(remembered_v2()));
            let poster = ctx.load_texture("poster_m2_only", img(), TextureOptions::LINEAR);
            app.images
                .arrived(ImageKey::new(ImageKind::Poster, "m2"), poster.clone());
            click_text(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
            let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
            let ids = painted_texture_ids(&out);
            assert!(ids.contains(&poster.id()), "poster not painted: {ids:?}");
            assert_start_screen_painted(&out, "Film Ripresa");
        }

        // No picture at all.
        {
            let (mut app, _log, _status, _nf) =
                start_screen_app_cached(false, Some(remembered_v2()));
            click_text(&ctx, size, "Film Ripresa", |ctx| app.draw_frame(ctx));
            let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
            assert_start_screen_painted(&out, "Film Ripresa");
        }
    }

    #[test]
    fn test_start_screen_fits_900x560_with_long_title() {
        let click_size = Vec2::new(1000.0, 1400.0);
        let screen_size = Vec2::new(900.0, 560.0);
        let screen = Rect::from_min_size(Pos2::ZERO, screen_size);
        let ctx = egui::Context::default();
        let (mut app, _log, _status, _nf) =
            start_screen_app_cached(false, Some(remembered_v2()));
        let long_title = "Titolo molto lungo per il test ".repeat(10);
        app.items_by_id.get_mut("m2").unwrap().name = long_title.clone();
        app.resume_items[0].name = long_title.clone();
        click_text(&ctx, click_size, &long_title, |ctx| app.draw_frame(ctx));
        assert!(is_opened_for(&app, "m2"));

        let out = run_settled_frame(&ctx, screen_size, |ctx| app.draw_frame(ctx));
        let (rects, texts) = collect_output(&out);
        let title = texts
            .iter()
            .find(|t| t.text == long_title)
            .expect("long title not painted");
        assert!(title.rows <= 3, "title rows: {}", title.rows);
        assert!(
            screen.contains_rect(title.rect),
            "title outside screen: {:?}",
            title.rect
        );
        let label = texts
            .iter()
            .find(|t| t.text == "Avvio del video...")
            .expect("start label not painted");
        assert!(
            screen.contains_rect(label.rect),
            "label outside screen: {:?}",
            label.rect
        );
        let annulla = texts
            .iter()
            .find(|t| t.text == "Annulla")
            .expect("Annulla not painted");
        assert!(
            screen.contains_rect(annulla.rect),
            "Annulla outside screen: {:?}",
            annulla.rect
        );
        let button = rects
            .iter()
            .find(|r| r.fill == theme::BUTTON_SOFT && r.rect.contains(annulla.rect.center()))
            .expect("Annulla button background not painted");
        assert!(
            screen.contains_rect(button.rect),
            "button outside screen: {:?}",
            button.rect
        );
        assert_eq!(button.rect.height(), theme::BUTTON_HEIGHT);
        assert!(button.rect.width() >= theme::BUTTON_MIN_W);
    }

    #[test]
    fn test_series_episode_resume_card_starts_remembered_version() {
        let (mut app, log) = make_resume_card_app(false);
        let episode = make_resume_card_item("ep1", "series", "Pilota");
        app.items_by_id.insert("ep1".into(), episode.clone());
        app.resume_items = vec![episode];
        app.last_versions.entry("p1".into()).or_default().insert(
            "ep1".into(),
            LastVersion {
                version_id: Some("v2".into()),
                release: Some("r2".into()),
            },
        );
        app.streams_cache.insert("ep1".into(), make_versions(3));
        let ctx = egui::Context::default();
        click_browse_text(&mut app, &ctx, Vec2::new(1000.0, 1400.0), "Pilota");
        assert_eq!(app.active_stream_idx, Some(1));
        assert_eq!(app.streams[1].version_id.as_deref(), Some("v2"));
        assert!(!app.show_versions_modal);
        assert!(mock_player_opened(&log));
    }

    #[test]
    fn test_resume_card_reuses_last_version_saved_by_another_app() {
        let size = Vec2::new(1000.0, 1400.0);
        let ctx = egui::Context::default();
        let (mut app1, _log1) = make_resume_card_app(false);
        app1.streams_cache.insert("m2".into(), make_versions(3));
        click_browse_text(&mut app1, &ctx, size, "Film Ripresa");
        assert!(app1.show_versions_modal);
        assert!(app1.active_stream_idx.is_none());
        click_text(&ctx, size, "Versione 2", |ctx| app1.render_versions_modal(ctx));
        assert_eq!(app1.active_stream_idx, Some(1));
        assert_eq!(app1.streams[1].version_id.as_deref(), Some("v2"));
        assert_eq!(
            app1.last_versions["p1"]["m2"],
            LastVersion {
                version_id: Some("v2".into()),
                release: Some("r2".into()),
            }
        );

        let dir =
            std::env::temp_dir().join(format!("streamfast_t5c1_resume_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        cache::save_last_versions_in(&dir, &app1.last_versions);

        let (mut app2, log2) = make_resume_card_app(false);
        app2.last_versions = cache::load_last_versions_in(&dir);
        let versions = make_versions(3);
        let reordered = vec![
            versions[2].clone(),
            versions[0].clone(),
            versions[1].clone(),
        ];
        app2.streams_cache.insert("m2".into(), reordered);
        let ctx2 = egui::Context::default();
        click_browse_text(&mut app2, &ctx2, size, "Film Ripresa");
        let idx1 = app1.active_stream_idx.expect("first app started v2");
        let idx2 = app2.active_stream_idx.expect("second app starts v2");
        assert_eq!(
            app2.streams[idx2].version_id,
            app1.streams[idx1].version_id
        );
        assert_eq!(app2.streams[idx2].version_id.as_deref(), Some("v2"));
        assert_ne!(idx2, idx1, "versions order changed, so the index cannot match");
        assert!(!app2.show_versions_modal);
        assert!(mock_player_opened(&log2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_version_picked_after_reopening_the_list_reports_position_for_the_episode() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.active_profile_id = Some("p1".into());
        app.selected_item_id = Some("series1".into());
        app.selected_episode_id = Some("ep1".into());

        let mut first = sample_stream("Jellyfin", "Prima versione");
        first.url = "http://127.0.0.1/first.mp4".into();
        first.version_id = Some("v1".into());
        first.release = Some("r1".into());
        let mut second = sample_stream("Torrentio", "Seconda versione");
        second.url = "http://127.0.0.1/second.mp4".into();
        second.version_id = Some("v2".into());
        second.release = Some("r2".into());
        app.streams_cache
            .insert("ep1".into(), vec![first.clone(), second.clone()]);

        let ctx = egui::Context::default();
        let size = Vec2::new(1000.0, 700.0);
        app.load_streams("series", "ep1", "S01E01 · Episodio", "2024", &ctx);
        app.open_and_play(&first, Some(0));
        assert_eq!(app.active_stream_url.as_deref(), Some(first.url.as_str()));

        // Close the list for real, as Escape does in the modal.
        app.show_versions_modal = true;
        let _ = run_frame(
            &ctx,
            size,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_versions_modal(ctx),
        );
        assert_eq!(app.selected_episode_id, None);
        assert!(!app.show_versions_modal);

        app.show_versions_modal = true;
        click_text(&ctx, size, "Seconda versione", |ctx| {
            app.render_versions_modal(ctx)
        });
        assert_eq!(app.active_playback_item_id.as_deref(), Some("ep1"));
        assert_eq!(app.active_stream_url.as_deref(), Some(second.url.as_str()));
        assert_eq!(app.active_stream_idx, Some(1));
    }

    fn serve_streams_once(body: &'static str) -> (String, mpsc::Receiver<String>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 1024];
            loop {
                let n = conn.read(&mut chunk).unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            let request = String::from_utf8_lossy(&buf);
            let request_line = request.lines().next().unwrap_or("").to_string();
            let _ = tx.send(request_line);
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = conn.write_all(response.as_bytes());
            let _ = conn.flush();
        });
        (format!("http://{}", addr), rx)
    }

    struct SearchRecordServer {
        base_url: String,
        paths: Arc<Mutex<Vec<String>>>,
        stop: Arc<std::sync::atomic::AtomicBool>,
        handle: Option<thread::JoinHandle<()>>,
    }

    impl SearchRecordServer {
        fn start(delay: Duration) -> Self {
            use std::io::{Read, Write};
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let addr = listener.local_addr().unwrap();
            let paths = Arc::new(Mutex::new(Vec::new()));
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let paths_c = Arc::clone(&paths);
            let stop_c = Arc::clone(&stop);
            let handle = thread::spawn(move || {
                while !stop_c.load(std::sync::atomic::Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((mut conn, _)) => {
                            // Windows: accepted sockets inherit the listener's non-blocking mode.
                            let _ = conn.set_nonblocking(false);
                            let paths = Arc::clone(&paths_c);
                            thread::spawn(move || {
                                let mut buf = Vec::new();
                                let mut chunk = [0u8; 1024];
                                loop {
                                    match conn.read(&mut chunk) {
                                        Ok(0) | Err(_) => break,
                                        Ok(n) => {
                                            buf.extend_from_slice(&chunk[..n]);
                                            if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                                                break;
                                            }
                                        }
                                    }
                                }
                                let request = String::from_utf8_lossy(&buf);
                                let request_line = request.lines().next().unwrap_or("");
                                let path = request_line
                                    .split_whitespace()
                                    .nth(1)
                                    .unwrap_or("")
                                    .to_string();
                                paths.lock().unwrap().push(path);
                                if !delay.is_zero() {
                                    thread::sleep(delay);
                                }
                                let body = r#"{"metas":[]}"#;
                                let response = format!(
                                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                    body.len(),
                                    body
                                );
                                let _ = conn.write_all(response.as_bytes());
                                let _ = conn.flush();
                            });
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            });
            Self {
                base_url: format!("http://{}", addr),
                paths,
                stop,
                handle: Some(handle),
            }
        }

        fn recorded(&self) -> Vec<String> {
            self.paths.lock().unwrap().clone()
        }
    }

    impl Drop for SearchRecordServer {
        fn drop(&mut self) {
            self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
        }
    }

    fn search_catalogs_fixture(prefix: &str) -> Vec<crate::types::CatalogRef> {
        (0..9)
            .map(|i| crate::types::CatalogRef {
                media_type: if i % 2 == 0 { "movie" } else { "series" }.into(),
                id: format!("{prefix}_{i}"),
                name: format!("Ricerca {i}"),
            })
            .collect()
    }

    fn strip_stremio_prefix(path: &str, uuid: &str, password: &str) -> String {
        let prefix = format!("/stremio/{uuid}/{password}");
        path.strip_prefix(&prefix).unwrap_or(path).to_string()
    }

    #[test]
    fn test_search_asks_only_search_catalogs_with_the_query_address() {
        let server = SearchRecordServer::start(Duration::ZERO);
        let mut app = make_home_app(
            vec![("home_movies", "Film"), ("home_series", "Serie")],
            Vec::new(),
        );
        let search_catalogs = search_catalogs_fixture("search");
        app.manifest.as_mut().unwrap().search_catalogs = search_catalogs.clone();
        app.base_url = server.base_url.clone();
        app.uuid = "test-uuid".into();
        app.password = "test-pass".into();
        app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
        let ctx = egui::Context::default();

        app.search_query = "due parole".into();
        app.trigger_search(&ctx, true);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.search_loading && Instant::now() < deadline {
            app.process_messages(&ctx);
            thread::sleep(Duration::from_millis(10));
        }
        assert!(!app.search_loading, "search did not finish");

        let recorded: Vec<String> = server
            .recorded()
            .into_iter()
            .map(|p| strip_stremio_prefix(&p, "test-uuid", "test-pass"))
            .collect();
        let expected: HashSet<String> = search_catalogs
            .iter()
            .map(|c| format!("/catalog/{}/{}/search=due%20parole.json", c.media_type, c.id))
            .collect();
        assert_eq!(recorded.len(), expected.len(), "recorded: {recorded:?}");
        let recorded_set: HashSet<String> = recorded.into_iter().collect();
        assert_eq!(recorded_set, expected);
    }

    #[test]
    fn test_new_search_stops_the_replaced_search_from_asking_more_catalogs() {
        let server = SearchRecordServer::start(Duration::from_millis(100));
        let mut app = make_home_app(
            vec![("home_movies", "Film"), ("home_series", "Serie")],
            Vec::new(),
        );
        let search_catalogs = search_catalogs_fixture("search");
        app.manifest.as_mut().unwrap().search_catalogs = search_catalogs.clone();
        app.base_url = server.base_url.clone();
        app.uuid = "test-uuid".into();
        app.password = "test-pass".into();
        app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
        let ctx = egui::Context::default();

        app.search_query = "uno".into();
        app.trigger_search(&ctx, true);
        let first_deadline = Instant::now() + Duration::from_secs(10);
        while !server
            .recorded()
            .iter()
            .any(|p| p.ends_with("/search=uno.json"))
            && Instant::now() < first_deadline
        {
            thread::sleep(Duration::from_millis(2));
        }
        assert!(
            server
                .recorded()
                .iter()
                .any(|p| p.ends_with("/search=uno.json")),
            "first search never asked a catalog"
        );

        app.search_query = "due".into();
        app.trigger_search(&ctx, true);
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.search_loading && Instant::now() < deadline {
            app.process_messages(&ctx);
            thread::sleep(Duration::from_millis(10));
        }
        assert!(!app.search_loading, "second search did not finish");

        let recorded = server.recorded();
        let uno_count = recorded
            .iter()
            .filter(|p| p.ends_with("/search=uno.json"))
            .count();
        assert!(uno_count <= 4, "replaced search asked {uno_count} catalogs");
        let due_paths: HashSet<String> = recorded
            .iter()
            .filter(|p| p.ends_with("/search=due.json"))
            .map(|p| strip_stremio_prefix(p, "test-uuid", "test-pass"))
            .collect();
        let expected_due: HashSet<String> = search_catalogs
            .iter()
            .map(|c| format!("/catalog/{}/{}/search=due.json", c.media_type, c.id))
            .collect();
        assert_eq!(due_paths, expected_due);
        let due_count = recorded
            .iter()
            .filter(|p| p.ends_with("/search=due.json"))
            .count();
        assert_eq!(due_count, expected_due.len());
    }

    #[test]
    fn test_refresh_asks_the_server_again_for_the_episode_of_a_reopened_list() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        let played_url = "http://127.0.0.1/played.mp4";
        let body = "{\"streams\":[{\"name\":\"Nuova\",\"title\":\"Versione nuova\",\"url\":\"http://127.0.0.1/new.mp4\"},{\"name\":\"Vecchia\",\"title\":\"Versione vecchia\",\"url\":\"http://127.0.0.1/played.mp4\"}]}";
        let (base_url, req_rx) = serve_streams_once(body);
        app.base_url = base_url;
        app.uuid = "test-uuid".into();
        app.password = "test-pass".into();
        app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));

        let mut old1 = sample_stream("Jellyfin", "Prima versione");
        old1.url = played_url.into();
        old1.version_id = Some("v1".into());
        old1.release = Some("r1".into());
        let mut old2 = sample_stream("Torrentio", "Seconda versione");
        old2.url = "http://127.0.0.1/other.mp4".into();
        old2.version_id = Some("v2".into());
        old2.release = Some("r2".into());
        app.streams_cache
            .insert("ep1".into(), vec![old1.clone(), old2]);
        app.selected_item_id = Some("series1".into());
        app.selected_episode_id = Some("ep1".into());

        let ctx = egui::Context::default();
        let size = Vec2::new(1000.0, 700.0);
        app.load_streams("series", "ep1", "S01E01 · Episodio", "2024", &ctx);
        app.open_and_play(&old1, Some(0));
        assert_eq!(app.active_stream_url.as_deref(), Some(played_url));

        // Close the list for real, as Escape does in the modal, then reopen it.
        app.show_versions_modal = true;
        let _ = run_frame(
            &ctx,
            size,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_versions_modal(ctx),
        );
        assert_eq!(app.selected_episode_id, None);
        assert!(!app.show_versions_modal);
        app.show_versions_modal = true;

        click_text(&ctx, size, "Aggiorna", |ctx| {
            app.render_versions_modal(ctx)
        });

        let request_line = req_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("server received the refresh request");
        assert!(
            request_line.contains("/stream/series/ep1.json"),
            "request line was {request_line:?}"
        );

        let deadline = Instant::now() + Duration::from_secs(10);
        while app.streams_loading && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
            app.process_messages(&ctx);
        }
        assert!(!app.streams_loading, "refresh answer did not arrive");
        assert_eq!(app.streams.len(), 2);
        assert_eq!(app.streams[0].url, "http://127.0.0.1/new.mp4");
        assert_eq!(app.streams[0].title, "Versione nuova");
        assert_eq!(app.streams[1].url, played_url);
        let cached = app.streams_cache.get("ep1").expect("refreshed cache entry");
        assert_eq!(cached.len(), 2);
        assert_eq!(cached[0].url, "http://127.0.0.1/new.mp4");
        assert_eq!(cached[1].url, played_url);
        assert_eq!(app.versions_modal_title, "S01E01 · Episodio");
        assert_eq!(app.versions_modal_year, "2024");
        assert_eq!(app.active_stream_idx, Some(1));
    }

    #[test]
    fn test_refresh_with_auto_play_keeps_the_list_open_and_starts_nothing() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log.clone(), status, nf)));
        app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
        // Already being fetched, so refresh returns before spawning a thread.
        app.streams_fetching_id = Some("ep1".into());
        app.auto_play_first_stream = false;
        app.streams_cache.insert("ep1".into(), make_versions(2));

        let ctx = egui::Context::default();
        let size = Vec2::new(1000.0, 700.0);
        app.load_streams("series", "ep1", "S01E01", "2024", &ctx);
        assert!(app.show_versions_modal);
        assert!(!app.streams_loading);

        app.auto_play_first_stream = true;
        click_text(&ctx, size, "Aggiorna", |ctx| {
            app.render_versions_modal(ctx)
        });
        assert!(app.streams_loading);
        assert!(app.show_versions_modal);
        assert!(!app.streams_cache.contains_key("ep1"));
        assert_eq!(app.pending_auto_play_item_id, None);

        deliver_streams(&mut app, &ctx, "ep1", Ok(make_versions(3)));
        assert_eq!(app.streams.len(), 3);
        assert!(app.show_versions_modal);
        assert!(!mock_player_opened(&log));
    }

    #[test]
    fn test_refresh_answer_arriving_with_the_list_closed_is_kept() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log.clone(), status, nf)));
        app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
        // Already being fetched, so refresh returns before spawning a thread.
        app.streams_fetching_id = Some("ep1".into());
        app.auto_play_first_stream = false;
        app.streams_cache.insert("ep1".into(), make_versions(3));

        let ctx = egui::Context::default();
        let size = Vec2::new(1000.0, 700.0);
        app.load_streams("series", "ep1", "S01E01", "2024", &ctx);
        let playing = app.streams[0].clone();
        app.open_and_play(&playing, Some(0));
        assert_eq!(app.view, View::Player);
        assert_eq!(app.selected_episode_id, None);

        app.show_versions_modal = true;
        click_text(&ctx, size, "Aggiorna", |ctx| {
            app.render_versions_modal(ctx)
        });
        app.show_versions_modal = false;
        deliver_streams(&mut app, &ctx, "ep1", Ok(make_versions(3)));
        assert_eq!(app.streams.len(), 3);
        assert!(!app.streams_loading);
        assert!(!app.show_versions_modal);
    }

    fn make_series_app() -> StreamFastApp {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.items_by_id.insert(
            "s1".into(),
            make_resume_card_item("s1", "series", "Serie Prova"),
        );
        let ctx = egui::Context::default();
        app.open_detail("s1".into(), &ctx);
        app
    }

    fn send_seasons(
        app: &mut StreamFastApp,
        ctx: &egui::Context,
        series_id: &str,
        res: Result<Vec<Season>, String>,
    ) {
        let prefetch = match &res {
            Ok(seasons) => seasons
                .iter()
                .take(12)
                .map(|season| season.id.clone())
                .collect(),
            Err(_) => Vec::new(),
        };
        app.tx
            .send(WorkerMsg::SeasonsLoaded {
                gen: app.generation,
                series_id: series_id.to_string(),
                res,
                prefetch,
            })
            .unwrap();
        app.process_messages(ctx);
    }

    fn send_episodes(
        app: &mut StreamFastApp,
        ctx: &egui::Context,
        series_id: &str,
        season_id: &str,
        res: Result<Vec<Episode>, String>,
    ) {
        app.tx
            .send(WorkerMsg::EpisodesLoaded {
                gen: app.generation,
                series_id: series_id.to_string(),
                season_id: season_id.to_string(),
                res,
            })
            .unwrap();
        app.process_messages(ctx);
    }

    fn detail_modal_texts(app: &mut StreamFastApp, ctx: &egui::Context) -> Vec<String> {
        let out = run_settled_frame(ctx, Vec2::new(1000.0, 900.0), |ctx| {
            app.render_detail_modal(ctx)
        });
        let (_, texts) = collect_output(&out);
        texts.into_iter().map(|t| t.text).collect()
    }

    fn versions_modal_texts(app: &mut StreamFastApp, ctx: &egui::Context) -> Vec<String> {
        let out = run_settled_frame(ctx, Vec2::new(1000.0, 900.0), |ctx| {
            app.render_versions_modal(ctx)
        });
        let (_, texts) = collect_output(&out);
        texts.into_iter().map(|t| t.text).collect()
    }

    fn test_season(id: &str, number: u32) -> Season {
        Season {
            id: id.into(),
            number,
            name: format!("Stagione {number}"),
        }
    }

    fn test_episode(id: &str, season_number: u32, episode_number: u32, name: &str) -> Episode {
        Episode {
            id: id.into(),
            season_number,
            episode_number,
            name: name.into(),
            description: None,
            runtime_minutes: None,
            image_url: None,
            premiere_date: None,
        }
    }

    fn make_movie_versions_app(auto_play: bool) -> (StreamFastApp, egui::Context) {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.active_profile_id = Some("p1".into());
        app.auto_play_first_stream = auto_play;
        app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
        let ctx = egui::Context::default();
        app.streams_fetching_id = Some("m1".into());
        app.load_streams("movie", "m1", "Film", "2024", &ctx);
        (app, ctx)
    }

    #[test]
    fn test_failed_seasons_show_the_error_until_a_retry_succeeds() {
        let mut app = make_series_app();
        let ctx = egui::Context::default();
        send_seasons(
            &mut app,
            &ctx,
            "s1",
            Err("Il server non risponde.".into()),
        );
        let texts = detail_modal_texts(&mut app, &ctx);
        assert!(
            texts
                .iter()
                .any(|t| t == "Impossibile caricare le stagioni. Il server non risponde."),
            "error not painted: {texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t.contains("Nessun episodio disponibile.")),
            "empty text painted with error: {texts:?}"
        );

        app.open_detail("s1".into(), &ctx);
        let texts = detail_modal_texts(&mut app, &ctx);
        assert!(
            !texts.iter().any(|t| t.contains("Impossibile")),
            "error kept after retry: {texts:?}"
        );

        send_seasons(&mut app, &ctx, "s1", Ok(vec![test_season("sea1", 1)]));
        send_episodes(
            &mut app,
            &ctx,
            "s1",
            "sea1",
            Ok(vec![test_episode("ep1", 1, 1, "Episodio Uno")]),
        );
        let texts = detail_modal_texts(&mut app, &ctx);
        assert!(
            texts.iter().any(|t| t == "Episodio Uno"),
            "episode not painted: {texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t.contains("Impossibile")),
            "error painted after success: {texts:?}"
        );
    }

    #[test]
    fn test_empty_seasons_still_show_the_empty_text() {
        let mut app = make_series_app();
        let ctx = egui::Context::default();
        send_seasons(&mut app, &ctx, "s1", Ok(vec![]));
        let texts = detail_modal_texts(&mut app, &ctx);
        assert!(
            texts.iter().any(|t| t == "Nessun episodio disponibile."),
            "empty text not painted: {texts:?}"
        );
        assert!(!texts.iter().any(|t| t.contains("Impossibile")));
    }

    #[test]
    fn test_failed_episodes_show_the_error_and_remove_the_previous_season() {
        let mut app = make_series_app();
        let ctx = egui::Context::default();
        let sea1 = test_season("sea1", 1);
        let sea2 = test_season("sea2", 2);
        send_seasons(&mut app, &ctx, "s1", Ok(vec![sea1, sea2.clone()]));
        send_episodes(
            &mut app,
            &ctx,
            "s1",
            "sea1",
            Ok(vec![test_episode("ep_s1", 1, 1, "Episodio Stagione 1")]),
        );
        let texts = detail_modal_texts(&mut app, &ctx);
        assert!(texts.iter().any(|t| t == "Episodio Stagione 1"));

        send_episodes(
            &mut app,
            &ctx,
            "s1",
            "sea2",
            Err("Il server non risponde.".into()),
        );
        let texts = detail_modal_texts(&mut app, &ctx);
        assert!(!texts.iter().any(|t| t.contains("Impossibile")));
        assert!(texts.iter().any(|t| t == "Episodio Stagione 1"));

        app.selected_season_idx = 1;
        app.load_episodes("s1", sea2.clone(), &ctx);
        send_episodes(
            &mut app,
            &ctx,
            "s1",
            "sea2",
            Err("Il server non risponde.".into()),
        );
        let texts = detail_modal_texts(&mut app, &ctx);
        assert!(
            texts
                .iter()
                .any(|t| t == "Impossibile caricare gli episodi. Il server non risponde."),
            "error not painted: {texts:?}"
        );
        assert!(!texts.iter().any(|t| t == "Episodio Stagione 1"));

        app.load_episodes("s1", sea2, &ctx);
        let texts = detail_modal_texts(&mut app, &ctx);
        assert!(!texts.iter().any(|t| t.contains("Impossibile")));
        send_episodes(
            &mut app,
            &ctx,
            "s1",
            "sea2",
            Ok(vec![test_episode("ep_s2", 2, 1, "Episodio Stagione 2")]),
        );
        let texts = detail_modal_texts(&mut app, &ctx);
        assert!(
            texts.iter().any(|t| t == "Episodio Stagione 2"),
            "episode not painted: {texts:?}"
        );
        assert!(!texts.iter().any(|t| t.contains("Impossibile")));
    }

    #[test]
    fn test_empty_episodes_still_show_the_empty_text() {
        let mut app = make_series_app();
        let ctx = egui::Context::default();
        send_seasons(&mut app, &ctx, "s1", Ok(vec![test_season("sea1", 1)]));
        send_episodes(&mut app, &ctx, "s1", "sea1", Ok(vec![]));
        let texts = detail_modal_texts(&mut app, &ctx);
        assert!(
            texts.iter().any(|t| t == "Nessun episodio disponibile."),
            "empty text not painted: {texts:?}"
        );
        assert!(!texts.iter().any(|t| t.contains("Impossibile")));
    }

    #[test]
    fn test_late_failure_does_not_remove_arrived_episodes() {
        let mut app = make_series_app();
        let ctx = egui::Context::default();
        send_seasons(&mut app, &ctx, "s1", Ok(vec![test_season("sea1", 1)]));
        send_episodes(
            &mut app,
            &ctx,
            "s1",
            "sea1",
            Ok(vec![test_episode("ep1", 1, 1, "Episodio Uno")]),
        );
        send_episodes(
            &mut app,
            &ctx,
            "s1",
            "sea1",
            Err("Il server non risponde.".into()),
        );
        send_seasons(
            &mut app,
            &ctx,
            "s1",
            Err("Il server non risponde.".into()),
        );
        let texts = detail_modal_texts(&mut app, &ctx);
        assert!(
            texts.iter().any(|t| t == "Episodio Uno"),
            "episode removed by late failure: {texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t.contains("Impossibile")),
            "error painted by late failure: {texts:?}"
        );
    }

    #[test]
    fn test_failed_versions_show_the_error_until_a_retry_succeeds() {
        let (mut app, ctx) = make_movie_versions_app(false);
        deliver_streams(
            &mut app,
            &ctx,
            "m1",
            Err("Il server non risponde.".into()),
        );
        let texts = versions_modal_texts(&mut app, &ctx);
        assert!(
            texts
                .iter()
                .any(|t| t == "Impossibile caricare le versioni. Il server non risponde."),
            "error not painted: {texts:?}"
        );
        assert!(!texts.iter().any(|t| t.contains("Nessuna versione trovata.")));
        assert!(!texts.iter().any(|t| t.contains("m1")));
        assert!(app.error_text.is_none());

        app.streams_fetching_id = Some("m1".into());
        app.refresh_versions(&ctx);
        let texts = versions_modal_texts(&mut app, &ctx);
        assert!(
            texts
                .iter()
                .any(|t| t.contains("Ricerca stream su AIOStreams...")),
            "spinner not painted: {texts:?}"
        );
        assert!(!texts.iter().any(|t| t.contains("Impossibile")));

        deliver_streams(&mut app, &ctx, "m1", Ok(make_versions(2)));
        let texts = versions_modal_texts(&mut app, &ctx);
        assert!(!texts.iter().any(|t| t.contains("Impossibile")));
        assert!(
            texts.iter().any(|t| t.contains("Versione 1")),
            "version not painted: {texts:?}"
        );
    }

    #[test]
    fn test_failed_versions_with_auto_play_open_the_list_with_the_error() {
        let (mut app, ctx) = make_movie_versions_app(true);
        deliver_streams(
            &mut app,
            &ctx,
            "m1",
            Err("Il server non risponde.".into()),
        );
        assert!(app.show_versions_modal);
        assert_eq!(app.versions_item_id.as_deref(), Some("m1"));
        let texts = versions_modal_texts(&mut app, &ctx);
        assert!(
            texts
                .iter()
                .any(|t| t == "Impossibile caricare le versioni. Il server non risponde."),
            "error not painted: {texts:?}"
        );
        assert!(!texts.iter().any(|t| t.contains("Nessuna versione trovata.")));
    }

    #[test]
    fn test_empty_versions_still_show_the_empty_text() {
        let (mut app, ctx) = make_movie_versions_app(false);
        deliver_streams(&mut app, &ctx, "m1", Ok(vec![]));
        let texts = versions_modal_texts(&mut app, &ctx);
        assert!(
            texts
                .iter()
                .any(|t| t == "Nessuna versione trovata."),
            "empty text not painted: {texts:?}"
        );
        assert!(!texts.iter().any(|t| t.contains("Impossibile")));
    }

    fn make_catalogs_app() -> StreamFastApp {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.client = None;
        app.active_profile_id = Some("p1".into());
        app.manifest_loading = false;
        app.catalog_queue = LoadQueue::new(MAX_OPEN_CATALOGS);
        for id in ["movies", "new", "series"] {
            app.catalog_queue.request(id.to_string());
        }
        for _ in 0..3 {
            app.catalog_queue.next();
        }
        app.manifest = Some(Manifest {
            id: "m".into(),
            name: "AIO".into(),
            version: "1.0".into(),
            description: None,
            logo: None,
            types: vec!["movie".into(), "series".into()],
            catalogs: vec![
                crate::types::CatalogRef {
                    media_type: "movie".into(),
                    id: "movies".into(),
                    name: "Film popolari".into(),
                },
                crate::types::CatalogRef {
                    media_type: "movie".into(),
                    id: "new".into(),
                    name: "Film nuovi".into(),
                },
                crate::types::CatalogRef {
                    media_type: "series".into(),
                    id: "series".into(),
                    name: "Serie popolari".into(),
                },
            ],
            search_catalogs: Vec::new(),
        });
        app
    }

    fn send_catalog(
        app: &mut StreamFastApp,
        ctx: &egui::Context,
        id: &str,
        res: Result<Vec<CatalogItem>, String>,
    ) {
        app.tx
            .send(WorkerMsg::CatalogLoaded {
                gen: app.generation,
                catalog_id: id.to_string(),
                res,
            })
            .unwrap();
        app.process_messages(ctx);
    }

    fn send_resume(
        app: &mut StreamFastApp,
        ctx: &egui::Context,
        res: Result<Vec<CatalogItem>, String>,
    ) {
        app.tx
            .send(WorkerMsg::ResumeLoaded {
                gen: app.generation,
                profile_id: app.active_profile_id.clone(),
                res,
            })
            .unwrap();
        app.process_messages(ctx);
    }

    fn browse_painted_texts(
        app: &mut StreamFastApp,
        ctx: &egui::Context,
        size: Vec2,
    ) -> Vec<PaintedText> {
        let out = run_settled_frame(ctx, size, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.render_browse(ui, ctx);
            });
        });
        let (_, texts) = collect_output(&out);
        texts
    }

    fn browse_texts(app: &mut StreamFastApp, ctx: &egui::Context) -> Vec<String> {
        browse_painted_texts(app, ctx, Vec2::new(1000.0, 2000.0))
            .into_iter()
            .map(|t| t.text)
            .collect()
    }

    #[test]
    fn test_failed_catalog_shows_its_name_and_reason_and_the_others_stay() {
        let mut app = make_catalogs_app();
        let ctx = egui::Context::default();
        let r1 = "Il server non risponde.";
        send_catalog(
            &mut app,
            &ctx,
            "movies",
            Ok(vec![make_resume_card_item("m1", "movie", "Film Uno")]),
        );
        send_catalog(&mut app, &ctx, "new", Err(r1.into()));
        send_catalog(
            &mut app,
            &ctx,
            "series",
            Ok(vec![make_resume_card_item("s1", "series", "Serie Uno")]),
        );
        let texts = browse_texts(&mut app, &ctx);
        let expected =
            "Impossibile caricare il catalogo \"Film nuovi\". Il server non risponde.";
        assert_eq!(
            texts.iter().filter(|t| t.as_str() == expected).count(),
            1,
            "error not painted: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "Film popolari"),
            "row title missing: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "Serie popolari"),
            "row title missing: {texts:?}"
        );
        let impossibili: Vec<_> = texts
            .iter()
            .filter(|t| t.contains("Impossibile"))
            .collect();
        assert_eq!(
            impossibili.len(),
            1,
            "unexpected error texts: {impossibili:?}"
        );
    }

    #[test]
    fn test_all_catalogs_failed_for_the_same_reason_show_one_message() {
        let mut app = make_catalogs_app();
        let ctx = egui::Context::default();
        let r1 = "Il server non risponde.";
        send_catalog(&mut app, &ctx, "movies", Err(r1.into()));
        send_catalog(&mut app, &ctx, "new", Err(r1.into()));
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            !texts.iter().any(|t| t.contains("Impossibile")),
            "premature error: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "Caricamento cataloghi..."),
            "spinner missing: {texts:?}"
        );
        send_catalog(&mut app, &ctx, "series", Err(r1.into()));
        let texts = browse_texts(&mut app, &ctx);
        let impossibili: Vec<_> = texts
            .iter()
            .filter(|t| t.contains("Impossibile"))
            .collect();
        assert_eq!(
            impossibili.len(),
            1,
            "expected one error: {impossibili:?}"
        );
        assert_eq!(
            impossibili[0].as_str(),
            "Impossibile caricare i cataloghi. Il server non risponde."
        );
    }

    #[test]
    fn test_all_catalogs_failed_for_different_reasons_show_each_one() {
        let mut app = make_catalogs_app();
        let ctx = egui::Context::default();
        let r1 = "Il server non risponde.";
        let r2 = "Il server ha dato una risposta illeggibile.";
        send_catalog(&mut app, &ctx, "movies", Err(r1.into()));
        send_catalog(&mut app, &ctx, "new", Err(r1.into()));
        send_catalog(&mut app, &ctx, "series", Err(r2.into()));
        let texts = browse_texts(&mut app, &ctx);
        let expected = [
            "Impossibile caricare il catalogo \"Film popolari\". Il server non risponde.",
            "Impossibile caricare il catalogo \"Film nuovi\". Il server non risponde.",
            "Impossibile caricare il catalogo \"Serie popolari\". Il server ha dato una risposta illeggibile.",
        ];
        let impossibili: Vec<_> = texts
            .iter()
            .filter(|t| t.contains("Impossibile"))
            .collect();
        assert_eq!(
            impossibili.len(),
            3,
            "expected three errors: {impossibili:?}"
        );
        for e in expected {
            assert_eq!(
                texts.iter().filter(|t| t.as_str() == e).count(),
                1,
                "missing error {e}: {texts:?}"
            );
        }
    }

    #[test]
    fn test_movie_and_series_pages_show_the_error_instead_of_the_empty_text() {
        let mut app = make_catalogs_app();
        let ctx = egui::Context::default();
        let r1 = "Il server non risponde.";
        send_catalog(&mut app, &ctx, "movies", Err(r1.into()));
        send_catalog(&mut app, &ctx, "new", Ok(vec![]));
        send_catalog(
            &mut app,
            &ctx,
            "series",
            Ok(vec![make_resume_card_item("s1", "series", "Serie Uno")]),
        );
        app.nav = NavFilter::Movies;
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            texts.iter().any(|t| {
                t == "Impossibile caricare il catalogo \"Film popolari\". Il server non risponde."
            }),
            "movie error missing: {texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t.contains("Nessun film disponibile")),
            "empty text drawn: {texts:?}"
        );
        app.nav = NavFilter::Series;
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            texts.iter().any(|t| t == "Serie Uno"),
            "series missing: {texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t.contains("Impossibile")),
            "unexpected error: {texts:?}"
        );

        let mut app = make_catalogs_app();
        send_catalog(
            &mut app,
            &ctx,
            "movies",
            Ok(vec![make_resume_card_item("m1", "movie", "Film Uno")]),
        );
        send_catalog(
            &mut app,
            &ctx,
            "new",
            Ok(vec![make_resume_card_item("m2", "movie", "Film Due")]),
        );
        send_catalog(&mut app, &ctx, "series", Err(r1.into()));
        app.nav = NavFilter::Series;
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            texts.iter().any(|t| {
                t == "Impossibile caricare il catalogo \"Serie popolari\". Il server non risponde."
            }),
            "series error missing: {texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t.contains("Nessuna serie disponibile")),
            "empty text drawn: {texts:?}"
        );
        app.nav = NavFilter::Movies;
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            texts.iter().any(|t| t == "Film Uno"),
            "film missing: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "Film Due"),
            "film missing: {texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t.contains("Impossibile")),
            "unexpected error: {texts:?}"
        );
    }

    #[test]
    fn test_movie_page_shows_the_error_above_the_films_that_arrived() {
        let mut app = make_catalogs_app();
        let ctx = egui::Context::default();
        let r1 = "Il server non risponde.";
        send_catalog(
            &mut app,
            &ctx,
            "movies",
            Ok(vec![make_resume_card_item("m1", "movie", "Film Uno")]),
        );
        send_catalog(&mut app, &ctx, "new", Err(r1.into()));
        send_catalog(&mut app, &ctx, "series", Ok(vec![]));
        app.nav = NavFilter::Movies;
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            texts.iter().any(|t| t == "Film Uno"),
            "film missing: {texts:?}"
        );
        assert!(
            texts
                .iter()
                .any(|t| t == "Impossibile caricare il catalogo \"Film nuovi\". Il server non risponde."),
            "error missing: {texts:?}"
        );
        app.nav = NavFilter::Series;
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            texts
                .iter()
                .any(|t| t == "Nessuna serie disponibile nei cataloghi caricati."),
            "empty text missing: {texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t.contains("Impossibile")),
            "unexpected error: {texts:?}"
        );
    }

    #[test]
    fn test_empty_catalogs_still_show_the_empty_text() {
        let mut app = make_catalogs_app();
        let ctx = egui::Context::default();
        send_catalog(&mut app, &ctx, "movies", Ok(vec![]));
        send_catalog(&mut app, &ctx, "new", Ok(vec![]));
        send_catalog(&mut app, &ctx, "series", Ok(vec![]));
        app.nav = NavFilter::Movies;
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            texts
                .iter()
                .any(|t| t == "Nessun film disponibile nei cataloghi caricati."),
            "movie empty text missing: {texts:?}"
        );
        app.nav = NavFilter::Series;
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            texts
                .iter()
                .any(|t| t == "Nessuna serie disponibile nei cataloghi caricati."),
            "series empty text missing: {texts:?}"
        );
        app.nav = NavFilter::Home;
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            !texts.iter().any(|t| t.contains("Impossibile")),
            "unexpected error: {texts:?}"
        );
    }

    #[test]
    fn test_failed_continue_watching_shows_the_error_and_keeps_old_cards() {
        let mut app = make_catalogs_app();
        let ctx = egui::Context::default();
        let r1 = "Il server non risponde.";
        send_catalog(
            &mut app,
            &ctx,
            "movies",
            Ok(vec![make_resume_card_item("m1", "movie", "Film Uno")]),
        );
        send_catalog(&mut app, &ctx, "new", Ok(vec![]));
        send_catalog(&mut app, &ctx, "series", Ok(vec![]));
        send_resume(&mut app, &ctx, Err(r1.into()));
        app.nav = NavFilter::Home;
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            texts
                .iter()
                .any(|t| t == "Impossibile caricare Continua a guardare. Il server non risponde."),
            "resume error missing: {texts:?}"
        );
        app.nav = NavFilter::Movies;
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            !texts.iter().any(|t| t.contains("Impossibile")),
            "resume error painted on Movies: {texts:?}"
        );
        app.nav = NavFilter::Home;
        send_resume(
            &mut app,
            &ctx,
            Ok(vec![make_resume_card_item("r1", "movie", "Ripresa Uno")]),
        );
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            !texts.iter().any(|t| t.contains("Impossibile")),
            "resume error not cleared: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "Ripresa Uno"),
            "card missing: {texts:?}"
        );
        send_resume(&mut app, &ctx, Err(r1.into()));
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            texts
                .iter()
                .any(|t| t == "Impossibile caricare Continua a guardare. Il server non risponde."),
            "resume error missing: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "Ripresa Uno"),
            "old card lost: {texts:?}"
        );
        send_resume(
            &mut app,
            &ctx,
            Ok(vec![make_resume_card_item("r1", "movie", "Ripresa Uno")]),
        );
        let before = browse_texts(&mut app, &ctx);
        assert!(
            !before.iter().any(|t| t.contains("Impossibile")),
            "resume error not cleared: {before:?}"
        );
        app.tx
            .send(WorkerMsg::ResumeLoaded {
                gen: app.generation,
                profile_id: Some("p2".into()),
                res: Err(r1.into()),
            })
            .unwrap();
        app.process_messages(&ctx);
        let after = browse_texts(&mut app, &ctx);
        assert!(
            !after.iter().any(|t| t.contains("Impossibile")),
            "other profile error painted: {after:?}"
        );
        assert!(
            after.iter().any(|t| t == "Ripresa Uno"),
            "card missing: {after:?}"
        );
    }

    #[test]
    fn test_reloading_clears_the_loading_errors() {
        let mut app = make_catalogs_app();
        let ctx = egui::Context::default();
        let r1 = "Il server non risponde.";
        send_catalog(&mut app, &ctx, "movies", Ok(vec![]));
        send_catalog(&mut app, &ctx, "new", Ok(vec![]));
        send_catalog(&mut app, &ctx, "series", Ok(vec![]));
        send_resume(&mut app, &ctx, Err(r1.into()));
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            texts
                .iter()
                .any(|t| t == "Impossibile caricare Continua a guardare. Il server non risponde."),
            "resume error missing: {texts:?}"
        );
        app.load_continue_watching(&ctx);
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            !texts.iter().any(|t| t.contains("Impossibile")),
            "resume error not cleared: {texts:?}"
        );

        send_catalog(&mut app, &ctx, "movies", Err(r1.into()));
        send_resume(&mut app, &ctx, Err(r1.into()));
        app.base_url = "http://127.0.0.1:9".into();
        app.connect(&ctx);
        assert!(app.catalog_errors.is_empty(), "connect must clear catalog_errors");
        assert!(app.resume_error.is_none(), "connect must clear resume_error");
    }

    #[test]
    fn test_long_loading_error_wraps_inside_the_window() {
        let mut app = make_catalogs_app();
        let ctx = egui::Context::default();
        let long = "Il server non risponde. Controlla l'indirizzo, la connessione e che il server sia acceso.";
        send_catalog(
            &mut app,
            &ctx,
            "movies",
            Ok(vec![make_resume_card_item("m1", "movie", "Film Uno")]),
        );
        send_catalog(&mut app, &ctx, "new", Err(long.into()));
        send_catalog(&mut app, &ctx, "series", Ok(vec![]));
        let painted = browse_painted_texts(&mut app, &ctx, Vec2::new(700.0, 2000.0));
        let err = painted
            .iter()
            .find(|t| t.text.starts_with("Impossibile caricare il catalogo"))
            .unwrap_or_else(|| {
                panic!(
                    "error not painted: {:?}",
                    painted.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
                )
            });
        assert!(
            err.rows > 1,
            "error did not wrap: rows={}",
            err.rows
        );
        assert!(
            err.rect.right() <= 700.0,
            "error overflows window: right={}",
            err.rect.right()
        );
    }

    fn mock_server_test_app(server: &MockAioStreamsServer) -> StreamFastApp {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        let cfg = server.default_config();
        app.base_url = cfg.base_url;
        app.uuid = cfg.uuid;
        app.password = cfg.password;
        app.active_profile_id = cfg.active_profile_id;
        app.profile_picked = true;
        app
    }

    fn closed_port_config() -> AioConfig {
        AioConfig {
            base_url: "http://127.0.0.1:9".into(),
            uuid: "u".into(),
            password: "p".into(),
            active_profile_id: Some("p1".into()),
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
        }
    }

    fn browse_frame_with_events(
        app: &mut StreamFastApp,
        ctx: &egui::Context,
        size: Vec2,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        run_frame(ctx, size, events, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.render_browse(ui, ctx);
            });
        })
    }

    fn settle_browse(
        app: &mut StreamFastApp,
        ctx: &egui::Context,
        timeout: Duration,
    ) -> Option<egui::FullOutput> {
        let deadline = Instant::now() + timeout;
        let size = Vec2::new(1000.0, 700.0);
        loop {
            app.process_messages(ctx);
            let _ = browse_frame_with_events(app, ctx, size, vec![]);
            app.process_messages(ctx);
            if !app.is_loading() && app.manifest.is_some() {
                let out = browse_frame_with_events(app, ctx, size, vec![]);
                app.process_messages(ctx);
                if !app.is_loading() {
                    return Some(out);
                }
            }
            if Instant::now() >= deadline {
                return None;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn visible_texts_with_pos(output: &egui::FullOutput) -> Vec<(String, Pos2)> {
        fn walk(
            shape: &egui::epaint::Shape,
            clip: Rect,
            out: &mut Vec<(String, Pos2)>,
        ) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    let rect = Rect::from_min_size(t.pos, t.galley.size());
                    if rect_inside_clip(rect, clip) {
                        out.push((t.galley.job.text.clone(), t.pos));
                    }
                }
                egui::epaint::Shape::Vec(v) => {
                    for inner in v {
                        walk(inner, clip, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for cs in &output.shapes {
            walk(&cs.shape, cs.clip_rect, &mut out);
        }
        out
    }

    fn record_visible_catalogs(
        out: &egui::FullOutput,
        manifest: &[crate::types::CatalogRef],
        app: &StreamFastApp,
        seen_ids: &mut Vec<String>,
        seen_errors: &mut HashSet<String>,
    ) {
        let mut visible = visible_texts_with_pos(out);
        visible.sort_by(|a, b| {
            a.1.y.partial_cmp(&b.1.y).unwrap_or(std::cmp::Ordering::Equal)
        });
        for (text, _) in &visible {
            if text.starts_with("Impossibile") {
                seen_errors.insert(text.clone());
            }
        }
        for (text, _) in visible {
            if let Some(cat) = manifest.iter().find(|c| c.name == text) {
                if !seen_ids.contains(&cat.id) {
                    assert!(
                        app.catalog_rows.contains_key(&cat.id),
                        "title {:?} painted on a placeholder row",
                        cat.name
                    );
                    seen_ids.push(cat.id.clone());
                }
            }
        }
    }

    fn make_home_app(
        catalogs: Vec<(&str, &str)>,
        rows: Vec<(&str, Vec<CatalogItem>)>,
    ) -> StreamFastApp {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.active_profile_id = Some("p1".into());
        app.manifest_loading = false;
        app.manifest = Some(Manifest {
            id: "m".into(),
            name: "AIO".into(),
            version: "1.0".into(),
            description: None,
            logo: None,
            types: vec!["movie".into()],
            catalogs: catalogs
                .into_iter()
                .map(|(id, name)| crate::types::CatalogRef {
                    media_type: "movie".into(),
                    id: id.into(),
                    name: name.into(),
                })
                .collect(),
            search_catalogs: Vec::new(),
        });
        for (id, items) in rows {
            app.catalog_rows.insert(id.into(), items);
        }
        let catalog_ids: Vec<String> = app
            .manifest
            .as_ref()
            .unwrap()
            .catalogs
            .iter()
            .map(|c| c.id.clone())
            .collect();
        for id in catalog_ids {
            if let Some(items) = app.catalog_rows.get(&id) {
                app.page_titles.add(items);
            }
        }
        app
    }

    fn home_text_top(app: &mut StreamFastApp, ctx: &egui::Context, wanted: &str) -> f32 {
        let painted = browse_painted_texts(app, ctx, Vec2::new(1000.0, 2000.0));
        painted
            .iter()
            .find(|t| t.text == wanted)
            .unwrap_or_else(|| {
                panic!(
                    "text {wanted:?} not painted: {:?}",
                    painted.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
                )
            })
            .rect
            .top()
    }

    fn make_36_catalogs_app(client: Option<Arc<AioStreamsClient>>) -> StreamFastApp {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.active_profile_id = Some("p1".into());
        app.profile_picked = true;
        app.manifest_loading = false;
        app.catalog_queue = LoadQueue::new(MAX_OPEN_CATALOGS);
        app.manifest = Some(Manifest {
            id: "m".into(),
            name: "AIO".into(),
            version: "1.0".into(),
            description: None,
            logo: None,
            types: vec!["movie".into()],
            catalogs: (0..36)
                .map(|i| crate::types::CatalogRef {
                    media_type: "movie".into(),
                    id: format!("c{i}"),
                    name: format!("Catalogo {i}"),
                })
                .collect(),
            search_catalogs: Vec::new(),
        });
        app.client = client;
        app
    }

    #[test]
    fn test_home_scrolling_loads_every_catalog_and_only_the_failing_error() {
        let server = MockAioStreamsServer::start().expect("mock server");
        server.set_failing_catalog(true);
        let mut app = mock_server_test_app(&server);
        let ctx = egui::Context::default();
        app.connect(&ctx);
        assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.manifest.is_some()
        }));
        let catalogs = app.manifest.as_ref().unwrap().catalogs.clone();
        assert_eq!(catalogs.len(), 37);
        let failing_id = crate::mock_server::FAILING_CATALOG_ID.to_string();
        let expected_ids: Vec<String> = catalogs
            .iter()
            .filter(|c| c.id != failing_id)
            .map(|c| c.id.clone())
            .collect();
        assert_eq!(expected_ids.len(), 36);
        let size = Vec2::new(1000.0, 700.0);
        let _ = browse_frame_with_events(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
        );
        let mut seen_ids: Vec<String> = Vec::new();
        let mut seen_errors: HashSet<String> = HashSet::new();
        let out = settle_browse(&mut app, &ctx, Duration::from_secs(10))
            .expect("initial settle");
        record_visible_catalogs(&out, &catalogs, &app, &mut seen_ids, &mut seen_errors);
        let deadline = Instant::now() + Duration::from_secs(45);
        let mut steps = 0;
        while seen_ids.len() < expected_ids.len() {
            assert!(
                Instant::now() < deadline && steps < 300,
                "did not reach the bottom: seen {} of {}, errors {:?}",
                seen_ids.len(),
                expected_ids.len(),
                seen_errors
            );
            let _ = browse_frame_with_events(
                &mut app,
                &ctx,
                size,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -300.0),
                    modifiers: egui::Modifiers::NONE,
                }],
            );
            let out = settle_browse(&mut app, &ctx, Duration::from_secs(10))
                .expect("settle after scroll step");
            record_visible_catalogs(&out, &catalogs, &app, &mut seen_ids, &mut seen_errors);
            steps += 1;
        }
        assert_eq!(seen_ids, expected_ids, "catalogs not met in server order");
        for c in &catalogs {
            if c.id == failing_id {
                assert!(!app.catalog_rows.contains_key(&c.id));
                assert!(app.catalog_errors.contains_key(&c.id));
            } else {
                assert!(
                    app.catalog_rows.contains_key(&c.id),
                    "catalog {} did not arrive",
                    c.name
                );
                assert!(!app.catalog_errors.contains_key(&c.id));
            }
        }
        assert_eq!(app.catalog_rows.len(), 36);
        assert_eq!(app.catalog_errors.len(), 1);
        assert_eq!(seen_errors.len(), 1, "unexpected errors: {:?}", seen_errors);
        let only_error = seen_errors.iter().next().unwrap();
        assert!(
            only_error.starts_with(
                "Impossibile caricare il catalogo \"Catalogo che non risponde\"."
            ),
            "wrong error text: {only_error:?}"
        );
        let max_open = server.max_open_catalog_requests();
        assert!(max_open <= 4, "more than 4 open: {max_open}");
        assert!(max_open > 1, "requests never overlapped: {max_open}");
    }

    #[test]
    fn test_home_without_scrolling_asks_only_the_first_four() {
        let server = MockAioStreamsServer::start().expect("mock server");
        let mut app = mock_server_test_app(&server);
        let ctx = egui::Context::default();
        app.connect(&ctx);
        assert!(settle_browse(&mut app, &ctx, Duration::from_secs(10)).is_some());
        let catalogs = app.manifest.as_ref().unwrap().catalogs.clone();
        assert_eq!(catalogs.len(), 36);
        for cat in catalogs.iter().take(FIRST_CATALOGS) {
            assert!(
                app.catalog_rows.contains_key(&cat.id),
                "first catalog {} did not arrive",
                cat.name
            );
        }
        let last_id = catalogs.last().unwrap().id.clone();
        assert!(!app.catalog_rows.contains_key(&last_id));
        assert!(!app.catalog_errors.contains_key(&last_id));
        assert_eq!(app.catalog_queue.open_count(), 0);
        assert!(!app.catalog_queue.is_busy());
        assert!(!app.is_loading());
        let arrived = app.catalog_rows.len();
        assert!(
            arrived * 2 < catalogs.len(),
            "too many catalogs arrived without scrolling: {arrived}"
        );
    }

    #[test]
    fn test_manifest_arrival_opens_exactly_the_first_four_catalogs() {
        let server = MockAioStreamsServer::start().expect("mock server");
        let mut app = mock_server_test_app(&server);
        let ctx = egui::Context::default();
        app.connect(&ctx);
        assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.manifest.is_some()
        }));
        assert_eq!(app.catalog_queue.open_count(), 4);
        assert!(app.catalog_rows.is_empty());
    }

    #[test]
    fn test_fast_jump_to_the_bottom_ask_the_last_catalogs_not_the_middle() {
        let server = MockAioStreamsServer::start().expect("mock server");
        let mut app = mock_server_test_app(&server);
        let ctx = egui::Context::default();
        app.connect(&ctx);
        assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.manifest.is_some()
        }));
        assert_eq!(app.catalog_queue.open_count(), 4);
        let catalogs = app.manifest.as_ref().unwrap().catalogs.clone();
        assert_eq!(catalogs.len(), 36);
        let size = Vec2::new(1000.0, 700.0);
        let _ = browse_frame_with_events(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
        );
        let _ = browse_frame_with_events(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -100000.0),
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(settle_browse(&mut app, &ctx, Duration::from_secs(10)).is_some());
        let last_id = catalogs.last().unwrap().id.clone();
        assert!(
            app.catalog_rows.contains_key(&last_id),
            "last catalog did not arrive"
        );
        let middle_missing = catalogs[10..25].iter().any(|c| {
            !app.catalog_rows.contains_key(&c.id)
                && !app.catalog_errors.contains_key(&c.id)
        });
        assert!(middle_missing, "middle catalogs should not have arrived");
    }

    #[test]
    fn test_placeholder_row_has_the_same_height_as_an_arrived_row() {
        for top10 in [false, true] {
            let ctx = egui::Context::default();
            let item_a = make_resume_card_item("a1", "movie", "Titolo A");
            let item_b = make_resume_card_item("b1", "movie", "Titolo B");
            let mut placeholder = make_home_app(
                vec![("a", "Primo Catalogo"), ("b", "Secondo Catalogo")],
                vec![("b", vec![item_b.clone()])],
            );
            let mut arrived = make_home_app(
                vec![("a", "Primo Catalogo"), ("b", "Secondo Catalogo")],
                vec![("a", vec![item_a]), ("b", vec![item_b])],
            );
            if top10 {
                for app in [&mut placeholder, &mut arrived] {
                    app.top10_mode = "manual".into();
                    app.top10_catalog_ids = vec!["a".into()];
                }
            }
            let y_placeholder =
                home_text_top(&mut placeholder, &ctx, "Secondo Catalogo");
            let y_arrived = home_text_top(&mut arrived, &ctx, "Secondo Catalogo");
            assert!(
                (y_placeholder - y_arrived).abs() <= 0.5,
                "top10={top10}: placeholder y {y_placeholder}, arrived y {y_arrived}"
            );
        }
    }

    #[test]
    fn test_old_gen_catalog_answer_changes_nothing() {
        let mut app = make_catalogs_app();
        let ctx = egui::Context::default();
        let old_gen = app.generation.wrapping_sub(1);
        app.tx
            .send(WorkerMsg::CatalogLoaded {
                gen: old_gen,
                catalog_id: "movies".into(),
                res: Ok(vec![make_resume_card_item("m1", "movie", "Film Uno")]),
            })
            .unwrap();
        app.tx
            .send(WorkerMsg::CatalogLoaded {
                gen: old_gen,
                catalog_id: "new".into(),
                res: Err("vecchio errore".into()),
            })
            .unwrap();
        app.process_messages(&ctx);
        assert!(app.catalog_rows.is_empty());
        assert!(app.catalog_errors.is_empty());
        assert_eq!(app.catalog_queue.open_count(), 3);
        assert!(app.is_loading());
    }

    #[test]
    fn test_catalog_error_disappears_when_the_catalog_arrives() {
        let mut app = make_catalogs_app();
        let ctx = egui::Context::default();
        send_catalog(
            &mut app,
            &ctx,
            "movies",
            Err("Il server non risponde.".into()),
        );
        send_catalog(&mut app, &ctx, "new", Err("Altro motivo.".into()));
        send_catalog(&mut app, &ctx, "series", Err("Altro motivo.".into()));
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            texts.iter().any(|t| {
                t == "Impossibile caricare il catalogo \"Film popolari\". Il server non risponde."
            }),
            "movie error missing: {texts:?}"
        );
        send_catalog(
            &mut app,
            &ctx,
            "movies",
            Ok(vec![make_resume_card_item("m1", "movie", "Film Uno")]),
        );
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            !texts.iter().any(|t| {
                t == "Impossibile caricare il catalogo \"Film popolari\". Il server non risponde."
            }),
            "movie error did not disappear: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "Film popolari"),
            "row title missing: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "Film Uno"),
            "row item missing: {texts:?}"
        );
        assert!(
            texts
                .iter()
                .any(|t| t == "Impossibile caricare il catalogo \"Film nuovi\". Altro motivo."),
            "other error missing: {texts:?}"
        );
    }

    #[test]
    fn test_common_error_tries_the_next_four_and_none_without_a_client() {
        let ctx = egui::Context::default();
        let reason = "Motivo uguale.";
        // The mock server does not know these ids: it answers 404 to each, at once.
        // A closed port would do too, but Windows takes 2 s to refuse a connection.
        let server = MockAioStreamsServer::start().expect("mock server");
        for with_client in [false, true] {
            let mut app = if with_client {
                make_36_catalogs_app(Some(Arc::new(AioStreamsClient::new(
                    server.default_config(),
                ))))
            } else {
                make_36_catalogs_app(None)
            };
            for i in 0..4 {
                assert!(app.catalog_queue.request(format!("c{i}")));
            }
            if with_client {
                app.start_catalogs(&ctx);
            } else {
                for _ in 0..4 {
                    app.catalog_queue.next();
                }
                for i in 0..4 {
                    send_catalog(
                        &mut app,
                        &ctx,
                        &format!("c{i}"),
                        Err(reason.into()),
                    );
                }
            }
            if with_client {
                assert!(pump_until(&mut app, &ctx, Duration::from_secs(15), |a| {
                    a.catalog_errors.len() == 4
                }));
            }
            assert!(!app.is_loading());
            let reasons: HashSet<String> = app.catalog_errors.values().cloned().collect();
            assert_eq!(reasons.len(), 1, "first four errors must match: {reasons:?}");
            let first_err = reasons.iter().next().unwrap().clone();
            let expected_common = format!("Impossibile caricare i cataloghi. {first_err}");
            let size = Vec2::new(1000.0, 700.0);
            let out = browse_frame_with_events(&mut app, &ctx, size, vec![]);
            let texts: Vec<String> = visible_texts_with_pos(&out)
                .into_iter()
                .map(|(t, _)| t)
                .collect();
            let common_count = texts
                .iter()
                .filter(|t| t.as_str() == expected_common)
                .count();
            let impossible_count = texts
                .iter()
                .filter(|t| t.contains("Impossibile"))
                .count();
            assert_eq!(common_count, 1, "texts: {texts:?}");
            assert_eq!(impossible_count, 1, "texts: {texts:?}");
            assert!(
                !texts.iter().any(|t| t.starts_with("Catalogo ")),
                "catalog title painted under common error: {texts:?}"
            );
            if !with_client {
                assert_eq!(app.catalog_queue.open_count(), 0);
                assert!(!app.catalog_queue.is_busy());
            } else {
                assert_eq!(app.catalog_queue.open_count(), 4);
                let deadline = Instant::now() + Duration::from_secs(30);
                loop {
                    app.process_messages(&ctx);
                    let _ = browse_frame_with_events(&mut app, &ctx, size, vec![]);
                    app.process_messages(&ctx);
                    if app.catalog_errors.len() == 36 && !app.is_loading() {
                        break;
                    }
                    assert!(
                        Instant::now() < deadline,
                        "not all failed: {} errors, loading {}",
                        app.catalog_errors.len(),
                        app.is_loading()
                    );
                    thread::sleep(Duration::from_millis(10));
                }
                let out = browse_frame_with_events(&mut app, &ctx, size, vec![]);
                let texts: Vec<String> = visible_texts_with_pos(&out)
                    .into_iter()
                    .map(|(t, _)| t)
                    .collect();
                assert_eq!(
                    texts
                        .iter()
                        .filter(|t| t.contains("Impossibile"))
                        .count(),
                    1,
                    "expected one message after all failed: {texts:?}"
                );
                assert!(
                    !texts.iter().any(|t| t.starts_with("Catalogo ")),
                    "placeholder title painted: {texts:?}"
                );
                assert!(!app.is_loading());
                send_catalog(
                    &mut app,
                    &ctx,
                    "c20",
                    Ok(vec![make_resume_card_item("m20", "movie", "Titolo Ventuno")]),
                );
                let out = browse_frame_with_events(
                    &mut app,
                    &ctx,
                    Vec2::new(1000.0, 2000.0),
                    vec![],
                );
                let texts: Vec<String> = visible_texts_with_pos(&out)
                    .into_iter()
                    .map(|(t, _)| t)
                    .collect();
                assert!(
                    texts.iter().any(|t| t == "Catalogo 20"),
                    "arrived row title missing: {texts:?}"
                );
                assert!(
                    texts.iter().any(|t| t == "Titolo Ventuno"),
                    "arrived row item missing: {texts:?}"
                );
                assert!(
                    !texts
                        .iter()
                        .any(|t| t.starts_with("Impossibile caricare i cataloghi.")),
                    "common error still shown: {texts:?}"
                );
                assert!(
                    texts.iter().any(|t| {
                        t.starts_with(
                            "Impossibile caricare il catalogo \"Catalogo 0\".",
                        )
                    }),
                    "named error missing: {texts:?}"
                );
            }
        }
    }

    static CATALOGS_TMP_SEQ: std::sync::atomic::AtomicU64 =
        std::sync::atomic::AtomicU64::new(1);

    fn catalogs_temp_dir(name: &str) -> PathBuf {
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let d = base.join(format!(
            "sf_ui_catalogs_{name}_{}_{}",
            std::process::id(),
            CATALOGS_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn saved_catalogs_file(dir: &std::path::Path, account: &str) -> PathBuf {
        dir.join("home")
            .join(format!("cat-{}.json", cache::hash_key(account)))
    }

    fn send_three_catalogs(app: &mut StreamFastApp, ctx: &egui::Context) {
        send_catalog(
            app,
            ctx,
            "movies",
            Ok(vec![make_resume_card_item("m1", "movie", "Film Uno")]),
        );
        send_catalog(
            app,
            ctx,
            "new",
            Ok(vec![make_resume_card_item("m2", "movie", "Film Due")]),
        );
        send_catalog(
            app,
            ctx,
            "series",
            Ok(vec![make_resume_card_item("s1", "series", "Serie Uno")]),
        );
    }

    #[test]
    fn test_catalogs_saved_after_all_three_arrive() {
        let dir = catalogs_temp_dir("after_three");
        let mut app = make_catalogs_app();
        app.catalogs_dir = Some(dir.clone());
        let account = saved_home::account_key(&app.base_url, &app.uuid);
        let path = saved_catalogs_file(&dir, &account);
        let ctx = egui::Context::default();

        send_catalog(
            &mut app,
            &ctx,
            "movies",
            Ok(vec![make_resume_card_item("m1", "movie", "Film Uno")]),
        );
        assert!(app.catalogs_saver.is_none(), "no save while catalogs load");
        assert!(app.catalogs_dirty);
        assert!(!path.exists());

        send_catalog(
            &mut app,
            &ctx,
            "new",
            Ok(vec![make_resume_card_item("m2", "movie", "Film Due")]),
        );
        assert!(app.catalogs_saver.is_none(), "no save while catalogs load");
        assert!(app.catalogs_dirty);
        assert!(!path.exists());

        send_catalog(
            &mut app,
            &ctx,
            "series",
            Ok(vec![make_resume_card_item("s1", "series", "Serie Uno")]),
        );
        assert!(
            app.catalogs_saver.is_some(),
            "the last arrival must start the save"
        );
        assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.catalogs_saver.is_none()
        }));
        let saved = saved_home::load_catalogs_in(&dir, &account).expect("saved home written");
        assert_eq!(saved.manifest.catalogs.len(), 3);
        assert_eq!(saved.rows.len(), 3);
        assert_eq!(saved.rows["movies"][0].name, "Film Uno");
        assert_eq!(saved.rows["new"][0].name, "Film Due");
        assert_eq!(saved.rows["series"][0].name, "Serie Uno");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_catalogs_saved_when_last_answer_is_an_error() {
        let dir = catalogs_temp_dir("last_error");
        let mut app = make_catalogs_app();
        app.catalogs_dir = Some(dir.clone());
        let account = saved_home::account_key(&app.base_url, &app.uuid);
        let path = saved_catalogs_file(&dir, &account);
        let ctx = egui::Context::default();

        send_catalog(
            &mut app,
            &ctx,
            "movies",
            Ok(vec![make_resume_card_item("m1", "movie", "Film Uno")]),
        );
        send_catalog(
            &mut app,
            &ctx,
            "new",
            Ok(vec![make_resume_card_item("m2", "movie", "Film Due")]),
        );
        assert!(app.catalogs_saver.is_none());
        assert!(!path.exists());

        send_catalog(&mut app, &ctx, "series", Err("Il server non risponde.".into()));
        assert!(
            app.catalogs_saver.is_some(),
            "the error as last answer must start the save"
        );
        assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.catalogs_saver.is_none()
        }));
        let saved = saved_home::load_catalogs_in(&dir, &account).expect("saved home written");
        assert_eq!(saved.rows.len(), 2);
        assert_eq!(saved.rows["movies"][0].name, "Film Uno");
        assert_eq!(saved.rows["new"][0].name, "Film Due");
        assert!(!saved.rows.contains_key("series"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_catalog_arrival_during_save_starts_no_second_and_saves_newest() {
        let dir = catalogs_temp_dir("arrival_during_save");
        let mut app = make_catalogs_app();
        app.catalogs_dir = Some(dir.clone());
        let account = saved_home::account_key(&app.base_url, &app.uuid);
        let path = saved_catalogs_file(&dir, &account);
        let ctx = egui::Context::default();

        send_three_catalogs(&mut app, &ctx);
        assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.catalogs_saver.is_none()
        }));
        assert!(path.exists());
        std::fs::remove_file(&path).unwrap();

        // A save that stays in progress until the test releases it.
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let tx_done = app.tx.clone();
        app.catalogs_saver = Some(thread::spawn(move || {
            let _ = release_rx.recv();
            let _ = tx_done.send(WorkerMsg::CatalogsSaved);
        }));

        send_catalog(
            &mut app,
            &ctx,
            "movies",
            Ok(vec![make_resume_card_item("m3", "movie", "Film Nuovo")]),
        );
        thread::sleep(Duration::from_millis(50));
        assert!(app.catalogs_dirty, "the arrival must be remembered");
        assert!(!path.exists(), "no second save may start while one runs");
        assert!(
            app.catalogs_saver
                .as_ref()
                .map(|h| !h.is_finished())
                .unwrap_or(false),
            "the blocked saver must still be the one in progress"
        );

        release_tx.send(()).unwrap();
        assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.catalogs_saver.is_none() && path.exists()
        }));
        let saved = saved_home::load_catalogs_in(&dir, &account).expect("saved home written");
        assert_eq!(saved.rows.len(), 3);
        assert_eq!(saved.rows["movies"][0].name, "Film Nuovo");
        assert_eq!(saved.rows["new"][0].name, "Film Due");
        assert_eq!(saved.rows["series"][0].name, "Serie Uno");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_forget_saved_catalogs_deletes_file_when_save_ends() {
        let dir = catalogs_temp_dir("forget_during_save");
        let mut app = make_catalogs_app();
        app.catalogs_dir = Some(dir.clone());
        let account = saved_home::account_key(&app.base_url, &app.uuid);
        let path = saved_catalogs_file(&dir, &account);
        let ctx = egui::Context::default();

        send_three_catalogs(&mut app, &ctx);
        assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.catalogs_saver.is_none()
        }));
        assert!(path.exists());

        // A save in progress that writes the file when released.
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let tx_done = app.tx.clone();
        let dir_w = dir.clone();
        let account_w = account.clone();
        let manifest_w = app.manifest.clone().unwrap();
        let rows_w = app.catalog_rows.clone();
        app.catalogs_saver = Some(thread::spawn(move || {
            let _ = release_rx.recv();
            saved_home::save_catalogs_in(&dir_w, &account_w, &manifest_w, &rows_w, &[]);
            let _ = tx_done.send(WorkerMsg::CatalogsSaved);
        }));

        app.forget_saved_catalogs();
        assert!(!app.catalogs_dirty);
        assert!(app.catalogs_discard);
        assert!(!path.exists(), "forget must delete the old file at once");

        release_tx.send(()).unwrap();
        assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.catalogs_saver.is_none()
        }));
        assert!(
            !path.exists(),
            "the save that ended must not bring the file back"
        );
        assert!(!app.catalogs_discard);
        assert!(app.catalogs_saver.is_none(), "nothing is saved again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_on_exit_deletes_catalogs_file_marked_discarded() {
        let dir = catalogs_temp_dir("on_exit_discard");
        let mut app = make_catalogs_app();
        app.catalogs_dir = Some(dir.clone());
        let account = saved_home::account_key(&app.base_url, &app.uuid);
        let path = saved_catalogs_file(&dir, &account);
        let ctx = egui::Context::default();

        send_three_catalogs(&mut app, &ctx);
        assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.catalogs_saver.is_none()
        }));
        assert!(path.exists());

        let (release_tx, release_rx) = mpsc::channel::<()>();
        let tx_done = app.tx.clone();
        let dir_w = dir.clone();
        let account_w = account.clone();
        let manifest_w = app.manifest.clone().unwrap();
        let rows_w = app.catalog_rows.clone();
        app.catalogs_saver = Some(thread::spawn(move || {
            let _ = release_rx.recv();
            saved_home::save_catalogs_in(&dir_w, &account_w, &manifest_w, &rows_w, &[]);
            let _ = tx_done.send(WorkerMsg::CatalogsSaved);
        }));

        app.forget_saved_catalogs();
        release_tx.send(()).unwrap();
        <StreamFastApp as eframe::App>::on_exit(&mut app, None);
        assert!(
            !path.exists(),
            "on_exit must wait for the save and delete the discarded file"
        );
        assert!(app.catalogs_saver.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_no_catalogs_dir_starts_no_save() {
        let mut app = make_catalogs_app();
        assert!(app.catalogs_dir.is_none());
        let ctx = egui::Context::default();

        send_catalog(
            &mut app,
            &ctx,
            "movies",
            Ok(vec![make_resume_card_item("m1", "movie", "Film Uno")]),
        );
        assert!(app.catalogs_saver.is_none());
        send_catalog(
            &mut app,
            &ctx,
            "new",
            Ok(vec![make_resume_card_item("m2", "movie", "Film Due")]),
        );
        assert!(app.catalogs_saver.is_none());
        send_catalog(
            &mut app,
            &ctx,
            "series",
            Ok(vec![make_resume_card_item("s1", "series", "Serie Uno")]),
        );
        thread::sleep(Duration::from_millis(50));
        assert!(
            app.catalogs_saver.is_none(),
            "without a cache folder no save starts"
        );
    }

    #[test]
    fn test_backdrop_is_asked_only_for_the_banner_title() {
        let mut app = make_catalogs_app();
        let ctx = egui::Context::default();
        let with_backdrop = |id: &str, media_type: &str, name: &str| {
            let mut item = make_resume_card_item(id, media_type, name);
            item.backdrop = Some(format!("http://127.0.0.1:9/{id}.png"));
            item
        };
        let draw = |app: &mut StreamFastApp| {
            let _ = browse_frame_ends(app, &ctx, Vec2::new(1000.0, 700.0), vec![]);
            let keys: Vec<String> = app
                .images
                .wanted()
                .iter()
                .filter(|job| job.key.kind == ImageKind::Backdrop)
                .map(|job| job.key.id.clone())
                .collect();
            assert_eq!(keys, vec!["m1".to_string()]);
        };
        send_catalog(
            &mut app,
            &ctx,
            "movies",
            Ok(vec![with_backdrop("m1", "movie", "Film Uno")]),
        );
        draw(&mut app);
        send_catalog(
            &mut app,
            &ctx,
            "new",
            Ok(vec![with_backdrop("m2", "movie", "Film Due")]),
        );
        draw(&mut app);
        send_catalog(
            &mut app,
            &ctx,
            "series",
            Ok(vec![with_backdrop("s1", "series", "Serie Uno")]),
        );
        draw(&mut app);
    }

    #[test]
    fn test_empty_catalog_leaves_no_gap() {
        let ctx = egui::Context::default();
        let item = make_resume_card_item("b1", "movie", "Titolo B");
        let mut with_empty = make_home_app(
            vec![("e", "Vuoto"), ("b", "Sotto")],
            vec![("e", vec![]), ("b", vec![item.clone()])],
        );
        let mut without_empty = make_home_app(
            vec![("b", "Sotto")],
            vec![("b", vec![item])],
        );
        let y_with = home_text_top(&mut with_empty, &ctx, "Sotto");
        let y_without = home_text_top(&mut without_empty, &ctx, "Sotto");
        assert!(
            (y_with - y_without).abs() <= 0.5,
            "empty catalog shifted the next row: with {y_with}, without {y_without}"
        );
    }

    const S500: &str = "Il server ha un problema (codice 500). Riprova tra poco.";

    fn serve_jellyfin_actions(status: u16) -> (String, mpsc::Receiver<String>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            while let Ok((mut conn, _)) = listener.accept() {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                loop {
                    let Ok(n) = conn.read(&mut chunk) else {
                        break;
                    };
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let head_end = buf
                    .windows(4)
                    .position(|w| w == b"\r\n\r\n")
                    .map(|p| p + 4)
                    .unwrap_or(buf.len());
                let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                let request_line = head.lines().next().unwrap_or("").to_string();
                let content_length: usize = head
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
                    match conn.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        Err(_) => break,
                    }
                }
                let (status_line, body) = if request_line.contains("AuthenticateByName") {
                    (
                        "HTTP/1.1 200 OK".to_string(),
                        "{\"AccessToken\":\"t\",\"User\":{\"Id\":\"p1\",\"Name\":\"Uno\"}}"
                            .to_string(),
                    )
                } else if status == 200
                    && request_line.starts_with("GET ")
                    && request_line.contains("/UserItems/")
                    && request_line.contains("/UserData")
                {
                    let _ = tx.send(request_line);
                    (
                        "HTTP/1.1 200 OK".to_string(),
                        "{\"IsFavorite\":true,\"Likes\":true}".to_string(),
                    )
                } else {
                    let _ = tx.send(request_line);
                    (format!("HTTP/1.1 {status} Error"), "{}".to_string())
                };
                let response = format!(
                    "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = conn.write_all(response.as_bytes());
                let _ = conn.flush();
            }
        });
        (format!("http://{}/jellyfin", addr), rx)
    }

    fn make_action_app(status: u16) -> (StreamFastApp, mpsc::Receiver<String>) {
        let (mut app, _log) = make_resume_card_app(false);
        app.resume_items.clear();
        for (id, name) in [("r1", "Film Uno"), ("r2", "Film Due"), ("r3", "Film Tre")] {
            let mut item = make_resume_card_item(id, "movie", name);
            item.progress_percent = Some(40.0);
            app.items_by_id.insert(id.to_string(), item.clone());
            app.resume_items.push(item);
        }
        let (base_url, rx) = serve_jellyfin_actions(status);
        app.base_url = base_url;
        app.uuid = "test-uuid".into();
        app.password = "test-pass".into();
        app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
        (app, rx)
    }

    fn ask_action(app: &mut StreamFastApp, ctx: &egui::Context, id: &str, action: ItemAction) {
        ctx.data_mut(|d| {
            d.insert_temp(
                egui::Id::new("pending_item_action"),
                (id.to_string(), action),
            );
        });
        app.run_pending_item_action(ctx);
    }

    fn wait_action(app: &mut StreamFastApp, ctx: &egui::Context) {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut held = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let msg = app
                .rx
                .recv_timeout(left)
                .expect("action answer did not arrive");
            let done = matches!(msg, WorkerMsg::ItemActionDone { .. });
            held.push(msg);
            if done {
                for msg in held {
                    app.tx.send(msg).unwrap();
                }
                app.process_messages(ctx);
                return;
            }
            assert!(
                Instant::now() < deadline,
                "action answer did not arrive"
            );
        }
    }

    fn action_frame(app: &mut StreamFastApp, ctx: &egui::Context) -> egui::FullOutput {
        run_settled_frame(ctx, Vec2::new(1000.0, 2000.0), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.render_browse(ui, ctx);
            });
            app.render_notice(ctx);
        })
    }

    #[test]
    fn test_failed_favorite_shows_a_notice_that_goes_away() {
        for (action, sentence) in [
            (
                ItemAction::Favorite(true),
                "Impossibile aggiungere \"Film Uno\" ai preferiti.",
            ),
            (
                ItemAction::Favorite(false),
                "Impossibile rimuovere \"Film Uno\" dai preferiti.",
            ),
        ] {
            let (mut app, req_rx) = make_action_app(500);
            let ctx = egui::Context::default();
            let out = action_frame(&mut app, &ctx);
            let (_, texts) = collect_output(&out);
            assert!(!texts.iter().any(|t| t.text.contains("Impossibile")));
            ask_action(&mut app, &ctx, "r1", action);
            wait_action(&mut app, &ctx);
            let line = req_rx
                .recv_timeout(Duration::from_secs(10))
                .expect("server got the favorite request");
            assert!(
                line.contains("/UserFavoriteItems/r1"),
                "request line was {line:?}"
            );
            let out = action_frame(&mut app, &ctx);
            let (_, texts) = collect_output(&out);
            let expected = format!("{sentence} {S500}");
            assert!(
                texts.iter().any(|t| t.text == expected),
                "notice not painted: {:?}",
                texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
            );
            app.notice.as_mut().unwrap().1 = Instant::now();
            let out = action_frame(&mut app, &ctx);
            let (_, texts) = collect_output(&out);
            assert!(!texts.iter().any(|t| t.text.contains("Impossibile")));
            assert!(app.notice.is_none());
        }
    }

    #[test]
    fn test_failed_played_shows_a_notice_that_goes_away() {
        for (action, sentence) in [
            (
                ItemAction::Played(true),
                "Impossibile segnare \"Film Uno\" come visto.",
            ),
            (
                ItemAction::Played(false),
                "Impossibile segnare \"Film Uno\" come non visto.",
            ),
        ] {
            let (mut app, req_rx) = make_action_app(500);
            let ctx = egui::Context::default();
            let out = action_frame(&mut app, &ctx);
            let (_, texts) = collect_output(&out);
            assert!(!texts.iter().any(|t| t.text.contains("Impossibile")));
            ask_action(&mut app, &ctx, "r1", action);
            wait_action(&mut app, &ctx);
            let line = req_rx
                .recv_timeout(Duration::from_secs(10))
                .expect("server got the played request");
            assert!(
                line.contains("/UserPlayedItems/r1"),
                "request line was {line:?}"
            );
            let out = action_frame(&mut app, &ctx);
            let (_, texts) = collect_output(&out);
            let expected = format!("{sentence} {S500}");
            assert!(
                texts.iter().any(|t| t.text == expected),
                "notice not painted: {:?}",
                texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
            );
            app.notice.as_mut().unwrap().1 = Instant::now();
            let out = action_frame(&mut app, &ctx);
            let (_, texts) = collect_output(&out);
            assert!(!texts.iter().any(|t| t.text.contains("Impossibile")));
            assert!(app.notice.is_none());
        }
    }

    #[test]
    fn test_failed_rating_shows_a_notice_that_goes_away() {
        for (action, sentence) in [
            (
                ItemAction::Like(Some(true)),
                "Impossibile salvare il voto per \"Film Uno\".",
            ),
            (
                ItemAction::Like(Some(false)),
                "Impossibile salvare il voto per \"Film Uno\".",
            ),
            (
                ItemAction::Like(None),
                "Impossibile rimuovere il voto per \"Film Uno\".",
            ),
        ] {
            let (mut app, req_rx) = make_action_app(500);
            let ctx = egui::Context::default();
            let out = action_frame(&mut app, &ctx);
            let (_, texts) = collect_output(&out);
            assert!(!texts.iter().any(|t| t.text.contains("Impossibile")));
            ask_action(&mut app, &ctx, "r1", action);
            wait_action(&mut app, &ctx);
            let line = req_rx
                .recv_timeout(Duration::from_secs(10))
                .expect("server got the rating request");
            assert!(
                line.contains("/UserItems/r1/Rating"),
                "request line was {line:?}"
            );
            let out = action_frame(&mut app, &ctx);
            let (_, texts) = collect_output(&out);
            let expected = format!("{sentence} {S500}");
            assert!(
                texts.iter().any(|t| t.text == expected),
                "notice not painted: {:?}",
                texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
            );
            app.notice.as_mut().unwrap().1 = Instant::now();
            let out = action_frame(&mut app, &ctx);
            let (_, texts) = collect_output(&out);
            assert!(!texts.iter().any(|t| t.text.contains("Impossibile")));
            assert!(app.notice.is_none());
        }
    }

    #[test]
    fn test_failed_removal_puts_the_card_back_in_place_with_its_progress() {
        let (mut app, _req_rx) = make_action_app(500);
        let ctx = egui::Context::default();
        ask_action(&mut app, &ctx, "r2", ItemAction::RemoveResume);
        let out = action_frame(&mut app, &ctx);
        let (_, texts) = collect_output(&out);
        assert!(!texts.iter().any(|t| t.text == "Film Due"));
        assert!(texts.iter().any(|t| t.text == "Film Uno"));
        assert!(texts.iter().any(|t| t.text == "Film Tre"));
        assert!(!texts.iter().any(|t| t.text.contains("Impossibile")));

        wait_action(&mut app, &ctx);
        let out = action_frame(&mut app, &ctx);
        let (_, texts) = collect_output(&out);
        let mut ordered: Vec<(f32, String)> = texts
            .iter()
            .filter(|t| ["Film Uno", "Film Due", "Film Tre"].contains(&t.text.as_str()))
            .map(|t| (t.rect.left(), t.text.clone()))
            .collect();
        ordered.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        let mut names: Vec<&str> = Vec::new();
        for (_, name) in &ordered {
            if !names.contains(&name.as_str()) {
                names.push(name.as_str());
            }
        }
        assert_eq!(names, vec!["Film Uno", "Film Due", "Film Tre"]);

        let bars: Vec<Rect> = collect_clipped_rects(&out)
            .into_iter()
            .filter(|(clip, r)| {
                r.fill == theme::ACCENT
                    && (clip.height() - theme::PROGRESS_HEIGHT).abs() < 0.01
            })
            .map(|(clip, _)| clip)
            .collect();
        assert_eq!(bars.len(), 3, "progress bars: {bars:?}");
        let width = bars[0].width();
        for bar in &bars {
            assert!((bar.width() - width).abs() < 0.01, "bars={bars:?}");
        }
        let due = texts
            .iter()
            .filter(|t| t.text == "Film Due")
            .min_by(|a, b| a.rect.left().partial_cmp(&b.rect.left()).unwrap())
            .unwrap();
        assert!(
            bars.iter().any(|bar| (bar.left() - due.rect.left()).abs() <= 3.0),
            "no bar under Film Due: bars={bars:?} due_left={}",
            due.rect.left()
        );

        let expected = format!("Impossibile rimuovere \"Film Due\" da Continua a guardare. {S500}");
        assert!(
            texts.iter().any(|t| t.text == expected),
            "notice not painted: {:?}",
            texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
        );
        app.notice.as_mut().unwrap().1 = Instant::now();
        let out = action_frame(&mut app, &ctx);
        let (_, texts) = collect_output(&out);
        assert!(!texts.iter().any(|t| t.text.contains("Impossibile")));
        assert!(app.notice.is_none());
    }

    #[test]
    fn test_two_failed_removals_keep_the_order_of_the_cards() {
        let (mut app, _req_rx) = make_action_app(500);
        let ctx = egui::Context::default();
        ask_action(&mut app, &ctx, "r1", ItemAction::RemoveResume);
        ask_action(&mut app, &ctx, "r2", ItemAction::RemoveResume);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !app.resume_removing.is_empty() && Instant::now() < deadline {
            app.process_messages(&ctx);
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            app.resume_removing.is_empty(),
            "removal answers did not arrive"
        );
        let out = action_frame(&mut app, &ctx);
        let (_, texts) = collect_output(&out);
        let mut ordered: Vec<(f32, String)> = texts
            .iter()
            .filter(|t| ["Film Uno", "Film Due", "Film Tre"].contains(&t.text.as_str()))
            .map(|t| (t.rect.left(), t.text.clone()))
            .collect();
        ordered.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        let mut names: Vec<&str> = Vec::new();
        for (_, name) in &ordered {
            if !names.contains(&name.as_str()) {
                names.push(name.as_str());
            }
        }
        assert_eq!(names, vec!["Film Uno", "Film Due", "Film Tre"]);
    }

    #[test]
    fn test_failed_removal_does_not_touch_the_cards_of_another_profile() {
        let (mut app, _req_rx) = make_action_app(500);
        let ctx = egui::Context::default();
        ask_action(&mut app, &ctx, "r2", ItemAction::RemoveResume);
        app.active_profile_id = Some("p2".into());
        let mut other = make_resume_card_item("x1", "movie", "Film Altro");
        other.progress_percent = Some(40.0);
        app.items_by_id.insert("x1".into(), other.clone());
        app.resume_items = vec![other];
        wait_action(&mut app, &ctx);
        assert!(app.resume_removing.is_empty());
        assert!(app.notice.is_some());
        let out = action_frame(&mut app, &ctx);
        let (_, texts) = collect_output(&out);
        assert!(texts.iter().any(|t| t.text == "Film Altro"));
        for name in ["Film Uno", "Film Due", "Film Tre"] {
            assert!(
                !texts.iter().any(|t| t.text == name),
                "{name} painted: {:?}",
                texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
            );
        }
        let expected = format!("Impossibile rimuovere \"Film Due\" da Continua a guardare. {S500}");
        assert!(texts.iter().any(|t| t.text == expected));
    }

    #[test]
    fn test_successful_actions_show_no_notice() {
        let (mut app, _req_rx) = make_action_app(200);
        let ctx = egui::Context::default();
        for action in [
            ItemAction::Favorite(true),
            ItemAction::Favorite(false),
            ItemAction::Played(true),
            ItemAction::Played(false),
            ItemAction::Like(Some(true)),
            ItemAction::Like(Some(false)),
            ItemAction::Like(None),
        ] {
            ask_action(&mut app, &ctx, "r1", action);
            wait_action(&mut app, &ctx);
            assert!(app.notice.is_none());
            let out = action_frame(&mut app, &ctx);
            let (_, texts) = collect_output(&out);
            assert!(!texts.iter().any(|t| t.text.contains("Impossibile")));
        }
        ask_action(&mut app, &ctx, "r2", ItemAction::RemoveResume);
        wait_action(&mut app, &ctx);
        assert!(app.notice.is_none());
        let out = action_frame(&mut app, &ctx);
        let (_, texts) = collect_output(&out);
        assert!(!texts.iter().any(|t| t.text.contains("Impossibile")));
        assert!(!texts.iter().any(|t| t.text == "Film Due"));
        let ids: Vec<&str> = app.resume_items.iter().map(|it| it.id.as_str()).collect();
        assert_eq!(ids, vec!["r1", "r3"]);
    }

    #[test]
    fn test_action_without_connection_shows_a_notice() {
        let (mut app, _req_rx) = make_action_app(500);
        app.client = None;
        let ctx = egui::Context::default();
        ask_action(&mut app, &ctx, "r1", ItemAction::Favorite(true));
        wait_action(&mut app, &ctx);
        let out = action_frame(&mut app, &ctx);
        let (_, texts) = collect_output(&out);
        let expected =
            "Impossibile aggiungere \"Film Uno\" ai preferiti. L'app non è collegata al server.";
        assert!(
            texts.iter().any(|t| t.text == expected),
            "notice not painted: {:?}",
            texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
        );

        ask_action(&mut app, &ctx, "r2", ItemAction::RemoveResume);
        let out = action_frame(&mut app, &ctx);
        let (_, texts) = collect_output(&out);
        assert!(!texts.iter().any(|t| t.text == "Film Due"));
        wait_action(&mut app, &ctx);
        let out = action_frame(&mut app, &ctx);
        let (_, texts) = collect_output(&out);
        assert!(texts.iter().any(|t| t.text == "Film Due"));
        let expected = "Impossibile rimuovere \"Film Due\" da Continua a guardare. L'app non è collegata al server.";
        assert!(
            texts.iter().any(|t| t.text == expected),
            "notice not painted: {:?}",
            texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn test_notice_is_drawn_over_the_versions_list_and_asks_to_be_redrawn() {
        fn shape_has_text(shape: &egui::epaint::Shape, wanted: &str) -> bool {
            match shape {
                egui::epaint::Shape::Text(t) => t.galley.job.text == wanted,
                egui::epaint::Shape::Vec(v) => v.iter().any(|s| shape_has_text(s, wanted)),
                _ => false,
            }
        }

        let (mut app, _req_rx) = make_action_app(500);
        let ctx = egui::Context::default();
        ask_action(&mut app, &ctx, "r1", ItemAction::Favorite(true));
        wait_action(&mut app, &ctx);
        let notice_text = app.notice.as_ref().unwrap().0.clone();

        app.show_versions_modal = true;
        app.streams = make_versions(3);
        app.versions_item_id = Some("r1".into());
        let size = Vec2::new(1000.0, 900.0);
        let out = run_settled_frame(&ctx, size, |ctx| {
            app.render_versions_modal(ctx);
            app.render_notice(ctx);
        });
        let notice_text_i = out
            .shapes
            .iter()
            .position(|cs| shape_has_text(&cs.shape, &notice_text))
            .expect("notice text shape");
        let notice_box_i = out
            .shapes
            .iter()
            .position(|cs| {
                matches!(
                    &cs.shape,
                    egui::epaint::Shape::Rect(r)
                        if r.fill == crate::theme::SURFACE_HOVER && r.rect.width() < 700.0
                )
            })
            .expect("notice box shape");
        let modal_surface_i = out
            .shapes
            .iter()
            .position(|cs| {
                matches!(
                    &cs.shape,
                    egui::epaint::Shape::Rect(r)
                        if r.fill == theme::SURFACE && r.rect.width() > 700.0
                )
            })
            .expect("versions modal surface");
        let versions_last_i = out
            .shapes
            .iter()
            .enumerate()
            .filter(|(_, cs)| {
                ["Versione 1", "Versione 2", "Versione 3"]
                    .iter()
                    .any(|v| shape_has_text(&cs.shape, v))
            })
            .map(|(i, _)| i)
            .max()
            .expect("versions list rows");
        let first_notice_i = notice_text_i.min(notice_box_i);
        assert!(
            modal_surface_i < first_notice_i,
            "modal={modal_surface_i} notice={first_notice_i}"
        );
        assert!(
            versions_last_i < first_notice_i,
            "versions={versions_last_i} notice={first_notice_i}"
        );
        let notice_box_rect = match &out.shapes[notice_box_i].shape {
            egui::epaint::Shape::Rect(r) => r.rect,
            _ => unreachable!(),
        };
        for (i, cs) in out.shapes.iter().enumerate().skip(first_notice_i) {
            let vb = cs.shape.visual_bounding_rect();
            assert!(
                notice_box_rect.expand(1.0).contains_rect(vb),
                "shape {i} after the notice box: {vb:?} outside {notice_box_rect:?}"
            );
        }

        let (_, texts) = collect_output(&out);
        let notice = texts
            .iter()
            .find(|t| t.text == notice_text)
            .expect("notice text painted");
        assert!(notice.rect.min.x >= 0.0 && notice.rect.min.y >= 0.0);
        assert!(notice.rect.max.x <= size.x && notice.rect.max.y <= size.y);

        let out = run_settled_frame(&ctx, size, |ctx| app.render_notice(ctx));
        let repaint_delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        assert!(
            repaint_delay <= NOTICE_DURATION,
            "repaint_delay={repaint_delay:?}"
        );
        app.notice = None;
        let out = run_settled_frame(&ctx, size, |ctx| app.render_notice(ctx));
        let repaint_delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        assert!(
            repaint_delay > NOTICE_DURATION,
            "repaint_delay={repaint_delay:?}"
        );
    }

    #[test]
    fn test_long_notice_wraps_inside_the_window() {
        let (mut app, _req_rx) = make_action_app(500);
        let long_name = "Un titolo davvero molto lungo con molte parole che non finiscono mai e continuano ancora per superare i cento caratteri";
        assert!(long_name.chars().count() >= 100);
        app.items_by_id.get_mut("r1").unwrap().name = long_name.to_string();
        let ctx = egui::Context::default();
        ask_action(&mut app, &ctx, "r1", ItemAction::Favorite(true));
        wait_action(&mut app, &ctx);
        let out =
            run_settled_frame(&ctx, Vec2::new(700.0, 600.0), |ctx| app.render_notice(ctx));
        let (_, texts) = collect_output(&out);
        let notice = texts
            .iter()
            .find(|t| t.text.starts_with("Impossibile aggiungere"))
            .expect("notice text painted");
        assert!(notice.rows > 1, "notice did not wrap: rows={}", notice.rows);
        assert!(notice.rect.left() >= 0.0, "left={}", notice.rect.left());
        assert!(notice.rect.right() <= 700.0, "right={}", notice.rect.right());
        assert!(
            notice.rect.bottom() <= 600.0,
            "bottom={}",
            notice.rect.bottom()
        );
    }

    #[derive(Clone, Debug)]
    struct SessionLogEntry {
        route: String,
        item_id: String,
        ticks: u64,
        is_paused: Option<bool>,
        token: String,
    }

    struct MockJfPlaybackState {
        items: Vec<(String, String, String)>, // (id, name, type)
        positions: HashMap<(String, String), u64>, // (user, id) -> ticks
        buffered: HashMap<(String, String), u64>,
        sessions: Vec<SessionLogEntry>,
        list_requests: usize,
        list_log: Vec<(String, String)>,
        open_sessions: usize,
        max_open_sessions: usize,
    }

    struct MockJfPlaybackServer {
        base_url: String,
        state: Arc<Mutex<MockJfPlaybackState>>,
        stop: Arc<std::sync::atomic::AtomicBool>,
        fail_stopped: Arc<std::sync::atomic::AtomicBool>,
        fail_progress: Arc<std::sync::atomic::AtomicBool>,
        hold_progress: Arc<std::sync::atomic::AtomicBool>,
        hold_stopped: Arc<std::sync::atomic::AtomicBool>,
        only_with_position: Arc<std::sync::atomic::AtomicBool>,
        buffer_progress: Arc<std::sync::atomic::AtomicBool>,
        refuse_token: Arc<std::sync::atomic::AtomicBool>,
        thread: Option<thread::JoinHandle<()>>,
    }

    fn mock_user_for_token(token: &str) -> String {
        if token == "tok" || token.is_empty() {
            return "u1".to_string();
        }
        token
            .strip_prefix("tok-")
            .unwrap_or("u1")
            .to_string()
    }

    fn read_mock_jf_request(
        conn: &mut std::net::TcpStream,
    ) -> Option<(String, String, String, String)> {
        use std::io::Read;
        let mut buf = Vec::new();
        let mut tmp = [0u8; 1024];
        let mut head_end = None;
        loop {
            match conn.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => {
                    buf.extend_from_slice(&tmp[..n]);
                    if head_end.is_none() {
                        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            head_end = Some(p + 4);
                        }
                    }
                    if let Some(he) = head_end {
                        let head = String::from_utf8_lossy(&buf[..he]);
                        let cl = head
                            .lines()
                            .find_map(|line| {
                                let (k, v) = line.split_once(':')?;
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    v.trim().parse::<usize>().ok()
                                } else {
                                    None
                                }
                            })
                            .unwrap_or(0);
                        if buf.len() >= he + cl {
                            break;
                        }
                    }
                }
                Err(_) => break,
            }
        }
        let he = head_end?;
        let head = String::from_utf8_lossy(&buf[..he]).to_string();
        let body = String::from_utf8_lossy(&buf[he..]).to_string();
        let first = head.lines().next()?;
        let mut parts = first.split_whitespace();
        Some((
            parts.next()?.to_string(),
            parts.next()?.to_string(),
            head,
            body,
        ))
    }

    fn handle_mock_jf_connection(
        mut conn: std::net::TcpStream,
        state_c: Arc<Mutex<MockJfPlaybackState>>,
        stop_c: Arc<std::sync::atomic::AtomicBool>,
        fail_c: Arc<std::sync::atomic::AtomicBool>,
        fail_progress_c: Arc<std::sync::atomic::AtomicBool>,
        hold_progress_c: Arc<std::sync::atomic::AtomicBool>,
        hold_stopped_c: Arc<std::sync::atomic::AtomicBool>,
        only_with_position_c: Arc<std::sync::atomic::AtomicBool>,
        buffer_progress_c: Arc<std::sync::atomic::AtomicBool>,
        refuse_token_c: Arc<std::sync::atomic::AtomicBool>,
    ) {
        use std::io::Write;
        use std::sync::atomic::Ordering;
        let _ = conn.set_nonblocking(false);
        let _ = conn.set_read_timeout(Some(Duration::from_secs(2)));
        let Some((method, full_path, headers, body)) = read_mock_jf_request(&mut conn) else {
            return;
        };
        let path = full_path.split('?').next().unwrap_or(&full_path).to_string();
        let token = headers
            .lines()
            .skip(1)
            .find_map(|line| {
                let (k, v) = line.split_once(':')?;
                if k.trim().eq_ignore_ascii_case("x-emby-token") {
                    Some(v.trim().to_string())
                } else {
                    None
                }
            })
            .unwrap_or_default();
        let is_playing = method == "POST" && path == "/jellyfin/Sessions/Playing";
        let is_progress = method == "POST" && path == "/jellyfin/Sessions/Playing/Progress";
        let is_stopped = method == "POST" && path == "/jellyfin/Sessions/Playing/Stopped";
        let is_session = is_playing || is_progress || is_stopped;
        let parsed: serde_json::Value = if is_session {
            serde_json::from_str(&body).unwrap_or_default()
        } else {
            serde_json::Value::Null
        };
        let item_id = parsed
            .get("ItemId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let ticks = parsed
            .get("PositionTicks")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let is_paused = parsed.get("IsPaused").and_then(|v| v.as_bool());
        if is_session {
            let mut st = state_c.lock().unwrap();
            st.sessions.push(SessionLogEntry {
                route: path.clone(),
                item_id: item_id.clone(),
                ticks,
                is_paused,
                token: token.clone(),
            });
            st.open_sessions += 1;
            st.max_open_sessions = st.max_open_sessions.max(st.open_sessions);
        }
        let status: &str;
        let resp_body: String;
        if is_session {
            while (((is_playing || is_progress) && hold_progress_c.load(Ordering::Relaxed))
                || (is_stopped && hold_stopped_c.load(Ordering::Relaxed)))
                && !stop_c.load(Ordering::Relaxed)
            {
                thread::sleep(Duration::from_millis(5));
            }
            if stop_c.load(Ordering::Relaxed) {
                state_c.lock().unwrap().open_sessions -= 1;
                return;
            }
            let user = mock_user_for_token(&token);
            if is_stopped {
                if fail_c.load(Ordering::Relaxed) {
                    status = "500 Internal Server Error";
                    resp_body = r#"{"error":"stopped rejected"}"#.to_string();
                } else {
                    if !item_id.is_empty() {
                        let mut st = state_c.lock().unwrap();
                        st.positions.insert((user.clone(), item_id.clone()), ticks);
                        st.buffered.remove(&(user, item_id.clone()));
                    }
                    status = "204 No Content";
                    resp_body = String::new();
                }
            } else if fail_progress_c.load(Ordering::Relaxed) {
                status = "500 Internal Server Error";
                resp_body = r#"{"error":"progress rejected"}"#.to_string();
            } else {
                if is_progress && !item_id.is_empty() {
                    let mut st = state_c.lock().unwrap();
                    if buffer_progress_c.load(Ordering::Relaxed) {
                        st.buffered.insert((user, item_id.clone()), ticks);
                    } else {
                        st.positions.insert((user, item_id.clone()), ticks);
                    }
                }
                status = "204 No Content";
                resp_body = String::new();
            }
            // Count the report closed before the client can see the answer.
            state_c.lock().unwrap().open_sessions -= 1;
        } else if method == "POST" && path == "/jellyfin/Users/AuthenticateByName" {
            status = "200 OK";
            resp_body =
                r#"{"AccessToken":"tok","User":{"Id":"u1","Name":"Marco"}}"#.to_string();
        } else if method == "POST" && path == "/jellyfin/AIOStreams/Token" {
            let uid = serde_json::from_str::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| {
                    v.get("UserId")
                        .and_then(|u| u.as_str())
                        .map(str::to_string)
                })
                .filter(|u| !u.is_empty());
            if refuse_token_c.load(Ordering::Relaxed) {
                status = "403 Forbidden";
                resp_body = r#"{"error":"token refused"}"#.to_string();
            } else {
                match uid {
                    Some(uid) => {
                        status = "200 OK";
                        resp_body = serde_json::json!({
                            "AccessToken": format!("tok-{uid}"),
                            "User": { "Id": uid, "Name": uid }
                        })
                        .to_string();
                    }
                    None => {
                        status = "404 Not Found";
                        resp_body = r#"{"error":"not found"}"#.to_string();
                    }
                }
            }
        } else if method == "GET" && path.ends_with("/Items/Resume") {
            let uid = path
                .split("/Users/")
                .nth(1)
                .and_then(|rest| rest.split('/').next())
                .unwrap_or("u1")
                .to_string();
            let only = only_with_position_c.load(Ordering::Relaxed);
            let mut st = state_c.lock().unwrap();
            st.list_requests += 1;
            st.list_log.push((uid.clone(), token.clone()));
            let items: Vec<serde_json::Value> = st
                .items
                .iter()
                .filter_map(|(id, name, item_type)| {
                    let ticks = st
                        .positions
                        .get(&(uid.clone(), id.clone()))
                        .copied()
                        .unwrap_or(0);
                    if only && ticks == 0 {
                        return None;
                    }
                    Some(serde_json::json!({
                        "Id": id,
                        "Name": name,
                        "Type": item_type,
                        "ProductionYear": 2024,
                        "UserData": {
                            "PlaybackPositionTicks": ticks,
                            "PlayedPercentage": if ticks > 0 { 42.5 } else { 0.0 }
                        }
                    }))
                })
                .collect();
            status = "200 OK";
            resp_body = serde_json::json!({ "Items": items }).to_string();
        } else if method == "GET" && path.ends_with("/Views") {
            status = "200 OK";
            resp_body = r#"{"Items":[]}"#.to_string();
        } else if method == "POST" && path.contains("/PlaybackInfo") {
            status = "200 OK";
            resp_body = r#"{"MediaSources":[{"Id":"ms1","Name":"Stream 1","Path":"http://127.0.0.1/v.mp4","Container":"mp4","MediaStreams":[]}]}"#.to_string();
        } else {
            status = "404 Not Found";
            resp_body = r#"{"error":"not found"}"#.to_string();
        }
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            resp_body.len(),
            resp_body
        );
        let _ = conn.write_all(response.as_bytes());
        let _ = conn.flush();
    }

    impl MockJfPlaybackServer {
        fn start(items: Vec<(String, String, String)>) -> Self {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            Self::from_listener(listener, items)
        }

        fn start_on(addr: std::net::SocketAddr, items: Vec<(String, String, String)>) -> Self {
            let listener = std::net::TcpListener::bind(addr).unwrap();
            Self::from_listener(listener, items)
        }

        fn from_listener(
            listener: std::net::TcpListener,
            items: Vec<(String, String, String)>,
        ) -> Self {
            use std::sync::atomic::{AtomicBool, Ordering};
            listener.set_nonblocking(true).unwrap();
            let addr = listener.local_addr().unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let fail_stopped = Arc::new(AtomicBool::new(false));
            let fail_progress = Arc::new(AtomicBool::new(false));
            let hold_progress = Arc::new(AtomicBool::new(false));
            let hold_stopped = Arc::new(AtomicBool::new(false));
            let only_with_position = Arc::new(AtomicBool::new(false));
            let buffer_progress = Arc::new(AtomicBool::new(false));
            let refuse_token = Arc::new(AtomicBool::new(false));
            let state = Arc::new(Mutex::new(MockJfPlaybackState {
                items,
                positions: HashMap::new(),
                buffered: HashMap::new(),
                sessions: Vec::new(),
                list_requests: 0,
                list_log: Vec::new(),
                open_sessions: 0,
                max_open_sessions: 0,
            }));
            let stop_c = Arc::clone(&stop);
            let fail_c = Arc::clone(&fail_stopped);
            let fail_progress_c = Arc::clone(&fail_progress);
            let hold_progress_c = Arc::clone(&hold_progress);
            let hold_stopped_c = Arc::clone(&hold_stopped);
            let only_with_position_c = Arc::clone(&only_with_position);
            let buffer_progress_c = Arc::clone(&buffer_progress);
            let refuse_token_c = Arc::clone(&refuse_token);
            let state_c = Arc::clone(&state);
            let handle = thread::spawn(move || {
                while !stop_c.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((conn, _)) => {
                            let state_h = Arc::clone(&state_c);
                            let stop_h = Arc::clone(&stop_c);
                            let fail_h = Arc::clone(&fail_c);
                            let fail_progress_h = Arc::clone(&fail_progress_c);
                            let hold_h = Arc::clone(&hold_progress_c);
                            let hold_stopped_h = Arc::clone(&hold_stopped_c);
                            let only_with_position_h = Arc::clone(&only_with_position_c);
                            let buffer_progress_h = Arc::clone(&buffer_progress_c);
                            let refuse_token_h = Arc::clone(&refuse_token_c);
                            thread::spawn(move || {
                                handle_mock_jf_connection(
                                    conn,
                                    state_h,
                                    stop_h,
                                    fail_h,
                                    fail_progress_h,
                                    hold_h,
                                    hold_stopped_h,
                                    only_with_position_h,
                                    buffer_progress_h,
                                    refuse_token_h,
                                );
                            });
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            });
            Self {
                base_url: format!("http://{addr}/jellyfin"),
                state,
                stop,
                fail_stopped,
                fail_progress,
                hold_progress,
                hold_stopped,
                only_with_position,
                buffer_progress,
                refuse_token,
                thread: Some(handle),
            }
        }

        fn set_fail_stopped(&self, fail: bool) {
            self.fail_stopped.store(fail, std::sync::atomic::Ordering::Relaxed);
        }

        fn set_fail_progress(&self, fail: bool) {
            self.fail_progress.store(fail, std::sync::atomic::Ordering::Relaxed);
        }

        fn set_hold_progress(&self, hold: bool) {
            self.hold_progress.store(hold, std::sync::atomic::Ordering::Relaxed);
        }

        fn set_hold_stopped(&self, hold: bool) {
            self.hold_stopped.store(hold, std::sync::atomic::Ordering::Relaxed);
        }

        fn set_only_with_position(&self, only: bool) {
            self.only_with_position
                .store(only, std::sync::atomic::Ordering::Relaxed);
        }

        fn set_buffer_progress(&self, on: bool) {
            self.buffer_progress
                .store(on, std::sync::atomic::Ordering::Relaxed);
        }

        fn set_refuse_token(&self, refuse: bool) {
            self.refuse_token
                .store(refuse, std::sync::atomic::Ordering::Relaxed);
        }

        fn flush_buffered_progress(&self) {
            let mut st = self.state.lock().unwrap();
            let buffered = std::mem::take(&mut st.buffered);
            st.positions.extend(buffered);
        }

        fn list_requests(&self) -> usize {
            self.state.lock().unwrap().list_requests
        }

        fn list_log(&self) -> Vec<(String, String)> {
            self.state.lock().unwrap().list_log.clone()
        }

        fn session_log(&self) -> Vec<SessionLogEntry> {
            self.state.lock().unwrap().sessions.clone()
        }

        fn open_sessions(&self) -> usize {
            self.state.lock().unwrap().open_sessions
        }

        fn max_open_sessions(&self) -> usize {
            self.state.lock().unwrap().max_open_sessions
        }

        fn set_position_secs_for(&self, user: &str, item_id: &str, secs: f64) {
            self.state.lock().unwrap().positions.insert(
                (user.to_string(), item_id.to_string()),
                (secs * 10_000_000.0) as u64,
            );
        }

        fn set_position_secs(&self, item_id: &str, secs: f64) {
            self.set_position_secs_for("u1", item_id, secs);
        }

        fn position_ticks_for(&self, user: &str, item_id: &str) -> Option<u64> {
            self.state
                .lock()
                .unwrap()
                .positions
                .get(&(user.to_string(), item_id.to_string()))
                .copied()
        }

        fn position_ticks(&self, item_id: &str) -> Option<u64> {
            self.position_ticks_for("u1", item_id)
        }
    }

    impl Drop for MockJfPlaybackServer {
        fn drop(&mut self) {
            self.stop
                .store(true, std::sync::atomic::Ordering::Relaxed);
            if let Some(h) = self.thread.take() {
                let _ = h.join();
            }
        }
    }

    fn pump_until(
        app: &mut StreamFastApp,
        ctx: &egui::Context,
        timeout: Duration,
        mut cond: impl FnMut(&StreamFastApp) -> bool,
    ) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            app.process_messages(ctx);
            if cond(app) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn make_jf_playback_app(
        srv: &MockJfPlaybackServer,
    ) -> (StreamFastApp, MockLog, Arc<Mutex<PlayerStatus>>) {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus {
            state: PlaybackState::Idle,
            position_secs: 0.0,
            duration_secs: 2000.0,
            tracks: MediaTrackInfo::default(),
        }));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log.clone(), status.clone(), nf)));
        app.nav = NavFilter::Home;
        app.view = View::Browse;
        app.auto_play_first_stream = true;
        app.active_profile_id = Some("u1".into());
        app.base_url = srv.base_url.clone();
        app.uuid = "u1".into();
        app.password = "pw".into();
        app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
        (app, log, status)
    }

    fn load_resume_from_server(app: &mut StreamFastApp, ctx: &egui::Context) {
        app.resume_items.clear();
        app.resume_positions.clear();
        app.load_continue_watching(ctx);
        let arrived = pump_until(app, ctx, Duration::from_secs(10), |a| {
            a.resume_error.is_none() && !a.resume_items.is_empty()
        });
        assert!(arrived, "resume list did not arrive: {:?}", app.resume_error);
    }

    fn click_card_and_wait_player(app: &mut StreamFastApp, ctx: &egui::Context, name: &str) {
        click_browse_text(app, ctx, Vec2::new(1000.0, 1400.0), name);
        let opened = pump_until(app, ctx, Duration::from_secs(10), |a| a.view == View::Player);
        assert!(opened, "player did not open for {name}");
    }

    fn press_escape_in_player(app: &mut StreamFastApp, ctx: &egui::Context, st: &PlayerStatus) {
        let _ = run_frame(
            ctx,
            Vec2::new(1000.0, 700.0),
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_player(ctx, st),
        );
    }

    static WATCH_TMP_SEQ: std::sync::atomic::AtomicU64 =
        std::sync::atomic::AtomicU64::new(1);

    fn watch_temp_dir(name: &str) -> PathBuf {
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let d = base.join(format!(
            "sf_ui_watch_{name}_{}_{}",
            std::process::id(),
            WATCH_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn attach_watch_store(app: &mut StreamFastApp, dir: &std::path::Path) -> WatchStore {
        let store = WatchStore::open(dir.to_path_buf());
        app.watch_store = Some(store.clone());
        store
    }

    fn flush_watch(store: &WatchStore) {
        assert!(store.flush(Duration::from_secs(5)), "watch store flush timed out");
    }

    fn aged_tracker() -> WatchTracker {
        WatchTracker::new(
            Instant::now()
                .checked_sub(Duration::from_secs(5))
                .expect("instant 5 s ago"),
        )
    }

    fn watch_file(dir: &std::path::Path) -> Option<serde_json::Value> {
        let bytes = std::fs::read(dir.join("watch_positions.json")).ok()?;
        Some(serde_json::from_slice(&bytes).expect("watch_positions.json must be valid json"))
    }

    fn start_jf_playback_with_watch(
        srv: &MockJfPlaybackServer,
        dir: &std::path::Path,
        name: &str,
    ) -> (
        StreamFastApp,
        MockLog,
        Arc<Mutex<PlayerStatus>>,
        WatchStore,
        egui::Context,
    ) {
        let (mut app, log, status) = make_jf_playback_app(srv);
        let store = attach_watch_store(&mut app, dir);
        let ctx = egui::Context::default();
        load_resume_from_server(&mut app, &ctx);
        click_card_and_wait_player(&mut app, &ctx, name);
        (app, log, status, store, ctx)
    }

    fn playing_at(position_secs: f64) -> PlayerStatus {
        PlayerStatus {
            state: PlaybackState::Playing,
            position_secs,
            duration_secs: 2000.0,
            ..Default::default()
        }
    }

    fn paused_at(position_secs: f64) -> PlayerStatus {
        PlayerStatus {
            state: PlaybackState::Paused,
            position_secs,
            duration_secs: 2000.0,
            ..Default::default()
        }
    }

    fn wait_sessions(
        srv: &MockJfPlaybackServer,
        count: usize,
        timeout: Duration,
    ) -> Vec<SessionLogEntry> {
        let deadline = Instant::now() + timeout;
        loop {
            let log = srv.session_log();
            if log.len() >= count {
                return log;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {count} session reports, got {}",
                log.len()
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn wait_no_new_sessions(
        srv: &MockJfPlaybackServer,
        count: usize,
        duration: Duration,
    ) {
        let deadline = Instant::now() + duration;
        loop {
            assert_eq!(
                srv.session_log().len(),
                count,
                "unexpected extra session report"
            );
            if Instant::now() >= deadline {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn wait_open_sessions(srv: &MockJfPlaybackServer, open: usize, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        loop {
            if srv.open_sessions() == open {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {open} open reports, got {}",
                srv.open_sessions()
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn finish_report_lane(
        app: &mut StreamFastApp,
        status: &PlayerStatus,
        now: Instant,
        ctx: &egui::Context,
    ) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            app.send_server_report(status, now, ctx);
            if app.report_lane.is_none() {
                return;
            }
            assert!(Instant::now() < deadline, "report lane did not finish");
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn click_button_text_pos(
        ctx: &egui::Context,
        size: Vec2,
        text: &str,
        mut render: impl FnMut(&egui::Context),
    ) {
        let out = run_settled_frame(ctx, size, &mut render);
        let (_, texts) = collect_output(&out);
        let pos = texts
            .iter()
            .find(|t| t.text == text)
            .unwrap_or_else(|| panic!("button {text} not painted"))
            .rect
            .center();
        let _ = run_frame(
            ctx,
            size,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut render,
        );
        let _ = run_frame(
            ctx,
            size,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut render,
        );
    }

    fn assert_close_refresh_and_replay(item_type: &str, item_id: &str, name: &str) {
        let srv = MockJfPlaybackServer::start(vec![(
            item_id.to_string(),
            name.to_string(),
            item_type.to_string(),
        )]);
        let (mut app, log, status) = make_jf_playback_app(&srv);
        let ctx = egui::Context::default();
        load_resume_from_server(&mut app, &ctx);
        assert_eq!(app.resume_items.len(), 1);
        assert_eq!(app.resume_positions.get(item_id), None);

        click_card_and_wait_player(&mut app, &ctx, name);
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 754.0;
            st.duration_secs = 2000.0;
        }
        assert_eq!(app.pending_start_secs, None);
        let st = app.poll_player(&ctx);
        assert!(
            log.seeks.lock().unwrap().is_empty(),
            "no start seek expected before close"
        );
        press_escape_in_player(&mut app, &ctx, &st);
        assert_eq!(app.view, View::Browse, "Escape must close the video");
        assert_eq!(app.active_playback_item_id, None);
        assert_eq!(
            app.resume_positions.get(item_id).copied(),
            Some(754.0),
            "closing must update resume_positions at once"
        );

        let refreshed = pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.resume_items
                .iter()
                .any(|it| it.id == item_id && it.resume_position_secs == Some(754.0))
        });
        assert!(
            refreshed,
            "ResumeLoaded after close did not carry 754 s: {:?}",
            app.resume_items
                .iter()
                .map(|it| (it.id.clone(), it.resume_position_secs))
                .collect::<Vec<_>>()
        );

        log.seeks.lock().unwrap().clear();
        click_card_and_wait_player(&mut app, &ctx, name);
        assert_eq!(app.pending_start_secs, Some(754.0));
        let _ = app.poll_player(&ctx);
        assert_eq!(
            *log.seeks.lock().unwrap(),
            vec![754.0],
            "clicking the refreshed card must seek exactly once to 754"
        );
        let _ = app.poll_player(&ctx);
        assert_eq!(
            *log.seeks.lock().unwrap(),
            vec![754.0],
            "must not seek again"
        );
    }

    #[test]
    fn test_close_video_refreshes_resume_and_reopens_at_position_for_movie_and_episode() {
        assert_close_refresh_and_replay("Movie", "m_jf", "Film Ripresa");
        assert_close_refresh_and_replay("Episode", "ep_jf", "Episodio Ripresa");
    }

    fn assert_on_exit_reports_position_for_new_app(item_type: &str, item_id: &str, name: &str) {
        let srv = MockJfPlaybackServer::start(vec![(
            item_id.to_string(),
            name.to_string(),
            item_type.to_string(),
        )]);
        let (mut app, _log, status) = make_jf_playback_app(&srv);
        let ctx = egui::Context::default();
        load_resume_from_server(&mut app, &ctx);
        click_card_and_wait_player(&mut app, &ctx, name);
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 754.0;
            st.duration_secs = 2000.0;
        }
        <StreamFastApp as eframe::App>::on_exit(&mut app, None);
        assert_eq!(
            srv.position_ticks(item_id),
            Some(7_540_000_000),
            "server must have 754 s when on_exit returns"
        );

        let (mut app2, log2, _status2) = make_jf_playback_app(&srv);
        let ctx2 = egui::Context::default();
        load_resume_from_server(&mut app2, &ctx2);
        assert_eq!(app2.resume_positions.get(item_id).copied(), Some(754.0));
        click_card_and_wait_player(&mut app2, &ctx2, name);
        assert_eq!(app2.pending_start_secs, Some(754.0));
        let _ = app2.poll_player(&ctx2);
        assert_eq!(*log2.seeks.lock().unwrap(), vec![754.0]);
    }

    #[test]
    fn test_app_close_reports_position_for_new_app_movie_and_episode() {
        assert_on_exit_reports_position_for_new_app("Movie", "m_close", "Film Chiusura");
        assert_on_exit_reports_position_for_new_app(
            "Episode",
            "ep_close",
            "Episodio Chiusura",
        );
    }

    #[test]
    fn test_pending_start_seeks_only_once_loaded_and_once() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log.clone(), status.clone(), nf)));
        app.versions_item_id = Some("m1".into());
        app.resume_positions.insert("m1".into(), 754.0);
        let stream = sample_stream("AIO", "Film");
        app.open_and_play(&stream, Some(0));
        assert_eq!(app.pending_start_secs, Some(754.0));
        let ctx = egui::Context::default();

        // Loading, duration 0: no seek, pending kept.
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Loading;
            st.position_secs = 0.0;
            st.duration_secs = 0.0;
        }
        let _ = app.poll_player(&ctx);
        assert!(log.seeks.lock().unwrap().is_empty(), "must not seek while Loading/duration 0");
        assert_eq!(app.pending_start_secs, Some(754.0));

        // Playing, duration 0: still no seek.
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.duration_secs = 0.0;
        }
        let _ = app.poll_player(&ctx);
        assert!(log.seeks.lock().unwrap().is_empty(), "must not seek with duration 0");
        assert_eq!(app.pending_start_secs, Some(754.0));

        // Loaded: seek once and return the refreshed status.
        status.lock().unwrap().duration_secs = 2000.0;
        let st = app.poll_player(&ctx);
        assert_eq!(*log.seeks.lock().unwrap(), vec![754.0]);
        assert_eq!(app.pending_start_secs, None);
        assert!(
            (st.position_secs - 754.0).abs() < 1e-9,
            "returned status must be refreshed after seek, got {}",
            st.position_secs
        );
        let _ = app.poll_player(&ctx);
        assert_eq!(*log.seeks.lock().unwrap(), vec![754.0], "must not seek again");
    }

    #[test]
    fn test_close_while_pending_reports_saved_point_not_zero() {
        let srv = MockJfPlaybackServer::start(vec![(
            "m_pend".into(),
            "Film Caricamento".into(),
            "Movie".into(),
        )]);
        srv.set_position_secs("m_pend", 400.0);
        let (mut app, log, status) = make_jf_playback_app(&srv);
        let ctx = egui::Context::default();
        load_resume_from_server(&mut app, &ctx);
        assert_eq!(app.resume_positions.get("m_pend").copied(), Some(400.0));
        click_card_and_wait_player(&mut app, &ctx, "Film Caricamento");
        assert_eq!(app.pending_start_secs, Some(400.0));
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Loading;
            st.position_secs = 0.0;
            st.duration_secs = 0.0;
        }
        let st = app.poll_player(&ctx);
        assert!(log.seeks.lock().unwrap().is_empty(), "must not seek while loading");
        assert_eq!(app.pending_start_secs, Some(400.0));
        press_escape_in_player(&mut app, &ctx, &st);
        let deadline = Instant::now() + Duration::from_secs(5);
        let got = loop {
            let cur = srv.position_ticks("m_pend");
            if cur == Some(4_000_000_000) || Instant::now() >= deadline {
                break cur;
            }
            thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(
            got,
            Some(4_000_000_000),
            "closing during loading must report the saved point, not 0"
        );
    }

    #[test]
    fn test_version_switch_keeps_position() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus {
            state: PlaybackState::Playing,
            position_secs: 120.0,
            duration_secs: 2000.0,
            tracks: MediaTrackInfo::default(),
        }));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log.clone(), status.clone(), nf)));
        app.versions_item_id = Some("m1".into());
        let ctx = egui::Context::default();
        let first = sample_stream("AIO", "Prima versione");
        let second = sample_stream("Torrentio", "Seconda versione");

        app.open_and_play(&first, Some(0));
        assert_eq!(app.pending_start_secs, None);
        // Switching version while watching carries the current player position.
        app.open_and_play(&second, Some(1));
        assert_eq!(app.pending_start_secs, Some(120.0));
        let _ = app.poll_player(&ctx);
        assert_eq!(*log.seeks.lock().unwrap(), vec![120.0]);

        // Switching while the start is still pending keeps the saved point.
        log.seeks.lock().unwrap().clear();
        app.pending_start_secs = Some(754.0);
        status.lock().unwrap().position_secs = 0.0;
        app.open_and_play(&first, Some(0));
        assert_eq!(app.pending_start_secs, Some(754.0));

        // Current position unusable and nothing pending: fall back to resume_positions.
        app.pending_start_secs = None;
        status.lock().unwrap().position_secs = 0.0;
        app.resume_positions.insert("m1".into(), 300.0);
        app.open_and_play(&second, Some(1));
        assert_eq!(app.pending_start_secs, Some(300.0));
    }

    #[test]
    fn test_manual_seek_clears_pending_start() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus {
            state: PlaybackState::Playing,
            position_secs: 100.0,
            duration_secs: 2000.0,
            tracks: MediaTrackInfo::default(),
        }));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log.clone(), status, nf)));
        app.view = View::Player;
        app.pending_start_secs = Some(754.0);
        let ctx = egui::Context::default();
        let st = PlayerStatus {
            state: PlaybackState::Playing,
            position_secs: 100.0,
            duration_secs: 2000.0,
            tracks: MediaTrackInfo::default(),
        };
        let _ = run_frame(
            &ctx,
            Vec2::new(1000.0, 700.0),
            vec![egui::Event::Key {
                key: egui::Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_player(ctx, &st),
        );
        assert_eq!(app.pending_start_secs, None, "manual seek must clear pending start");
        assert_eq!(*log.seeks.lock().unwrap(), vec![764.0]);
    }

    #[test]
    fn test_watch_a_playing_saves_after_5s_and_pause_saves_at_once() {
        let dir = watch_temp_dir("a_playing");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_a".into(),
            "Film Salva".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, status, store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Salva");
        app.start_screen = None;
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 10.0;
            st.duration_secs = 2000.0;
        }
        app.watch_tracker = Some(WatchTracker::new(Instant::now()));
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        assert!(store.get("u1", "m_a").is_none(), "nothing saved before 5 s");
        assert!(!dir.join("watch_positions.json").exists());

        app.watch_tracker = Some(aged_tracker());
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        let point = store.get("u1", "m_a").expect("point saved after 5 s");
        assert_eq!(point.position_secs, 10.0);
        assert_eq!(point.duration_secs, 2000.0);
        let text = std::fs::read_to_string(dir.join("watch_positions.json")).unwrap();
        assert!(text.contains("\"u1\""), "profile id key: {text}");
        assert!(text.contains("\"m_a\""), "title id key: {text}");
        assert!(!text.contains(srv.base_url.as_str()), "address leaked: {text}");
        assert!(!text.contains("http"), "http leaked: {text}");
        assert!(!text.contains("pw"), "password leaked: {text}");
        assert!(!text.contains("tok"), "token leaked: {text}");

        app.watch_tracker = Some(WatchTracker::new(Instant::now()));
        status.lock().unwrap().position_secs = 20.0;
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        assert_eq!(
            store.get("u1", "m_a").unwrap().position_secs,
            10.0,
            "still playing under 5 s: nothing new"
        );
        status.lock().unwrap().state = PlaybackState::Paused;
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        assert_eq!(
            store.get("u1", "m_a").unwrap().position_secs,
            20.0,
            "pausing saves at once"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_watch_b_second_app_finds_point_after_killed_first() {
        let dir = watch_temp_dir("b_killed");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_b".into(),
            "Film Ucciso".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, status, store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Ucciso");
        app.start_screen = None;
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Paused;
            st.position_secs = 321.0;
            st.duration_secs = 2000.0;
        }
        app.watch_tracker = Some(WatchTracker::new(Instant::now()));
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        // Killed process: no on_exit of the first app.
        drop(app);

        let (mut app2, _log2, _status2) = make_jf_playback_app(&srv);
        attach_watch_store(&mut app2, &dir);
        let point = app2
            .watch_store
            .as_ref()
            .unwrap()
            .get("u1", "m_b")
            .expect("second app finds the point on disk");
        assert_eq!(point.position_secs, 321.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_watch_c_seek_awaited_5s_and_1201_followed() {
        let dir = watch_temp_dir("c_5s");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_c".into(),
            "Film Punto".into(),
            "Movie".into(),
        )]);
        srv.set_position_secs("m_c", 1200.0);
        let (mut app, log, status, store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Punto");
        app.start_screen = None;
        assert_eq!(app.pending_start_secs, Some(1200.0));
        *log.seek_keeps_position.lock().unwrap() = true;
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 0.04;
            st.duration_secs = 2000.0;
        }
        let _ = app.poll_player(&ctx);
        assert_eq!(*log.seeks.lock().unwrap(), vec![1200.0], "start seek sent");

        let mut tracker = aged_tracker();
        tracker.start_seek_sent(1200.0);
        app.watch_tracker = Some(tracker);
        status.lock().unwrap().position_secs = 1.8;
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        assert_eq!(
            store.get("u1", "m_c").map(|p| p.position_secs),
            Some(1200.0),
            "0.04 and 1.8 do not clear the awaited start 1200"
        );

        let mut tracker = aged_tracker();
        tracker.start_seek_sent(1200.0);
        app.watch_tracker = Some(tracker);
        status.lock().unwrap().position_secs = 1201.0;
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        assert_eq!(
            store.get("u1", "m_c").map(|p| p.position_secs),
            Some(1201.0),
            "1201 is followed normally"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_watch_c_seek_awaited_pause_saves_1200() {
        let dir = watch_temp_dir("c_pause");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_cp".into(),
            "Film Pausa".into(),
            "Movie".into(),
        )]);
        srv.set_position_secs("m_cp", 1200.0);
        let (mut app, log, status, store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Pausa");
        app.start_screen = None;
        *log.seek_keeps_position.lock().unwrap() = true;
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 0.04;
            st.duration_secs = 2000.0;
        }
        let _ = app.poll_player(&ctx);
        assert_eq!(*log.seeks.lock().unwrap(), vec![1200.0]);
        status.lock().unwrap().position_secs = 1.8;
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        assert!(store.get("u1", "m_cp").is_none(), "playing under 5 s");
        status.lock().unwrap().state = PlaybackState::Paused;
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        assert_eq!(
            store.get("u1", "m_cp").map(|p| p.position_secs),
            Some(1200.0),
            "pausing saves the awaited 1200"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_watch_c_close_at_awaited_1200_reports_and_keeps_resume() {
        // Escape run.
        let dir = watch_temp_dir("c_escape");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_ce".into(),
            "Film Chiusura Punto".into(),
            "Movie".into(),
        )]);
        srv.set_position_secs("m_ce", 1200.0);
        let (mut app, log, status, _store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Chiusura Punto");
        app.start_screen = None;
        *log.seek_keeps_position.lock().unwrap() = true;
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 0.04;
            st.duration_secs = 2000.0;
        }
        let _ = app.poll_player(&ctx);
        assert_eq!(*log.seeks.lock().unwrap(), vec![1200.0]);
        status.lock().unwrap().position_secs = 1.8;
        let st = status.lock().unwrap().clone();
        press_escape_in_player(&mut app, &ctx, &st);
        assert_eq!(app.resume_positions.get("m_ce").copied(), Some(1200.0));
        let rx = app.stop_reports.pop().expect("close report queued");
        rx.recv_timeout(Duration::from_secs(5))
            .expect("close report finished");
        assert_eq!(
            srv.position_ticks("m_ce"),
            Some(12_000_000_000),
            "Escape close must report 1200 s ticks"
        );
        let _ = std::fs::remove_dir_all(&dir);

        // on_exit run.
        let dir2 = watch_temp_dir("c_exit");
        let srv2 = MockJfPlaybackServer::start(vec![(
            "m_cx".into(),
            "Film Uscita Punto".into(),
            "Movie".into(),
        )]);
        srv2.set_position_secs("m_cx", 1200.0);
        let (mut app2, log2, status2, _store2, ctx2) =
            start_jf_playback_with_watch(&srv2, &dir2, "Film Uscita Punto");
        app2.start_screen = None;
        *log2.seek_keeps_position.lock().unwrap() = true;
        {
            let mut st = status2.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 0.04;
            st.duration_secs = 2000.0;
        }
        let _ = app2.poll_player(&ctx2);
        assert_eq!(*log2.seeks.lock().unwrap(), vec![1200.0]);
        status2.lock().unwrap().position_secs = 1.8;
        <StreamFastApp as eframe::App>::on_exit(&mut app2, None);
        assert_eq!(
            srv2.position_ticks("m_cx"),
            Some(12_000_000_000),
            "on_exit must report 1200 s ticks when it returns"
        );
        assert_eq!(app2.resume_positions.get("m_cx").copied(), Some(1200.0));
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn test_watch_c_version_switch_uses_awaited_point() {
        let dir = watch_temp_dir("c_switch");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_cs".into(),
            "Film Versione".into(),
            "Movie".into(),
        )]);
        srv.set_position_secs("m_cs", 1200.0);
        let (mut app, log, status, _store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Versione");
        app.start_screen = None;
        *log.seek_keeps_position.lock().unwrap() = true;
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 0.04;
            st.duration_secs = 2000.0;
        }
        let _ = app.poll_player(&ctx);
        assert_eq!(*log.seeks.lock().unwrap(), vec![1200.0]);
        status.lock().unwrap().position_secs = 1.8;
        let other = sample_stream("Torrentio", "Seconda versione");
        app.open_and_play(&other, Some(1));
        assert_eq!(app.pending_start_secs, Some(1200.0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_watch_d_close_accepted_removes_entry_escape_and_on_exit() {
        // Escape.
        let dir = watch_temp_dir("d_escape");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_d".into(),
            "Film Rimuovi".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, status, store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Rimuovi");
        app.start_screen = None;
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 500.0;
            st.duration_secs = 2000.0;
        }
        app.watch_tracker = Some(aged_tracker());
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        assert_eq!(store.get("u1", "m_d").map(|p| p.position_secs), Some(500.0));
        assert!(dir.join("watch_positions.json").exists());
        status.lock().unwrap().position_secs = 600.0;
        let st = status.lock().unwrap().clone();
        press_escape_in_player(&mut app, &ctx, &st);
        let rx = app.stop_reports.pop().expect("close report queued");
        rx.recv_timeout(Duration::from_secs(5))
            .expect("close report finished");
        assert_eq!(store.get("u1", "m_d"), None);
        assert!(
            !dir.join("watch_positions.json").exists(),
            "accepted close must remove the entry from disk"
        );
        assert_eq!(srv.position_ticks("m_d"), Some(6_000_000_000));
        let _ = std::fs::remove_dir_all(&dir);

        // on_exit: check right when it returns, without flush.
        let dir2 = watch_temp_dir("d_exit");
        let srv2 = MockJfPlaybackServer::start(vec![(
            "m_dx".into(),
            "Film Rimuovi Uscita".into(),
            "Movie".into(),
        )]);
        let (mut app2, _log2, status2, store2, ctx2) =
            start_jf_playback_with_watch(&srv2, &dir2, "Film Rimuovi Uscita");
        app2.start_screen = None;
        {
            let mut st = status2.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 600.0;
            st.duration_secs = 2000.0;
        }
        app2.watch_tracker = Some(aged_tracker());
        let _ = app2.poll_player(&ctx2);
        flush_watch(&store2);
        assert!(dir2.join("watch_positions.json").exists());
        status2.lock().unwrap().position_secs = 650.0;
        <StreamFastApp as eframe::App>::on_exit(&mut app2, None);
        assert!(
            !dir2.join("watch_positions.json").exists(),
            "on_exit must leave the entry removed on disk when it returns"
        );
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn test_watch_e_close_refused_keeps_entry_escape_and_on_exit() {
        // Escape with 500 from the server.
        let dir = watch_temp_dir("e_escape");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_e".into(),
            "Film Rifiuto".into(),
            "Movie".into(),
        )]);
        srv.set_fail_stopped(true);
        let (mut app, _log, status, store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Rifiuto");
        app.start_screen = None;
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 500.0;
            st.duration_secs = 2000.0;
        }
        app.watch_tracker = Some(aged_tracker());
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        assert_eq!(store.get("u1", "m_e").map(|p| p.position_secs), Some(500.0));
        status.lock().unwrap().position_secs = 520.0;
        let st = status.lock().unwrap().clone();
        press_escape_in_player(&mut app, &ctx, &st);
        let rx = app.stop_reports.pop().expect("close report queued");
        rx.recv_timeout(Duration::from_secs(5))
            .expect("close report finished");
        flush_watch(&store);
        assert_eq!(
            store.get("u1", "m_e").map(|p| p.position_secs),
            Some(520.0),
            "refused close keeps the last position"
        );
        assert!(dir.join("watch_positions.json").exists());
        assert_eq!(srv.position_ticks("m_e"), None);
        let _ = std::fs::remove_dir_all(&dir);

        // on_exit with 500 from the server.
        let dir2 = watch_temp_dir("e_exit");
        let srv2 = MockJfPlaybackServer::start(vec![(
            "m_ex".into(),
            "Film Rifiuto Uscita".into(),
            "Movie".into(),
        )]);
        srv2.set_fail_stopped(true);
        let (mut app2, _log2, status2, store2, ctx2) =
            start_jf_playback_with_watch(&srv2, &dir2, "Film Rifiuto Uscita");
        app2.start_screen = None;
        {
            let mut st = status2.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 600.0;
            st.duration_secs = 2000.0;
        }
        app2.watch_tracker = Some(aged_tracker());
        let _ = app2.poll_player(&ctx2);
        flush_watch(&store2);
        status2.lock().unwrap().position_secs = 620.0;
        <StreamFastApp as eframe::App>::on_exit(&mut app2, None);
        let point = store2.get("u1", "m_ex").expect("refused close keeps entry");
        assert_eq!(point.position_secs, 620.0);
        assert!(dir2.join("watch_positions.json").exists());
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn test_watch_close_below_one_second_does_not_confirm() {
        let dir = watch_temp_dir("below_one");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_lo".into(),
            "Film Corto".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, status, store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Corto");
        app.start_screen = None;
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 500.0;
            st.duration_secs = 2000.0;
        }
        app.watch_tracker = Some(aged_tracker());
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        assert_eq!(store.get("u1", "m_lo").map(|p| p.position_secs), Some(500.0));
        status.lock().unwrap().position_secs = 0.5;
        let st = status.lock().unwrap().clone();
        press_escape_in_player(&mut app, &ctx, &st);
        let rx = app.stop_reports.pop().expect("close report queued");
        rx.recv_timeout(Duration::from_secs(5))
            .expect("close report finished");
        flush_watch(&store);
        assert_eq!(
            store.get("u1", "m_lo").map(|p| p.position_secs),
            Some(500.0),
            "below 1 s the Ok is not a confirmation"
        );
        assert_eq!(srv.position_ticks("m_lo"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_watch_f_ended_near_end_removes_and_early_ended_keeps_700() {
        // Ended at 1999 of 2000: poll removes, close keeps it gone.
        let dir = watch_temp_dir("f_finished");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_f".into(),
            "Film Finito".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, status, store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Finito");
        app.start_screen = None;
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 500.0;
            st.duration_secs = 2000.0;
        }
        app.watch_tracker = Some(aged_tracker());
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        assert!(store.get("u1", "m_f").is_some());
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Ended;
            st.position_secs = 1999.0;
        }
        app.watch_tracker = Some(WatchTracker::new(Instant::now()));
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        assert!(store.get("u1", "m_f").is_none(), "Ended 1999 removes entry");
        assert!(!dir.join("watch_positions.json").exists());
        let st = status.lock().unwrap().clone();
        press_escape_in_player(&mut app, &ctx, &st);
        let rx = app.stop_reports.pop().expect("close report queued");
        rx.recv_timeout(Duration::from_secs(5))
            .expect("close report finished");
        flush_watch(&store);
        assert!(!dir.join("watch_positions.json").exists());
        let _ = std::fs::remove_dir_all(&dir);

        // Close directly on Ended at 1999 removes the entry.
        let dir2 = watch_temp_dir("f_finished_close");
        let srv2 = MockJfPlaybackServer::start(vec![(
            "m_f2".into(),
            "Film Finito Chiuso".into(),
            "Movie".into(),
        )]);
        let (mut app2, _log2, status2, store2, ctx2) =
            start_jf_playback_with_watch(&srv2, &dir2, "Film Finito Chiuso");
        app2.start_screen = None;
        {
            let mut st = status2.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 500.0;
            st.duration_secs = 2000.0;
        }
        app2.watch_tracker = Some(aged_tracker());
        let _ = app2.poll_player(&ctx2);
        flush_watch(&store2);
        assert!(store2.get("u1", "m_f2").is_some());
        {
            let mut st = status2.lock().unwrap();
            st.state = PlaybackState::Ended;
            st.position_secs = 1999.0;
        }
        let st2 = status2.lock().unwrap().clone();
        press_escape_in_player(&mut app2, &ctx2, &st2);
        let rx2 = app2.stop_reports.pop().expect("close report queued");
        rx2.recv_timeout(Duration::from_secs(5))
            .expect("close report finished");
        assert!(store2.get("u1", "m_f2").is_none());
        assert!(!dir2.join("watch_positions.json").exists());
        let _ = std::fs::remove_dir_all(&dir2);

        // Ended at 700 of 2000 (broken connection) and close refused: entry 700.
        let dir3 = watch_temp_dir("f_early");
        let srv3 = MockJfPlaybackServer::start(vec![(
            "m_f3".into(),
            "Film Rotto".into(),
            "Movie".into(),
        )]);
        srv3.set_fail_stopped(true);
        let (mut app3, _log3, status3, store3, ctx3) =
            start_jf_playback_with_watch(&srv3, &dir3, "Film Rotto");
        app3.start_screen = None;
        {
            let mut st = status3.lock().unwrap();
            st.state = PlaybackState::Ended;
            st.position_secs = 700.0;
            st.duration_secs = 2000.0;
        }
        app3.watch_tracker = Some(aged_tracker());
        let _ = app3.poll_player(&ctx3);
        flush_watch(&store3);
        assert_eq!(store3.get("u1", "m_f3").map(|p| p.position_secs), Some(700.0));
        let st3 = status3.lock().unwrap().clone();
        press_escape_in_player(&mut app3, &ctx3, &st3);
        let rx3 = app3.stop_reports.pop().expect("close report queued");
        rx3.recv_timeout(Duration::from_secs(5))
            .expect("close report finished");
        flush_watch(&store3);
        assert_eq!(
            store3.get("u1", "m_f3").map(|p| p.position_secs),
            Some(700.0),
            "early Ended keeps 700 when close is refused"
        );
        let _ = std::fs::remove_dir_all(&dir3);
    }

    #[test]
    fn test_watch_g_resume_actions_remove_store_entry() {
        let dir = watch_temp_dir("g_actions");
        let srv = MockJfPlaybackServer::start(Vec::new());
        let (mut app, _log, _status) = make_jf_playback_app(&srv);
        let store = attach_watch_store(&mut app, &dir);
        app.active_profile_id = Some("p1".into());
        store.record("p1", "r1", 100.0, 2000.0);
        store.record("p1", "r3", 300.0, 2000.0);
        store.record("p2", "r2", 200.0, 2000.0);
        store.record("p2", "r4", 400.0, 2000.0);
        store.record("p2", "r5", 500.0, 2000.0);
        flush_watch(&store);
        app.finish_item_action(
            Some("p1".into()),
            "r1".into(),
            ItemAction::RemoveResume,
            Ok(()),
        );
        assert!(store.get("p1", "r1").is_none());
        app.finish_item_action(
            Some("p2".into()),
            "r2".into(),
            ItemAction::Played(true),
            Ok(()),
        );
        assert!(
            store.get("p2", "r2").is_none(),
            "Played Ok removes the entry of another profile"
        );
        app.finish_item_action(
            Some("p2".into()),
            "r5".into(),
            ItemAction::RemoveResume,
            Ok(()),
        );
        assert!(
            store.get("p2", "r5").is_none(),
            "RemoveResume Ok removes the entry of another profile"
        );
        app.finish_item_action(
            Some("p1".into()),
            "r3".into(),
            ItemAction::RemoveResume,
            Err("boom".into()),
        );
        assert_eq!(store.get("p1", "r3").map(|p| p.position_secs), Some(300.0));
        app.finish_item_action(
            Some("p2".into()),
            "r4".into(),
            ItemAction::Played(true),
            Err("boom".into()),
        );
        assert_eq!(store.get("p2", "r4").map(|p| p.position_secs), Some(400.0));
        flush_watch(&store);
        let value = watch_file(&dir).unwrap();
        assert!(value["p1"].get("r1").is_none());
        assert!(value["p2"].get("r2").is_none());
        assert!(value["p2"].get("r5").is_none());
        assert!(value["p1"].get("r3").is_some());
        assert!(value["p2"].get("r4").is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_watch_h_logout_buttons_clear_file_and_late_close_does_not_restore() {
        // Top bar "Disconnetti / Cambia istanza".
        let dir = watch_temp_dir("h_topbar");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_h".into(),
            "Film Esci".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, status, store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Esci");
        app.start_screen = None;
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 500.0;
            st.duration_secs = 2000.0;
        }
        app.watch_tracker = Some(aged_tracker());
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        assert!(dir.join("watch_positions.json").exists());
        let st = status.lock().unwrap().clone();
        press_escape_in_player(&mut app, &ctx, &st);
        let rx = app.stop_reports.pop().expect("close report queued");
        app.show_profile_menu = true;
        click_button_text_pos(&ctx, Vec2::new(1000.0, 700.0), "Disconnetti / Cambia istanza", |ctx| {
            app.render_top_bar(ctx)
        });
        assert!(app.watch_tracker.is_none(), "logout clears the tracker");
        flush_watch(&store);
        assert!(!dir.join("watch_positions.json").exists(), "file gone after logout");
        rx.recv_timeout(Duration::from_secs(5))
            .expect("late close report finished");
        flush_watch(&store);
        assert!(
            !dir.join("watch_positions.json").exists(),
            "late close report must not bring the entry back"
        );
        let _ = std::fs::remove_dir_all(&dir);

        // Settings tab 5 "Disconnetti".
        let dir2 = watch_temp_dir("h_settings");
        let srv2 = MockJfPlaybackServer::start(vec![(
            "m_h2".into(),
            "Film Esci Impostazioni".into(),
            "Movie".into(),
        )]);
        let (mut app2, _log2, status2, store2, ctx2) =
            start_jf_playback_with_watch(&srv2, &dir2, "Film Esci Impostazioni");
        app2.start_screen = None;
        {
            let mut st = status2.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 500.0;
            st.duration_secs = 2000.0;
        }
        app2.watch_tracker = Some(aged_tracker());
        let _ = app2.poll_player(&ctx2);
        flush_watch(&store2);
        assert!(dir2.join("watch_positions.json").exists());
        let st2 = status2.lock().unwrap().clone();
        press_escape_in_player(&mut app2, &ctx2, &st2);
        let rx2 = app2.stop_reports.pop().expect("close report queued");
        app2.show_settings_modal = true;
        app2.settings_tab = 5;
        click_button_text_pos(&ctx2, Vec2::new(1000.0, 700.0), "Disconnetti", |ctx| {
            app2.render_settings_modal(ctx)
        });
        assert!(app2.watch_tracker.is_none(), "logout clears the tracker");
        flush_watch(&store2);
        assert!(!dir2.join("watch_positions.json").exists(), "file gone after logout");
        rx2.recv_timeout(Duration::from_secs(5))
            .expect("late close report finished");
        flush_watch(&store2);
        assert!(
            !dir2.join("watch_positions.json").exists(),
            "late close report must not bring the entry back"
        );
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn test_watch_i_non_jellyfin_writes_nothing_and_missing_store_is_safe() {
        let dir = watch_temp_dir("i_non_jf");
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus {
            state: PlaybackState::Playing,
            position_secs: 10.0,
            duration_secs: 2000.0,
            tracks: MediaTrackInfo::default(),
        }));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status.clone(), nf)));
        app.active_profile_id = Some("u1".into());
        app.base_url = "http://127.0.0.1:1/stremio".into();
        app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
        assert!(!app.client.as_ref().unwrap().is_jellyfin());
        let store = attach_watch_store(&mut app, &dir);
        app.versions_item_id = Some("m_i".into());
        let stream = sample_stream("AIO", "Film Stremio");
        app.open_and_play(&stream, Some(0));
        app.start_screen = None;
        app.watch_tracker = Some(aged_tracker());
        let ctx = egui::Context::default();
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        assert!(store.get("u1", "m_i").is_none());
        assert!(!dir.join("watch_positions.json").exists(), "playing writes nothing");
        status.lock().unwrap().state = PlaybackState::Paused;
        status.lock().unwrap().position_secs = 20.0;
        let st = app.poll_player(&ctx);
        flush_watch(&store);
        assert!(!dir.join("watch_positions.json").exists(), "pausing writes nothing");
        press_escape_in_player(&mut app, &ctx, &st);
        if let Some(rx) = app.stop_reports.pop() {
            let _ = rx.recv_timeout(Duration::from_secs(5));
        }
        flush_watch(&store);
        assert!(!dir.join("watch_positions.json").exists(), "closing writes nothing");
        let _ = std::fs::remove_dir_all(&dir);

        // watch_store None: nothing breaks.
        let log2 = MockLog::default();
        let status2 = Arc::new(Mutex::new(PlayerStatus {
            state: PlaybackState::Playing,
            position_secs: 10.0,
            duration_secs: 2000.0,
            tracks: MediaTrackInfo::default(),
        }));
        let nf2 = Arc::new(Mutex::new(None));
        let mut app2 = make_test_app(Box::new(MockPlayer::new(log2, status2.clone(), nf2)));
        assert!(app2.watch_store.is_none());
        app2.versions_item_id = Some("m_i2".into());
        let stream2 = sample_stream("AIO", "Film Senza Store");
        app2.open_and_play(&stream2, Some(0));
        app2.start_screen = None;
        app2.watch_tracker = Some(aged_tracker());
        let ctx2 = egui::Context::default();
        let _ = app2.poll_player(&ctx2);
        status2.lock().unwrap().state = PlaybackState::Paused;
        let st2 = app2.poll_player(&ctx2);
        press_escape_in_player(&mut app2, &ctx2, &st2);
        <StreamFastApp as eframe::App>::on_exit(&mut app2, None);
    }

    #[test]
    fn test_watch_j_two_profiles_same_title_have_two_entries() {
        let dir = watch_temp_dir("j_profiles");
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus {
            state: PlaybackState::Playing,
            position_secs: 100.0,
            duration_secs: 2000.0,
            tracks: MediaTrackInfo::default(),
        }));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status.clone(), nf)));
        app.active_profile_id = Some("p1".into());
        app.base_url = "http://127.0.0.1:1/jellyfin".into();
        app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
        let store = attach_watch_store(&mut app, &dir);
        app.versions_item_id = Some("m_j".into());
        let stream = sample_stream("AIO", "Film Comune");
        app.open_and_play(&stream, Some(0));
        app.start_screen = None;
        app.watch_tracker = Some(aged_tracker());
        let ctx = egui::Context::default();
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        assert_eq!(store.get("p1", "m_j").map(|p| p.position_secs), Some(100.0));

        app.active_profile_id = Some("p2".into());
        status.lock().unwrap().position_secs = 200.0;
        app.watch_tracker = Some(aged_tracker());
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        let value = watch_file(&dir).unwrap();
        assert_eq!(value["p1"]["m_j"]["position_secs"].as_f64(), Some(100.0));
        assert_eq!(value["p2"]["m_j"]["position_secs"].as_f64(), Some(200.0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_watch_k_start_screen_still_shown_writes_nothing() {
        let dir = watch_temp_dir("k_start_screen");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_k".into(),
            "Film Avvio".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, status, store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Avvio");
        assert!(app.start_screen.is_some(), "start screen still shown");
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 10.0;
            st.duration_secs = 2000.0;
        }
        app.watch_tracker = Some(aged_tracker());
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        assert!(app.start_screen.is_some());
        assert!(store.get("u1", "m_k").is_none(), "start screen writes nothing");
        assert!(!dir.join("watch_positions.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_watch_l_arrow_while_start_pending() {
        // Duration unknown: only pending moves, no seek, no user_moved.
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus {
            state: PlaybackState::Playing,
            position_secs: 0.0,
            duration_secs: 0.0,
            tracks: MediaTrackInfo::default(),
        }));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log.clone(), status.clone(), nf)));
        app.view = View::Player;
        app.pending_start_secs = Some(1200.0);
        let mut tracker = WatchTracker::new(Instant::now());
        tracker.start_seek_sent(1200.0);
        app.watch_tracker = Some(tracker);
        let ctx = egui::Context::default();
        let st = PlayerStatus {
            state: PlaybackState::Playing,
            position_secs: 0.0,
            duration_secs: 0.0,
            tracks: MediaTrackInfo::default(),
        };
        let _ = run_frame(
            &ctx,
            Vec2::new(1000.0, 700.0),
            vec![key_event(egui::Key::ArrowRight)],
            |ctx| app.render_player(ctx, &st),
        );
        assert!(log.seeks.lock().unwrap().is_empty(), "no seek before duration known");
        assert_eq!(app.pending_start_secs, Some(1210.0), "pending moved by the step");
        assert_eq!(
            app.watch_tracker.as_ref().unwrap().point(0.0),
            1200.0,
            "user_moved must not be called while the start is pending"
        );
        status.lock().unwrap().duration_secs = 2000.0;
        let _ = app.poll_player(&ctx);
        assert_eq!(*log.seeks.lock().unwrap(), vec![1210.0], "seek once loaded");

        // Arrow right before the start seek lands: seek to 1200 + step.
        let log2 = MockLog::default();
        let status2 = Arc::new(Mutex::new(PlayerStatus {
            state: PlaybackState::Playing,
            position_secs: 0.0,
            duration_secs: 2000.0,
            tracks: MediaTrackInfo::default(),
        }));
        let nf2 = Arc::new(Mutex::new(None));
        let mut app2 = make_test_app(Box::new(MockPlayer::new(log2.clone(), status2, nf2)));
        app2.view = View::Player;
        app2.pending_start_secs = Some(1200.0);
        let st2 = PlayerStatus {
            state: PlaybackState::Playing,
            position_secs: 0.0,
            duration_secs: 2000.0,
            tracks: MediaTrackInfo::default(),
        };
        let _ = run_frame(
            &ctx,
            Vec2::new(1000.0, 700.0),
            vec![key_event(egui::Key::ArrowRight)],
            |ctx| app2.render_player(ctx, &st2),
        );
        assert_eq!(app2.pending_start_secs, None);
        assert_eq!(*log2.seeks.lock().unwrap(), vec![1210.0]);
    }

    #[test]
    fn test_watch_m_server_secs_on_disk_is_resume_loaded_value() {
        let dir = watch_temp_dir("m_server_secs");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_m".into(),
            "Film Server".into(),
            "Movie".into(),
        )]);
        srv.set_position_secs("m_m", 1200.0);
        let (mut app, _log, status, store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Server");
        assert_eq!(app.resume_positions.get("m_m").copied(), Some(1200.0));
        flush_watch(&store);
        assert!(
            !dir.join("watch_positions.json").exists(),
            "server points alone write nothing"
        );
        app.start_screen = None;
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 1200.0;
            st.duration_secs = 2000.0;
        }
        let _ = app.poll_player(&ctx);
        status.lock().unwrap().position_secs = 1250.0;
        app.watch_tracker = Some(aged_tracker());
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        let value = watch_file(&dir).unwrap();
        assert_eq!(value["u1"]["m_m"]["position_secs"].as_f64(), Some(1250.0));
        assert_eq!(value["u1"]["m_m"]["server_secs"].as_f64(), Some(1200.0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_watch_n_broken_file_recovers_and_saves_valid_file() {
        let dir = watch_temp_dir("n_broken");
        std::fs::write(dir.join("watch_positions.json"), b"{ not json").unwrap();
        let srv = MockJfPlaybackServer::start(vec![(
            "m_n".into(),
            "Film Riparato".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, status, store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Riparato");
        assert!(store.get("u1", "m_n").is_none());
        app.start_screen = None;
        {
            let mut st = status.lock().unwrap();
            st.state = PlaybackState::Playing;
            st.position_secs = 50.0;
            st.duration_secs = 2000.0;
        }
        app.watch_tracker = Some(aged_tracker());
        let _ = app.poll_player(&ctx);
        flush_watch(&store);
        let value = watch_file(&dir).unwrap();
        assert_eq!(value["u1"]["m_n"]["position_secs"].as_f64(), Some(50.0));
        assert_eq!(value["u1"]["m_n"]["duration_secs"].as_f64(), Some(2000.0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_successful_resume_actions_drop_saved_positions_and_err_keeps_them() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.active_profile_id = Some("p1".into());
        app.resume_positions.insert("r1".into(), 100.0);
        app.resume_positions.insert("r2".into(), 200.0);
        app.resume_positions.insert("r3".into(), 300.0);
        app.finish_item_action(
            Some("p1".into()),
            "r1".into(),
            ItemAction::RemoveResume,
            Ok(()),
        );
        assert_eq!(app.resume_positions.get("r1"), None);
        app.finish_item_action(
            Some("p1".into()),
            "r2".into(),
            ItemAction::Played(true),
            Ok(()),
        );
        assert_eq!(app.resume_positions.get("r2"), None);
        app.finish_item_action(
            Some("p1".into()),
            "r3".into(),
            ItemAction::RemoveResume,
            Err("boom".into()),
        );
        assert_eq!(app.resume_positions.get("r3").copied(), Some(300.0));
        let ctx = egui::Context::default();
        app.tx
            .send(WorkerMsg::ResumeLoaded {
                gen: app.generation,
                profile_id: Some("p1".into()),
                res: Err("boom".into()),
            })
            .unwrap();
        app.process_messages(&ctx);
        assert_eq!(
            app.resume_positions.get("r3").copied(),
            Some(300.0),
            "ResumeLoaded error must keep resume_positions"
        );
    }

    fn poster_test_item(
        id: &str,
        media_type: &str,
        name: &str,
        poster: &str,
    ) -> CatalogItem {
        CatalogItem {
            id: id.into(),
            media_type: media_type.into(),
            name: name.into(),
            poster: Some(poster.into()),
            backdrop: None,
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

    fn wanted_ids(app: &StreamFastApp) -> Vec<String> {
        app.images
            .wanted()
            .iter()
            .filter(|job| job.key.kind == ImageKind::Poster)
            .map(|job| job.key.id.clone())
            .collect()
    }

    fn browse_frame_ends(
        app: &mut StreamFastApp,
        ctx: &egui::Context,
        size: Vec2,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let out = browse_frame_with_events(app, ctx, size, events);
        let _ = app.images.end_frame(false);
        out
    }

    fn painted_titles(out: &egui::FullOutput) -> HashSet<String> {
        let (_, texts) = collect_output(out);
        texts
            .into_iter()
            .filter(|t| t.text.starts_with("Tit") && t.text.len() == 8)
            .map(|t| t.text)
            .collect()
    }

    fn fill_36_catalogs_with_60_titles(app: &mut StreamFastApp) {
        for c in 0..36 {
            let items: Vec<CatalogItem> = (0..60)
                .map(|i| {
                    let id = format!("id{c:02}_{i:02}");
                    poster_test_item(
                        &id,
                        "movie",
                        &format!("Tit{c:02}N{i:02}"),
                        &format!("/p/{id}.png"),
                    )
                })
                .collect();
            app.page_titles.add(&items);
            app.catalog_rows.insert(format!("c{c}"), items);
        }
    }

    fn home_row_wanted_expected(
        out: &egui::FullOutput,
        size: Vec2,
        base: &mut Option<(f32, f32)>,
    ) -> HashSet<String> {
        let (_, texts) = collect_output(out);
        if base.is_none() {
            let header = texts
                .iter()
                .find(|t| t.text == "Catalogo 0")
                .expect("first row header not painted");
            *base = Some((
                header.rect.left(),
                header.rect.center().y - theme::MIN_HIT * 0.5,
            ));
        }
        let (base_left, base_header_top0) = base.unwrap();
        let (row, header) = texts
            .iter()
            .find_map(|t| {
                let r: usize = t.text.strip_prefix("Catalogo ")?.parse().ok()?;
                Some((r, t))
            })
            .expect("no row header painted");
        let pitch = catalog_row_h(size) + theme::SECTION_GAP;
        let poster = theme::poster_size(size);
        let header_top = header.rect.center().y - theme::MIN_HIT * 0.5;
        let scroll_y = base_header_top0 + row as f32 * pitch - header_top;
        let margin = 8.0_f32;
        let clip = Rect::from_min_max(
            Pos2::new(margin, margin),
            Pos2::new(size.x - margin, size.y - margin),
        );
        let view_w = size.x - 2.0 * margin;
        let near_side = crate::home_view::NEAR_CARDS_W.max(0.8 * view_w);
        let near = Rect::from_min_max(
            Pos2::new(clip.min.x - near_side, clip.min.y - clip.height() * 0.5),
            Pos2::new(clip.max.x + near_side, clip.max.y + clip.height() * 1.5),
        );
        let cards_top0 = base_header_top0 + theme::MIN_HIT + theme::ROW_TITLE_GAP;
        let mut expected = HashSet::new();
        for r in 0..36 {
            let top = cards_top0 + r as f32 * pitch - scroll_y;
            for c in 0..60 {
                let left =
                    base_left + c as f32 * (poster.x + theme::POSTER_GAP_DESKTOP);
                let rect = Rect::from_min_size(
                    Pos2::new(left, top),
                    poster,
                );
                if rect.intersects(near) {
                    expected.insert(format!("id{r:02}_{c:02}"));
                }
            }
        }
        expected
    }

    #[test]
    fn test_posters_a_home_draws_and_wants_only_titles_near_the_view() {
        let mut app = make_36_catalogs_app(None);
        app.nav = NavFilter::Home;
        fill_36_catalogs_with_60_titles(&mut app);
        let ctx = egui::Context::default();
        let size = Vec2::new(1000.0, 700.0);
        let mut base = None;

        let out = browse_frame_ends(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
        );
        let titles = painted_titles(&out);
        assert!(!titles.is_empty(), "no card titles painted at the top");
        assert!(titles.len() <= 60, "too many titles at top: {}", titles.len());
        let wanted: HashSet<String> = wanted_ids(&app).into_iter().collect();
        assert_eq!(
            wanted,
            home_row_wanted_expected(&out, size, &mut base),
            "wanted cards are not exactly the ones near the view"
        );
        assert!(
            !wanted.contains(&"id00_59".to_string()),
            "last item of first row was wanted"
        );
        let far_row: Vec<String> = (0..60).map(|i| format!("id20_{i:02}")).collect();
        assert!(
            far_row.iter().all(|id| !wanted.contains(id)),
            "a row two screens away was wanted"
        );

        for _ in 0..3 {
            let out = browse_frame_ends(
                &mut app,
                &ctx,
                size,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -300.0),
                    modifiers: egui::Modifiers::NONE,
                }],
            );
            let titles = painted_titles(&out);
            assert!(!titles.is_empty(), "no card titles painted while scrolling");
            assert!(titles.len() <= 60, "too many titles while scrolling: {}", titles.len());
            let wanted: HashSet<String> = wanted_ids(&app).into_iter().collect();
            assert_eq!(
                wanted,
                home_row_wanted_expected(&out, size, &mut base),
                "wanted cards while scrolling are not exactly the ones near the view"
            );
        }

        for step in 0..3 {
            let out = browse_frame_ends(
                &mut app,
                &ctx,
                size,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -100000.0),
                    modifiers: egui::Modifiers::NONE,
                }],
            );
            if step == 2 {
                let titles = painted_titles(&out);
                assert!(!titles.is_empty(), "no card titles painted at the bottom");
                assert!(
                    titles.len() <= 60,
                    "too many titles at bottom: {}",
                    titles.len()
                );
                let wanted: HashSet<String> = wanted_ids(&app).into_iter().collect();
                assert_eq!(
                    wanted,
                    home_row_wanted_expected(&out, size, &mut base),
                    "wanted cards at the bottom are not exactly the ones near the view"
                );
                assert!(
                    wanted.iter().any(|id| id.starts_with("id35_")),
                    "last row not reached: {wanted:?}"
                );
            }
        }
    }

    #[test]
    fn test_posters_b_film_grid_draws_limited_titles_and_reaches_last() {
        let mut app = make_36_catalogs_app(None);
        app.nav = NavFilter::Movies;
        fill_36_catalogs_with_60_titles(&mut app);
        let ctx = egui::Context::default();
        let size = Vec2::new(1000.0, 700.0);

        let out = browse_frame_ends(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
        );
        let titles = painted_titles(&out);
        assert!(!titles.is_empty(), "no card titles painted at the top");
        assert!(titles.len() <= 60, "too many titles at top: {}", titles.len());

        let mut last_titles = HashSet::new();
        let _ = browse_frame_ends(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -1000000.0),
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let mut reached_last = false;
        for _ in 0..50 {
            let out = browse_frame_ends(&mut app, &ctx, size, vec![]);
            last_titles = painted_titles(&out);
            if last_titles.contains("Tit35N59") {
                reached_last = true;
                break;
            }
        }
        assert!(!last_titles.is_empty(), "no card titles painted at the bottom");
        assert!(
            last_titles.len() <= 60,
            "too many titles at bottom: {}",
            last_titles.len()
        );
        assert!(
            reached_last,
            "last title not reachable: {:?}",
            last_titles
        );
    }

    #[test]
    fn test_posters_c_row_arrow_wants_later_cards() {
        let items: Vec<CatalogItem> = (0..30)
            .map(|i| {
                let id = format!("row0_{i:02}");
                poster_test_item(
                    &id,
                    "movie",
                    &format!("Card {i:02}"),
                    &format!("/p/{id}.png"),
                )
            })
            .collect();
        let mut app = make_home_app(
            vec![("c0", "Catalogo 0")],
            vec![("c0", items)],
        );
        let ctx = egui::Context::default();
        let size = Vec2::new(1000.0, 700.0);

        let out = browse_frame_ends(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
        );
        let wanted = wanted_ids(&app);
        assert!(wanted.contains(&"row0_00".to_string()));
        assert!(
            !wanted.contains(&"row0_09".to_string()),
            "ninth card already wanted before scrolling: {wanted:?}"
        );
        let (_, texts) = collect_output(&out);
        let header = texts
            .iter()
            .find(|t| t.text == "Catalogo 0")
            .expect("row header not painted");
        let pad = theme::page_padding(size.x);
        let pos = Pos2::new(
            size.x - pad - theme::MIN_HIT * 0.5,
            header.rect.center().y,
        );
        let _ = browse_frame_ends(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(pos)],
        );
        let _ = browse_frame_ends(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let _ = browse_frame_ends(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        for _ in 0..15 {
            let _ = browse_frame_ends(&mut app, &ctx, size, vec![]);
        }
        let wanted = wanted_ids(&app);
        assert!(
            wanted.contains(&"row0_09".to_string()),
            "arrow did not want later cards: {wanted:?}"
        );
    }

    #[test]
    fn test_posters_d_other_views_want_visible_cards_only() {
        let size = Vec2::new(1000.0, 700.0);

        // Serie page
        {
            let items: Vec<CatalogItem> = (0..60)
                .map(|i| {
                    let id = format!("ser{i:02}");
                    poster_test_item(
                        &id,
                        "series",
                        &format!("Serie {i:02}"),
                        &format!("/p/{id}.png"),
                    )
                })
                .collect();
            let mut app =
                make_home_app(vec![("s0", "Serie popolari")], vec![("s0", items)]);
            app.manifest.as_mut().unwrap().catalogs[0].media_type = "series".into();
            app.nav = NavFilter::Series;
            let ctx = egui::Context::default();
            let _ = browse_frame_ends(
                &mut app,
                &ctx,
                size,
                vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
            );
            let wanted = wanted_ids(&app);
            assert!(
                wanted.iter().any(|id| id == "ser00"),
                "no visible series card wanted: {wanted:?}"
            );
            assert!(
                !wanted.iter().any(|id| id == "ser59"),
                "far series card wanted: {wanted:?}"
            );
        }

        // Search results
        {
            let items: Vec<CatalogItem> = (0..60)
                .map(|i| {
                    let id = format!("srch{i:02}");
                    poster_test_item(
                        &id,
                        "movie",
                        &format!("Ricerca {i:02}"),
                        &format!("/p/{id}.png"),
                    )
                })
                .collect();
            let mut app = make_home_app(vec![], vec![]);
            app.search_submitted = "prova".into();
            app.search_results = items;
            let ctx = egui::Context::default();
            let _ = browse_frame_ends(
                &mut app,
                &ctx,
                size,
                vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
            );
            let wanted = wanted_ids(&app);
            assert!(
                wanted.iter().any(|id| id == "srch00"),
                "no visible search card wanted: {wanted:?}"
            );
            assert!(
                !wanted.iter().any(|id| id == "srch59"),
                "far search card wanted: {wanted:?}"
            );
        }

        // Catalog window
        {
            let items: Vec<CatalogItem> = (0..60)
                .map(|i| {
                    let id = format!("catw{i:02}");
                    poster_test_item(
                        &id,
                        "movie",
                        &format!("Finestra {i:02}"),
                        &format!("/p/{id}.png"),
                    )
                })
                .collect();
            let mut app = make_home_app(
                vec![("cw", "Catalogo Finestra")],
                vec![("cw", items)],
            );
            app.catalog_modal = Some(("cw".into(), "Catalogo Finestra".into()));
            let ctx = egui::Context::default();
            for _ in 0..4 {
                let _ = run_frame(&ctx, size, vec![], |ctx| app.render_catalog_modal(ctx));
                let _ = app.images.end_frame(false);
            }
            let wanted = wanted_ids(&app);
            assert!(
                wanted.iter().any(|id| id == "catw00"),
                "no visible catalog-window card wanted: {wanted:?}"
            );
            assert!(
                !wanted.iter().any(|id| id == "catw59"),
                "far catalog-window card wanted: {wanted:?}"
            );
        }

        // Similar titles in the detail sheet
        {
            let mut app = make_home_app(vec![], vec![]);
            let current = {
                let mut it = poster_test_item("cur0", "movie", "Film Corrente", "/p/cur0.png");
                it.genres = vec!["Action".into()];
                it
            };
            app.items_by_id.insert("cur0".into(), current);
            for i in 0..8 {
                let id = format!("sim{i:02}");
                let mut it = poster_test_item(
                    &id,
                    "movie",
                    &format!("Simile {i:02}"),
                    &format!("/p/{id}.png"),
                );
                it.genres = vec!["Action".into()];
                app.items_by_id.insert(id, it);
            }
            app.selected_item_id = Some("cur0".into());
            app.show_detail_modal = true;
            let ctx = egui::Context::default();
            for _ in 0..4 {
                let _ = run_frame(&ctx, Vec2::new(1000.0, 900.0), vec![], |ctx| {
                    app.render_detail_modal(ctx)
                });
                let _ = app.images.end_frame(false);
            }
            let wanted = wanted_ids(&app);
            assert!(
                wanted.iter().any(|id| id.starts_with("sim")),
                "no visible similar card wanted: {wanted:?}"
            );
        }

        // Continua a guardare, including a card with a backdrop
        {
            let ctx = egui::Context::default();
            let mut app = make_home_app(vec![], vec![]);
            let mut resume: Vec<CatalogItem> = (0..60)
                .map(|i| {
                    let id = format!("res{i:02}");
                    let mut item = poster_test_item(
                        &id,
                        "movie",
                        &format!("Ripresa {i:02}"),
                        &format!("/p/{id}.png"),
                    );
                    item.landscape = vec![format!("/l/{id}.png")];
                    item
                })
                .collect();
            resume[0].backdrop = Some("/bd/res00.png".into());
            let bd_tex = ctx.load_texture(
                "bd_res00",
                ColorImage::new([1, 1], Color32::WHITE),
                TextureOptions::LINEAR,
            );
            app.images.want(
                ImageKind::Backdrop,
                "res00",
                &["/bd/res00.png".to_string()],
                Priority::Visible,
            );
            let _ = app.images.end_frame(false);
            app.images
                .arrived(ImageKey::new(ImageKind::Backdrop, "res00"), bd_tex);
            app.resume_items = resume;
            let _ = browse_frame_ends(
                &mut app,
                &ctx,
                size,
                vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
            );
            let wanted_landscape: Vec<String> = app
                .images
                .wanted()
                .iter()
                .filter(|job| job.key.kind == ImageKind::Landscape)
                .map(|job| job.key.id.clone())
                .collect();
            assert!(
                wanted_landscape.iter().any(|id| id == "res01"),
                "no visible resume card wanted: {wanted_landscape:?}"
            );
            assert!(
                wanted_landscape.iter().any(|id| id == "res00"),
                "card with loaded backdrop did not want its landscape: {wanted_landscape:?}"
            );
            assert!(
                !wanted_landscape.iter().any(|id| id == "res59"),
                "far resume card wanted: {wanted_landscape:?}"
            );
            let wanted = wanted_ids(&app);
            assert!(
                !wanted.iter().any(|id| id.starts_with("res")),
                "resume card asked its poster: {wanted:?}"
            );
        }
    }

    fn measure_clip_drawn_height(clip: Rect, mut draw: impl FnMut(&mut egui::Ui)) -> f32 {
        let ctx = egui::Context::default();
        let mut height = 0.0_f32;
        let _ = run_frame(&ctx, Vec2::new(1000.0, 900.0), vec![], |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::none())
                .show(ctx, |ui| {
                    ui.set_clip_rect(clip);
                    draw(ui);
                    height = ui.min_rect().height();
                });
        });
        height
    }

    #[test]
    fn test_posters_e_skipped_rows_and_grid_lines_keep_their_height() {
        let items: Vec<CatalogItem> = (0..12)
            .map(|i| {
                let id = format!("hid{i:02}");
                poster_test_item(
                    &id,
                    "movie",
                    &format!("Altezza {i:02}"),
                    &format!("/p/{id}.png"),
                )
            })
            .collect();
        let near_clip = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1000.0, 2000.0));
        let far_clip = Rect::from_min_max(Pos2::new(0.0, 20000.0), Pos2::new(1000.0, 22000.0));

        let measure_row = |clip: Rect, items: Option<&[CatalogItem]>, top10: bool| {
            let mut shelf = ImageShelf::new();
            let mut offsets = HashMap::new();
            let mut open_catalog = false;
            measure_clip_drawn_height(clip, |ui| {
                let _ = draw_catalog_row(
                    ui,
                    "row_height",
                    "Titolo",
                    items,
                    &mut shelf,
                    &mut offsets,
                    top10,
                    &mut open_catalog,
                );
            })
        };

        for (label, items_opt, top10) in [
            ("normal", Some(items.as_slice()), false),
            ("top10", Some(items.as_slice()), true),
            ("placeholder", None, false),
            ("top10 placeholder", None, true),
        ] {
            let near = measure_row(near_clip, items_opt, top10);
            let far = measure_row(far_clip, items_opt, top10);
            assert!(
                (near - far).abs() <= 0.5,
                "{label} row height near {near} != far {far}"
            );
        }

        let measure_grid = |clip: Rect| {
            let mut shelf = ImageShelf::new();
            measure_clip_drawn_height(clip, |ui| {
                let _ = draw_poster_grid(ui, &items, &mut shelf, 24.0, false);
            })
        };
        let near = measure_grid(near_clip);
        let far = measure_grid(far_clip);
        assert!(
            (near - far).abs() <= 0.5,
            "grid height near {near} != far {far}"
        );
    }

    fn poster_shelf_frame(
        app: &mut StreamFastApp,
        ctx: &egui::Context,
        size: Vec2,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let out = browse_frame_with_events(app, ctx, size, events);
        app.load_wanted_images(ctx);
        out
    }

    fn wait_for_current_posters(
        app: &mut StreamFastApp,
        ctx: &egui::Context,
        size: Vec2,
        max_posters: usize,
        max_bytes: usize,
    ) -> bool {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            app.process_messages(ctx);
            let _ = poster_shelf_frame(app, ctx, size, vec![]);
            assert!(app.images.len() <= max_posters, "shelf exceeded cap");
            assert!(
                app.images.bytes() <= max_bytes,
                "shelf exceeded byte limit"
            );
            assert!(app.images.in_flight() <= 10, "open downloads exceeded cap");
            let all_loaded = {
                let wanted = app.images.wanted();
                !wanted.is_empty()
                    && wanted
                        .iter()
                        .all(|job| app.images.get(job.key.kind, &job.key.id).is_some())
            };
            if all_loaded && app.images.in_flight() == 0 {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn test_posters_f_shelf_limits_and_eviction_with_mock_server() {
        let server = MockAioStreamsServer::start().expect("mock server");
        let mut app = mock_server_test_app(&server);
        let ctx = egui::Context::default();
        app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
        app.manifest_loading = false;
        let max_posters = 72;
        // The mock server sends 64x96 poster PNGs; the limit is that many posters in bytes.
        let max_bytes = max_posters * 64 * 96 * 4;
        app.images = ImageShelf::with_limits(max_bytes, 10);

        let mut manifest = Manifest {
            id: "m".into(),
            name: "AIO".into(),
            version: "1.0".into(),
            description: None,
            logo: None,
            types: vec!["movie".into()],
            catalogs: Vec::new(),
            search_catalogs: Vec::new(),
        };
        for r in 0..12 {
            let cat_id = format!("row{r}");
            manifest.catalogs.push(crate::types::CatalogRef {
                media_type: "movie".into(),
                id: cat_id.clone(),
                name: format!("Catalogo {r}"),
            });
            let items: Vec<CatalogItem> = (0..16)
                .map(|i| {
                    let id = format!("row{r}_{i:02}");
                    poster_test_item(
                        &id,
                        "movie",
                        &format!("Poster {r}-{i}"),
                        &format!("/assets/poster/{id}.png"),
                    )
                })
                .collect();
            app.page_titles.add(&items);
            app.catalog_rows.insert(cat_id, items);
        }
        app.manifest = Some(manifest);

        let size = Vec2::new(1000.0, 700.0);
        let _ = poster_shelf_frame(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
        );
        assert!(
            wait_for_current_posters(&mut app, &ctx, size, max_posters, max_bytes),
            "top posters did not load"
        );
        let top_ids = wanted_ids(&app);
        assert!(!top_ids.is_empty());
        for id in &top_ids {
            assert!(
                app.images.get(ImageKind::Poster, id).is_some(),
                "top poster {id} missing"
            );
        }

        let mut reached_bottom = false;
        for _ in 0..40 {
            let _ = poster_shelf_frame(
                &mut app,
                &ctx,
                size,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -600.0),
                    modifiers: egui::Modifiers::NONE,
                }],
            );
            assert!(app.images.len() <= max_posters);
            assert!(app.images.bytes() <= max_bytes);
            assert!(app.images.in_flight() <= 10);
            assert!(
                wait_for_current_posters(&mut app, &ctx, size, max_posters, max_bytes),
                "step posters did not load"
            );
            let wanted = wanted_ids(&app);
            assert!(
                wanted.len() < max_posters,
                "N is not larger than one position: {} wanted",
                wanted.len()
            );
            if wanted.iter().any(|id| id.starts_with("row11_")) {
                let _ = poster_shelf_frame(
                    &mut app,
                    &ctx,
                    size,
                    vec![egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: Vec2::new(0.0, -600.0),
                        modifiers: egui::Modifiers::NONE,
                    }],
                );
                assert!(wait_for_current_posters(
                    &mut app,
                    &ctx,
                    size,
                    max_posters,
                    max_bytes
                ));
                reached_bottom = true;
                break;
            }
        }
        assert!(reached_bottom, "never reached the bottom");

        let gone = top_ids
            .iter()
            .find(|id| app.images.get(ImageKind::Poster, id).is_none())
            .cloned();
        assert!(
            gone.is_some(),
            "no top poster evicted; shelf has {}",
            app.images.len()
        );
        let gone = gone.unwrap();

        let _ = poster_shelf_frame(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, 100000.0),
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(
            wait_for_current_posters(&mut app, &ctx, size, max_posters, max_bytes),
            "top posters did not reload"
        );
        assert!(
            app.images.get(ImageKind::Poster, &gone).is_some(),
            "top poster {gone} did not come back"
        );
    }

    #[test]
    fn test_posters_g_failed_and_old_generation_messages() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        let ctx = egui::Context::default();

        // Same generation failure frees the place and is not asked again.
        app.images.want(
            ImageKind::Poster,
            "p1",
            &["/p/p1.png".to_string()],
            Priority::Visible,
        );
        assert_eq!(app.images.end_frame(true).len(), 1);
        assert_eq!(app.images.in_flight(), 1);
        app.tx
            .send(WorkerMsg::ImageFailed {
                gen: app.generation,
                key: ImageKey::new(ImageKind::Poster, "p1"),
                cache_only: false,
            })
            .unwrap();
        app.process_messages(&ctx);
        assert_eq!(app.images.in_flight(), 0);
        app.images.want(
            ImageKind::Poster,
            "p1",
            &["/p/p1.png".to_string()],
            Priority::Visible,
        );
        assert!(app.images.end_frame(true).is_empty());

        // Old generation messages store nothing and free their places.
        let mut app = make_test_app(Box::new(MockPlayer::new(
            MockLog::default(),
            Arc::new(Mutex::new(PlayerStatus::default())),
            Arc::new(Mutex::new(None)),
        )));
        app.images.want(
            ImageKind::Poster,
            "live1",
            &["/p/live1.png".to_string()],
            Priority::Visible,
        );
        app.images.want(
            ImageKind::Poster,
            "live2",
            &["/p/live2.png".to_string()],
            Priority::Visible,
        );
        assert_eq!(app.images.end_frame(true).len(), 2);
        assert_eq!(app.images.in_flight(), 2);
        let old_gen = app.generation.wrapping_sub(1);
        let img = ImageRgba {
            width: 1,
            height: 1,
            pixels: vec![255, 255, 255, 255],
        };
        app.tx
            .send(WorkerMsg::ImageLoaded {
                gen: old_gen,
                key: ImageKey::new(ImageKind::Poster, "old_load"),
                image: img,
            })
            .unwrap();
        app.tx
            .send(WorkerMsg::ImageFailed {
                gen: old_gen,
                key: ImageKey::new(ImageKind::Poster, "old_fail"),
                cache_only: false,
            })
            .unwrap();
        app.process_messages(&ctx);
        assert_eq!(app.images.in_flight(), 0);
        assert_eq!(app.images.len(), 0);
        assert!(app.images.get(ImageKind::Poster, "old_load").is_none());
    }

    #[test]
    fn test_posters_h_arrived_catalog_out_of_view_asks_nothing() {
        let mut app = make_36_catalogs_app(None);
        let ctx = egui::Context::default();
        let size = Vec2::new(1000.0, 700.0);
        send_catalog(
            &mut app,
            &ctx,
            "c0",
            Ok(vec![{
                let mut it = poster_test_item("hero0", "movie", "Hero", "/p/hero.png");
                it.poster = None;
                it
            }]),
        );
        let _ = browse_frame_ends(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
        );
        let far_items: Vec<CatalogItem> = (0..10)
            .map(|i| {
                let id = format!("far{i:02}");
                poster_test_item(
                    &id,
                    "movie",
                    &format!("Lontano {i:02}"),
                    &format!("/p/{id}.png"),
                )
            })
            .collect();
        send_catalog(&mut app, &ctx, "c30", Ok(far_items));
        let _ = browse_frame_ends(&mut app, &ctx, size, vec![]);
        let wanted = wanted_ids(&app);
        assert!(
            wanted.is_empty(),
            "arrival of an off-screen catalog asked posters: {wanted:?}"
        );
    }

    #[test]
    fn fetch_first_image_tries_addresses_in_order_and_stops_at_first_success() {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        let client = AioStreamsClient::new(server.default_config());
        let url = |id: &str| {
            format!(
                "{}/Items/{}/Images/Primary?maxWidth=500&quality=78",
                server.base_url(),
                id
            )
        };
        let bad = url(crate::mock_jellyfin::MOVIE_IMAGES_404);
        let good = url(crate::mock_jellyfin::MOVIE_LOGO_WIDE);
        let never = url(crate::mock_jellyfin::MOVIE_LOGO_TALL);

        server.clear_requests();
        let job = ImageJob {
            key: ImageKey::new(ImageKind::Poster, crate::mock_jellyfin::MOVIE_LOGO_WIDE),
            urls: vec![bad.clone(), good, never],
            priority: Priority::Featured,
        };
        let image = fetch_first_image(&client, &job).expect("second address works");
        assert!(image.width > 0 && image.height > 0);
        assert!(image.width <= 600 && image.height <= 900);

        let records = server.requests();
        assert_eq!(
            records.len(),
            3,
            "one failed attempt then the two hops of the good one"
        );
        assert_eq!(records[0].host, crate::mock_jellyfin::MockHost::Instance);
        assert!(records[0]
            .target
            .contains(crate::mock_jellyfin::MOVIE_IMAGES_404));
        assert_eq!(records[1].host, crate::mock_jellyfin::MockHost::Instance);
        assert!(records[1]
            .target
            .contains(crate::mock_jellyfin::MOVIE_LOGO_WIDE));
        assert_eq!(records[2].host, crate::mock_jellyfin::MockHost::Images);
        assert!(records[0].received_at <= records[1].received_at);
        assert!(
            records
                .iter()
                .all(|req| !req.target.contains(crate::mock_jellyfin::MOVIE_LOGO_TALL)),
            "third address was asked"
        );

        server.clear_requests();
        let bad_job = ImageJob {
            key: ImageKey::new(ImageKind::Poster, "all_bad"),
            urls: vec![bad, url(crate::mock_jellyfin::MOVIE_NO_IMAGES)],
            priority: Priority::Featured,
        };
        assert!(fetch_first_image(&client, &bad_job).is_none());
        let records = server.requests();
        assert_eq!(records.len(), 2);
        assert!(records
            .iter()
            .all(|req| req.host == crate::mock_jellyfin::MockHost::Instance));
    }

    fn test_catalog_ref(media_type: &str, id: &str, name: &str) -> crate::types::CatalogRef {
        crate::types::CatalogRef {
            media_type: media_type.into(),
            id: id.into(),
            name: name.into(),
        }
    }

    fn test_manifest(catalogs: Vec<crate::types::CatalogRef>) -> Manifest {
        Manifest {
            id: "m".into(),
            name: "AIO".into(),
            version: "1.0".into(),
            description: None,
            logo: None,
            types: vec!["movie".into(), "series".into()],
            catalogs,
            search_catalogs: Vec::new(),
        }
    }

    fn scroll_page_until_idle(
        app: &mut StreamFastApp,
        ctx: &egui::Context,
        size: Vec2,
        is_complete: impl Fn(&StreamFastApp) -> bool,
    ) {
        let _ = browse_frame_with_events(
            app,
            ctx,
            size,
            vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
        );
        let deadline = Instant::now() + Duration::from_secs(45);
        let mut steps = 0;
        let mut last = app.catalog_rows.len();
        loop {
            assert!(
                Instant::now() < deadline && steps < 300,
                "did not finish scrolling: rows {}, errors {:?}",
                app.catalog_rows.len(),
                app.catalog_errors.keys().collect::<Vec<_>>()
            );
            let _ = browse_frame_with_events(
                app,
                ctx,
                size,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -300.0),
                    modifiers: egui::Modifiers::NONE,
                }],
            );
            let _ =
                settle_browse(app, ctx, Duration::from_secs(10)).expect("settle after scroll");
            let count = app.catalog_rows.len();
            if is_complete(app) && count == last {
                return;
            }
            last = count;
            steps += 1;
        }
    }

    fn visible_film_pos(out: &egui::FullOutput) -> Option<(String, f32)> {
        let mut texts = visible_texts_with_pos(out);
        texts.retain(|(t, _)| t.starts_with("Film "));
        texts.sort_by(|a, b| {
            a.1.y.partial_cmp(&b.1.y)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        texts.into_iter().next().map(|(t, p)| (t, p.y))
    }

    #[test]
    fn test_a_movie_page_loads_its_catalogs_while_scrolling() {
        let server = MockAioStreamsServer::start().expect("mock server");
        let mut app = mock_server_test_app(&server);
        let ctx = egui::Context::default();
        app.connect(&ctx);
        app.nav = NavFilter::Movies;
        let out = settle_browse(&mut app, &ctx, Duration::from_secs(10)).expect("initial settle");
        let first_film = app
            .page_titles
            .titles(false)
            .first()
            .map(|t| t.name.clone())
            .expect("no films on the page after settle");
        let (_, texts) = collect_output(&out);
        assert!(
            texts.iter().any(|t| t.text == first_film),
            "first film {first_film:?} not painted: {:?}",
            texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
        );
        let catalogs = app.manifest.as_ref().unwrap().catalogs.clone();
        let movie_ids: Vec<String> = catalogs
            .iter()
            .filter(|c| c.media_type.eq_ignore_ascii_case("movie"))
            .map(|c| c.id.clone())
            .collect();
        assert!(movie_ids.len() > FIRST_CATALOGS);
        let size = Vec2::new(1000.0, 700.0);
        scroll_page_until_idle(&mut app, &ctx, size, |a| {
            movie_ids.iter().all(|id| a.catalog_rows.contains_key(id))
        });
        for id in &movie_ids {
            assert!(
                app.catalog_rows.contains_key(id),
                "movie catalog {id} did not load"
            );
        }
        let far_series = catalogs
            .iter()
            .filter(|c| is_series(&c.media_type))
            .last()
            .expect("series catalog");
        assert!(
            !app.catalog_rows.contains_key(&far_series.id)
                && !app.catalog_errors.contains_key(&far_series.id),
            "far series catalog {} was asked",
            far_series.id
        );
        assert!(
            server.max_open_catalog_requests() <= 4,
            "more than 4 open: {}",
            server.max_open_catalog_requests()
        );
    }

    #[test]
    fn test_a_series_page_loads_its_catalogs_while_scrolling() {
        let server = MockAioStreamsServer::start().expect("mock server");
        let mut app = mock_server_test_app(&server);
        let ctx = egui::Context::default();
        app.connect(&ctx);
        app.nav = NavFilter::Series;
        let out = settle_browse(&mut app, &ctx, Duration::from_secs(10)).expect("initial settle");
        let first_series = app
            .page_titles
            .titles(true)
            .first()
            .map(|t| t.name.clone())
            .expect("no series on the page after settle");
        let (_, texts) = collect_output(&out);
        assert!(
            texts.iter().any(|t| t.text == first_series),
            "first series {first_series:?} not painted: {:?}",
            texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
        );
        let catalogs = app.manifest.as_ref().unwrap().catalogs.clone();
        let series_ids: Vec<String> = catalogs
            .iter()
            .filter(|c| is_series(&c.media_type))
            .map(|c| c.id.clone())
            .collect();
        assert!(series_ids.len() > FIRST_CATALOGS);
        let size = Vec2::new(1000.0, 700.0);
        scroll_page_until_idle(&mut app, &ctx, size, |a| {
            series_ids.iter().all(|id| a.catalog_rows.contains_key(id))
        });
        for id in &series_ids {
            assert!(
                app.catalog_rows.contains_key(id),
                "series catalog {id} did not load"
            );
        }
        let far_movie = catalogs
            .iter()
            .filter(|c| c.media_type.eq_ignore_ascii_case("movie"))
            .last()
            .expect("movie catalog");
        assert!(
            !app.catalog_rows.contains_key(&far_movie.id)
                && !app.catalog_errors.contains_key(&far_movie.id),
            "far movie catalog {} was asked",
            far_movie.id
        );
        assert!(
            server.max_open_catalog_requests() <= 4,
            "more than 4 open: {}",
            server.max_open_catalog_requests()
        );
    }

    #[test]
    fn test_b_movie_page_without_scrolling_does_not_ask_the_last_movie_catalog() {
        let server = MockAioStreamsServer::start().expect("mock server");
        let mut app = mock_server_test_app(&server);
        let ctx = egui::Context::default();
        app.connect(&ctx);
        app.nav = NavFilter::Movies;
        assert!(settle_browse(&mut app, &ctx, Duration::from_secs(10)).is_some());
        let catalogs = app.manifest.as_ref().unwrap().catalogs.clone();
        let last_movie = catalogs
            .iter()
            .filter(|c| c.media_type.eq_ignore_ascii_case("movie"))
            .last()
            .expect("movie catalog");
        assert!(!app.catalog_rows.contains_key(&last_movie.id));
        assert!(!app.catalog_errors.contains_key(&last_movie.id));
    }

    #[test]
    fn test_c_movie_page_keeps_arrival_order_and_first_card_position() {
        let mut app = make_catalogs_app();
        app.nav = NavFilter::Movies;
        let ctx = egui::Context::default();
        send_catalog(
            &mut app,
            &ctx,
            "new",
            Ok(vec![
                make_resume_card_item("a", "movie", "Film Alfa"),
                make_resume_card_item("b", "movie", "Film Beta"),
                make_resume_card_item("shared", "movie", "Film Condiviso"),
            ]),
        );
        let before_ids: Vec<String> = app
            .page_titles
            .titles(false)
            .iter()
            .map(|t| t.id.clone())
            .collect();
        assert_eq!(
            before_ids.iter().map(String::as_str).collect::<Vec<_>>(),
            ["a", "b", "shared"]
        );
        let painted_before = browse_painted_texts(&mut app, &ctx, Vec2::new(1000.0, 2000.0));
        let first_before = painted_before
            .iter()
            .find(|t| t.text == "Film Alfa")
            .expect("first card not painted before the second answer");
        let first_before_pos = first_before.rect.min;
        send_catalog(
            &mut app,
            &ctx,
            "movies",
            Ok(vec![
                make_resume_card_item("shared", "movie", "Film Condiviso"),
                make_resume_card_item("c", "movie", "Film Gamma"),
            ]),
        );
        let after_ids: Vec<String> = app
            .page_titles
            .titles(false)
            .iter()
            .map(|t| t.id.clone())
            .collect();
        assert_eq!(
            after_ids.iter().map(String::as_str).collect::<Vec<_>>(),
            ["a", "b", "shared", "c"]
        );
        assert!(after_ids.starts_with(&before_ids));
        assert_eq!(
            after_ids.iter().filter(|id| *id == "shared").count(),
            1,
            "duplicate title kept: {after_ids:?}"
        );
        let painted_after = browse_painted_texts(&mut app, &ctx, Vec2::new(1000.0, 2000.0));
        let first_after = painted_after
            .iter()
            .find(|t| t.text == "Film Alfa")
            .expect("first card not painted after the second answer");
        assert!(
            (first_before_pos - first_after.rect.min).length() <= 1.0,
            "first card moved: before {:?} after {:?}",
            first_before_pos,
            first_after.rect.min
        );
    }

    #[test]
    fn test_d_mixed_catalog_is_asked_on_both_pages() {
        for nav in [NavFilter::Movies, NavFilter::Series] {
            let server = MockAioStreamsServer::start().expect("mock server");
            let mut app = mock_server_test_app(&server);
            app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
            app.manifest_loading = false;
            app.catalog_queue = LoadQueue::new(MAX_OPEN_CATALOGS);
            app.manifest = Some(test_manifest(vec![
                test_catalog_ref("movie", "popular_movies", "Popular Movies"),
                test_catalog_ref("series", "top_series", "Top Series"),
                test_catalog_ref(
                    crate::types::MIXED_MEDIA_TYPE,
                    "mixed_missing",
                    "Misti",
                ),
            ]));
            app.nav = nav;
            let ctx = egui::Context::default();
            assert!(
                settle_browse(&mut app, &ctx, Duration::from_secs(10)).is_some(),
                "settle failed on {nav:?}"
            );
            assert!(
                app.catalog_errors.contains_key("mixed_missing"),
                "mixed catalog not asked on {nav:?}: rows {:?} errors {:?}",
                app.catalog_rows.keys().collect::<Vec<_>>(),
                app.catalog_errors.keys().collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn test_d_mixed_catalog_titles_split_between_the_two_pages() {
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.active_profile_id = Some("p1".into());
        app.manifest_loading = false;
        app.catalog_queue = LoadQueue::new(MAX_OPEN_CATALOGS);
        app.manifest = Some(test_manifest(vec![test_catalog_ref(
            crate::types::MIXED_MEDIA_TYPE,
            "mixed",
            "Misti",
        )]));
        let ctx = egui::Context::default();
        send_catalog(
            &mut app,
            &ctx,
            "mixed",
            Ok(vec![
                make_resume_card_item("fm", "movie", "Film Misto"),
                make_resume_card_item("sm", "series", "Serie Mista"),
            ]),
        );
        let film_ids: Vec<&str> = app
            .page_titles
            .titles(false)
            .iter()
            .map(|t| t.id.as_str())
            .collect();
        let series_ids: Vec<&str> = app
            .page_titles
            .titles(true)
            .iter()
            .map(|t| t.id.as_str())
            .collect();
        assert_eq!(film_ids, ["fm"]);
        assert_eq!(series_ids, ["sm"]);
        app.nav = NavFilter::Movies;
        let movie_texts: Vec<String> = browse_painted_texts(&mut app, &ctx, Vec2::new(1000.0, 2000.0))
            .into_iter()
            .map(|t| t.text)
            .collect();
        assert!(movie_texts.iter().any(|t| t == "Film Misto"));
        assert!(!movie_texts.iter().any(|t| t == "Serie Mista"));
        app.nav = NavFilter::Series;
        let series_texts: Vec<String> = browse_painted_texts(&mut app, &ctx, Vec2::new(1000.0, 2000.0))
            .into_iter()
            .map(|t| t.text)
            .collect();
        assert!(series_texts.iter().any(|t| t == "Serie Mista"));
        assert!(!series_texts.iter().any(|t| t == "Film Misto"));
    }

    #[test]
    fn test_e_loading_more_indicator_shows_at_the_end_while_catalogs_are_unanswered() {
        let mut app = make_catalogs_app();
        app.nav = NavFilter::Movies;
        let ctx = egui::Context::default();
        let size = Vec2::new(1000.0, 700.0);
        let films: Vec<CatalogItem> = (0..4)
            .map(|i| make_resume_card_item(&format!("m{i}"), "movie", &format!("Film {i}")))
            .collect();
        send_catalog(&mut app, &ctx, "movies", Ok(films));
        let painted = browse_painted_texts(&mut app, &ctx, size);
        let indicator = painted
            .iter()
            .find(|t| t.text == "Caricamento altri titoli...")
            .expect("loading-more indicator missing while new is unanswered");
        let last_title = painted
            .iter()
            .find(|t| t.text == "Film 3")
            .expect("last film title missing");
        assert!(
            indicator.rect.top() > last_title.rect.top(),
            "indicator not below the grid: indicator {:?}, title {:?}",
            indicator.rect,
            last_title.rect
        );
        send_catalog(&mut app, &ctx, "new", Ok(vec![]));
        let texts: Vec<String> = browse_painted_texts(&mut app, &ctx, size)
            .into_iter()
            .map(|t| t.text)
            .collect();
        assert!(
            !texts.iter().any(|t| t == "Caricamento altri titoli..."),
            "loading-more indicator did not disappear: {texts:?}"
        );
    }

    #[test]
    fn test_e_loading_more_indicator_is_not_painted_when_the_end_is_far() {
        let mut app = make_catalogs_app();
        app.nav = NavFilter::Movies;
        let ctx = egui::Context::default();
        let size = Vec2::new(1000.0, 700.0);
        let films: Vec<CatalogItem> = (0..60)
            .map(|i| make_resume_card_item(&format!("m{i:02}"), "movie", &format!("Film {i:02}")))
            .collect();
        send_catalog(&mut app, &ctx, "movies", Ok(films));
        let texts: Vec<String> = browse_painted_texts(&mut app, &ctx, size)
            .into_iter()
            .map(|t| t.text)
            .collect();
        assert!(
            !texts.iter().any(|t| t == "Caricamento altri titoli..."),
            "indicator painted while the end is far: {texts:?}"
        );
    }

    #[test]
    fn test_f_empty_text_waits_for_every_page_catalog() {
        let ctx = egui::Context::default();
        let mut app = make_catalogs_app();
        app.nav = NavFilter::Movies;
        send_catalog(&mut app, &ctx, "movies", Ok(vec![]));
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            texts.iter().any(|t| t == "Caricamento cataloghi..."),
            "spinner missing: {texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t.contains("Nessun film disponibile")),
            "empty text drawn while new is unanswered: {texts:?}"
        );
        send_catalog(&mut app, &ctx, "new", Ok(vec![]));
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            texts
                .iter()
                .any(|t| t == "Nessun film disponibile nei cataloghi caricati."),
            "empty text missing: {texts:?}"
        );

        let mut app = make_catalogs_app();
        app.nav = NavFilter::Movies;
        let r1 = "Il server non risponde.";
        send_catalog(&mut app, &ctx, "movies", Err(r1.into()));
        send_catalog(&mut app, &ctx, "new", Ok(vec![]));
        let texts = browse_texts(&mut app, &ctx);
        assert!(
            texts.iter().any(|t| {
                t == "Impossibile caricare il catalogo \"Film popolari\". Il server non risponde."
            }),
            "error missing: {texts:?}"
        );
        assert!(
            !texts.iter().any(|t| t.contains("Nessun film disponibile")),
            "empty text drawn next to the error: {texts:?}"
        );
    }

    #[test]
    fn test_g_error_above_grid_keeps_a_scrolled_title_in_place() {
        let mut app = make_catalogs_app();
        app.nav = NavFilter::Movies;
        let ctx = egui::Context::default();
        let size = Vec2::new(1000.0, 700.0);
        let films: Vec<CatalogItem> = (0..60)
            .map(|i| make_resume_card_item(&format!("m{i:02}"), "movie", &format!("Film {i:02}")))
            .collect();
        send_catalog(&mut app, &ctx, "movies", Ok(films));
        let _ = browse_frame_with_events(&mut app, &ctx, size, vec![]);
        let _ = browse_frame_with_events(&mut app, &ctx, size, vec![]);
        assert_eq!(
            app.page_errors_h
                .get(&NavFilter::Movies)
                .copied()
                .unwrap_or(0.0),
            0.0
        );
        let _ = browse_frame_with_events(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
        );
        let _ = browse_frame_with_events(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -1500.0),
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let mut before = None;
        let mut last_pos = None;
        for _ in 0..20 {
            let out = browse_frame_with_events(&mut app, &ctx, size, vec![]);
            let pos = visible_film_pos(&out);
            if pos.is_some() && pos == last_pos {
                before = pos;
                break;
            }
            last_pos = pos;
        }
        let (title, y_before) = before.expect("no stable visible film after scrolling");
        send_catalog(&mut app, &ctx, "new", Err("Il server non risponde.".into()));
        let _ = browse_frame_with_events(&mut app, &ctx, size, vec![]);
        let out = browse_frame_with_events(&mut app, &ctx, size, vec![]);
        let texts = visible_texts_with_pos(&out);
        let y_after = texts
            .iter()
            .find(|(t, _)| t == &title)
            .unwrap_or_else(|| panic!("title {title:?} not visible after error: {texts:?}"))
            .1
            .y;
        assert!(
            (y_after - y_before).abs() <= 1.0,
            "title {title:?} moved: before {y_before}, after {y_after}"
        );
    }

    #[test]
    fn test_g_error_at_the_top_is_painted_above_the_first_title() {
        let mut app = make_catalogs_app();
        app.nav = NavFilter::Movies;
        let ctx = egui::Context::default();
        let size = Vec2::new(1000.0, 700.0);
        let films: Vec<CatalogItem> = (0..30)
            .map(|i| make_resume_card_item(&format!("m{i:02}"), "movie", &format!("Film {i:02}")))
            .collect();
        send_catalog(&mut app, &ctx, "movies", Ok(films));
        let _ = browse_frame_with_events(&mut app, &ctx, size, vec![]);
        let _ = browse_frame_with_events(&mut app, &ctx, size, vec![]);
        send_catalog(&mut app, &ctx, "new", Err("Il server non risponde.".into()));
        let _ = browse_frame_with_events(&mut app, &ctx, size, vec![]);
        let out = browse_frame_with_events(&mut app, &ctx, size, vec![]);
        let texts = visible_texts_with_pos(&out);
        let error = "Impossibile caricare il catalogo \"Film nuovi\". Il server non risponde.";
        let error_pos = texts
            .iter()
            .find(|(t, _)| t == error)
            .unwrap_or_else(|| panic!("error not painted: {texts:?}"))
            .1;
        let first_pos = texts
            .iter()
            .find(|(t, _)| t == "Film 00")
            .unwrap_or_else(|| panic!("first title not painted: {texts:?}"))
            .1;
        assert!(
            error_pos.y < first_pos.y,
            "error not above first title: error {error_pos:?}, title {first_pos:?}"
        );
    }

    #[test]
    fn test_h_duplicate_only_catalog_does_not_stop_the_next_request() {
        let server = MockAioStreamsServer::start().expect("mock server");
        let mut app = mock_server_test_app(&server);
        app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
        app.manifest_loading = false;
        app.catalog_queue = LoadQueue::new(MAX_OPEN_CATALOGS);
        for i in 0..MAX_OPEN_CATALOGS {
            let id = format!("dummy{i}");
            app.catalog_queue.request(id);
            app.catalog_queue.next();
        }
        app.manifest = Some(test_manifest(vec![
            test_catalog_ref("movie", "movies", "Film popolari"),
            test_catalog_ref("movie", "a", "A"),
            test_catalog_ref("movie", "b", "B"),
            test_catalog_ref("movie", "c", "C"),
            test_catalog_ref("movie", "dup", "Duplicati"),
            test_catalog_ref("movie", "mock_azione", "Azione"),
        ]));
        app.nav = NavFilter::Movies;
        let ctx = egui::Context::default();
        let size = Vec2::new(1000.0, 700.0);
        send_catalog(
            &mut app,
            &ctx,
            "movies",
            Ok(vec![make_resume_card_item("film", "movie", "Film Base")]),
        );
        let _ = browse_frame_with_events(&mut app, &ctx, size, vec![]);
        for id in ["a", "b", "c"] {
            send_catalog(&mut app, &ctx, id, Ok(vec![]));
        }
        send_catalog(
            &mut app,
            &ctx,
            "dup",
            Ok(vec![make_resume_card_item("film", "movie", "Film Base")]),
        );
        assert_eq!(app.page_titles.titles(false).len(), 1);
        let out = browse_frame_with_events(&mut app, &ctx, size, vec![]);
        let (_, texts) = collect_output(&out);
        assert!(
            texts
                .iter()
                .any(|t| t.text == "Caricamento altri titoli..."),
            "loading stopped after a duplicate-only catalog: {:?}",
            texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
        );
        app.catalog_queue.finish(&"dummy0".to_string());
        let _ = browse_frame_with_events(&mut app, &ctx, size, vec![]);
        assert!(
            pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
                a.catalog_rows.contains_key("mock_azione")
            }),
            "next catalog was not asked after the duplicate-only one"
        );
    }

    #[test]
    fn test_reports_a_playing_started_then_progress_every_10s() {
        let dir = watch_temp_dir("rep_a");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_ra".into(),
            "Film Report A".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, _status, _store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Report A");
        app.start_screen = None;
        let base = Instant::now();
        let st = playing_at(10.0);
        app.send_server_report(&st, base, &ctx);
        let reqs = wait_sessions(&srv, 1, Duration::from_secs(5));
        assert_eq!(reqs[0].route, "/jellyfin/Sessions/Playing");
        assert_eq!(reqs[0].item_id, "m_ra");
        assert_eq!(reqs[0].ticks, 100_000_000);
        assert_eq!(reqs[0].is_paused, Some(false));
        finish_report_lane(&mut app, &st, base, &ctx);

        let st9 = playing_at(19.0);
        app.send_server_report(&st9, base + Duration::from_secs(9), &ctx);
        assert!(app.report_lane.is_none(), "nothing sent at +9 s");
        assert_eq!(srv.session_log().len(), 1);

        let st10 = playing_at(20.0);
        app.send_server_report(&st10, base + Duration::from_secs(10), &ctx);
        let reqs = wait_sessions(&srv, 2, Duration::from_secs(5));
        assert_eq!(reqs[1].route, "/jellyfin/Sessions/Playing/Progress");
        assert_eq!(reqs[1].ticks, 200_000_000);
        assert_eq!(reqs[1].is_paused, Some(false));
        finish_report_lane(&mut app, &st10, base + Duration::from_secs(10), &ctx);

        let st19 = playing_at(29.0);
        app.send_server_report(&st19, base + Duration::from_secs(19), &ctx);
        assert!(app.report_lane.is_none(), "nothing sent at +19 s");
        assert_eq!(srv.session_log().len(), 2);

        let st20 = playing_at(30.0);
        app.send_server_report(&st20, base + Duration::from_secs(20), &ctx);
        let reqs = wait_sessions(&srv, 3, Duration::from_secs(5));
        assert_eq!(reqs[2].route, "/jellyfin/Sessions/Playing/Progress");
        assert_eq!(reqs[2].ticks, 300_000_000);
        finish_report_lane(&mut app, &st20, base + Duration::from_secs(20), &ctx);
        let _ = std::fs::remove_dir_all(&dir);

        // Through poll_player: one call sends Playing.
        let dir2 = watch_temp_dir("rep_a_poll");
        let srv2 = MockJfPlaybackServer::start(vec![(
            "m_ra2".into(),
            "Film Report Poll".into(),
            "Movie".into(),
        )]);
        let (mut app2, _log2, status2, _store2, ctx2) =
            start_jf_playback_with_watch(&srv2, &dir2, "Film Report Poll");
        app2.start_screen = None;
        *status2.lock().unwrap() = playing_at(10.0);
        let _ = app2.poll_player(&ctx2);
        assert!(app2.report_lane.is_some(), "poll_player launched a report");
        let reqs = wait_sessions(&srv2, 1, Duration::from_secs(5));
        assert_eq!(reqs.len(), 1);
        assert_eq!(reqs[0].route, "/jellyfin/Sessions/Playing");
        assert_eq!(reqs[0].ticks, 100_000_000);
        wait_no_new_sessions(&srv2, 1, Duration::from_millis(50));
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn test_reports_b_pause_and_resume() {
        let dir = watch_temp_dir("rep_b");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_rb".into(),
            "Film Report B".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, _status, _store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Report B");
        app.start_screen = None;
        let base = Instant::now();
        let st = playing_at(10.0);
        app.send_server_report(&st, base, &ctx);
        wait_sessions(&srv, 1, Duration::from_secs(5));
        finish_report_lane(&mut app, &st, base, &ctx);

        let pause_t = base + Duration::from_secs(1);
        let paused = paused_at(15.0);
        app.send_server_report(&paused, pause_t, &ctx);
        let reqs = wait_sessions(&srv, 2, Duration::from_secs(5));
        assert_eq!(reqs[1].route, "/jellyfin/Sessions/Playing/Progress");
        assert_eq!(reqs[1].ticks, 150_000_000);
        assert_eq!(reqs[1].is_paused, Some(true));
        finish_report_lane(&mut app, &paused, pause_t, &ctx);

        let paused60 = paused_at(15.0);
        app.send_server_report(&paused60, base + Duration::from_secs(60), &ctx);
        assert!(app.report_lane.is_none(), "nothing sent while paused");
        assert_eq!(srv.session_log().len(), 2);

        let resume_t = base + Duration::from_secs(61);
        let playing = playing_at(15.0);
        app.send_server_report(&playing, resume_t, &ctx);
        let reqs = wait_sessions(&srv, 3, Duration::from_secs(5));
        assert_eq!(reqs[2].route, "/jellyfin/Sessions/Playing/Progress");
        assert_eq!(reqs[2].ticks, 150_000_000);
        assert_eq!(reqs[2].is_paused, Some(false));
        finish_report_lane(&mut app, &playing, resume_t, &ctx);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_reports_c_held_server_one_request_and_no_burst() {
        let dir = watch_temp_dir("rep_c");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_rc".into(),
            "Film Report C".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, status, _store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Report C");
        app.start_screen = None;
        let base = Instant::now();
        srv.set_hold_progress(true);
        let st = playing_at(10.0);
        app.send_server_report(&st, base, &ctx);
        wait_sessions(&srv, 1, Duration::from_secs(5));
        wait_open_sessions(&srv, 1, Duration::from_secs(5));

        let error_before = app.player_error.clone();
        let notice_before = app.notice.clone();
        let status_text_before = app.status_text.clone();
        for secs in 1..=300u64 {
            let st = if (30..60).contains(&secs) {
                paused_at(40.0)
            } else if secs < 30 {
                playing_at(10.0 + secs as f64)
            } else {
                playing_at(40.0 + (secs - 60) as f64)
            };
            app.send_server_report(&st, base + Duration::from_secs(secs), &ctx);
            assert!(app.report_lane.is_some(), "lane still open at {secs} s");
            assert_eq!(srv.session_log().len(), 1, "one request in the log");
        }
        assert_eq!(srv.max_open_sessions(), 1);
        assert_eq!(srv.open_sessions(), 1);
        assert_eq!(status.lock().unwrap().state, PlaybackState::Playing);
        assert_eq!(app.view, View::Player);
        assert_eq!(app.player_error, error_before);
        assert_eq!(app.notice, notice_before);
        assert_eq!(app.status_text, status_text_before);

        srv.set_hold_progress(false);
        let next_t = base + Duration::from_secs(301);
        let next_status = playing_at(281.0);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            app.send_server_report(&next_status, next_t, &ctx);
            if srv.session_log().len() >= 2 {
                break;
            }
            assert!(Instant::now() < deadline, "released report did not continue");
            thread::sleep(Duration::from_millis(10));
        }
        let reqs = wait_sessions(&srv, 2, Duration::from_secs(5));
        assert_eq!(reqs.len(), 2, "exactly one new report after release");
        assert_eq!(reqs[1].route, "/jellyfin/Sessions/Playing/Progress");
        assert_eq!(reqs[1].ticks, 2_810_000_000);
        assert_eq!(reqs[1].is_paused, Some(false));
        assert_eq!(srv.max_open_sessions(), 1);
        wait_no_new_sessions(&srv, 2, Duration::from_millis(80));
        assert_eq!(app.player_error, error_before);
        assert_eq!(app.notice, notice_before);
        assert_eq!(app.status_text, status_text_before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_reports_d_escape_and_on_exit_wait_for_held_progress() {
        // Escape while a Progress is held.
        let dir = watch_temp_dir("rep_d_escape");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_rd".into(),
            "Film Report D".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, _status, _store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Report D");
        app.start_screen = None;
        let base = Instant::now();
        let st0 = playing_at(10.0);
        app.send_server_report(&st0, base, &ctx);
        wait_sessions(&srv, 1, Duration::from_secs(5));
        finish_report_lane(&mut app, &st0, base, &ctx);

        srv.set_hold_progress(true);
        let st10 = playing_at(20.0);
        app.send_server_report(&st10, base + Duration::from_secs(10), &ctx);
        wait_sessions(&srv, 2, Duration::from_secs(5));
        wait_open_sessions(&srv, 1, Duration::from_secs(5));

        let closing = playing_at(25.0);
        press_escape_in_player(&mut app, &ctx, &closing);
        assert_eq!(app.view, View::Browse);
        wait_no_new_sessions(&srv, 2, Duration::from_millis(150));

        srv.set_hold_progress(false);
        let reqs = wait_sessions(&srv, 3, Duration::from_secs(5));
        assert_eq!(reqs.len(), 3);
        assert_eq!(reqs[2].route, "/jellyfin/Sessions/Playing/Stopped");
        assert_eq!(reqs[2].ticks, 250_000_000);
        assert_eq!(reqs[2].is_paused, None);
        let rx = app.stop_reports.pop().expect("stop report queued");
        rx.recv_timeout(Duration::from_secs(5))
            .expect("stop report finished");
        wait_no_new_sessions(&srv, 3, Duration::from_millis(50));
        assert_eq!(srv.max_open_sessions(), 1);
        let _ = app.poll_player(&ctx);
        let _ = app.poll_player(&ctx);
        assert_eq!(srv.session_log().len(), 3, "later polls add nothing");
        assert!(app.report_lane.is_none());
        let _ = std::fs::remove_dir_all(&dir);

        // on_exit waits for the held Progress, released from another thread.
        let dir2 = watch_temp_dir("rep_d_exit");
        let srv2 = MockJfPlaybackServer::start(vec![(
            "m_rd2".into(),
            "Film Report D Exit".into(),
            "Movie".into(),
        )]);
        let (mut app2, _log2, status2, _store2, ctx2) =
            start_jf_playback_with_watch(&srv2, &dir2, "Film Report D Exit");
        app2.start_screen = None;
        let base2 = Instant::now();
        let st0 = playing_at(10.0);
        app2.send_server_report(&st0, base2, &ctx2);
        wait_sessions(&srv2, 1, Duration::from_secs(5));
        finish_report_lane(&mut app2, &st0, base2, &ctx2);

        srv2.set_hold_progress(true);
        let st10 = playing_at(20.0);
        app2.send_server_report(&st10, base2 + Duration::from_secs(10), &ctx2);
        wait_sessions(&srv2, 2, Duration::from_secs(5));
        wait_open_sessions(&srv2, 1, Duration::from_secs(5));
        *status2.lock().unwrap() = playing_at(25.0);
        let hold = Arc::clone(&srv2.hold_progress);
        let releaser = thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            hold.store(false, std::sync::atomic::Ordering::Relaxed);
        });
        <StreamFastApp as eframe::App>::on_exit(&mut app2, None);
        releaser.join().unwrap();
        let reqs = srv2.session_log();
        assert_eq!(reqs.len(), 3);
        assert_eq!(reqs[2].route, "/jellyfin/Sessions/Playing/Stopped");
        assert_eq!(reqs[2].ticks, 250_000_000);
        wait_no_new_sessions(&srv2, 3, Duration::from_millis(50));
        assert_eq!(srv2.max_open_sessions(), 1);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn test_reports_e_reopen_waits_for_pending_stopped() {
        let dir = watch_temp_dir("rep_e");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_re".into(),
            "Film Report E".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, _status, _store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Report E");
        app.start_screen = None;
        let base = Instant::now();
        let st0 = playing_at(10.0);
        app.send_server_report(&st0, base, &ctx);
        wait_sessions(&srv, 1, Duration::from_secs(5));
        finish_report_lane(&mut app, &st0, base, &ctx);

        srv.set_hold_progress(true);
        let st10 = playing_at(20.0);
        app.send_server_report(&st10, base + Duration::from_secs(10), &ctx);
        wait_sessions(&srv, 2, Duration::from_secs(5));
        wait_open_sessions(&srv, 1, Duration::from_secs(5));

        press_escape_in_player(&mut app, &ctx, &playing_at(25.0));
        wait_no_new_sessions(&srv, 2, Duration::from_millis(100));

        click_card_and_wait_player(&mut app, &ctx, "Film Report E");
        app.start_screen = None;
        app.pending_start_secs = None;
        assert_eq!(app.active_playback_item_id.as_deref(), Some("m_re"));
        assert!(app.play_reports.is_some());
        let st30 = playing_at(30.0);
        app.send_server_report(&st30, base + Duration::from_secs(11), &ctx);
        assert!(app.report_lane.is_some(), "Playing waits behind Stopped");
        assert_eq!(srv.session_log().len(), 2, "no Playing while Stopped waits");

        srv.set_hold_progress(false);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            app.send_server_report(&st30, base + Duration::from_secs(11), &ctx);
            if srv.session_log().len() >= 4 {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "Stopped and the next Playing did not leave"
            );
            thread::sleep(Duration::from_millis(10));
        }
        let reqs = wait_sessions(&srv, 4, Duration::from_secs(5));
        assert_eq!(
            reqs.iter()
                .map(|e| e.route.as_str())
                .collect::<Vec<_>>(),
            vec![
                "/jellyfin/Sessions/Playing",
                "/jellyfin/Sessions/Playing/Progress",
                "/jellyfin/Sessions/Playing/Stopped",
                "/jellyfin/Sessions/Playing",
            ]
        );
        assert_eq!(reqs[2].ticks, 250_000_000);
        assert_eq!(reqs[3].ticks, 300_000_000);
        assert_eq!(reqs[3].item_id, "m_re");
        assert_eq!(srv.max_open_sessions(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_reports_f_refused_and_server_off_retry_every_10s() {
        // 500 on the two report routes.
        let dir = watch_temp_dir("rep_f_refused");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_rf".into(),
            "Film Report F".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, status, _store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Report F");
        app.start_screen = None;
        let base = Instant::now();
        srv.set_fail_progress(true);
        let error_before = app.player_error.clone();
        let notice_before = app.notice.clone();
        let status_text_before = app.status_text.clone();

        let st = playing_at(10.0);
        app.send_server_report(&st, base, &ctx);
        wait_sessions(&srv, 1, Duration::from_secs(5));
        finish_report_lane(&mut app, &st, base, &ctx);

        let st9 = playing_at(19.0);
        app.send_server_report(&st9, base + Duration::from_secs(9), &ctx);
        assert!(app.report_lane.is_none(), "refused Started retries only after 10 s");
        assert_eq!(srv.session_log().len(), 1);

        let st10 = playing_at(20.0);
        app.send_server_report(&st10, base + Duration::from_secs(10), &ctx);
        let reqs = wait_sessions(&srv, 2, Duration::from_secs(5));
        assert_eq!(reqs[1].route, "/jellyfin/Sessions/Playing");
        assert_eq!(reqs[1].ticks, 200_000_000);
        finish_report_lane(&mut app, &st10, base + Duration::from_secs(10), &ctx);

        assert_eq!(status.lock().unwrap().state, PlaybackState::Playing);
        assert_eq!(app.view, View::Player);
        assert_eq!(app.player_error, error_before);
        assert_eq!(app.notice, notice_before);
        assert_eq!(app.status_text, status_text_before);

        srv.set_fail_progress(false);
        let st19 = playing_at(29.0);
        app.send_server_report(&st19, base + Duration::from_secs(19), &ctx);
        assert!(app.report_lane.is_none());
        assert_eq!(srv.session_log().len(), 2);

        let st20 = playing_at(30.0);
        app.send_server_report(&st20, base + Duration::from_secs(20), &ctx);
        let reqs = wait_sessions(&srv, 3, Duration::from_secs(5));
        assert_eq!(reqs[2].route, "/jellyfin/Sessions/Playing");
        assert_eq!(reqs[2].ticks, 300_000_000);
        finish_report_lane(&mut app, &st20, base + Duration::from_secs(20), &ctx);

        let st30 = playing_at(40.0);
        app.send_server_report(&st30, base + Duration::from_secs(30), &ctx);
        let reqs = wait_sessions(&srv, 4, Duration::from_secs(5));
        assert_eq!(reqs[3].route, "/jellyfin/Sessions/Playing/Progress");
        assert_eq!(reqs[3].ticks, 400_000_000);
        assert!(
            reqs[..3]
                .iter()
                .all(|e| e.route == "/jellyfin/Sessions/Playing"),
            "no Progress before an accepted Playing"
        );
        finish_report_lane(&mut app, &st30, base + Duration::from_secs(30), &ctx);
        let _ = std::fs::remove_dir_all(&dir);

        // Listener closed, then a server accepts later.
        let dir2 = watch_temp_dir("rep_f_off");
        let srv_setup = MockJfPlaybackServer::start(vec![(
            "m_rf2".into(),
            "Film Report Off".into(),
            "Movie".into(),
        )]);
        let (mut app2, _log2, _status2, _store2, ctx2) =
            start_jf_playback_with_watch(&srv_setup, &dir2, "Film Report Off");
        drop(srv_setup);
        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let closed_addr = probe.local_addr().unwrap();
        drop(probe);
        app2.base_url = format!("http://{closed_addr}/jellyfin");
        app2.client = Some(Arc::new(AioStreamsClient::new(app2.current_config())));
        assert!(app2.client.as_ref().unwrap().is_jellyfin());
        app2.start_screen = None;
        let base2 = Instant::now();
        let error_before2 = app2.player_error.clone();
        let notice_before2 = app2.notice.clone();
        let status_text_before2 = app2.status_text.clone();

        let st = playing_at(10.0);
        app2.send_server_report(&st, base2, &ctx2);
        assert!(app2.report_lane.is_some(), "Started attempted");
        finish_report_lane(&mut app2, &st, base2, &ctx2);
        assert!(app2.report_lane.is_none());

        let st9 = playing_at(19.0);
        app2.send_server_report(&st9, base2 + Duration::from_secs(9), &ctx2);
        assert!(app2.report_lane.is_none(), "one retry per 10 s");
        let st10 = playing_at(20.0);
        app2.send_server_report(&st10, base2 + Duration::from_secs(10), &ctx2);
        assert!(app2.report_lane.is_some(), "retry at +10 s");
        finish_report_lane(&mut app2, &st10, base2 + Duration::from_secs(10), &ctx2);
        let st19 = playing_at(29.0);
        app2.send_server_report(&st19, base2 + Duration::from_secs(19), &ctx2);
        assert!(app2.report_lane.is_none(), "one retry per 10 s");
        assert_eq!(app2.player_error, error_before2);
        assert_eq!(app2.notice, notice_before2);
        assert_eq!(app2.status_text, status_text_before2);

        let srv_late = MockJfPlaybackServer::start_on(
            closed_addr,
            vec![("m_rf2".into(), "Film Report Off".into(), "Movie".into())],
        );
        let st20 = playing_at(30.0);
        app2.send_server_report(&st20, base2 + Duration::from_secs(20), &ctx2);
        let reqs = wait_sessions(&srv_late, 1, Duration::from_secs(5));
        assert_eq!(reqs[0].route, "/jellyfin/Sessions/Playing");
        assert_eq!(reqs[0].ticks, 300_000_000);
        finish_report_lane(&mut app2, &st20, base2 + Duration::from_secs(20), &ctx2);

        let st30 = playing_at(40.0);
        app2.send_server_report(&st30, base2 + Duration::from_secs(30), &ctx2);
        let reqs = wait_sessions(&srv_late, 2, Duration::from_secs(5));
        assert_eq!(reqs[0].route, "/jellyfin/Sessions/Playing");
        assert_eq!(reqs[1].route, "/jellyfin/Sessions/Playing/Progress");
        assert_eq!(reqs[1].ticks, 400_000_000);
        finish_report_lane(&mut app2, &st30, base2 + Duration::from_secs(30), &ctx2);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn test_reports_g_confirmation_updates_server_secs_only_when_accepted() {
        let dir = watch_temp_dir("rep_g");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_rg".into(),
            "Film Report G".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, _status, store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Report G");
        app.start_screen = None;
        app.watch_tracker = Some(aged_tracker());
        app.save_watch_point(&playing_at(100.0));
        flush_watch(&store);
        let value = watch_file(&dir).expect("watch file saved");
        assert_eq!(value["u1"]["m_rg"]["position_secs"].as_f64(), Some(100.0));
        assert!(value["u1"]["m_rg"]["server_secs"].is_null());

        let base = Instant::now();
        let st = playing_at(150.0);
        app.send_server_report(&st, base, &ctx);
        wait_sessions(&srv, 1, Duration::from_secs(5));
        finish_report_lane(&mut app, &st, base, &ctx);
        flush_watch(&store);
        let value = watch_file(&dir).unwrap();
        assert_eq!(
            value["u1"]["m_rg"]["position_secs"].as_f64(),
            Some(100.0),
            "saved position left unchanged"
        );
        assert_eq!(value["u1"]["m_rg"]["server_secs"].as_f64(), Some(150.0));

        let st10 = playing_at(160.0);
        app.send_server_report(&st10, base + Duration::from_secs(10), &ctx);
        wait_sessions(&srv, 2, Duration::from_secs(5));
        finish_report_lane(&mut app, &st10, base + Duration::from_secs(10), &ctx);
        flush_watch(&store);
        let value = watch_file(&dir).unwrap();
        assert_eq!(value["u1"]["m_rg"]["position_secs"].as_f64(), Some(100.0));
        assert_eq!(value["u1"]["m_rg"]["server_secs"].as_f64(), Some(160.0));

        srv.set_fail_progress(true);
        let st20 = playing_at(170.0);
        app.send_server_report(&st20, base + Duration::from_secs(20), &ctx);
        wait_sessions(&srv, 3, Duration::from_secs(5));
        finish_report_lane(&mut app, &st20, base + Duration::from_secs(20), &ctx);
        flush_watch(&store);
        let value = watch_file(&dir).unwrap();
        assert_eq!(value["u1"]["m_rg"]["position_secs"].as_f64(), Some(100.0));
        assert_eq!(
            value["u1"]["m_rg"]["server_secs"].as_f64(),
            Some(160.0),
            "refused report keeps the old server_secs"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_reports_h_short_view_sends_only_playing_and_stopped() {
        let dir = watch_temp_dir("rep_h");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_rh".into(),
            "Film Report H".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, _status, _store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Report H");
        app.start_screen = None;
        let base = Instant::now();
        let st = playing_at(10.0);
        app.send_server_report(&st, base, &ctx);
        wait_sessions(&srv, 1, Duration::from_secs(5));
        finish_report_lane(&mut app, &st, base, &ctx);

        press_escape_in_player(&mut app, &ctx, &playing_at(15.0));
        let reqs = wait_sessions(&srv, 2, Duration::from_secs(5));
        assert_eq!(reqs.len(), 2);
        assert_eq!(reqs[0].route, "/jellyfin/Sessions/Playing");
        assert_eq!(reqs[1].route, "/jellyfin/Sessions/Playing/Stopped");
        assert_eq!(reqs[1].ticks, 150_000_000);
        assert!(reqs
            .iter()
            .all(|e| e.route != "/jellyfin/Sessions/Playing/Progress"));
        let rx = app.stop_reports.pop().expect("stop report queued");
        rx.recv_timeout(Duration::from_secs(5))
            .expect("stop report finished");
        wait_no_new_sessions(&srv, 2, Duration::from_millis(50));
        assert_eq!(srv.max_open_sessions(), 1);
        assert_eq!(srv.position_ticks("m_rh"), Some(150_000_000));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_reports_i_non_jellyfin_sends_nothing() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let log = MockLog::default();
        let status = Arc::new(Mutex::new(playing_at(10.0)));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.active_profile_id = Some("u1".into());
        app.base_url = format!("http://{addr}/stremio");
        app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
        assert!(!app.client.as_ref().unwrap().is_jellyfin());
        app.versions_item_id = Some("m_ri".into());
        let stream = sample_stream("AIO", "Film Report I");
        app.open_and_play(&stream, Some(0));
        app.start_screen = None;
        let ctx = egui::Context::default();
        let base = Instant::now();
        for (secs, st) in [
            (0u64, playing_at(10.0)),
            (1, paused_at(10.0)),
            (60, playing_at(10.0)),
        ] {
            app.send_server_report(&st, base + Duration::from_secs(secs), &ctx);
            assert!(app.report_lane.is_none());
        }
        let deadline = Instant::now() + Duration::from_millis(150);
        loop {
            match listener.accept() {
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Ok(_) => panic!("unexpected connection to non-Jellyfin listener"),
                Err(e) => panic!("listener error: {e}"),
            }
            if Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn test_reports_j_awaited_start_point_1200_and_suppression() {
        let dir = watch_temp_dir("rep_j");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_rj".into(),
            "Film Report J".into(),
            "Movie".into(),
        )]);
        srv.set_position_secs("m_rj", 1200.0);
        let (mut app, log, status, _store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Report J");
        assert_eq!(app.pending_start_secs, Some(1200.0));
        assert!(app.start_screen.is_some());
        let base = Instant::now();

        // pending_start_secs Some: nothing leaves even with the start screen hidden.
        app.start_screen = None;
        app.send_server_report(&playing_at(0.04), base, &ctx);
        assert!(app.report_lane.is_none());
        assert!(srv.session_log().is_empty());

        // Start seek sent, start screen still shown: the seek happens, nothing leaves.
        app.start_screen = Some(StartScreen::new("m_rj".into(), "Film Report J".into()));
        *log.seek_keeps_position.lock().unwrap() = true;
        *status.lock().unwrap() = playing_at(0.04);
        let _ = app.poll_player(&ctx);
        assert_eq!(*log.seeks.lock().unwrap(), vec![1200.0], "start seek sent");
        assert_eq!(app.pending_start_secs, None);
        assert!(app.report_lane.is_none());
        assert!(srv.session_log().is_empty());

        app.start_screen = None;
        let st = playing_at(0.04);
        app.send_server_report(&st, base + Duration::from_secs(5), &ctx);
        let reqs = wait_sessions(&srv, 1, Duration::from_secs(5));
        assert_eq!(reqs[0].route, "/jellyfin/Sessions/Playing");
        assert_eq!(
            reqs[0].ticks, 12_000_000_000,
            "the awaited 1200 leaves, not 0.04"
        );
        finish_report_lane(&mut app, &st, base + Duration::from_secs(5), &ctx);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_reports_k_version_switch_keeps_session_and_new_title_starts_one() {
        let dir = watch_temp_dir("rep_k");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_rk".into(),
            "Film Report K".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, _status, _store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Report K");
        app.start_screen = None;
        let base = Instant::now();
        let st = playing_at(10.0);
        app.send_server_report(&st, base, &ctx);
        wait_sessions(&srv, 1, Duration::from_secs(5));
        finish_report_lane(&mut app, &st, base, &ctx);

        // Another version of the same title: same schedule, no second Playing.
        let other = sample_stream("Torrentio", "Seconda versione");
        app.open_and_play(&other, Some(1));
        assert!(app.play_reports.is_some());
        let st5 = playing_at(15.0);
        app.send_server_report(&st5, base + Duration::from_secs(5), &ctx);
        assert!(app.report_lane.is_none(), "no second Playing on version switch");
        assert_eq!(srv.session_log().len(), 1);
        let st10 = playing_at(20.0);
        app.send_server_report(&st10, base + Duration::from_secs(10), &ctx);
        let reqs = wait_sessions(&srv, 2, Duration::from_secs(5));
        assert_eq!(reqs[1].route, "/jellyfin/Sessions/Playing/Progress");
        assert_eq!(reqs[1].ticks, 200_000_000);
        finish_report_lane(&mut app, &st10, base + Duration::from_secs(10), &ctx);

        // Another title: a new Playing.
        app.versions_item_id = Some("m_rk2".into());
        let other_title = sample_stream("Torrentio", "Altro titolo");
        app.open_and_play(&other_title, Some(1));
        let st11 = playing_at(21.0);
        app.send_server_report(&st11, base + Duration::from_secs(11), &ctx);
        let reqs = wait_sessions(&srv, 3, Duration::from_secs(5));
        assert_eq!(reqs[2].route, "/jellyfin/Sessions/Playing");
        assert_eq!(reqs[2].item_id, "m_rk2");
        assert_eq!(reqs[2].ticks, 210_000_000);
        assert_eq!(reqs[2].is_paused, Some(false));
        finish_report_lane(&mut app, &st11, base + Duration::from_secs(11), &ctx);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_reports_l_without_watch_store() {
        let dir = watch_temp_dir("rep_l");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_rl".into(),
            "Film Report L".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, _status, _store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, "Film Report L");
        app.watch_store = None;
        assert!(app.watch_store.is_none());
        app.start_screen = None;
        let base = Instant::now();
        let st = playing_at(10.0);
        app.send_server_report(&st, base, &ctx);
        wait_sessions(&srv, 1, Duration::from_secs(5));
        finish_report_lane(&mut app, &st, base, &ctx);

        let st10 = playing_at(20.0);
        app.send_server_report(&st10, base + Duration::from_secs(10), &ctx);
        let reqs = wait_sessions(&srv, 2, Duration::from_secs(5));
        assert_eq!(reqs[1].route, "/jellyfin/Sessions/Playing/Progress");
        finish_report_lane(&mut app, &st10, base + Duration::from_secs(10), &ctx);

        press_escape_in_player(&mut app, &ctx, &playing_at(25.0));
        let reqs = wait_sessions(&srv, 3, Duration::from_secs(5));
        assert_eq!(reqs[2].route, "/jellyfin/Sessions/Playing/Stopped");
        let rx = app.stop_reports.pop().expect("stop report queued");
        rx.recv_timeout(Duration::from_secs(5))
            .expect("stop report finished");
        assert_eq!(srv.max_open_sessions(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn wait_for(what: &str, timeout: Duration, mut cond: impl FnMut() -> bool) {
        let deadline = Instant::now() + timeout;
        loop {
            if cond() {
                return;
            }
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn file_entry(
        dir: &std::path::Path,
        profile: &str,
        item_id: &str,
    ) -> Option<serde_json::Value> {
        watch_file(dir).and_then(|v| v.get(profile).and_then(|p| p.get(item_id)).cloned())
    }

    fn file_position(dir: &std::path::Path, profile: &str, item_id: &str) -> Option<f64> {
        file_entry(dir, profile, item_id)
            .and_then(|e| e.get("position_secs").and_then(|v| v.as_f64()))
    }

    fn crash_after_position(
        srv: &MockJfPlaybackServer,
        dir: &std::path::Path,
        name: &str,
        position: f64,
    ) {
        let (mut app, _log, status, store, ctx) =
            start_jf_playback_with_watch(srv, dir, name);
        app.start_screen = None;
        *status.lock().unwrap() = playing_at(position);
        app.watch_tracker = Some(aged_tracker());
        let _ = app.poll_player(&ctx);
        finish_report_lane(&mut app, &playing_at(position), Instant::now(), &ctx);
        flush_watch(&store);
        // Killed process: no on_exit and no close.
        drop(app);
    }

    fn crash_with_reports_refused(
        srv: &MockJfPlaybackServer,
        dir: &std::path::Path,
        name: &str,
        position: f64,
    ) {
        srv.set_fail_progress(true);
        srv.set_fail_stopped(true);
        crash_after_position(srv, dir, name, position);
    }

    fn make_jf_app_for_profile(
        srv: &MockJfPlaybackServer,
        profile: &str,
    ) -> (StreamFastApp, MockLog, Arc<Mutex<PlayerStatus>>) {
        let (mut app, log, status) = make_jf_playback_app(srv);
        app.active_profile_id = Some(profile.to_string());
        app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
        (app, log, status)
    }

    #[test]
    fn test_recovery_a_crash_movie_and_episode_restarts_from_local_point() {
        for (item_type, item_id, name) in [
            ("Movie", "m_ra", "Film Recupero"),
            ("Episode", "ep_ra", "Episodio Recupero"),
        ] {
            let dir = watch_temp_dir(&format!("rec_a_{item_id}"));
            let srv = MockJfPlaybackServer::start(vec![(
                item_id.to_string(),
                name.to_string(),
                item_type.to_string(),
            )]);
            crash_with_reports_refused(&srv, &dir, name, 500.0);
            assert_eq!(
                srv.position_ticks_for("u1", item_id),
                None,
                "{item_type}: server got nothing"
            );

            srv.set_fail_stopped(false);
            srv.set_fail_progress(false);
            srv.set_only_with_position(true);

            let (mut app2, log2, status2) = make_jf_playback_app(&srv);
            let store2 = attach_watch_store(&mut app2, &dir);
            let ctx2 = egui::Context::default();
            app2.load_continue_watching(&ctx2);
            let arrived = pump_until(&mut app2, &ctx2, Duration::from_secs(10), |a| {
                a.resume_items.iter().any(|it| it.id == item_id)
            });
            assert!(arrived, "{item_type}: title must appear after recovery");
            assert_eq!(
                srv.position_ticks_for("u1", item_id),
                Some(5_000_000_000),
                "{item_type}: server must get the recovered point"
            );
            flush_watch(&store2);
            assert!(
                store2.get("u1", item_id).is_none(),
                "{item_type}: entry removed from store"
            );
            assert!(
                file_entry(&dir, "u1", item_id).is_none(),
                "{item_type}: entry gone from file"
            );

            click_card_and_wait_player(&mut app2, &ctx2, name);
            let start = app2.pending_start_secs.expect("resume point for card");
            assert!(
                (495.0..=500.0).contains(&start),
                "{item_type}: start {start} must be at most 5 s before 500"
            );
            *status2.lock().unwrap() = playing_at(0.0);
            let _ = app2.poll_player(&ctx2);
            assert_eq!(
                *log2.seeks.lock().unwrap(),
                vec![start],
                "{item_type}: one seek"
            );
            let _ = app2.poll_player(&ctx2);
            assert_eq!(
                *log2.seeks.lock().unwrap(),
                vec![start],
                "{item_type}: no second seek"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn test_recovery_b_same_through_connect_and_reload_for_profile() {
        for path in ["connect", "reload"] {
            let item_id = "m_rb";
            let name = "Film Connessione";
            let dir = watch_temp_dir(&format!("rec_b_{path}"));
            let srv = MockJfPlaybackServer::start(vec![(
                item_id.into(),
                name.into(),
                "Movie".into(),
            )]);
            crash_with_reports_refused(&srv, &dir, name, 420.0);
            srv.set_fail_progress(false);
            srv.set_fail_stopped(false);
            srv.set_only_with_position(true);

            let (mut app, log, status) = make_jf_playback_app(&srv);
            let store = attach_watch_store(&mut app, &dir);
            let ctx = egui::Context::default();
            if path == "connect" {
                app.connect(&ctx);
            } else {
                app.manifest = Some(Manifest {
                    id: "m".into(),
                    name: "M".into(),
                    version: "1".into(),
                    description: None,
                    logo: None,
                    types: vec!["movie".into()],
                    catalogs: Vec::new(),
                    search_catalogs: Vec::new(),
                });
                app.reload_for_profile(
                    Profile {
                        id: "u1".into(),
                        name: "Marco".into(),
                        uuid: "u1".into(),
                        password: Some("pw".into()),
                        avatar_url: None,
                        avatar_rgba: None,
                    },
                    &ctx,
                );
            }
            assert_eq!(
                app.resume_positions.get(item_id).copied(),
                Some(420.0),
                "{path}: local point seeded before the list arrives"
            );
            let arrived = pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
                a.resume_items.iter().any(|it| it.id == item_id)
            });
            assert!(arrived, "{path}: recovered title in the row");
            assert_eq!(
                srv.position_ticks_for("u1", item_id),
                Some(4_200_000_000),
                "{path}: server got the point"
            );
            flush_watch(&store);
            assert!(
                file_entry(&dir, "u1", item_id).is_none(),
                "{path}: entry gone from file"
            );
            click_card_and_wait_player(&mut app, &ctx, name);
            let start = app.pending_start_secs.expect("card start point");
            assert!(
                (415.0..=420.0).contains(&start),
                "{path}: start {start} within 5 s of 420"
            );
            *status.lock().unwrap() = playing_at(0.0);
            let _ = app.poll_player(&ctx);
            assert_eq!(
                *log.seeks.lock().unwrap(),
                vec![start],
                "{path}: one seek"
            );
            drop(app);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn test_recovery_c_refused_stopped_keeps_entry_then_next_load_sends_it() {
        let dir = watch_temp_dir("rec_c");
        let name = "Film Rifiuto Recupero";
        let srv = MockJfPlaybackServer::start(vec![(
            "m_rc".into(),
            name.into(),
            "Movie".into(),
        )]);
        crash_with_reports_refused(&srv, &dir, name, 300.0);
        let expected = WatchStore::open(dir.clone())
            .get("u1", "m_rc")
            .expect("local point after crash");
        assert_eq!(expected.position_secs, 300.0);

        srv.set_fail_progress(false);
        srv.set_fail_stopped(true);
        let (mut app2, _log2, _status2) = make_jf_playback_app(&srv);
        let store2 = attach_watch_store(&mut app2, &dir);
        let ctx2 = egui::Context::default();
        let sessions_before = srv.session_log().len();
        app2.load_continue_watching(&ctx2);
        let arrived = pump_until(&mut app2, &ctx2, Duration::from_secs(10), |a| {
            a.resume_items.iter().any(|it| it.id == "m_rc")
                && a.resume_positions.get("m_rc").copied() == Some(300.0)
        });
        assert!(arrived, "list arrived with the local point");
        wait_for("refused Stopped attempted", Duration::from_secs(10), || {
            srv.session_log().len() > sessions_before
                && srv
                    .session_log()
                    .last()
                    .is_some_and(|e| e.route.ends_with("/Stopped"))
                && !store2.is_sending("u1", "m_rc")
        });
        assert_eq!(
            store2.get("u1", "m_rc"),
            Some(expected.clone()),
            "refused Stopped leaves the entry with its values"
        );
        assert_eq!(srv.position_ticks_for("u1", "m_rc"), None);

        click_card_and_wait_player(&mut app2, &ctx2, name);
        assert_eq!(
            app2.pending_start_secs,
            Some(300.0),
            "video starts from the local point"
        );
        drop(app2);

        srv.set_fail_stopped(false);
        srv.set_hold_stopped(true);
        let (mut app3, _log3, _status3) = make_jf_playback_app(&srv);
        let store3 = attach_watch_store(&mut app3, &dir);
        let ctx3 = egui::Context::default();
        let before3 = srv.session_log().len();
        let lists_before3 = srv.list_requests();
        app3.load_continue_watching(&ctx3);
        wait_for("held recovery Stopped", Duration::from_secs(10), || {
            srv.session_log().len() > before3 && srv.open_sessions() == 1
        });
        assert_eq!(
            store3.get("u1", "m_rc"),
            Some(expected.clone()),
            "entry stays while Stopped is held"
        );
        assert!(
            file_entry(&dir, "u1", "m_rc").is_some(),
            "file entry stays while Stopped is held"
        );
        assert_eq!(srv.position_ticks_for("u1", "m_rc"), None);

        srv.set_hold_stopped(false);
        wait_for("accepted Stopped removes entry", Duration::from_secs(10), || {
            store3.get("u1", "m_rc").is_none()
                && srv.list_requests() >= lists_before3 + 2
        });
        flush_watch(&store3);
        assert!(
            file_entry(&dir, "u1", "m_rc").is_none(),
            "entry gone from file after confirmation"
        );
        assert_eq!(
            srv.position_ticks_for("u1", "m_rc"),
            Some(3_000_000_000),
            "server has the recovered point"
        );
        pump_until(&mut app3, &ctx3, Duration::from_secs(5), |_a| true);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_recovery_d_list_request_failure_keeps_local_resume_position() {
        let dir = watch_temp_dir("rec_d");
        let name = "Film Senza Elenco";
        let srv = MockJfPlaybackServer::start(vec![(
            "m_rd".into(),
            name.into(),
            "Movie".into(),
        )]);
        crash_with_reports_refused(&srv, &dir, name, 360.0);
        let closed_url = srv.base_url.clone();
        drop(srv);

        let log = MockLog::default();
        let status = Arc::new(Mutex::new(PlayerStatus::default()));
        let nf = Arc::new(Mutex::new(None));
        let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
        app.nav = NavFilter::Home;
        app.view = View::Browse;
        app.auto_play_first_stream = true;
        app.active_profile_id = Some("u1".into());
        app.base_url = closed_url;
        app.uuid = "u1".into();
        app.password = "pw".into();
        let store = attach_watch_store(&mut app, &dir);
        let ctx = egui::Context::default();
        app.connect(&ctx);
        assert_eq!(
            app.resume_positions.get("m_rd").copied(),
            Some(360.0),
            "connect seeds the local point before the request"
        );
        let failed = pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.resume_error.is_some()
        });
        assert!(failed, "resume list failure must set resume_error");
        assert_eq!(
            app.resume_positions.get("m_rd").copied(),
            Some(360.0),
            "list failure keeps the seeded local point"
        );
        assert_eq!(
            store.get("u1", "m_rd").map(|p| p.position_secs),
            Some(360.0)
        );
        assert!(
            file_entry(&dir, "u1", "m_rd").is_some(),
            "crash entry stays on disk"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_recovery_e_server_point_wins_and_confirmed_point_gone_from_list() {
        // Another device advanced the server point: server wins, nothing sent.
        let dir = watch_temp_dir("rec_e1");
        let name = "Film Altro Dispositivo";
        let srv = MockJfPlaybackServer::start(vec![(
            "m_e1".into(),
            name.into(),
            "Movie".into(),
        )]);
        crash_with_reports_refused(&srv, &dir, name, 300.0);
        srv.set_fail_progress(false);
        srv.set_fail_stopped(false);
        srv.set_position_secs_for("u1", "m_e1", 900.0);
        srv.set_only_with_position(true);
        let sessions_before = srv.session_log().len();
        let lists_before = srv.list_requests();
        let (mut app, _log, _status) = make_jf_playback_app(&srv);
        let store = attach_watch_store(&mut app, &dir);
        let ctx = egui::Context::default();
        app.load_continue_watching(&ctx);
        let used = pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.resume_items.iter().any(|it| it.id == "m_e1")
                && a.resume_positions.get("m_e1").copied() == Some(900.0)
        });
        assert!(used, "server point must be used");
        flush_watch(&store);
        assert!(
            store.get("u1", "m_e1").is_none(),
            "stale local entry dropped"
        );
        assert!(
            file_entry(&dir, "u1", "m_e1").is_none(),
            "dropped entry removed from file"
        );
        assert_eq!(
            srv.list_requests(),
            lists_before + 1,
            "no resend after reconcile drops the entry"
        );
        wait_no_new_sessions(&srv, sessions_before, Duration::from_millis(150));
        assert_eq!(srv.position_ticks_for("u1", "m_e1"), Some(9_000_000_000));
        click_card_and_wait_player(&mut app, &ctx, name);
        assert_eq!(app.pending_start_secs, Some(900.0));
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);

        // Title gone from the list although the server had confirmed a point.
        let dir2 = watch_temp_dir("rec_e2");
        let name2 = "Film Confermato Sparito";
        let srv2 = MockJfPlaybackServer::start(vec![(
            "m_e2".into(),
            name2.into(),
            "Movie".into(),
        )]);
        let (mut first, _log_f, status_f, store_f, ctx_f) =
            start_jf_playback_with_watch(&srv2, &dir2, name2);
        first.start_screen = None;
        *status_f.lock().unwrap() = playing_at(500.0);
        first.watch_tracker = Some(aged_tracker());
        let _ = first.poll_player(&ctx_f);
        let reqs = wait_sessions(&srv2, 1, Duration::from_secs(5));
        assert_eq!(reqs[0].route, "/jellyfin/Sessions/Playing");
        assert_eq!(reqs[0].ticks, 5_000_000_000);
        finish_report_lane(&mut first, &playing_at(500.0), Instant::now(), &ctx_f);
        first.watch_tracker = Some(WatchTracker::new(Instant::now()));
        let future = Instant::now() + Duration::from_secs(11);
        first.send_server_report(&paused_at(500.0), future, &ctx_f);
        let reqs = wait_sessions(&srv2, 2, Duration::from_secs(5));
        assert_eq!(reqs[1].route, "/jellyfin/Sessions/Playing/Progress");
        finish_report_lane(&mut first, &paused_at(500.0), future, &ctx_f);
        flush_watch(&store_f);
        let point = store_f.get("u1", "m_e2").expect("local entry");
        assert_eq!(point.server_secs, Some(500.0));
        assert_eq!(srv2.position_ticks_for("u1", "m_e2"), Some(5_000_000_000));
        drop(first);

        srv2.set_only_with_position(true);
        srv2.set_position_secs_for("u1", "m_e2", 0.0);
        let sessions_before2 = srv2.session_log().len();
        let lists_before2 = srv2.list_requests();
        let (mut app2, _log2, _status2) = make_jf_playback_app(&srv2);
        let store2 = attach_watch_store(&mut app2, &dir2);
        let ctx2 = egui::Context::default();
        app2.resume_positions.insert("m_e2".into(), 777.0);
        app2.load_continue_watching(&ctx2);
        let dropped = pump_until(&mut app2, &ctx2, Duration::from_secs(10), |a| {
            a.resume_items.is_empty()
                && !a.resume_positions.contains_key("m_e2")
                && store2.get("u1", "m_e2").is_none()
        });
        assert!(
            dropped,
            "confirmed entry gone from the list must be dropped, not recovered"
        );
        flush_watch(&store2);
        assert!(file_entry(&dir2, "u1", "m_e2").is_none());
        assert_eq!(srv2.list_requests(), lists_before2 + 1);
        wait_no_new_sessions(&srv2, sessions_before2, Duration::from_millis(150));
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn test_recovery_f_buffered_progress_still_restarts_from_local_point() {
        let dir = watch_temp_dir("rec_f");
        let name = "Film Buffer";
        let srv = MockJfPlaybackServer::start(vec![(
            "m_rf".into(),
            name.into(),
            "Movie".into(),
        )]);
        srv.set_position_secs("m_rf", 480.0);
        let (mut app, log, status, store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, name);
        app.start_screen = None;
        *status.lock().unwrap() = playing_at(480.0);
        let _ = app.poll_player(&ctx);
        assert_eq!(*log.seeks.lock().unwrap(), vec![480.0]);
        let reqs = wait_sessions(&srv, 1, Duration::from_secs(5));
        assert_eq!(reqs[0].route, "/jellyfin/Sessions/Playing");
        assert_eq!(reqs[0].ticks, 4_800_000_000);
        finish_report_lane(&mut app, &playing_at(480.0), Instant::now(), &ctx);
        app.watch_tracker = Some(aged_tracker());
        app.save_watch_point(&playing_at(480.0));
        flush_watch(&store);
        let point = store.get("u1", "m_rf").expect("entry at 480");
        assert_eq!(point.position_secs, 480.0);
        assert_eq!(point.server_secs, Some(480.0));
        assert!(point.recent_reports.iter().any(|&v| v == 480.0));

        srv.set_buffer_progress(true);
        app.watch_tracker = Some(WatchTracker::new(Instant::now()));
        let future = Instant::now() + Duration::from_secs(11);
        app.send_server_report(&playing_at(600.0), future, &ctx);
        let reqs = wait_sessions(&srv, 2, Duration::from_secs(5));
        assert_eq!(reqs[1].route, "/jellyfin/Sessions/Playing/Progress");
        assert_eq!(reqs[1].ticks, 6_000_000_000);
        finish_report_lane(&mut app, &playing_at(600.0), future, &ctx);
        assert_eq!(
            srv.position_ticks_for("u1", "m_rf"),
            Some(4_800_000_000),
            "buffered progress stays out of the list"
        );
        flush_watch(&store);
        let point = store.get("u1", "m_rf").unwrap();
        assert_eq!(point.position_secs, 480.0);
        assert_eq!(point.server_secs, Some(600.0));
        assert!(point.recent_reports.iter().any(|&v| v == 480.0));
        assert!(point.recent_reports.iter().any(|&v| v == 600.0));

        app.watch_tracker = Some(aged_tracker());
        app.save_watch_point(&playing_at(604.0));
        flush_watch(&store);
        let point = store.get("u1", "m_rf").unwrap();
        assert_eq!(point.position_secs, 604.0);
        assert_eq!(point.server_secs, Some(600.0));
        assert!(point.recent_reports.iter().any(|&v| v == 480.0));
        assert!(point.recent_reports.iter().any(|&v| v == 600.0));
        drop(app);

        let (mut app2, _log2, _status2) = make_jf_playback_app(&srv);
        let store2 = attach_watch_store(&mut app2, &dir);
        let ctx2 = egui::Context::default();
        let lists_before = srv.list_requests();
        assert_eq!(
            srv.position_ticks_for("u1", "m_rf"),
            Some(4_800_000_000),
            "list still shows the start point 480"
        );
        app2.load_continue_watching(&ctx2);
        let recovered = pump_until(&mut app2, &ctx2, Duration::from_secs(10), |a| {
            a.resume_items
                .iter()
                .any(|it| it.id == "m_rf" && it.resume_position_secs == Some(604.0))
        });
        assert!(
            recovered,
            "restart must recover the local point 604 from list 480"
        );
        flush_watch(&store2);
        assert!(store2.get("u1", "m_rf").is_none());
        assert_eq!(
            srv.position_ticks_for("u1", "m_rf"),
            Some(6_040_000_000),
            "recovered point sent to the server"
        );
        assert!(srv
            .session_log()
            .iter()
            .any(|e| e.route.ends_with("/Stopped") && e.ticks == 6_040_000_000));
        assert!(srv.list_requests() >= lists_before + 2);
        click_card_and_wait_player(&mut app2, &ctx2, name);
        assert_eq!(app2.pending_start_secs, Some(604.0));
        srv.flush_buffered_progress();
        assert_eq!(
            srv.position_ticks_for("u1", "m_rf"),
            Some(6_040_000_000),
            "accepted Stopped is not undone by older buffered progress"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_recovery_g_two_profiles_and_refused_token() {
        let dir = watch_temp_dir("rec_g_profiles");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_g".into(),
            "Film Due Profili".into(),
            "Movie".into(),
        )]);
        let seed = WatchStore::open(dir.clone());
        seed.record("u1", "m_g", 100.0, 2000.0);
        seed.record("p2", "m_g", 200.0, 2000.0);
        assert!(seed.flush(Duration::from_secs(5)));
        drop(seed);
        srv.set_only_with_position(true);

        let (mut app_p2, _log_p2, _status_p2) = make_jf_app_for_profile(&srv, "p2");
        let store_p2 = attach_watch_store(&mut app_p2, &dir);
        let ctx_p2 = egui::Context::default();
        app_p2.load_continue_watching(&ctx_p2);
        let p2_row = pump_until(&mut app_p2, &ctx_p2, Duration::from_secs(10), |a| {
            a.resume_items
                .iter()
                .any(|it| it.id == "m_g" && it.resume_position_secs == Some(200.0))
        });
        assert!(p2_row, "p2 recovers its title at 200");
        assert!(store_p2.get("p2", "m_g").is_none());
        assert_eq!(
            store_p2.get("u1", "m_g").map(|p| p.position_secs),
            Some(100.0),
            "u1 entry untouched in memory"
        );
        flush_watch(&store_p2);
        assert_eq!(
            file_position(&dir, "u1", "m_g"),
            Some(100.0),
            "u1 entry unchanged on disk"
        );
        assert!(
            file_entry(&dir, "p2", "m_g").is_none(),
            "p2 entry removed on disk"
        );
        assert_eq!(srv.position_ticks_for("p2", "m_g"), Some(2_000_000_000));
        assert_eq!(srv.position_ticks_for("u1", "m_g"), None);
        let stopped: Vec<_> = srv
            .session_log()
            .into_iter()
            .filter(|e| e.route.ends_with("/Stopped"))
            .collect();
        assert_eq!(stopped.len(), 1);
        assert_eq!(stopped[0].item_id, "m_g");
        assert_eq!(stopped[0].ticks, 2_000_000_000);
        assert_eq!(stopped[0].token, "tok-p2", "p2's own token");
        let lists = srv.list_log();
        assert!(!lists.is_empty());
        assert!(
            lists
                .iter()
                .filter(|(u, _)| u == "p2")
                .all(|(_, t)| t == "tok-p2"),
            "p2 list requests use p2's token: {lists:?}"
        );
        drop(app_p2);

        let (mut app_u1, _log_u1, _status_u1) = make_jf_playback_app(&srv);
        let store_u1 = attach_watch_store(&mut app_u1, &dir);
        let ctx_u1 = egui::Context::default();
        app_u1.load_continue_watching(&ctx_u1);
        let u1_row = pump_until(&mut app_u1, &ctx_u1, Duration::from_secs(10), |a| {
            a.resume_items
                .iter()
                .any(|it| it.id == "m_g" && it.resume_position_secs == Some(100.0))
        });
        assert!(u1_row, "u1 recovers its title at 100");
        flush_watch(&store_u1);
        assert!(store_u1.get("u1", "m_g").is_none());
        assert_eq!(srv.position_ticks_for("u1", "m_g"), Some(1_000_000_000));
        assert_eq!(srv.position_ticks_for("p2", "m_g"), Some(2_000_000_000));
        let stopped: Vec<_> = srv
            .session_log()
            .into_iter()
            .filter(|e| e.route.ends_with("/Stopped"))
            .collect();
        assert_eq!(stopped.len(), 2);
        assert_eq!(stopped[1].token, "tok", "u1's own token");
        assert_eq!(stopped[1].ticks, 1_000_000_000);
        assert!(file_entry(&dir, "u1", "m_g").is_none());
        assert!(file_entry(&dir, "p2", "m_g").is_none());
        drop(app_u1);
        let _ = std::fs::remove_dir_all(&dir);

        // Token refused: nothing is sent and nothing is dropped.
        let dir2 = watch_temp_dir("rec_g_refused");
        let srv2 = MockJfPlaybackServer::start(vec![(
            "m_g2".into(),
            "Film Token Rifiutato".into(),
            "Movie".into(),
        )]);
        let seed2 = WatchStore::open(dir2.clone());
        seed2.record("u1", "m_g2", 100.0, 2000.0);
        seed2.record("p2", "m_g2", 200.0, 2000.0);
        assert!(seed2.flush(Duration::from_secs(5)));
        drop(seed2);
        srv2.set_refuse_token(true);
        let (mut app_r, _log_r, _status_r) = make_jf_app_for_profile(&srv2, "p2");
        let store_r = attach_watch_store(&mut app_r, &dir2);
        let ctx_r = egui::Context::default();
        app_r.load_continue_watching(&ctx_r);
        let refused_row = pump_until(&mut app_r, &ctx_r, Duration::from_secs(10), |a| {
            !a.resume_items.is_empty()
                && a.resume_positions.get("m_g2").copied() == Some(200.0)
        });
        assert!(refused_row, "refused token still shows the local point");
        wait_no_new_sessions(&srv2, 0, Duration::from_millis(150));
        assert_eq!(
            store_r.get("p2", "m_g2").map(|p| p.position_secs),
            Some(200.0),
            "refused token drops nothing"
        );
        assert_eq!(
            store_r.get("u1", "m_g2").map(|p| p.position_secs),
            Some(100.0)
        );
        flush_watch(&store_r);
        assert_eq!(file_position(&dir2, "p2", "m_g2"), Some(200.0));
        assert_eq!(file_position(&dir2, "u1", "m_g2"), Some(100.0));
        assert_eq!(srv2.position_ticks_for("p2", "m_g2"), None);
        assert_eq!(srv2.position_ticks_for("u1", "m_g2"), None);
        assert_eq!(srv2.list_requests(), 1);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn test_recovery_h_list_load_while_playing_leaves_entry_alone() {
        let dir = watch_temp_dir("rec_h");
        let name = "Film In Visione";
        let srv = MockJfPlaybackServer::start(vec![(
            "m_play".into(),
            name.into(),
            "Movie".into(),
        )]);
        srv.set_position_secs("m_play", 500.0);
        let (mut app, _log, _status, store, ctx) =
            start_jf_playback_with_watch(&srv, &dir, name);
        app.start_screen = None;
        app.watch_tracker = Some(aged_tracker());
        app.save_watch_point(&playing_at(500.0));
        flush_watch(&store);
        let entry = store.get("u1", "m_play").expect("playing entry");
        assert_eq!(entry.position_secs, 500.0);
        assert_eq!(entry.server_secs, Some(500.0));
        assert!(srv.session_log().is_empty());
        srv.set_position_secs("m_play", 900.0);
        let lists_before = srv.list_requests();
        app.load_continue_watching(&ctx);
        let refreshed = pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.resume_items
                .iter()
                .any(|it| it.id == "m_play" && it.resume_position_secs == Some(900.0))
        });
        assert!(refreshed, "list load arrived with server point 900");
        assert_eq!(
            app.resume_positions.get("m_play").copied(),
            Some(500.0),
            "local overlay stays on resume_positions"
        );
        assert_eq!(
            srv.list_requests(),
            lists_before + 1,
            "entry in use is not recovered"
        );
        wait_no_new_sessions(&srv, 0, Duration::from_millis(150));
        assert_eq!(
            store.get("u1", "m_play").map(|p| p.position_secs),
            Some(500.0),
            "entry not dropped"
        );
        flush_watch(&store);
        assert_eq!(
            file_position(&dir, "u1", "m_play"),
            Some(500.0),
            "entry on disk unchanged"
        );
        assert_eq!(
            srv.position_ticks_for("u1", "m_play"),
            Some(9_000_000_000),
            "no Stopped sent"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_recovery_i_opened_or_closed_while_stopped_held_orders_reports() {
        // Title opened while recovery Stopped is held.
        let dir = watch_temp_dir("rec_i_open");
        let name = "Film Aperto Durante";
        let srv = MockJfPlaybackServer::start(vec![(
            "m_i1".into(),
            name.into(),
            "Movie".into(),
        )]);
        crash_with_reports_refused(&srv, &dir, name, 300.0);
        srv.set_fail_progress(false);
        srv.set_fail_stopped(false);
        srv.set_hold_stopped(true);
        let (mut app, log, status) = make_jf_playback_app(&srv);
        let store = attach_watch_store(&mut app, &dir);
        let ctx = egui::Context::default();
        let sessions_before = srv.session_log().len();
        app.load_continue_watching(&ctx);
        let row = pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.resume_items.iter().any(|it| it.id == "m_i1")
                && a.resume_positions.get("m_i1").copied() == Some(300.0)
        });
        assert!(row, "list arrived while Stopped held");
        wait_for("recovery Stopped held", Duration::from_secs(10), || {
            srv.session_log().len() == sessions_before + 1 && srv.open_sessions() == 1
        });
        let first = srv.session_log();
        assert_eq!(first.last().unwrap().route, "/jellyfin/Sessions/Playing/Stopped");
        assert_eq!(first.last().unwrap().ticks, 3_000_000_000);

        click_card_and_wait_player(&mut app, &ctx, name);
        assert_eq!(app.pending_start_secs, Some(300.0));
        app.start_screen = None;
        *status.lock().unwrap() = playing_at(360.0);
        let _ = app.poll_player(&ctx);
        assert_eq!(*log.seeks.lock().unwrap(), vec![300.0]);
        assert!(app.report_lane.is_none(), "no Playing while Stopped held");
        app.watch_tracker = Some(WatchTracker::new(Instant::now()));
        app.send_server_report(&playing_at(360.0), Instant::now(), &ctx);
        assert!(app.report_lane.is_none(), "report still blocked");
        wait_no_new_sessions(&srv, sessions_before + 1, Duration::from_millis(120));
        assert_eq!(srv.position_ticks_for("u1", "m_i1"), None);

        srv.set_hold_stopped(false);
        wait_for("recovery Stopped finished", Duration::from_secs(10), || {
            !store.is_sending("u1", "m_i1") && srv.open_sessions() == 0
        });
        app.watch_tracker = Some(WatchTracker::new(Instant::now()));
        *status.lock().unwrap() = playing_at(360.0);
        app.send_server_report(&playing_at(360.0), Instant::now(), &ctx);
        let reqs = wait_sessions(&srv, sessions_before + 2, Duration::from_secs(5));
        assert_eq!(
            reqs[sessions_before].route,
            "/jellyfin/Sessions/Playing/Stopped"
        );
        assert_eq!(
            reqs[sessions_before + 1].route,
            "/jellyfin/Sessions/Playing"
        );
        assert_eq!(reqs[sessions_before + 1].ticks, 3_600_000_000);
        finish_report_lane(&mut app, &playing_at(360.0), Instant::now(), &ctx);
        app.watch_tracker = Some(WatchTracker::new(Instant::now()));
        let future = Instant::now() + Duration::from_secs(11);
        app.send_server_report(&paused_at(370.0), future, &ctx);
        let reqs = wait_sessions(&srv, sessions_before + 3, Duration::from_secs(5));
        assert_eq!(
            reqs[sessions_before + 2].route,
            "/jellyfin/Sessions/Playing/Progress"
        );
        assert_eq!(reqs[sessions_before + 2].ticks, 3_700_000_000);
        finish_report_lane(&mut app, &paused_at(370.0), future, &ctx);
        assert_eq!(
            srv.position_ticks_for("u1", "m_i1"),
            Some(3_700_000_000),
            "server ends with the newer position"
        );
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);

        // Video closed while recovery Stopped is held.
        let dir2 = watch_temp_dir("rec_i_close");
        let name2 = "Film Chiuso Durante";
        let srv2 = MockJfPlaybackServer::start(vec![(
            "m_i2".into(),
            name2.into(),
            "Movie".into(),
        )]);
        crash_with_reports_refused(&srv2, &dir2, name2, 300.0);
        srv2.set_fail_progress(false);
        srv2.set_fail_stopped(false);
        srv2.set_hold_stopped(true);
        let (mut app2, _log2, status2) = make_jf_playback_app(&srv2);
        let store2 = attach_watch_store(&mut app2, &dir2);
        let ctx2 = egui::Context::default();
        let before2 = srv2.session_log().len();
        app2.load_continue_watching(&ctx2);
        let row2 = pump_until(&mut app2, &ctx2, Duration::from_secs(10), |a| {
            a.resume_items.iter().any(|it| it.id == "m_i2")
                && a.resume_positions.get("m_i2").copied() == Some(300.0)
        });
        assert!(row2);
        wait_for("held Stopped", Duration::from_secs(10), || {
            srv2.session_log().len() == before2 + 1 && srv2.open_sessions() == 1
        });
        click_card_and_wait_player(&mut app2, &ctx2, name2);
        app2.start_screen = None;
        *status2.lock().unwrap() = playing_at(300.0);
        let _ = app2.poll_player(&ctx2);
        assert_eq!(app2.pending_start_secs, None);
        *status2.lock().unwrap() = playing_at(320.0);
        app2.watch_tracker = Some(WatchTracker::new(Instant::now()));
        press_escape_in_player(&mut app2, &ctx2, &playing_at(320.0));
        assert_eq!(app2.view, View::Browse);
        let rx = app2.stop_reports.pop().expect("close stop queued");
        wait_no_new_sessions(&srv2, before2 + 1, Duration::from_millis(150));
        assert_eq!(srv2.position_ticks_for("u1", "m_i2"), None);

        srv2.set_hold_stopped(false);
        rx.recv_timeout(Duration::from_secs(5))
            .expect("close stop finished after held Stopped");
        let reqs2 = srv2.session_log();
        let after: Vec<_> = reqs2[before2..].iter().collect();
        assert_eq!(after.len(), 2, "recovery Stopped then close Stopped");
        assert_eq!(after[0].route, "/jellyfin/Sessions/Playing/Stopped");
        assert_eq!(after[0].ticks, 3_000_000_000);
        assert_eq!(after[1].route, "/jellyfin/Sessions/Playing/Stopped");
        assert_eq!(after[1].ticks, 3_200_000_000);
        assert_eq!(
            srv2.position_ticks_for("u1", "m_i2"),
            Some(3_200_000_000),
            "server ends with the close position"
        );
        flush_watch(&store2);
        assert!(store2.get("u1", "m_i2").is_none());
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn test_recovery_j_nothing_pending_one_list_and_first_list_before_held_stopped() {
        let dir = watch_temp_dir("rec_j_none");
        let srv = MockJfPlaybackServer::start(vec![(
            "m_j1".into(),
            "Film Niente".into(),
            "Movie".into(),
        )]);
        let (mut app, _log, _status) = make_jf_playback_app(&srv);
        let _store = attach_watch_store(&mut app, &dir);
        let ctx = egui::Context::default();
        app.load_continue_watching(&ctx);
        let arrived = pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            !a.resume_items.is_empty()
        });
        assert!(arrived);
        assert_eq!(
            srv.list_requests(),
            1,
            "nothing pending: exactly one list request"
        );
        assert!(
            srv.session_log().is_empty(),
            "nothing pending: no session request"
        );
        wait_no_new_sessions(&srv, 0, Duration::from_millis(120));
        assert_eq!(srv.list_requests(), 1);
        let _ = std::fs::remove_dir_all(&dir);

        let dir2 = watch_temp_dir("rec_j_held");
        let name2 = "Film Elenco";
        let srv2 = MockJfPlaybackServer::start(vec![(
            "m_j2".into(),
            name2.into(),
            "Movie".into(),
        )]);
        crash_with_reports_refused(&srv2, &dir2, name2, 300.0);
        srv2.set_fail_progress(false);
        srv2.set_fail_stopped(false);
        srv2.set_hold_stopped(true);
        let (mut app2, _log2, _status2) = make_jf_playback_app(&srv2);
        let store2 = attach_watch_store(&mut app2, &dir2);
        let ctx2 = egui::Context::default();
        let lists_before = srv2.list_requests();
        let before = srv2.session_log().len();
        app2.load_continue_watching(&ctx2);
        let arrived2 = pump_until(&mut app2, &ctx2, Duration::from_secs(10), |a| {
            a.resume_items.iter().any(|it| it.id == "m_j2")
                && a.resume_positions.get("m_j2").copied() == Some(300.0)
        });
        assert!(
            arrived2,
            "first list must have arrived while Stopped is held"
        );
        wait_for("Stopped held", Duration::from_secs(10), || {
            srv2.session_log().len() == before + 1 && srv2.open_sessions() == 1
        });
        assert!(
            app2.resume_items.iter().any(|it| it.id == "m_j2"),
            "row shows the title during held Stopped"
        );
        assert_eq!(
            srv2.list_requests(),
            lists_before + 1,
            "still only the first list request"
        );
        srv2.set_hold_stopped(false);
        wait_for("recovery finishes", Duration::from_secs(10), || {
            srv2.list_requests() >= lists_before + 2 && srv2.open_sessions() == 0
        });
        pump_until(&mut app2, &ctx2, Duration::from_secs(10), |_a| {
            store2.get("u1", "m_j2").is_none()
        });
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn test_recovery_k_two_loads_at_once_one_stopped_both_end_with_title() {
        let dir = watch_temp_dir("rec_k_two");
        let name = "Film Due Carichi";
        let srv = MockJfPlaybackServer::start(vec![(
            "m_k".into(),
            name.into(),
            "Movie".into(),
        )]);
        crash_with_reports_refused(&srv, &dir, name, 300.0);
        srv.set_fail_progress(false);
        srv.set_fail_stopped(false);
        srv.set_hold_stopped(true);
        let (mut app, _log, _status) = make_jf_playback_app(&srv);
        let store = attach_watch_store(&mut app, &dir);
        let ctx = egui::Context::default();
        let lists_before = srv.list_requests();
        let sessions_before = srv.session_log().len();
        app.load_continue_watching(&ctx);
        app.load_continue_watching(&ctx);
        wait_for("two first lists and one held Stopped", Duration::from_secs(10), || {
            srv.list_requests() == lists_before + 2
                && srv.session_log().len() == sessions_before + 1
                && srv.open_sessions() == 1
        });
        assert!(srv
            .session_log()
            .last()
            .is_some_and(|e| e.route.ends_with("/Stopped")));
        thread::sleep(Duration::from_millis(200));
        srv.set_hold_stopped(false);
        wait_for("recovery done", Duration::from_secs(10), || {
            srv.open_sessions() == 0
                && !store.is_sending("u1", "m_k")
                && store.get("u1", "m_k").is_none()
        });
        wait_for("refetch requests", Duration::from_secs(10), || {
            srv.list_requests() >= lists_before + 3
        });
        let row = pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.resume_items
                .iter()
                .any(|it| it.id == "m_k" && it.resume_position_secs == Some(300.0))
        });
        assert!(row, "title must be in the row after both loads");
        thread::sleep(Duration::from_millis(120));
        pump_until(&mut app, &ctx, Duration::from_secs(2), |a| {
            a.resume_items.iter().any(|it| it.id == "m_k")
        });
        assert!(
            app.resume_items.iter().any(|it| it.id == "m_k"),
            "title stays in the row"
        );
        let log = srv.session_log();
        let stopped: Vec<_> = log[sessions_before..]
            .iter()
            .filter(|e| e.route.ends_with("/Stopped"))
            .collect();
        assert_eq!(stopped.len(), 1, "exactly one recovery Stopped");
        assert_eq!(stopped[0].ticks, 3_000_000_000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    mod image_timing;
    mod image_queue;
    mod home_banner;
    mod title_logo;
    mod top_bar;
    mod wide_pictures;
    mod tmdb_key;
    mod tmdb_fallback;
    mod continue_row;
    mod item_menu_marks;
    mod catalog_rows;
    mod close_icons;
    mod catalog_pages;
    mod speed;
    mod home_frame;
    mod style_check;
    mod settings_page;
    mod detail_sheet;
    mod versions_window;
    mod pages_look;
    mod access_pages;
    mod player_controls;
    mod instant_search;
    mod tmdb_titles;
    mod start_timing;
    mod saved_start;
    mod series_open;
    mod prepare_ahead;
    mod start_timing_log;
    mod still_mouse;
}
