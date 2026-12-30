use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::scroll_area::ScrollBarVisibility;
use eframe::egui::{
    self, Align, Color32, ColorImage, CursorIcon, FontId, Layout, Margin, Mesh, Pos2, Rect,
    RichText, Rounding, Stroke, TextureHandle, TextureOptions, Vec2,
};

use crate::aiostreams::AioStreamsClient;
use crate::cache;
use crate::config;
use crate::image_cache::ImageCache;
use crate::load_queue::LoadQueue;
use crate::mock_jellyfin::{MockJellyfinServer, DEMO_IMAGE_DELAY};
use crate::mock_server::MockAioStreamsServer;
use crate::page_titles::PageTitles;
use crate::player::{create_player, MediaPlayer};
use crate::image_fit::shrink_to_fit;
use crate::posters::{ImageJob, ImageKey, ImageKind, ImageShelf, Priority};
use crate::server_reports::{Report, ReportSchedule};
use crate::start_screen::StartScreen;
use crate::title_logo::{
    show_title, TitleLogoWaits, TitleLook, BANNER_LOGO_MAX, SHEET_LOGO_MAX,
};
use crate::types::{
    AioConfig, AudioCodec, CatalogItem, DynamicRange, Episode, ImageRgba, LastVersion, Manifest,
    PlaybackState, PlayerStatus, Profile, Season, StreamVersion, VideoCodec,
};
use crate::tmdb::{
    state_text, TmdbKeyState, ATTRIBUTION, ATTRIBUTION_IT, KEY_MEMORY, KEY_PURPOSE, KEY_WHERE,
    MISSING_NOTICE,
};
use crate::tmdb_search::{
    valid_imdb_id, valid_tmdb_id, Answer, Outcome, Query, Resolved, Subject, TmdbClient, TmdbHosts,
    TmdbSearches, Want,
};
use crate::updater::{self, UpdateInfo};
use crate::resume_recovery::load_resume;
use crate::watch_positions::{
    is_finished, UseGuard, WatchStep, WatchStore, WatchTracker, SAVE_INTERVAL,
};

pub(crate) const BG_DARK: Color32 = Color32::from_rgb(10, 12, 16);
const BG_HERO: Color32 = Color32::from_rgb(16, 18, 25);
const BG_SURFACE: Color32 = Color32::from_rgb(16, 19, 26);
const BG_CARD: Color32 = Color32::from_rgb(28, 33, 44);
const BG_CARD_HOVER: Color32 = Color32::from_rgb(40, 47, 62);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(56, 65, 82);
const ACCENT_RED: Color32 = Color32::from_rgb(229, 9, 20);
pub(crate) const TEXT_PRIMARY: Color32 = Color32::from_rgb(244, 245, 248);
const TEXT_MUTED: Color32 = Color32::from_rgb(156, 163, 176);
const PLACEHOLDER_COLOR: Color32 = Color32::from_rgb(102, 110, 124);

const POSTER_W: f32 = 212.0;
const POSTER_H: f32 = 312.0;
// Title line (28 px arrow buttons) + gap (12) + card (POSTER_H + 28): approximate height of one catalog row.
const CATALOG_ROW_H: f32 = 28.0 + 12.0 + POSTER_H + 28.0;
const MAX_OPEN_CATALOGS: usize = 4;
const FIRST_CATALOGS: usize = 4;
const LANDSCAPE_W: f32 = 304.0;
const LANDSCAPE_H: f32 = 171.0;
// One arrow step of a catalog row: how far left/right of the clip a poster is asked in advance.
const NEAR_CARDS_W: f32 = 680.0;
const HERO_H: f32 = 460.0;
const ROUND_SM: Rounding = Rounding::same(6.0);
const ROUND_MD: Rounding = Rounding::same(10.0);
const ROUND_LG: Rounding = Rounding::same(12.0);
const SCRIM_COLOR: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 128);
const UPDATE_CHECK_INTERVAL: Duration = Duration::from_secs(90);
const NOTICE_DURATION: Duration = Duration::from_secs(6);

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
    SearchLoaded {
        gen: u64,
        query: String,
        res: Result<Vec<CatalogItem>, String>,
    },
    ImageLoaded {
        gen: u64,
        key: ImageKey,
        image: ImageRgba,
    },
    // The error text is not sent: it may hold an address.
    ImageFailed {
        gen: u64,
        key: ImageKey,
    },
    SeasonsLoaded {
        gen: u64,
        series_id: String,
        res: Result<Vec<Season>, String>,
    },
    EpisodesLoaded {
        gen: u64,
        series_id: String,
        season_id: String,
        res: Result<Vec<Episode>, String>,
    },
    StreamsLoaded {
        gen: u64,
        item_id: String,
        res: Result<Vec<StreamVersion>, String>,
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
    latest_search: Arc<AtomicU64>,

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
    manifest: Option<Manifest>,
    resume_items: Vec<CatalogItem>,
    resume_error: Option<String>, // why "Continua a guardare" could not be loaded
    resume_positions: HashMap<String, f64>, // item id -> resume position in seconds
    resume_removing: HashSet<(Option<String>, String)>, // (profile id, item id) of cards hidden while removal is asked
    notice: Option<(String, Instant)>, // failed-action message and when it goes away
    info_notice: Option<(String, Instant)>, // neutral information message and when it goes away
    catalog_rows: HashMap<String, Vec<CatalogItem>>,
    page_titles: PageTitles,
    page_errors_h: HashMap<NavFilter, f32>,
    // Where catalogs.json is written; None outside Normal mode and in tests.
    catalogs_dir: Option<PathBuf>,
    // Bounded image cache; Some only where catalogs_dir is Some, or injected by a test.
    image_cache: Option<Arc<ImageCache>>,
    catalogs_dirty: bool, // rows arrived since the last save started
    catalogs_saver: Option<thread::JoinHandle<()>>,
    catalogs_discard: bool, // the file must be deleted when the save in progress ends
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
                auto_login_pending = true;
                (saved.base_url, saved.uuid, saved.password, saved.active_profile_id)
            } else {
                (String::new(), String::new(), String::new(), None)
            }
        } else {
            (String::new(), String::new(), String::new(), None)
        };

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

        let (cached_manifest, cached_rows) = if auto_login_pending {
            match cache::load_catalogs() {
                Some((m, r)) => (Some(m), r),
                None => (None, HashMap::new()),
            }
        } else {
            (None, HashMap::new())
        };
        let mut initial_items = HashMap::new();
        for items in cached_rows.values() {
            for it in items {
                initial_items.insert(it.id.clone(), it.clone());
            }
        }
        let mut page_titles = PageTitles::default();
        if let Some(ref manifest) = cached_manifest {
            for cat in &manifest.catalogs {
                if let Some(items) = cached_rows.get(&cat.id) {
                    page_titles.add(items);
                }
            }
        }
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

        Self {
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
            latest_search: Arc::new(AtomicU64::new(0)),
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
            profiles: if auto_login_pending {
                cache::load_profiles()
            } else {
                Vec::new()
            },
            profile_textures: HashMap::new(),
            manifest: cached_manifest,
            resume_items: Vec::new(),
            resume_error: None,
            resume_positions: HashMap::new(),
            resume_removing: HashSet::new(),
            notice: None,
            info_notice: None,
            catalog_rows: cached_rows,
            page_titles,
            page_errors_h: HashMap::new(),
            catalogs_dir,
            image_cache,
            catalogs_dirty: false,
            catalogs_saver: None,
            catalogs_discard: false,
            catalog_errors: HashMap::new(),
            row_scroll_offsets: HashMap::new(),
            items_by_id: initial_items,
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
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        if self.style_applied {
            return;
        }

        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "inter_regular".to_owned(),
            egui::FontData::from_static(include_bytes!("../assets/fonts/Inter-Regular.ttf")).into(),
        );
        fonts.font_data.insert(
            "inter_semi".to_owned(),
            egui::FontData::from_static(include_bytes!("../assets/fonts/Inter-SemiBold.ttf")).into(),
        );
        fonts.font_data.insert(
            "inter_bold".to_owned(),
            egui::FontData::from_static(include_bytes!("../assets/fonts/Inter-Bold.ttf")).into(),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "inter_regular".to_owned());
        fonts
            .families
            .insert(
                egui::FontFamily::Name("inter_semi".into()),
                vec!["inter_semi".to_owned(), "inter_regular".to_owned()],
            );
        fonts
            .families
            .insert(
                egui::FontFamily::Name("inter_bold".into()),
                vec!["inter_bold".to_owned(), "inter_regular".to_owned()],
            );
        ctx.set_fonts(fonts);

        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG_DARK;
        visuals.window_fill = BG_SURFACE;
        visuals.extreme_bg_color = Color32::from_rgb(12, 14, 20);
        visuals.faint_bg_color = BG_CARD;
        visuals.window_rounding = ROUND_MD;
        visuals.menu_rounding = ROUND_SM;
        visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
        visuals.window_shadow = egui::epaint::Shadow::NONE;
        visuals.popup_shadow = egui::epaint::Shadow::NONE;

        visuals.widgets.noninteractive.rounding = ROUND_SM;
        visuals.widgets.noninteractive.bg_fill = BG_SURFACE;
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

        visuals.widgets.inactive.rounding = ROUND_SM;
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(28, 32, 42);
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

        visuals.widgets.hovered.rounding = ROUND_SM;
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(44, 50, 64);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(130, 140, 160));
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);

        visuals.widgets.active.rounding = ROUND_SM;
        visuals.widgets.active.bg_fill = Color32::from_rgb(58, 66, 84);
        visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);

        visuals.widgets.open.rounding = ROUND_SM;
        visuals.selection.bg_fill = ACCENT_RED;
        visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);

        ctx.set_visuals(visuals);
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
        self.generation += 1;
        let gen = self.generation;
        self.tmdb_searches.new_connection();
        self.manifest_loading = true;
        self.catalog_queue.clear();
        self.error_text = None;
        self.status_text = "Connessione...".to_string();
        if self.mode != AppMode::Normal {
            self.profiles.clear();
            self.profile_textures.clear();
        }
        self.manifest = None;
        self.resume_items.clear();
        self.resume_positions.clear();
        self.catalog_rows.clear();
        self.page_titles.clear();
        self.page_errors_h.clear();
        self.catalogs_dirty = false;
        self.resume_error = None;
        self.catalog_errors.clear();
        self.items_by_id.clear();
        self.images.clear();
        self.title_logos.clear();
        self.search_results.clear();
        self.search_submitted.clear();
        self.search_error = None;
        self.search_loading = false;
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

        let active_pid = cfg.active_profile_id.clone();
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
        if self.client.is_none() || self.manifest.is_none() {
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
            let gen = self.generation;
            let cc = Arc::clone(client);
            let tx_c = self.tx.clone();
            let ctx_c = ctx.clone();
            thread::spawn(move || {
                let res = cc.fetch_catalog(&media_type, &id);
                let _ = tx_c.send(WorkerMsg::CatalogLoaded {
                    gen,
                    catalog_id: id,
                    res,
                });
                ctx_c.request_repaint();
            });
        }
    }

    fn save_catalogs_if_idle(&mut self, ctx: &egui::Context) {
        if !self.catalogs_dirty || self.is_loading() || self.catalogs_saver.is_some() {
            return;
        }
        let Some(dir) = self.catalogs_dir.clone() else {
            return;
        };
        let Some(manifest) = self.manifest.clone() else {
            return;
        };
        self.catalogs_dirty = false;
        let rows = self.catalog_rows.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.catalogs_saver = Some(thread::spawn(move || {
            cache::save_catalogs_in(&dir, &manifest, &rows);
            let _ = tx.send(WorkerMsg::CatalogsSaved);
            ctx.request_repaint();
        }));
    }

    fn forget_saved_catalogs(&mut self) {
        self.catalogs_dirty = false;
        if let Some(dir) = self.catalogs_dir.as_deref() {
            cache::clear_catalogs_in(dir);
        }
        if self.catalogs_saver.is_some() {
            // The save still in progress would bring back the file once it ends.
            self.catalogs_discard = true;
        }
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

    fn trigger_search(&mut self, ctx: &egui::Context) {
        let q = self.search_query.trim().to_string();
        if q.is_empty() {
            self.search_submitted.clear();
            self.search_results.clear();
            self.search_loading = false;
            self.search_error = None;
            return;
        }
        let Some(ref client) = self.client else {
            return;
        };
        let catalogs = self
            .manifest
            .as_ref()
            .map(|m| m.search_catalogs.clone())
            .unwrap_or_default();

        self.search_gen += 1;
        let sgen = self.search_gen;
        self.latest_search.store(sgen, Ordering::Relaxed);
        self.search_submitted = q.clone();
        self.search_loading = true;
        self.search_error = None;
        self.search_results.clear();
        self.show_detail_modal = false;
        self.show_versions_modal = false;
        if self.view != View::Browse {
            self.view = View::Browse;
        }

        let client = Arc::clone(client);
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let latest = Arc::clone(&self.latest_search);
        thread::spawn(move || {
            // Typing starts a new search after every 180 ms pause, and a replaced
            // search must stop asking catalogs.
            let res = client.search_while(&q, &catalogs, &|| {
                latest.load(Ordering::Relaxed) == sgen
            });
            let _ = tx.send(WorkerMsg::SearchLoaded {
                gen: sgen,
                query: q,
                res,
            });
            ctx.request_repaint();
        });
    }

    fn clear_series_state(&mut self) {
        self.seasons.clear();
        self.seasons_series_id = None;
        self.selected_season_idx = 0;
        self.selected_season_id = None;
        self.episodes.clear();
        self.episodes_loading = false;
        self.episodes_error = None;
        self.selected_episode_id = None;
        self.selected_episode_label = None;
    }

    fn open_detail(&mut self, item_id: String, ctx: &egui::Context) {
        self.selected_item_id = Some(item_id.clone());
        self.show_detail_modal = true;
        self.show_versions_modal = false;
        self.pending_auto_play_item_id = None;
        self.streams.clear();
        self.streams_error = None;
        self.versions_item_id = None;
        self.active_stream_idx = None;
        self.clear_series_state();

        if let Some(item) = self.items_by_id.get(&item_id).cloned() {
            if is_series(&item.media_type) {
                self.load_seasons(&item.id, ctx);
            } else {
                // Prefetch streams silently so clicking "Riproduci" is instant.
                self.prefetch_streams(&item.media_type, &item.id, ctx);
            }
        }
    }

    fn load_seasons(&mut self, series_id: &str, ctx: &egui::Context) {
        self.seasons_series_id = Some(series_id.to_string());
        if let Some(cached) = self.seasons_cache.get(series_id).cloned() {
            self.seasons = cached;
            self.selected_season_idx = 0;
            if let Some(first) = self.seasons.first().cloned() {
                self.load_episodes(series_id, first, ctx);
            } else {
                self.episodes_loading = false;
            }
            return;
        }
        let Some(ref client) = self.client else {
            return;
        };
        self.episodes_loading = true;
        let gen = self.generation;
        let client = Arc::clone(client);
        let series_id = series_id.to_string();
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        thread::spawn(move || {
            let res = client.fetch_seasons(&series_id);
            let all_seasons: Vec<Season> = res
                .as_ref()
                .ok()
                .map(|s| s.iter().take(12).cloned().collect())
                .unwrap_or_default();
            let _ = tx.send(WorkerMsg::SeasonsLoaded {
                gen,
                series_id: series_id.clone(),
                res,
            });
            ctx.request_repaint();
            // Prefetch all seasons' episodes in parallel so season switching is instant.
            for season in all_seasons {
                let c = Arc::clone(&client);
                let sid = series_id.clone();
                let season_id = season.id.clone();
                let tx_e = tx.clone();
                let ctx_e = ctx.clone();
                thread::spawn(move || {
                    let ep_res = c.fetch_episodes(&sid, &season);
                    let _ = tx_e.send(WorkerMsg::EpisodesLoaded {
                        gen,
                        series_id: sid,
                        season_id,
                        res: ep_res,
                    });
                    ctx_e.request_repaint();
                });
            }
        });
    }

    fn load_episodes(&mut self, series_id: &str, season: Season, ctx: &egui::Context) {
        self.episodes_error = None;
        self.streams_error = None;
        self.selected_season_id = Some(season.id.clone());
        let cache_key = format!("{series_id}:{}", season.id);
        if let Some(cached) = self.episodes_cache.get(&cache_key).cloned() {
            self.episodes = cached;
            self.episodes_loading = false;
            self.selected_episode_id = None;
            self.selected_episode_label = None;
            self.streams.clear();
            self.versions_item_id = None;
            return;
        }
        let Some(ref client) = self.client else {
            return;
        };
        // Keep current episodes visible until new season arrives to avoid shrinking/jumping.
        self.episodes_loading = true;
        self.selected_episode_id = None;
        self.selected_episode_label = None;
        self.streams.clear();
        self.versions_item_id = None;

        let gen = self.generation;
        let client = Arc::clone(client);
        let series_id = series_id.to_string();
        let season_id = season.id.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        thread::spawn(move || {
            let res = client.fetch_episodes(&series_id, &season);
            let _ = tx.send(WorkerMsg::EpisodesLoaded {
                gen,
                series_id,
                season_id,
                res,
            });
            ctx.request_repaint();
        });
    }

    fn reload_for_profile(&mut self, profile: Profile, ctx: &egui::Context) {
        let account_changed = (!profile.uuid.is_empty() && profile.uuid != self.uuid)
            || matches!(profile.password.as_deref(), Some(pw) if pw != self.password);
        self.active_profile_id = Some(profile.id);
        if !profile.uuid.is_empty() {
            self.uuid = profile.uuid;
        }
        if let Some(pw) = profile.password {
            self.password = pw;
        }
        self.profile_picked = true;
        self.show_profile_menu = false;
        self.save_preferences();
        if self.manifest.is_some() {
            if self.client.is_some() {
                let client = AioStreamsClient::new(self.current_config())
                    .with_image_cache(self.image_cache.clone());
                self.client = Some(Arc::new(client));
            }
            if account_changed {
                self.read_tmdb_key(ctx);
            }
            self.resume_items.clear();
            self.resume_positions.clear();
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
        for job in jobs {
            let client = Arc::clone(client);
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            thread::spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    fetch_first_image(&client, &job)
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
                        let _ = tx.send(WorkerMsg::ImageFailed { gen, key: job.key });
                    }
                }
                ctx.request_repaint();
            });
        }
    }

    fn prefetch_streams(&mut self, media_type: &str, item_id: &str, ctx: &egui::Context) {
        if self.streams_cache.contains_key(item_id)
            || self.streams_fetching_id.as_deref() == Some(item_id)
        {
            return;
        }
        let Some(ref client) = self.client else {
            return;
        };
        self.streams_fetching_id = Some(item_id.to_string());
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

        if self.streams_fetching_id.as_deref() == Some(item_id) {
            return;
        }
        self.streams_fetching_id = Some(item_id.to_string());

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
                        if self.mode == AppMode::Normal {
                            cache::save_profiles(&profiles);
                        }
                        for p in &profiles {
                            if let Some(ref img) = p.avatar_rgba {
                                let tex =
                                    texture_from_rgba(ctx, &format!("avatar_{}", p.id), img);
                                self.profile_textures.insert(p.id.clone(), tex);
                            }
                        }
                        if self.active_profile_id.is_none() {
                            self.active_profile_id = profiles.first().map(|p| p.id.clone());
                        }
                        self.profiles = profiles;
                        if self.mode != AppMode::SmokeTest
                            && !self.profile_picked
                            && !self.profiles.is_empty()
                        {
                            self.view = View::Profiles;
                        }
                    }
                    Err(e) => {
                        self.error_text = Some(e.clone());
                        self.manifest_loading = false;
                        self.view = View::Login;
                        self.fail_smoke(format!("Profiles error: {e}"), ctx);
                    }
                },
                WorkerMsg::ManifestLoaded { gen, res } if gen == self.generation => match res {
                    Ok(manifest) => {
                        self.error_text = None;
                        self.status_text = format!("{} cataloghi", manifest.catalogs.len());
                        self.save_preferences();
                        self.manifest_loading = false;
                        let first_ids: Vec<String> = manifest
                            .catalogs
                            .iter()
                            .take(FIRST_CATALOGS)
                            .map(|c| c.id.clone())
                            .collect();
                        self.manifest = Some(manifest);
                        for id in first_ids {
                            self.catalog_queue.request(id);
                        }
                        if self.view != View::Player {
                            if self.mode == AppMode::SmokeTest || self.profile_picked {
                                self.view = View::Browse;
                            } else if !self.profiles.is_empty() {
                                self.view = View::Profiles;
                            }
                        }
                        self.start_catalogs(ctx);
                    }
                    Err(e) => {
                        self.manifest_loading = false;
                        self.catalog_queue.clear();
                        self.error_text = Some(format!("Errore connessione: {e}"));
                        self.status_text = format!("Errore: {e}");
                        self.view = View::Login;
                        self.fail_smoke(format!("Manifest error: {e}"), ctx);
                    }
                },
                WorkerMsg::ResumeLoaded {
                    gen,
                    profile_id,
                    res,
                } if gen == self.generation && profile_id == self.active_profile_id => {
                    match res {
                        Ok(items) => {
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
                            self.resume_items = items;
                            self.resume_error = None;
                        }
                        Err(e) => {
                            self.resume_error =
                                Some(format!("Impossibile caricare Continua a guardare. {e}"));
                        }
                    }
                }
                WorkerMsg::CatalogLoaded {
                    gen,
                    catalog_id,
                    res,
                } if gen == self.generation => {
                    self.catalog_queue.finish(&catalog_id);
                    match res {
                        Ok(items) => {
                            self.page_titles.add(&items);
                            self.catalog_errors.remove(&catalog_id);
                            for it in &items {
                                self.items_by_id.insert(it.id.clone(), it.clone());
                            }
                            self.catalog_rows.insert(catalog_id, items);
                            self.catalogs_dirty = true;
                        }
                        Err(e) => {
                            self.fail_smoke(format!("Catalog error: {e}"), ctx);
                            self.catalog_errors.insert(catalog_id, e);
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
                            cache::clear_catalogs_in(dir);
                        }
                    }
                    self.save_catalogs_if_idle(ctx);
                }
                WorkerMsg::SearchLoaded { gen, query, res } if gen == self.search_gen => {
                    self.search_loading = false;
                    match res {
                        Ok(items) => {
                            let mut seen: HashSet<String> =
                                self.search_results.iter().map(|i| i.id.clone()).collect();
                            for it in &items {
                                self.items_by_id.insert(it.id.clone(), it.clone());
                                if seen.insert(it.id.clone()) {
                                    self.search_results.push(it.clone());
                                }
                            }
                            self.search_error = None;
                        }
                        Err(e) => {
                            self.search_error = Some(format!("Errore ricerca '{query}': {e}"));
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
                WorkerMsg::ImageFailed { gen, key } => {
                    if gen == self.generation {
                        self.images.failed(&key);
                    } else {
                        self.images.ended_for_old_connection();
                    }
                }
                WorkerMsg::SeasonsLoaded {
                    gen,
                    series_id,
                    res,
                } if gen == self.generation && self.seasons_series_id.as_deref() == Some(&series_id) => {
                    match res {
                        Ok(seasons) => {
                            self.episodes_error = None;
                            self.seasons_cache.insert(series_id.clone(), seasons.clone());
                            self.seasons = seasons;
                            self.selected_season_idx = 0;
                            if let Some(first) = self.seasons.first().cloned() {
                                // Season 1 episodes are already being fetched in the same worker thread.
                                self.selected_season_id = Some(first.id.clone());
                                let cache_key = format!("{series_id}:{}", first.id);
                                if let Some(cached) = self.episodes_cache.get(&cache_key).cloned() {
                                    self.episodes = cached;
                                    self.episodes_loading = false;
                                } else {
                                    // The worker is fetching them; an earlier failed answer may have set this to false.
                                    self.episodes_loading = true;
                                }
                            } else {
                                self.episodes_loading = false;
                            }
                        }
                        Err(e) => {
                            // If another request already brought the seasons, keep them.
                            if !self.seasons_cache.contains_key(&series_id) {
                                self.episodes_loading = false;
                                self.episodes_error =
                                    Some(format!("Impossibile caricare le stagioni. {e}"));
                            }
                        }
                    }
                }
                WorkerMsg::EpisodesLoaded {
                    gen,
                    series_id,
                    season_id,
                    res,
                } if gen == self.generation && self.seasons_series_id.as_deref() == Some(&series_id) => {
                    let is_current_season = self.selected_season_id.as_deref() == Some(&season_id);
                    if is_current_season {
                        self.episodes_loading = false;
                    }
                    match res {
                        Ok(eps) => {
                            let cache_key = format!("{series_id}:{season_id}");
                            self.episodes_cache.insert(cache_key, eps.clone());
                            if is_current_season {
                                self.episodes_error = None;
                                self.episodes = eps;
                            }
                        }
                        Err(e) => {
                            let cache_key = format!("{series_id}:{season_id}");
                            if is_current_season && !self.episodes_cache.contains_key(&cache_key) {
                                // These episodes belong to the previous season; do not show them under the new one.
                                self.episodes.clear();
                                self.episodes_error =
                                    Some(format!("Impossibile caricare gli episodi. {e}"));
                            }
                        }
                    }
                }
                WorkerMsg::StreamsLoaded { gen, item_id, res } if gen == self.generation => {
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
                            if is_selected || is_auto_play {
                                self.streams_error = None;
                            }
                            self.streams_cache.insert(item_id.clone(), streams.clone());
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
                _ => {}
            }
        }
        self.update_search_ready();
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
            }
            WatchStep::Finished => {
                if let Some((store, profile)) = self.watch_target() {
                    store.remove(&profile, &item_id);
                }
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

        egui::TopBottomPanel::top("navbar")
            .exact_height(60.0)
            .frame(
                egui::Frame::none()
                    .fill(Color32::from_rgba_unmultiplied(10, 12, 16, 248))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(24, 28, 36)))
                    .inner_margin(Margin::symmetric(24.0, 8.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let logo_resp = ui
                        .add(
                            egui::Label::new(
                                RichText::new("STREAMFAST")
                                    .size(22.0)
                                    .strong()
                                    .color(ACCENT_RED),
                            )
                            .sense(egui::Sense::click()),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand);
                    if logo_resp.clicked() && self.manifest.is_some() {
                        self.search_query.clear();
                        self.search_submitted.clear();
                        self.show_detail_modal = false;
                        self.show_versions_modal = false;
                        self.view = View::Browse;
                        self.nav = NavFilter::Home;
                    }

                    ui.add_space(28.0);
                    if self.manifest.is_some() && self.view != View::Profiles {
                        for (label, filter) in [
                            ("Home", NavFilter::Home),
                            ("Film", NavFilter::Movies),
                            ("Serie", NavFilter::Series),
                        ] {
                            let active = self.nav == filter
                                && self.view == View::Browse
                                && self.search_submitted.is_empty();
                            let resp = ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(label)
                                            .size(15.5)
                                            .color(if active { Color32::WHITE } else { TEXT_MUTED })
                                            .strong(),
                                    )
                                    .min_size(Vec2::new(0.0, 34.0))
                                    .fill(if active {
                                        Color32::from_rgb(36, 40, 50)
                                    } else {
                                        Color32::TRANSPARENT
                                    })
                                    .stroke(if active {
                                        Stroke::new(1.0_f32, Color32::from_rgb(66, 74, 92))
                                    } else {
                                        Stroke::NONE
                                    })
                                    .rounding(ROUND_SM),
                                )
                                .on_hover_cursor(CursorIcon::PointingHand);
                            if resp.clicked() {
                                self.nav = filter;
                                self.search_query.clear();
                                self.search_submitted.clear();
                                self.search_results.clear();
                                self.show_detail_modal = false;
                                self.view = View::Browse;
                            }
                            ui.add_space(4.0);
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let active_profile = self
                            .profiles
                            .iter()
                            .find(|p| self.active_profile_id.as_deref() == Some(p.id.as_str()))
                            .cloned();

                        if let Some(ref p) = active_profile {
                            if let Some(tex) = self.profile_textures.get(&p.id) {
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::splat(34.0),
                                    egui::Sense::click(),
                                );
                                let uv = cover_uv(tex.size_vec2(), rect.size());
                                ui.painter().image(tex.id(), rect, uv, Color32::WHITE);
                                if resp.hovered() {
                                    ui.painter().rect_stroke(
                                        rect,
                                        ROUND_SM,
                                        Stroke::new(2.0_f32, Color32::WHITE),
                                    );
                                }
                                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    self.show_profile_menu = !self.show_profile_menu;
                                }
                            } else if ui
                                .button(&p.name)
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.show_profile_menu = !self.show_profile_menu;
                            }
                        } else if self.view != View::Login
                            && ui
                                .button("Connetti")
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                        {
                            self.view = View::Login;
                        }

                        if self.view != View::Login {
                            ui.add_space(10.0);
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Impostazioni")
                                            .size(13.0)
                                            .color(TEXT_MUTED),
                                    )
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                    .rounding(ROUND_SM),
                                )
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.show_detail_modal = false;
                                self.show_versions_modal = false;
                                self.show_settings_modal = true;
                            }
                        }

                        if let Some(ref upd) = self.available_update {
                            ui.add_space(10.0);
                            if self.update_in_progress {
                                ui.label(
                                    RichText::new("Aggiornamento...")
                                        .size(12.5)
                                        .color(TEXT_MUTED),
                                );
                                ui.spinner();
                            } else {
                                let btn = egui::Button::new(
                                    RichText::new(format!("Aggiorna v{}", upd.version))
                                        .size(12.5)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(ACCENT_RED)
                                .stroke(Stroke::NONE)
                                .rounding(ROUND_SM);
                                if ui
                                    .add(btn)
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    run_update = Some(upd.clone());
                                }
                            }
                        }

                        if self.manifest.is_some() && self.view != View::Profiles {
                            ui.add_space(12.0);
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.search_query)
                                    .desired_width(210.0)
                                    .hint_text(
                                        RichText::new("Cerca film o serie...")
                                            .color(PLACEHOLDER_COLOR),
                                    ),
                            );
                            if resp.changed() {
                                self.search_last_change = Some(Instant::now());
                                let q = self.search_query.trim().to_ascii_lowercase();
                                if q.is_empty() {
                                    self.search_submitted.clear();
                                    self.search_results.clear();
                                    self.search_error = None;
                                    self.search_loading = false;
                                } else {
                                    // Instant 0ms local results while remote AIOStreams search loads
                                    self.search_submitted = self.search_query.trim().to_string();
                                    self.search_results = self
                                        .items_by_id
                                        .values()
                                        .filter(|it| it.name.to_ascii_lowercase().contains(&q))
                                        .cloned()
                                        .collect();
                                    self.show_detail_modal = false;
                                    self.show_versions_modal = false;
                                    if self.view != View::Browse {
                                        self.view = View::Browse;
                                    }
                                }
                            }
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                submit_search = true;
                            }
                        }

                        if self.is_loading() || self.search_loading {
                            ui.add_space(8.0);
                            ui.spinner();
                        }
                    });
                });
            });

        if let Some(msg) = self.update_status.clone() {
            let mut dismiss = false;
            egui::TopBottomPanel::top("update_banner")
                .exact_height(28.0)
                .frame(
                    egui::Frame::none()
                        .fill(Color32::from_rgb(28, 34, 46))
                        .inner_margin(Margin::symmetric(24.0, 4.0)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(msg).size(12.5).color(TEXT_PRIMARY));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .small_button("Chiudi")
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                dismiss = true;
                            }
                        });
                    });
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
            self.trigger_search(ctx);
        } else if let Some(changed_at) = self.search_last_change {
            if changed_at.elapsed() >= Duration::from_millis(180) {
                self.search_last_change = None;
                self.trigger_search(ctx);
            } else {
                ctx.request_repaint_after(Duration::from_millis(60));
            }
        }

        if self.show_profile_menu {
            let mut chosen: Option<Profile> = None;
            let mut open_profiles = false;
            let mut open_settings = false;
            let mut logout = false;
            egui::Window::new("Profilo")
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::RIGHT_TOP, Vec2::new(-24.0, 60.0))
                .frame(
                    egui::Frame::none()
                        .fill(BG_SURFACE)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .inner_margin(Margin::same(10.0)),
                )
                .show(ctx, |ui| {
                    ui.set_min_width(190.0);
                    for p in &self.profiles {
                        let selected = self.active_profile_id.as_deref() == Some(p.id.as_str());
                        ui.horizontal(|ui| {
                            if let Some(tex) = self.profile_textures.get(&p.id) {
                                let (r, _) =
                                    ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::hover());
                                ui.painter().image(
                                    tex.id(),
                                    r,
                                    cover_uv(tex.size_vec2(), r.size()),
                                    Color32::WHITE,
                                );
                            }
                            if ui
                                .selectable_label(selected, &p.name)
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                chosen = Some(p.clone());
                            }
                        });
                    }
                    ui.separator();
                    if ui
                        .button("Cambia profilo")
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        open_profiles = true;
                    }
                    if ui
                        .button("Impostazioni")
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        open_settings = true;
                    }
                    if ui
                        .button("Disconnetti / Cambia istanza")
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        logout = true;
                    }
                });
            if let Some(p) = chosen {
                self.reload_for_profile(p, ctx);
            }
            if open_profiles {
                self.show_profile_menu = false;
                self.view = View::Profiles;
            }
            if open_settings {
                self.show_profile_menu = false;
                self.show_detail_modal = false;
                self.show_versions_modal = false;
                self.show_settings_modal = true;
            }
            if logout {
                self.generation = self.generation.wrapping_add(1);
                self.forget_tmdb_key();
                self.manifest_loading = false;
                self.catalog_queue.clear();
                self.show_profile_menu = false;
                self.profile_picked = false;
                self.last_versions.clear();
                self.resume_positions.clear();
                if let Some(ref store) = self.watch_store {
                    store.clear();
                }
                self.watch_tracker = None;
                self.watch_use = None;
                self.play_reports = None;
                if self.mode == AppMode::Normal {
                    config::clear_config();
                    cache::clear_profiles();
                    self.forget_saved_catalogs();
                    cache::clear_last_versions();
                }
                self.forget_saved_images();
                self.view = View::Login;
            }
        }
    }

    fn render_settings_modal(&mut self, ctx: &egui::Context) {
        if !self.show_settings_modal {
            return;
        }
        let screen = ctx.screen_rect();
        let modal_size = egui::vec2(
            900.0_f32.min((screen.width() - 32.0).max(320.0)),
            580.0_f32.min((screen.height() - 32.0).max(260.0)),
        );
        let modal_pos = screen.center() - modal_size * 0.5;
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));

        egui::Area::new(egui::Id::new("settings_modal_scrim"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .interactable(true)
            .show(ctx, |ui| {
                let (_, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(screen, 0.0, SCRIM_COLOR);
                if resp.clicked() {
                    close = true;
                }
            });

        egui::Area::new(egui::Id::new("settings_modal"))
            .order(egui::Order::Foreground)
            .fixed_pos(modal_pos)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(BG_SURFACE)
                    .stroke(egui::Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(ROUND_LG)
                    .inner_margin(16.0)
                    .show(ui, |ui| {
                        let inner = modal_size - egui::vec2(32.0, 32.0);
                        ui.set_min_size(inner);
                        ui.set_max_size(inner);

                        let mut changed = false;

                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(200.0, ui.available_height()),
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new("VISIONE")
                                            .small()
                                            .color(PLACEHOLDER_COLOR)
                                            .strong(),
                                    );
                                    for (idx, label) in [
                                        (0usize, "Riproduzione"),
                                        (1, "Lettore"),
                                        (2, "Audio"),
                                        (3, "Sottotitoli"),
                                    ] {
                                        if ui
                                            .selectable_label(self.settings_tab == idx, label)
                                            .on_hover_cursor(CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            self.settings_tab = idx;
                                        }
                                    }

                                    ui.add_space(12.0);
                                    ui.label(
                                        egui::RichText::new("ASPETTO E STILE")
                                            .small()
                                            .color(PLACEHOLDER_COLOR)
                                            .strong(),
                                    );
                                    for (idx, label) in [(4usize, "Esplorazione")] {
                                        if ui
                                            .selectable_label(self.settings_tab == idx, label)
                                            .on_hover_cursor(CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            self.settings_tab = idx;
                                        }
                                    }

                                    ui.add_space(12.0);
                                    ui.label(
                                        egui::RichText::new("APP")
                                            .small()
                                            .color(PLACEHOLDER_COLOR)
                                            .strong(),
                                    );
                                    for (idx, label) in [
                                        (5usize, "Account"),
                                        (6, "Cache"),
                                        (7, "Informazioni"),
                                    ] {
                                        if ui
                                            .selectable_label(self.settings_tab == idx, label)
                                            .on_hover_cursor(CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            self.settings_tab = idx;
                                        }
                                    }
                                },
                            );

                            ui.separator();

                            let right_size = ui.available_size();
                            ui.allocate_ui_with_layout(
                                right_size,
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                    ui.horizontal(|ui| {
                                        let title = match self.settings_tab {
                                            0 => "Riproduzione",
                                            1 => "Lettore",
                                            2 => "Audio",
                                            3 => "Sottotitoli",
                                            4 => "Esplorazione",
                                            5 => "Account",
                                            6 => "Cache",
                                            _ => "Informazioni",
                                        };
                                        ui.label(
                                            egui::RichText::new(title)
                                                .size(18.0)
                                                .family(title_font_family(ctx))
                                                .color(Color32::WHITE),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new(" X ").strong(),
                                                        )
                                                        .fill(BG_CARD)
                                                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                                        .rounding(ROUND_SM),
                                                    )
                                                    .on_hover_cursor(CursorIcon::PointingHand)
                                                    .clicked()
                                                {
                                                    close = true;
                                                }
                                            },
                                        );
                                    });
                                    ui.separator();
                                    ui.add_space(8.0);
                                    egui::ScrollArea::vertical()
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| {
                                            self.render_settings_tab_content(
                                                ui,
                                                ctx,
                                                &mut changed,
                                                &mut close,
                                            );
                                        });
                                },
                            );
                        });

                        if changed {
                            self.save_preferences();
                        }
                        if close {
                            self.show_settings_modal = false;
                        }
                    });
            });
    }

    fn render_settings_tab_content(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        changed: &mut bool,
        close: &mut bool,
    ) {
        match self.settings_tab {
            0 => {
                if ui
                    .checkbox(
                        &mut self.auto_play_first_stream,
                        "Riproduci automaticamente la prima versione",
                    )
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .changed()
                {
                    *changed = true;
                }
            }
            1 => {
                ui.label(
                    RichText::new(format!("Volume iniziale: {}%", self.default_volume))
                        .color(TEXT_MUTED),
                );
                if ui
                    .add(egui::Slider::new(&mut self.default_volume, 0..=100))
                    .changed()
                {
                    self.volume = self.default_volume as f32;
                    self.player.set_volume(self.volume as f64);
                    *changed = true;
                }

                ui.add_space(12.0);
                let backend_name = self.player.capabilities().backend_name.to_string();
                ui.label(format!("Backend attivo: {backend_name}"));

                if backend_name != "libmpv" {
                    ui.add_space(8.0);
                    if self.libmpv_installing {
                        ui.spinner();
                    } else if ui
                        .button("Installa libmpv (codec universali)")
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.install_libmpv_async(ctx);
                    }
                }
            }
            2 => {
                let width = ui.available_width();
                let mut selection_changed = false;

                egui::ComboBox::from_id_salt("pref_audio_lang")
                    .width(width)
                    .selected_text(self.default_audio_lang.clone())
                    .show_ui(ui, |ui| {
                        for &lang in AUDIO_LANG_OPTIONS {
                            if ui
                                .selectable_value(
                                    &mut self.default_audio_lang,
                                    lang.to_string(),
                                    lang,
                                )
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .changed()
                            {
                                selection_changed = true;
                            }
                        }
                    });

                if selection_changed {
                    *changed = true;
                }
            }
            3 => {
                let width = ui.available_width();
                let mut selection_changed = false;

                egui::ComboBox::from_id_salt("pref_sub_lang")
                    .width(width)
                    .selected_text(self.default_sub_lang.clone())
                    .show_ui(ui, |ui| {
                        for &lang in SUB_LANG_OPTIONS {
                            if ui
                                .selectable_value(
                                    &mut self.default_sub_lang,
                                    lang.to_string(),
                                    lang,
                                )
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .changed()
                            {
                                selection_changed = true;
                            }
                        }
                    });

                if selection_changed {
                    *changed = true;
                }
            }
            4 => {
                ui.label(RichText::new("Cataloghi con numeroni Top 10").color(TEXT_MUTED));
                ui.add_space(6.0);
                egui::ComboBox::from_id_salt("top10_mode_combo")
                    .width(ui.available_width())
                    .selected_text(match self.top10_mode.as_str() {
                        "auto" => "Automatico",
                        "manual" => "Manuale",
                        _ => "Disattivato",
                    })
                    .show_ui(ui, |ui| {
                        for (value, label) in [
                            ("off", "Disattivato"),
                            ("auto", "Automatico"),
                            ("manual", "Manuale"),
                        ] {
                            if ui
                                .selectable_value(&mut self.top10_mode, value.to_string(), label)
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .changed()
                            {
                                *changed = true;
                            }
                        }
                    });
                if self.top10_mode == "manual" {
                    if let Some(ref m) = self.manifest {
                        ui.add_space(8.0);
                        for cat in &m.catalogs {
                            let mut checked = self.top10_catalog_ids.contains(&cat.id);
                            if ui.checkbox(&mut checked, &cat.name).changed() {
                                if checked {
                                    if !self.top10_catalog_ids.contains(&cat.id) {
                                        self.top10_catalog_ids.push(cat.id.clone());
                                    }
                                } else {
                                    self.top10_catalog_ids.retain(|id| id != &cat.id);
                                }
                                *changed = true;
                            }
                        }
                    }
                }
                // DISABLED: "Etichette sui poster" checkbox — phase 1.3
                // Original intent: turn labels on the posters ("Nuova uscita", "Con X", ...) on and off.
                // Why disabled: nothing draws the labels, so the option had no effect.
                // Re-enable if: the poster labels are drawn and read `poster_labels_enabled`.
            }
            5 => {
                if let Some(p) = self
                    .profiles
                    .iter()
                    .find(|p| self.active_profile_id.as_deref() == Some(p.id.as_str()))
                {
                    ui.label(
                        RichText::new(format!("Profilo attivo: {}", p.name)).color(Color32::WHITE),
                    );
                    ui.add_space(8.0);
                }
                if ui
                    .button("Cambia profilo")
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    self.profile_picked = false;
                    self.view = View::Profiles;
                    *close = true;
                }
                ui.add_space(8.0);
                if ui
                    .button("Disconnetti")
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    self.generation = self.generation.wrapping_add(1);
                    self.forget_tmdb_key();
                    self.manifest_loading = false;
                    self.catalog_queue.clear();
                    self.show_profile_menu = false;
                    self.profile_picked = false;
                    self.last_versions.clear();
                    self.resume_positions.clear();
                    if let Some(ref store) = self.watch_store {
                        store.clear();
                    }
                    self.watch_tracker = None;
                    self.watch_use = None;
                    self.play_reports = None;
                    if self.mode == AppMode::Normal {
                        config::clear_config();
                        cache::clear_profiles();
                        self.forget_saved_catalogs();
                        cache::clear_last_versions();
                    }
                    self.forget_saved_images();
                    self.view = View::Login;
                    *close = true;
                }
            }
            6 => {
                if ui
                    .button("Svuota cache")
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    self.forget_saved_catalogs();
                    self.forget_saved_images();
                    self.streams_cache.clear();
                    self.seasons_cache.clear();
                    self.episodes_cache.clear();
                }
            }
            _ => {
                ui.label(format!("Versione: {}", updater::CURRENT_VERSION));
                ui.label(format!(
                    "Backend: {}",
                    self.player.capabilities().backend_name
                ));
                ui.label(format!("Server: {}", self.base_url));
                ui.add_space(10.0);

                if ui
                    .button("Cerca aggiornamenti")
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    self.last_update_check = Instant::now();
                    self.check_update_async(ctx);
                }

                if let Some(ref s) = self.update_status {
                    ui.add_space(6.0);
                    ui.label(s);
                }

                if let Some(upd) = self.available_update.clone() {
                    ui.add_space(6.0);
                    if ui
                        .button(format!("Aggiorna v{}", upd.version))
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.install_update_async(upd, ctx);
                    }
                }

                ui.add_space(10.0);
                ui.add(
                    egui::Label::new(RichText::new(state_text(&self.tmdb_key)).color(TEXT_PRIMARY))
                        .wrap(),
                );
                ui.add(egui::Label::new(RichText::new(KEY_PURPOSE)).wrap());
                ui.add(egui::Label::new(RichText::new(KEY_WHERE)).wrap());
                ui.add(egui::Label::new(RichText::new(KEY_MEMORY)).wrap());
                ui.add_space(10.0);
                if let Some(tex) = self.tmdb_logo_texture(ctx) {
                    let ts = tex.size_vec2();
                    let draw_w = 108.0_f32;
                    let draw_h = if ts.x > 0.0 { draw_w * ts.y / ts.x } else { 0.0 };
                    let (rect, _) = ui.allocate_exact_size(
                        Vec2::new(draw_w, draw_h),
                        egui::Sense::hover(),
                    );
                    ui.painter().image(
                        tex.id(),
                        rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                ui.add(egui::Label::new(RichText::new(ATTRIBUTION)).wrap());
                ui.add(
                    egui::Label::new(RichText::new(ATTRIBUTION_IT).color(TEXT_MUTED)).wrap(),
                );
            }
        }
    }

    fn render_profiles(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut chosen: Option<Profile> = None;
        let avail_w = ui.available_width().max(320.0);
        let avail_h = ui.available_height().max(260.0);

        if self.profiles.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space((avail_h * 0.36).max(60.0));
                ui.label(
                    RichText::new("Chi sta guardando?")
                        .size(32.0)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.add_space(18.0);
                ui.spinner();
                ui.add_space(8.0);
                ui.label(RichText::new("Caricamento profili...").color(TEXT_MUTED));
            });
            return;
        }

        let count = self.profiles.len();
        let gap = 24.0_f32;
        let max_tile = 148.0_f32;
        let min_tile = 88.0_f32;
        let ideal_cols = ((avail_w - 64.0) / (max_tile + gap)).floor().max(1.0) as usize;
        let cols = count.min(ideal_cols).max(1);
        let tile_size = (((avail_w - 64.0) - (cols.saturating_sub(1) as f32 * gap)) / cols as f32)
            .clamp(min_tile, max_tile);

        let rows = count.div_ceil(cols);
        let grid_h = rows as f32 * (tile_size + 40.0) + rows.saturating_sub(1) as f32 * gap;
        let top_pad = ((avail_h - grid_h - 90.0) * 0.42).max(24.0);

        egui::ScrollArea::vertical()
            .id_salt("profiles_scroll")
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(top_pad);
                    ui.label(
                        RichText::new("Chi sta guardando?")
                            .size(34.0)
                            .strong()
                            .color(Color32::WHITE),
                    );
                    ui.add_space(32.0);

                    for row in self.profiles.chunks(cols) {
                        let row_w = row.len() as f32 * tile_size
                            + row.len().saturating_sub(1) as f32 * gap;
                        let side_pad = ((ui.available_width() - row_w) * 0.5).max(16.0);
                        ui.horizontal(|ui| {
                            ui.add_space(side_pad);
                            for (i, p) in row.iter().enumerate() {
                                let (rect, click) = ui.allocate_exact_size(
                                    Vec2::new(tile_size, tile_size + 32.0),
                                    egui::Sense::click(),
                                );
                                let hovered = click.hovered();
                                let img_rect =
                                    Rect::from_min_size(rect.min, Vec2::splat(tile_size));
                                if let Some(tex) = self.profile_textures.get(&p.id) {
                                    let uv = cover_uv(tex.size_vec2(), img_rect.size());
                                    ui.painter().image(
                                        tex.id(),
                                        img_rect,
                                        uv,
                                        if hovered {
                                            Color32::WHITE
                                        } else {
                                            Color32::from_gray(228)
                                        },
                                    );
                                } else {
                                    ui.painter().rect_filled(
                                        img_rect,
                                        Rounding::ZERO,
                                        if hovered { BG_CARD_HOVER } else { BG_CARD },
                                    );
                                    let initial =
                                        p.name.chars().next().unwrap_or('U').to_string();
                                    ui.painter().text(
                                        img_rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        initial,
                                        FontId::proportional(tile_size * 0.36),
                                        Color32::WHITE,
                                    );
                                }
                                ui.painter().rect_stroke(
                                    img_rect,
                                    Rounding::ZERO,
                                    if hovered {
                                        Stroke::new(3.0_f32, Color32::WHITE)
                                    } else {
                                        Stroke::new(1.0_f32, BORDER_SUBTLE)
                                    },
                                );
                                ui.painter().text(
                                    Pos2::new(img_rect.center().x, img_rect.bottom() + 10.0),
                                    egui::Align2::CENTER_TOP,
                                    truncate_text(&p.name, 16),
                                    FontId::proportional(15.0),
                                    if hovered { Color32::WHITE } else { TEXT_MUTED },
                                );
                                if click.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    chosen = Some(p.clone());
                                }
                                if i + 1 < row.len() {
                                    ui.add_space(gap);
                                }
                            }
                        });
                        ui.add_space(gap);
                    }
                });
            });

        if let Some(p) = chosen {
            self.reload_for_profile(p, ctx);
        }
    }

    fn render_login(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut do_connect = false;
        let mut do_mock = false;

        ui.vertical_centered(|ui| {
            let card_h = 430.0_f32;
            ui.add_space(((ui.available_height() - card_h) * 0.42).max(24.0));
            egui::Frame::none()
                .fill(BG_SURFACE)
                .rounding(Rounding::ZERO)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .inner_margin(Margin::same(32.0))
                .show(ui, |ui| {
                    ui.set_width(440.0);
                    ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                        ui.label(
                            RichText::new("STREAMFAST")
                                .size(28.0)
                                .strong()
                                .color(ACCENT_RED),
                        );
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new("Accedi alla tua istanza AIOStreams")
                                .size(13.5)
                                .color(TEXT_MUTED),
                        );
                        ui.add_space(22.0);

                        ui.label(RichText::new("Istanza rapida").size(12.5).color(TEXT_MUTED));
                        ui.add_space(4.0);
                        let current_label = PUBLIC_INSTANCES
                            .get(self.selected_instance_idx)
                            .map(|(lbl, _)| *lbl)
                            .unwrap_or("Personalizzato...");
                        egui::ComboBox::from_id_salt("instance_preset")
                            .width(ui.available_width())
                            .selected_text(current_label)
                            .show_ui(ui, |ui| {
                                for (idx, (label, url)) in PUBLIC_INSTANCES.iter().enumerate() {
                                    let resp = ui
                                        .selectable_value(
                                            &mut self.selected_instance_idx,
                                            idx,
                                            *label,
                                        )
                                        .on_hover_cursor(CursorIcon::PointingHand);
                                    if resp.clicked() && !url.is_empty() {
                                        self.base_url = (*url).to_string();
                                    }
                                }
                            });

                        ui.add_space(12.0);
                        ui.label(RichText::new("URL Istanza").size(12.5).color(TEXT_MUTED));
                        ui.add_space(4.0);
                        let url_resp = ui.add_sized(
                            [ui.available_width(), 36.0],
                            egui::TextEdit::singleline(&mut self.base_url).hint_text(
                                RichText::new("https://esempio.me/jellyfin")
                                    .color(PLACEHOLDER_COLOR),
                            ),
                        );
                        if url_resp.changed() {
                            self.selected_instance_idx = PUBLIC_INSTANCES
                                .iter()
                                .position(|(_, u)| !u.is_empty() && *u == self.base_url.trim())
                                .unwrap_or(0);
                        }

                        ui.add_space(12.0);
                        ui.label(RichText::new("UUID / Username").size(12.5).color(TEXT_MUTED));
                        ui.add_space(4.0);
                        ui.add_sized(
                            [ui.available_width(), 36.0],
                            egui::TextEdit::singleline(&mut self.uuid).hint_text(
                                RichText::new("Inserisci UUID").color(PLACEHOLDER_COLOR),
                            ),
                        );

                        ui.add_space(12.0);
                        ui.label(RichText::new("Password").size(12.5).color(TEXT_MUTED));
                        ui.add_space(4.0);
                        let pw_resp = ui.add_sized(
                            [ui.available_width(), 36.0],
                            egui::TextEdit::singleline(&mut self.password)
                                .password(true)
                                .hint_text(
                                    RichText::new("Inserisci password").color(PLACEHOLDER_COLOR),
                                ),
                        );
                        if pw_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            do_connect = true;
                        }

                        if let Some(ref err) = self.error_text {
                            ui.add_space(12.0);
                            ui.label(
                                RichText::new(err)
                                    .color(Color32::from_rgb(255, 110, 110))
                                    .size(12.5),
                            );
                        }

                        ui.add_space(22.0);
                        ui.horizontal(|ui| {
                            let connect_btn = egui::Button::new(
                                RichText::new("Connetti")
                                    .size(14.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(ACCENT_RED)
                            .stroke(Stroke::NONE)
                            .rounding(Rounding::ZERO)
                            .min_size(Vec2::new(150.0, 40.0));
                            if ui
                                .add(connect_btn)
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                do_connect = true;
                            }

                            ui.add_space(10.0);
                            let mock_btn = egui::Button::new(
                                RichText::new("Demo Mock").size(14.0).color(TEXT_PRIMARY),
                            )
                            .fill(Color32::from_rgb(36, 40, 50))
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .rounding(Rounding::ZERO)
                            .min_size(Vec2::new(120.0, 40.0));
                            if ui
                                .add(mock_btn)
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                do_mock = true;
                            }

                            if self.is_loading() {
                                ui.add_space(10.0);
                                ui.spinner();
                            }
                        });

                        ui.add_space(14.0);
                        ui.label(
                            RichText::new(format!(
                                "StreamFast v{} — Credenziali salvate automaticamente in locale",
                                updater::CURRENT_VERSION
                            ))
                            .size(11.5)
                            .color(PLACEHOLDER_COLOR),
                        );
                    });
                });
        });

        if do_connect {
            self.profile_picked = false;
            self.connect(ctx);
        }
        if do_mock {
            self.start_mock_and_connect(ctx);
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

        let out = egui::ScrollArea::vertical()
            .id_salt(("browse_scroll", self.nav, search_active))
            .auto_shrink([false, false])
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                let content_top = ui.cursor().top();
                ui.add_space(12.0);

                // Remote search results
                if search_active {
                    ui.horizontal(|ui| {
                        ui.add_space(24.0);
                        ui.label(
                            RichText::new(format!("Risultati per \"{}\"", self.search_submitted))
                                .size(24.0)
                                .strong()
                                .color(Color32::WHITE),
                        );
                    });
                    ui.add_space(16.0);

                    if self.search_loading {
                        ui.horizontal(|ui| {
                            ui.add_space(24.0);
                            ui.spinner();
                            ui.label(RichText::new("Ricerca su AIOStreams...").color(TEXT_MUTED));
                        });
                    } else if let Some(ref err) = self.search_error {
                        ui.horizontal(|ui| {
                            ui.add_space(24.0);
                            ui.label(
                                RichText::new(err).color(Color32::from_rgb(255, 120, 120)),
                            );
                        });
                    } else if self.search_results.is_empty() {
                        ui.horizontal(|ui| {
                            ui.add_space(24.0);
                            ui.label(
                                RichText::new("Nessun risultato trovato.").color(TEXT_MUTED),
                            );
                        });
                    } else {
                        let results = self.search_results.clone();
                        if let Some(id) = draw_poster_grid(ui, &results, &mut self.images) {
                            open_detail_id = Some(id);
                        }
                    }
                    ui.add_space(28.0);
                    return;
                }

                // Large Hero Banner using real Backdrop (fallback to contain-fitted Poster so nothing is cropped!)
                if let Some(ref hero) = hero_item {
                    let w = (ui.available_width() - 48.0).max(520.0);
                    ui.horizontal(|ui| {
                        ui.add_space(24.0);
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(w, HERO_H), egui::Sense::hover());
                        let p = ui.painter();
                        p.rect_filled(rect, Rounding::ZERO, BG_HERO);

                        let priority = if rect.intersects(ui.clip_rect()) {
                            Some(Priority::Featured)
                        } else if rect.intersects(near_rect(ui)) {
                            Some(Priority::Near)
                        } else {
                            None
                        };
                        if let Some(priority) = priority {
                            self.images.want(
                                ImageKind::Backdrop,
                                &hero.id,
                                hero.backdrop.as_slice(),
                                priority,
                            );
                            self.images.want(
                                ImageKind::Logo,
                                &hero.id,
                                hero.logo.as_slice(),
                                priority,
                            );
                            if self.images.get(ImageKind::Backdrop, &hero.id).is_none() {
                                self.images.want(
                                    ImageKind::Poster,
                                    &hero.id,
                                    hero.poster.as_slice(),
                                    priority,
                                );
                            }
                            if priority != Priority::Near {
                                self.images.note_missing(
                                    ImageKind::Backdrop,
                                    &hero.id,
                                    hero.backdrop.as_slice(),
                                );
                                self.images.note_missing(
                                    ImageKind::Logo,
                                    &hero.id,
                                    hero.logo.as_slice(),
                                );
                            }
                        }

                        let loaded_backdrop = if priority.is_some() {
                            self.images.get(ImageKind::Backdrop, &hero.id)
                        } else {
                            None
                        };
                        if let Some(tex) = loaded_backdrop {
                            let art_w = (w * 0.72).max(400.0);
                            let art_rect = Rect::from_min_max(
                                Pos2::new(rect.right() - art_w, rect.top()),
                                rect.right_bottom(),
                            );
                            let uv = cover_uv(tex.size_vec2(), art_rect.size());
                            p.image(tex.id(), art_rect, uv, Color32::WHITE);
                            paint_horizontal_gradient(
                                p,
                                Rect::from_min_max(
                                    art_rect.left_top(),
                                    Pos2::new(art_rect.left() + art_w * 0.58, rect.bottom()),
                                ),
                                BG_HERO,
                                Color32::from_rgba_unmultiplied(BG_HERO.r(), BG_HERO.g(), BG_HERO.b(), 0),
                            );
                            paint_vertical_gradient(
                                p,
                                Rect::from_min_max(
                                    Pos2::new(art_rect.left(), rect.bottom() - 140.0),
                                    rect.right_bottom(),
                                ),
                                Color32::from_rgba_unmultiplied(BG_HERO.r(), BG_HERO.g(), BG_HERO.b(), 0),
                                BG_HERO,
                            );
                        } else if priority.is_some() {
                            if let Some(tex) = self.images.get(ImageKind::Poster, &hero.id) {
                                // Fit full poster without cropping faces until backdrop arrives
                                let ts = tex.size_vec2();
                                let aspect = if ts.y > 0.0 { ts.x / ts.y } else { 0.67 };
                                let draw_h = HERO_H;
                                let draw_w = (draw_h * aspect).min(w * 0.52);
                                let art_rect = Rect::from_min_max(
                                    Pos2::new(rect.right() - draw_w - 28.0, rect.top()),
                                    Pos2::new(rect.right() - 28.0, rect.bottom()),
                                );
                                p.image(
                                    tex.id(),
                                    art_rect,
                                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                                paint_horizontal_gradient(
                                    p,
                                    Rect::from_min_max(
                                        art_rect.left_top(),
                                        Pos2::new(art_rect.left() + draw_w * 0.45, rect.bottom()),
                                    ),
                                    BG_HERO,
                                    Color32::from_rgba_unmultiplied(BG_HERO.r(), BG_HERO.g(), BG_HERO.b(), 0),
                                );
                                paint_vertical_gradient(
                                    p,
                                    Rect::from_min_max(
                                        Pos2::new(art_rect.left(), rect.bottom() - 120.0),
                                        art_rect.right_bottom(),
                                    ),
                                    Color32::from_rgba_unmultiplied(BG_HERO.r(), BG_HERO.g(), BG_HERO.b(), 0),
                                    BG_HERO,
                                );
                            }
                        }

                        p.rect_stroke(rect, Rounding::ZERO, Stroke::new(1.0_f32, BORDER_SUBTLE));

                        let (title_look, title_logo) = if priority.is_some() {
                            let logo_tex = self.images.get(ImageKind::Logo, &hero.id).cloned();
                            let logo_cannot = self.images.cannot_come(
                                ImageKind::Logo,
                                &hero.id,
                                hero.logo.as_slice(),
                            );
                            let look = self.title_logos.look(
                                &hero.id,
                                !logo_cannot,
                                logo_tex.is_some(),
                                logo_cannot,
                                Instant::now(),
                            );
                            (look, logo_tex)
                        } else {
                            (TitleLook::Name, None)
                        };

                        let text_rect = Rect::from_min_max(
                            rect.left_top() + Vec2::new(44.0, 96.0),
                            Pos2::new(rect.left() + (w * 0.50).max(340.0), rect.bottom() - 36.0),
                        );
                        #[allow(deprecated)]
                        ui.allocate_ui_at_rect(text_rect, |ui| {
                            ui.vertical(|ui| {
                                ui.set_max_width(text_rect.width());
                                let mut title_job = egui::text::LayoutJob::default();
                                RichText::new(&hero.name)
                                    .size(42.0)
                                    .strong()
                                    .color(Color32::WHITE)
                                    .append_to(
                                        &mut title_job,
                                        ui.style(),
                                        egui::FontSelection::Default,
                                        ui.text_valign(),
                                    );
                                title_job.wrap.max_width = ui.available_width();
                                title_job.wrap.max_rows = 3;
                                let name_galley = ui.fonts(|f| f.layout_job(title_job));
                                show_title(
                                    ui,
                                    name_galley,
                                    &title_look,
                                    title_logo.as_ref(),
                                    &hero.name,
                                    BANNER_LOGO_MAX,
                                );
                                ui.add_space(10.0);
                                let mut meta = Vec::new();
                                meta.push(
                                    if is_series(&hero.media_type) {
                                        "Serie"
                                    } else {
                                        "Film"
                                    }
                                    .to_string(),
                                );
                                if let Some(ref yr) = hero.release_info {
                                    meta.push(yr.clone());
                                }
                                if let Some(ref r) = hero.imdb_rating {
                                    meta.push(format!("IMDb {r}"));
                                }
                                ui.label(
                                    RichText::new(meta.join("  |  "))
                                        .size(14.5)
                                        .color(TEXT_MUTED),
                                );
                                ui.add_space(16.0);
                                if let Some(ref desc) = hero.description {
                                    let desc_text = truncate_text(desc, 260);
                                    let desc_color = Color32::from_rgb(224, 228, 236);
                                    let desc_widget = egui::WidgetText::from(
                                        RichText::new(&desc_text).size(15.0).color(desc_color),
                                    );
                                    let full_galley = desc_widget.clone().into_galley(
                                        ui,
                                        Some(egui::TextWrapMode::Wrap),
                                        ui.available_width(),
                                        egui::FontSelection::Default,
                                    );
                                    let budget = text_rect.bottom()
                                        - ui.cursor().top()
                                        - 28.0
                                        - 44.0
                                        - ui.spacing().item_spacing.y;
                                    let mut used = 0.0_f32;
                                    let mut fit_rows = 0usize;
                                    for row in &full_galley.rows {
                                        if used + row.height() > budget {
                                            break;
                                        }
                                        used += row.height();
                                        fit_rows += 1;
                                    }
                                    let total_rows = full_galley.rows.len();
                                    if fit_rows >= total_rows {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(desc_text)
                                                    .size(15.0)
                                                    .color(desc_color),
                                            )
                                            .wrap(),
                                        );
                                    } else if fit_rows > 0 {
                                        let mut job = desc_widget.into_layout_job(
                                            ui.style(),
                                            egui::FontSelection::Default,
                                            ui.text_valign(),
                                        );
                                        job.wrap.max_width = ui.available_width();
                                        job.wrap.max_rows = fit_rows;
                                        ui.add(egui::Label::new(job).wrap());
                                    }
                                }
                                ui.add_space(28.0);
                                ui.horizontal(|ui| {
                                    let play_btn = egui::Button::new(
                                        RichText::new("Riproduci")
                                            .size(15.5)
                                            .strong()
                                            .color(Color32::BLACK),
                                    )
                                    .fill(Color32::WHITE)
                                    .stroke(Stroke::NONE)
                                    .rounding(Rounding::ZERO)
                                    .min_size(Vec2::new(146.0, 44.0));
                                    if ui
                                        .add(play_btn)
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        play_item = Some(hero.clone());
                                    }

                                    ui.add_space(12.0);
                                    let info_btn = egui::Button::new(
                                        RichText::new("Altre info")
                                            .size(15.5)
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(Color32::from_rgba_unmultiplied(64, 70, 86, 220))
                                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(100, 108, 128)))
                                    .rounding(Rounding::ZERO)
                                    .min_size(Vec2::new(124.0, 44.0));
                                    if ui
                                        .add(info_btn)
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        open_detail_id = Some(hero.id.clone());
                                    }
                                });
                            });
                        });
                    });
                    ui.add_space(32.0);
                }

                // Error for "Continua a guardare" (only on Home)
                if self.nav == NavFilter::Home {
                    if let Some(ref err) = self.resume_error {
                        draw_load_error(ui, err);
                        ui.add_space(16.0);
                    }
                }

                // Continue Watching row (16:9 landscape cards, synced per profile; click starts the remembered version)
                if self.nav == NavFilter::Home {
                    let pid = self.active_profile_id.clone();
                    let resume_copy: Vec<CatalogItem> = self
                        .resume_items
                        .iter()
                        .filter(|it| !self.resume_removing.contains(&(pid.clone(), it.id.clone())))
                        .cloned()
                        .collect();
                    if !resume_copy.is_empty() {
                        if let Some(id) = draw_landscape_row(
                            ui,
                            "resume_row",
                            "Continua a guardare",
                            &resume_copy,
                            &mut self.images,
                            &mut self.row_scroll_offsets,
                        ) {
                            if let Some(it) = self.items_by_id.get(&id).cloned() {
                                play_item = Some(it);
                                play_from_resume = true;
                            }
                        }
                        ui.add_space(30.0);
                    }
                }

                // Film / Serie page: full grid; Home: big horizontal rows with hidden scrollbars + arrows
                if self.nav != NavFilter::Home {
                    let want_series = self.nav == NavFilter::Series;
                    ui.horizontal(|ui| {
                        ui.add_space(24.0);
                        ui.label(
                            RichText::new(if self.nav == NavFilter::Movies {
                                "Film"
                            } else {
                                "Serie TV"
                            })
                            .size(28.0)
                            .strong()
                            .color(Color32::WHITE),
                        );
                    });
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
                    for text in &error_texts {
                        draw_load_error(ui, text);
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
                    if grid_empty && page_loading {
                        ui.vertical_centered(|ui| {
                            ui.add_space(60.0);
                            ui.spinner();
                            ui.label(RichText::new("Caricamento cataloghi...").color(TEXT_MUTED));
                        });
                    } else if grid_empty {
                        if error_texts.is_empty() && self.manifest.is_some() {
                            ui.horizontal(|ui| {
                                ui.add_space(24.0);
                                ui.label(
                                    RichText::new(if want_series {
                                        "Nessuna serie disponibile nei cataloghi caricati."
                                    } else {
                                        "Nessun film disponibile nei cataloghi caricati."
                                    })
                                    .color(TEXT_MUTED),
                                );
                            });
                        }
                    } else if let Some(id) =
                        draw_poster_grid(ui, self.page_titles.titles(want_series), &mut self.images)
                    {
                        open_detail_id = Some(id);
                    }
                    let clip = ui.clip_rect();
                    let end_near =
                        grid_empty || ui.cursor().top() < clip.bottom() + clip.height();
                    if end_near {
                        for cat in page_catalogs
                            .iter()
                            .filter(|c| {
                                !self.catalog_rows.contains_key(&c.id)
                                    && !self.catalog_errors.contains_key(&c.id)
                            })
                            .take(FIRST_CATALOGS)
                        {
                            near.push(cat.id.clone());
                        }
                    }
                    if !grid_empty && !near.is_empty() {
                        ui.vertical_centered(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new("Caricamento altri titoli...").color(TEXT_MUTED),
                            );
                        });
                    }
                    ui.add_space(24.0);
                } else {
                    let error_texts = self.catalog_error_texts(&catalogs, self.is_loading());
                    let common_error = self
                        .common_catalog_error(&catalogs)
                        .filter(|text| error_texts.iter().any(|(_, t)| t == text));
                    if let Some(ref text) = common_error {
                        draw_load_error(ui, text);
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
                    } else {
                        let none_loaded = catalogs
                            .iter()
                            .all(|c| !self.catalog_rows.contains_key(&c.id));
                        if none_loaded && self.is_loading() && error_texts.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.add_space(80.0);
                                ui.spinner();
                                ui.label(
                                    RichText::new("Caricamento cataloghi...").color(TEXT_MUTED),
                                );
                            });
                        }
                        let clip = ui.clip_rect();
                        let clip_h = clip.height();
                        let near_clip = Rect::from_min_max(
                            Pos2::new(clip.min.x, clip.min.y - clip_h),
                            Pos2::new(clip.max.x, clip.max.y + clip_h),
                        );
                        for cat in &catalogs {
                            let show_top10 = should_show_top10(
                                &self.top10_mode,
                                &self.top10_catalog_ids,
                                &cat.id,
                                &cat.name,
                            );
                            if let Some(items) = self.catalog_rows.get(&cat.id) {
                                if items.is_empty() {
                                    continue;
                                }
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
                                    self.catalog_modal = Some((cat.id.clone(), cat.name.clone()));
                                }
                                ui.add_space(30.0);
                            } else if let Some((_, text)) =
                                error_texts.iter().find(|(id, _)| id == &cat.id)
                            {
                                draw_load_error(ui, text);
                                ui.add_space(30.0);
                            } else {
                                if !self.catalog_errors.contains_key(&cat.id) {
                                    let top = ui.cursor().top();
                                    let row_rect = Rect::from_min_size(
                                        Pos2::new(0.0, top),
                                        Vec2::new(1.0, CATALOG_ROW_H),
                                    );
                                    if row_rect.intersects(near_clip) {
                                        near.push(cat.id.clone());
                                    }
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
                                ui.add_space(30.0);
                            }
                        }
                    }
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
        }

        if !search_active && self.client.is_some() && self.manifest.is_some() {
            self.catalog_queue.keep_waiting(|id| near.contains(id));
            for id in &near {
                self.catalog_queue.request(id.clone());
            }
            self.start_catalogs(ctx);
            self.save_catalogs_if_idle(ctx);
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

    fn render_catalog_modal(&mut self, ctx: &egui::Context) {
        let Some((cat_id, cat_name)) = self.catalog_modal.clone() else {
            return;
        };
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape))
            && !self.show_detail_modal
            && !self.show_versions_modal
            && !self.show_settings_modal;
        let mut open_detail_id: Option<String> = None;

        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("catalog_modal_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(rect, Rounding::ZERO, SCRIM_COLOR);
                if resp.clicked()
                    && !self.show_detail_modal
                    && !self.show_versions_modal
                    && !self.show_settings_modal
                {
                    close = true;
                }
            });

        let modal_w = (screen.width() - 64.0)
            .clamp(360.0, 1180.0)
            .min((screen.width() - 24.0).max(240.0));
        let modal_h = (screen.height() - 56.0)
            .clamp(320.0, 860.0)
            .min((screen.height() - 24.0).max(240.0));
        let items = self.catalog_rows.get(&cat_id).cloned().unwrap_or_default();

        egui::Area::new(egui::Id::new("catalog_modal_box"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(BG_SURFACE)
                    .rounding(ROUND_LG)
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(76, 84, 100)))
                    .inner_margin(Margin::symmetric(0.0, 16.0))
                    .show(ui, |ui| {
                        ui.set_width(modal_w);
                        ui.set_max_height(modal_h);

                        ui.horizontal(|ui| {
                            ui.add_space(24.0);
                            ui.label(
                                RichText::new(&cat_name)
                                    .size(24.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                            ui.label(
                                RichText::new(format!("({} titoli)", items.len()))
                                    .size(13.5)
                                    .color(TEXT_MUTED),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add_space(24.0);
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("X")
                                                .size(14.0)
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(BG_CARD)
                                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                        .rounding(ROUND_SM)
                                        .min_size(Vec2::splat(32.0)),
                                    )
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    close = true;
                                }
                            });
                        });
                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(12.0);

                        egui::ScrollArea::vertical()
                            .id_salt(("catalog_modal_scroll", &cat_id))
                            .max_height((modal_h - 84.0).max(160.0))
                            .show(ui, |ui| {
                                if let Some(id) =
                                    draw_poster_grid(ui, &items, &mut self.images)
                                {
                                    open_detail_id = Some(id);
                                }
                            });
                    });
            });

        if close {
            self.catalog_modal = None;
        }
        if let Some(id) = open_detail_id {
            self.open_detail(id, ctx);
        }
    }

    fn render_detail_modal(&mut self, ctx: &egui::Context) {
        if !self.show_detail_modal {
            return;
        }
        let Some(item_id) = self.selected_item_id.clone() else {
            self.show_detail_modal = false;
            return;
        };
        let Some(item) = self.items_by_id.get(&item_id).cloned() else {
            self.show_detail_modal = false;
            return;
        };

        let header_picture = want_wide_picture(&mut self.images, &item);
        self.images.want(
            ImageKind::Logo,
            &item.id,
            item.logo.as_slice(),
            Priority::Featured,
        );
        self.images
            .note_missing(ImageKind::Logo, &item.id, item.logo.as_slice());

        let logo_tex = self.images.get(ImageKind::Logo, &item.id).cloned();
        let logo_cannot = self
            .images
            .cannot_come(ImageKind::Logo, &item.id, item.logo.as_slice());
        let title_look = self.title_logos.look(
            &item.id,
            !logo_cannot,
            logo_tex.is_some(),
            logo_cannot,
            Instant::now(),
        );

        let series_mode = is_series(&item.media_type);
        let mut close = !self.show_versions_modal && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut fetch_movie_versions = false;
        let mut next_season: Option<(usize, Season)> = None;
        let mut clicked_ep: Option<Episode> = None;
        let mut switch_detail_id: Option<String> = None;

        let screen = ctx.screen_rect();
        // Scrim MUST be strictly BELOW the modal box (Middle < Foreground) so clicks work!
        egui::Area::new(egui::Id::new("detail_modal_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(rect, Rounding::ZERO, SCRIM_COLOR);
                if resp.clicked() && !self.show_versions_modal && !self.show_settings_modal {
                    close = true;
                }
            });

        let modal_w = (screen.width() - 48.0)
            .clamp(320.0, 860.0)
            .min((screen.width() - 16.0).max(200.0));
        let modal_h = (screen.height() - 40.0)
            .clamp(300.0, 820.0)
            .min((screen.height() - 16.0).max(200.0));
        let bd_h = if series_mode {
            240.0_f32
        } else {
            (modal_h * 0.42).clamp(210.0, 320.0)
        };

        egui::Area::new(egui::Id::new("detail_modal_box"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(BG_SURFACE)
                    .rounding(Rounding::ZERO)
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(76, 84, 100)))
                    .inner_margin(Margin::ZERO)
                    .show(ui, |ui| {
                        ui.set_width(modal_w);
                        ui.set_max_height(modal_h);

                        // Keep scrolled content from painting past the sheet's edges.
                        ui.visuals_mut().clip_rect_margin = 0.0;
                        egui::ScrollArea::vertical()
                            .id_salt(("detail_modal_scroll", &item.id))
                            .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
                            .max_height(modal_h)
                            .show(ui, |ui| {
                                // Top backdrop header with smooth fade
                                let (top_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(modal_w, bd_h),
                                    egui::Sense::hover(),
                                );
                                let p = ui.painter();
                                p.rect_filled(top_rect, Rounding::ZERO, BG_HERO);

                                if let Some(tex) = header_picture.as_ref() {
                                    // Bias vertical crop upward (0.20) so actors' faces are never clipped.
                                    let uv = cover_uv_biased(tex.size_vec2(), top_rect.size(), 0.20);
                                    p.image(tex.id(), top_rect, uv, Color32::WHITE);
                                }
                                paint_vertical_gradient(
                                    p,
                                    Rect::from_min_max(
                                        Pos2::new(top_rect.left(), top_rect.bottom() - 160.0),
                                        top_rect.right_bottom(),
                                    ),
                                    Color32::from_rgba_unmultiplied(
                                        BG_SURFACE.r(),
                                        BG_SURFACE.g(),
                                        BG_SURFACE.b(),
                                        0,
                                    ),
                                    BG_SURFACE,
                                );

                                // Close button top-right
                                let close_rect = Rect::from_min_size(
                                    Pos2::new(top_rect.right() - 46.0, top_rect.top() + 14.0),
                                    Vec2::splat(32.0),
                                );
                                let c_resp = ui.interact(
                                    close_rect,
                                    egui::Id::new("detail_close_btn"),
                                    egui::Sense::click(),
                                );
                                p.rect_filled(
                                    close_rect,
                                    Rounding::ZERO,
                                    if c_resp.hovered() {
                                        ACCENT_RED
                                    } else {
                                        Color32::from_rgba_unmultiplied(18, 21, 28, 210)
                                    },
                                );
                                p.text(
                                    close_rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "X",
                                    FontId::proportional(14.0),
                                    Color32::WHITE,
                                );
                                if c_resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    close = true;
                                }

                                // Title & Play CTA over bottom of backdrop
                                let cta_rect = Rect::from_min_max(
                                    Pos2::new(top_rect.left() + 28.0, top_rect.bottom() - 104.0),
                                    Pos2::new(top_rect.right() - 28.0, top_rect.bottom() - 8.0),
                                );
                                #[allow(deprecated)]
                                ui.allocate_ui_at_rect(cta_rect, |ui| {
                                    ui.set_max_width(cta_rect.width());
                                    ui.vertical(|ui| {
                                        let max_chars =
                                            (cta_rect.width() / 15.0).floor().max(16.0) as usize;
                                        let title_text = truncate_text(&item.name, max_chars);
                                        let mut title_job = egui::text::LayoutJob::default();
                                        RichText::new(&title_text)
                                            .size(26.0)
                                            .strong()
                                            .color(Color32::WHITE)
                                            .append_to(
                                                &mut title_job,
                                                ui.style(),
                                                egui::FontSelection::Default,
                                                ui.text_valign(),
                                            );
                                        title_job.wrap.max_width = ui.available_width();
                                        title_job.wrap.max_rows = 1;
                                        title_job.wrap.break_anywhere = true;
                                        let name_galley =
                                            ui.fonts(|f| f.layout_job(title_job));
                                        show_title(
                                            ui,
                                            name_galley,
                                            &title_look,
                                            logo_tex.as_ref(),
                                            &item.name,
                                            SHEET_LOGO_MAX,
                                        );
                                        ui.add_space(8.0);
                                        if !series_mode {
                                            ui.horizontal(|ui| {
                                                let btn = egui::Button::new(
                                                    RichText::new("Riproduci")
                                                        .size(14.5)
                                                        .strong()
                                                        .color(Color32::BLACK),
                                                )
                                                .fill(Color32::WHITE)
                                                .stroke(Stroke::NONE)
                                                .rounding(Rounding::ZERO)
                                                .min_size(Vec2::new(144.0, 38.0));
                                                if ui
                                                    .add(btn)
                                                    .on_hover_cursor(CursorIcon::PointingHand)
                                                    .clicked()
                                                {
                                                    fetch_movie_versions = true;
                                                }
                                            });
                                        }
                                    });
                                });

                                // Meta + overview
                                ui.add_space(6.0);
                                egui::Frame::none()
                                    .inner_margin(Margin::symmetric(28.0, 6.0))
                                    .show(ui, |ui| {
                                        let mut meta = Vec::new();
                                        meta.push(
                                            if series_mode { "Serie TV" } else { "Film" }
                                                .to_string(),
                                        );
                                        if let Some(ref yr) = item.release_info {
                                            meta.push(yr.clone());
                                        }
                                        if let Some(ref r) = item.imdb_rating {
                                            meta.push(format!("IMDb {r}"));
                                        }
                                        ui.label(
                                            RichText::new(meta.join("  |  "))
                                                .size(13.5)
                                                .color(TEXT_MUTED),
                                        );
                                        ui.add_space(8.0);
                                        if let Some(ref desc) = item.description {
                                            let shown_desc = if series_mode {
                                                desc.clone()
                                            } else {
                                                truncate_text(desc, 340)
                                            };
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(shown_desc)
                                                        .size(13.5)
                                                        .color(Color32::from_rgb(220, 224, 232)),
                                                )
                                                .wrap(),
                                            );
                                        }
                                        if !item.genres.is_empty() || !item.cast.is_empty() {
                                            ui.add_space(8.0);
                                            if !item.cast.is_empty() {
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.label(
                                                        RichText::new("Cast:")
                                                            .size(12.5)
                                                            .color(PLACEHOLDER_COLOR),
                                                    );
                                                    ui.label(
                                                        RichText::new(item.cast.join(", "))
                                                            .size(12.5)
                                                            .color(TEXT_MUTED),
                                                    );
                                                });
                                            }
                                            if !item.genres.is_empty() {
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.label(
                                                        RichText::new("Generi:")
                                                            .size(12.5)
                                                            .color(PLACEHOLDER_COLOR),
                                                    );
                                                    ui.label(
                                                        RichText::new(item.genres.join(", "))
                                                            .size(12.5)
                                                            .color(TEXT_MUTED),
                                                    );
                                                });
                                            }
                                        }

                                        // Series Seasons Dropdown & Episodes
                                        if series_mode {
                                            ui.add_space(20.0);
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new("Episodi")
                                                        .size(20.0)
                                                        .strong()
                                                        .color(Color32::WHITE),
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        if !self.seasons.is_empty() {
                                                            let cur_name = self
                                                                .seasons
                                                                .get(self.selected_season_idx)
                                                                .map(|s| s.name.as_str())
                                                                .unwrap_or("Stagione");
                                                            egui::ComboBox::from_id_salt(
                                                                "detail_season_dropdown",
                                                            )
                                                            .selected_text(cur_name)
                                                            .width(160.0)
                                                            .show_ui(ui, |ui| {
                                                                for (idx, s) in
                                                                    self.seasons.iter().enumerate()
                                                                {
                                                                    if ui
                                                                        .selectable_label(
                                                                            idx == self
                                                                                .selected_season_idx,
                                                                            &s.name,
                                                                        )
                                                                        .on_hover_cursor(
                                                                            CursorIcon::PointingHand,
                                                                        )
                                                                        .clicked()
                                                                    {
                                                                        next_season =
                                                                            Some((idx, s.clone()));
                                                                    }
                                                                }
                                                            });
                                                        }
                                                    },
                                                );
                                            });
                                            ui.add_space(12.0);

                                            if self.episodes_loading {
                                                ui.horizontal(|ui| {
                                                    ui.spinner();
                                                    ui.label(
                                                        RichText::new("Caricamento episodi...")
                                                            .color(TEXT_MUTED),
                                                    );
                                                });
                                            } else if let Some(ref err) = self.episodes_error {
                                                ui.label(
                                                    RichText::new(err).color(Color32::from_rgb(
                                                        255, 120, 120,
                                                    )),
                                                );
                                            } else if self.episodes.is_empty() {
                                                ui.label(
                                                    RichText::new("Nessun episodio disponibile.")
                                                        .color(TEXT_MUTED),
                                                );
                                            } else {
                                                let row_w = ui.available_width();
                                                let season_key = format!(
                                                    "{}:{}",
                                                    item.id,
                                                    self.selected_season_id
                                                        .as_deref()
                                                        .unwrap_or("default")
                                                );
                                                let has_more = self.episodes.len() > 10;
                                                let is_expanded =
                                                    self.expanded_seasons.contains(&season_key);
                                                let visible_count = if has_more && !is_expanded {
                                                    10
                                                } else {
                                                    self.episodes.len()
                                                };
                                                for (idx, ep) in
                                                    self.episodes.iter().take(visible_count).enumerate()
                                                {
                                                    let inner_pad = Margin::symmetric(14.0, 12.0);
                                                    let mut prepared = egui::Frame::none()
                                                        .fill(BG_CARD)
                                                        .stroke(Stroke::new(
                                                            1.0_f32,
                                                            BORDER_SUBTLE,
                                                        ))
                                                        .rounding(ROUND_SM)
                                                        .inner_margin(inner_pad)
                                                        .outer_margin(Margin {
                                                            left: 0.0,
                                                            right: 0.0,
                                                            top: 0.0,
                                                            bottom: 12.0,
                                                        })
                                                        .begin(ui);
                                                    {
                                                        let ui = &mut prepared.content_ui;
                                                        let content_w = (row_w - 28.0).max(200.0);
                                                        ui.set_width(content_w);
                                                        ui.horizontal(|ui| {
                                                            ui.spacing_mut().item_spacing.x = 14.0;
                                                            let (num_rect, _) = ui
                                                                .allocate_exact_size(
                                                                    Vec2::new(26.0, 76.0),
                                                                    egui::Sense::hover(),
                                                                );
                                                            ui.painter().text(
                                                                num_rect.center(),
                                                                egui::Align2::CENTER_CENTER,
                                                                format!("{}", ep.episode_number),
                                                                FontId::proportional(18.0),
                                                                TEXT_MUTED,
                                                            );

                                                            let (thumb_rect, _) = ui
                                                                .allocate_exact_size(
                                                                    Vec2::new(134.0, 76.0),
                                                                    egui::Sense::hover(),
                                                                );
                                                            let episode_priority =
                                                                if thumb_rect.intersects(ui.clip_rect()) {
                                                                    Some(Priority::Featured)
                                                                } else if thumb_rect.intersects(near_rect(ui)) {
                                                                    Some(Priority::Near)
                                                                } else {
                                                                    None
                                                                };
                                                            if let Some(priority) = episode_priority {
                                                                self.images.want(
                                                                    ImageKind::Episode,
                                                                    &ep.id,
                                                                    ep.image_url.as_slice(),
                                                                    priority,
                                                                );
                                                                if priority != Priority::Near {
                                                                    self.images.note_missing(
                                                                        ImageKind::Episode,
                                                                        &ep.id,
                                                                        ep.image_url.as_slice(),
                                                                    );
                                                                }
                                                                let episode_tex = self
                                                                    .images
                                                                    .get(ImageKind::Episode, &ep.id);
                                                                let stand_in = self
                                                                    .images
                                                                    .get(ImageKind::Backdrop, &item.id)
                                                                    .or_else(|| {
                                                                        self.images.get(
                                                                            ImageKind::Poster,
                                                                            &item.id,
                                                                        )
                                                                    });
                                                                if let Some(tex) = episode_tex.or(stand_in) {
                                                                    let tint = if episode_tex.is_some() {
                                                                        Color32::WHITE
                                                                    } else {
                                                                        Color32::from_gray(165)
                                                                    };
                                                                    ui.painter().image(
                                                                        tex.id(),
                                                                        thumb_rect,
                                                                        cover_uv(
                                                                            tex.size_vec2(),
                                                                            thumb_rect.size(),
                                                                        ),
                                                                        tint,
                                                                    );
                                                                } else {
                                                                    ui.painter().rect_filled(
                                                                        thumb_rect,
                                                                        ROUND_SM,
                                                                        Color32::from_gray(30),
                                                                    );
                                                                }
                                                            }
                                                            let row_hovered = ui
                                                                .ctx()
                                                                .pointer_hover_pos()
                                                                .map(|p| {
                                                                    thumb_rect
                                                                        .expand2(Vec2::new(
                                                                            content_w, 12.0,
                                                                        ))
                                                                        .contains(p)
                                                                })
                                                                .unwrap_or(false);
                                                            if row_hovered {
                                                                ui.painter().rect_filled(
                                                                    thumb_rect,
                                                                    Rounding::ZERO,
                                                                    Color32::from_rgba_unmultiplied(
                                                                        0, 0, 0, 110,
                                                                    ),
                                                                );
                                                                ui.painter().circle_filled(
                                                                    thumb_rect.center(),
                                                                    18.0,
                                                                    Color32::from_rgba_unmultiplied(
                                                                        18, 21, 28, 210,
                                                                    ),
                                                                );
                                                                draw_icon_play(
                                                                    ui.painter(),
                                                                    thumb_rect.center()
                                                                        + Vec2::new(1.0, 0.0),
                                                                    Color32::WHITE,
                                                                );
                                                            }

                                                            let text_w = (content_w
                                                                - 26.0
                                                                - 134.0
                                                                - 28.0)
                                                                .max(120.0);
                                                            ui.vertical(|ui| {
                                                                ui.set_width(text_w);
                                                                ui.set_max_width(text_w);
                                                                let runtime_text = ep
                                                                    .runtime_minutes
                                                                    .map(format_duration_minutes);
                                                                let runtime_w = runtime_text
                                                                    .as_deref()
                                                                    .map(|rt| {
                                                                        ui.painter()
                                                                            .layout_no_wrap(
                                                                                rt.to_string(),
                                                                                FontId::proportional(
                                                                                    12.5,
                                                                                ),
                                                                                TEXT_MUTED,
                                                                            )
                                                                            .size()
                                                                            .x
                                                                            + 10.0
                                                                    })
                                                                    .unwrap_or(0.0);
                                                                let title_w = if runtime_w > 0.0 {
                                                                    (text_w - runtime_w - 6.0)
                                                                        .max(60.0)
                                                                } else {
                                                                    text_w
                                                                };
                                                                let mut title_center_y = 0.0_f32;
                                                                let mut rt_right = 0.0_f32;
                                                                ui.horizontal(|ui| {
                                                                    ui.spacing_mut()
                                                                        .item_spacing
                                                                        .x = 6.0;
                                                                    let title_out = ui
                                                                        .allocate_ui_with_layout(
                                                                            Vec2::new(title_w, 0.0),
                                                                            Layout::top_down(
                                                                                Align::LEFT,
                                                                            ),
                                                                            |ui| {
                                                                                ui.set_max_width(
                                                                                    title_w,
                                                                                );
                                                                                ui.add(
                                                                                    egui::Label::new(
                                                                                        RichText::new(
                                                                                            truncate_text(
                                                                                                &ep.name,
                                                                                                72,
                                                                                            ),
                                                                                        )
                                                                                        .family(
                                                                                            title_font_family(ui.ctx()),
                                                                                        )
                                                                                        .size(14.5)
                                                                                        .color(
                                                                                            Color32::WHITE,
                                                                                        ),
                                                                                    )
                                                                                    .wrap(),
                                                                                );
                                                                            },
                                                                        );
                                                                    title_center_y =
                                                                        title_out.response.rect.top()
                                                                            + 9.5;
                                                                    if runtime_w > 0.0 {
                                                                        let (r, _) = ui
                                                                            .allocate_exact_size(
                                                                                Vec2::new(
                                                                                    runtime_w, 19.0,
                                                                                ),
                                                                                egui::Sense::hover(),
                                                                            );
                                                                        rt_right = r.right();
                                                                    }
                                                                });
                                                                if let Some(ref rt) = runtime_text {
                                                                    ui.painter().text(
                                                                        Pos2::new(
                                                                            rt_right,
                                                                            title_center_y,
                                                                        ),
                                                                        egui::Align2::RIGHT_CENTER,
                                                                        rt,
                                                                        FontId::proportional(12.5),
                                                                        TEXT_MUTED,
                                                                    );
                                                                }
                                                                let desc_text = ep
                                                                    .description
                                                                    .as_deref()
                                                                    .filter(|s| {
                                                                        !s.trim().is_empty()
                                                                    })
                                                                    .map(|s| truncate_text(s, 175))
                                                                    .or_else(|| {
                                                                        ep.premiere_date
                                                                            .as_deref()
                                                                            .map(|d| {
                                                                                format!(
                                                                                    "In arrivo: {d}"
                                                                                )
                                                                            })
                                                                    });
                                                                if let Some(d) = desc_text {
                                                                    ui.add_space(4.0);
                                                                    ui.add(
                                                                        egui::Label::new(
                                                                            RichText::new(d)
                                                                                .size(12.5)
                                                                                .color(TEXT_MUTED),
                                                                        )
                                                                        .wrap(),
                                                                    );
                                                                }
                                                            });
                                                        });
                                                    }
                                                    let card_rect = prepared
                                                        .content_ui
                                                        .min_rect()
                                                        .expand2(Vec2::new(14.0, 12.0));
                                                    let resp = ui.interact(
                                                        card_rect,
                                                        egui::Id::new(("ep_row", idx, &ep.id)),
                                                        egui::Sense::click(),
                                                    );
                                                    if resp.hovered() {
                                                        prepared.frame.fill = BG_CARD_HOVER;
                                                        prepared.frame.stroke =
                                                            Stroke::new(1.0_f32, Color32::WHITE);
                                                    }
                                                    prepared.end(ui);
                                                    if resp
                                                        .on_hover_cursor(CursorIcon::PointingHand)
                                                        .clicked()
                                                    {
                                                        clicked_ep = Some(ep.clone());
                                                    }
                                                }
                                                if has_more {
                                                    ui.add_space(4.0);
                                                    let (div_rect, _) = ui.allocate_exact_size(
                                                        Vec2::new(row_w, 36.0),
                                                        egui::Sense::hover(),
                                                    );
                                                    let cy = div_rect.center().y;
                                                    let cx = div_rect.center().x;
                                                    let btn_r = 16.0_f32;
                                                    let line_stroke =
                                                        Stroke::new(1.0_f32, BORDER_SUBTLE);
                                                    let p = ui.painter();
                                                    p.line_segment(
                                                        [
                                                            Pos2::new(div_rect.left(), cy),
                                                            Pos2::new(cx - btn_r - 8.0, cy),
                                                        ],
                                                        line_stroke,
                                                    );
                                                    p.line_segment(
                                                        [
                                                            Pos2::new(cx + btn_r + 8.0, cy),
                                                            Pos2::new(div_rect.right(), cy),
                                                        ],
                                                        line_stroke,
                                                    );
                                                    let btn_rect = Rect::from_center_size(
                                                        Pos2::new(cx, cy),
                                                        Vec2::splat(btn_r * 2.0),
                                                    );
                                                    let btn_resp = ui.interact(
                                                        btn_rect,
                                                        egui::Id::new(("ep_expand", &season_key)),
                                                        egui::Sense::click(),
                                                    );
                                                    p.circle_filled(
                                                        Pos2::new(cx, cy),
                                                        btn_r,
                                                        if btn_resp.hovered() {
                                                            BG_CARD_HOVER
                                                        } else {
                                                            BG_CARD
                                                        },
                                                    );
                                                    p.circle_stroke(
                                                        Pos2::new(cx, cy),
                                                        btn_r,
                                                        Stroke::new(
                                                            1.2_f32,
                                                            if btn_resp.hovered() {
                                                                Color32::WHITE
                                                            } else {
                                                                Color32::from_rgb(130, 140, 160)
                                                            },
                                                        ),
                                                    );
                                                    let chev_s = Stroke::new(2.0_f32, Color32::WHITE);
                                                    let dy = if is_expanded { -3.0 } else { 3.0 };
                                                    p.line_segment(
                                                        [
                                                            Pos2::new(cx - 5.5, cy - dy),
                                                            Pos2::new(cx, cy + dy),
                                                        ],
                                                        chev_s,
                                                    );
                                                    p.line_segment(
                                                        [
                                                            Pos2::new(cx, cy + dy),
                                                            Pos2::new(cx + 5.5, cy - dy),
                                                        ],
                                                        chev_s,
                                                    );
                                                    if btn_resp
                                                        .on_hover_cursor(CursorIcon::PointingHand)
                                                        .clicked()
                                                    {
                                                        if is_expanded {
                                                            self.expanded_seasons
                                                                .remove(&season_key);
                                                        } else {
                                                            self.expanded_seasons
                                                                .insert(season_key);
                                                        }
                                                    }
                                                }
                                            }
                                        }

                                        // "Altri titoli simili" shown on both Movies and Series (after episodes).
                                        let similar =
                                            select_similar_movies(&item, &self.items_by_id, 8);
                                        if !similar.is_empty() {
                                            ui.add_space(20.0);
                                            ui.label(
                                                RichText::new("Altri titoli simili")
                                                    .size(18.0)
                                                    .strong()
                                                    .color(Color32::WHITE),
                                            );
                                            ui.add_space(10.0);
                                            let avail_w = ui.available_width();
                                            let gap = 14.0_f32;
                                            let aspect = POSTER_W / POSTER_H;
                                            let cols = ((avail_w + gap) / (96.0 + gap))
                                                .floor()
                                                .clamp(1.0, 4.0);
                                            let sim_w = ((avail_w - gap * (cols - 1.0)) / cols)
                                                .floor();
                                            let sim_h = (sim_w / aspect).round();
                                            let near = near_rect(ui);
                                            for chunk in similar.chunks(cols as usize) {
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = gap;
                                                    for sim in chunk {
                                                        if draw_poster_card(
                                                            ui,
                                                            sim,
                                                            &mut self.images,
                                                            ImageKind::Poster,
                                                            Priority::Featured,
                                                            near,
                                                            sim_w,
                                                            sim_h,
                                                        ) {
                                                            switch_detail_id = Some(sim.id.clone());
                                                        }
                                                    }
                                                });
                                                ui.add_space(14.0);
                                            }
                                        }
                                        ui.add_space(20.0);
                                    });
                            });
                    });
            });

        if let Some(next_id) = switch_detail_id {
            self.open_detail(next_id, ctx);
            return;
        }
        if close {
            self.show_detail_modal = false;
            if !self.show_versions_modal {
                self.selected_episode_id = None;
                self.selected_episode_label = None;
            }
        }
        if fetch_movie_versions {
            self.selected_episode_id = None;
            self.selected_episode_label = None;
            let yr = item.release_info.as_deref().unwrap_or("");
            self.load_streams(&item.media_type, &item.id, &item.name, yr, ctx);
        }
        if let Some((idx, s)) = next_season {
            self.selected_season_idx = idx;
            self.load_episodes(&item.id, s, ctx);
        }
        if let Some(ep) = clicked_ep {
            let lbl = format!("S{:02}E{:02} · {}", ep.season_number, ep.episode_number, ep.name);
            let yr = item.release_info.as_deref().unwrap_or("");
            self.selected_episode_id = Some(ep.id.clone());
            self.selected_episode_label = Some(lbl.clone());
            self.load_streams("series", &ep.id, &lbl, yr, ctx);
        }
    }

    fn render_versions_modal(&mut self, ctx: &egui::Context) {
        if !self.show_versions_modal {
            self.versions_scroll_pending = true;
            return;
        }
        let last_idx: Option<usize> = match self.versions_item_id.as_deref() {
            Some(item_id) => self
                .last_version_for(item_id)
                .and_then(|last| find_last_version(&self.streams, last)),
            None => None,
        };
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut chosen: Option<(usize, StreamVersion)> = None;
        let mut do_refresh = false;

        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("versions_modal_backdrop"))
            .order(egui::Order::Tooltip)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                // Lighter scrim so app remains subtly visible
                ui.painter()
                    .rect_filled(rect, Rounding::ZERO, Color32::from_black_alpha(128));
                if resp.clicked() {
                    close = true;
                }
            });

        let modal_w = (screen.width() - 48.0)
            .clamp(320.0, 860.0)
            .min((screen.width() - 16.0).max(200.0));
        let modal_h = (screen.height() - 64.0)
            .clamp(320.0, 740.0)
            .min((screen.height() - 16.0).max(200.0));
        let scroll_h = (modal_h - 150.0).max(160.0);
        let filter_q = self.versions_filter.trim().to_ascii_lowercase();

        egui::Area::new(egui::Id::new("versions_modal_box"))
            .order(egui::Order::Debug)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(BG_SURFACE)
                    .rounding(Rounding::ZERO)
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(84, 92, 108)))
                    .inner_margin(Margin::same(22.0))
                    .show(ui, |ui| {
                        ui.set_width(modal_w);
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(if self.versions_modal_title.is_empty() {
                                        "Scegli versione"
                                    } else {
                                        &self.versions_modal_title
                                    })
                                    .size(21.0)
                                    .strong()
                                    .color(Color32::WHITE),
                                );
                                let sub = if !self.versions_modal_year.is_empty() {
                                    format!(
                                        "{}  ·  {} versioni",
                                        self.versions_modal_year,
                                        self.streams.len()
                                    )
                                } else {
                                    format!("{} versioni", self.streams.len())
                                };
                                ui.label(RichText::new(sub).size(13.0).color(TEXT_MUTED));
                            });
                            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(" X ")
                                                .size(14.0)
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(BG_CARD)
                                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                        .rounding(Rounding::ZERO),
                                    )
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    close = true;
                                }
                                ui.add_space(6.0);
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Aggiorna")
                                                .size(12.5)
                                                .color(TEXT_PRIMARY),
                                        )
                                        .fill(BG_CARD)
                                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                        .rounding(Rounding::ZERO),
                                    )
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    do_refresh = true;
                                }
                            });
                        });

                        ui.add_space(12.0);
                        ui.add_sized(
                            [ui.available_width(), 34.0],
                            egui::TextEdit::singleline(&mut self.versions_filter)
                                .vertical_align(egui::Align::Center)
                                .hint_text(
                                    RichText::new(
                                        "Filtra versioni (es. 4K, 1080p, IT, DV, Atmos)...",
                                    )
                                    .color(PLACEHOLDER_COLOR),
                                ),
                        );
                        ui.add_space(12.0);

                        if self.streams_loading {
                            ui.vertical_centered(|ui| {
                                ui.add_space(60.0);
                                ui.spinner();
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new("Ricerca stream su AIOStreams...")
                                        .color(TEXT_MUTED),
                                );
                                ui.add_space(60.0);
                            });
                        } else if self.streams.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.add_space(60.0);
                                if let Some(ref err) = self.streams_error {
                                    ui.label(
                                        RichText::new(err)
                                            .color(Color32::from_rgb(255, 120, 120)),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new("Nessuna versione trovata.")
                                            .color(TEXT_MUTED),
                                    );
                                }
                                ui.add_space(60.0);
                            });
                        } else {
                            ui.allocate_ui_with_layout(
                                Vec2::new(ui.available_width(), scroll_h),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    egui::ScrollArea::vertical()
                                        .id_salt("versions_modal_scroll")
                                        .scroll_bar_visibility(
                                            ScrollBarVisibility::VisibleWhenNeeded,
                                        )
                                        .max_height(scroll_h)
                                        .show(ui, |ui| {
                                            ui.set_min_height(scroll_h);
                                            let row_w = ui.available_width();
                                            let scroll_pending = self.versions_scroll_pending;
                                            let scroll_target = last_idx.unwrap_or(0);
                                            for (idx, stream) in self.streams.iter().enumerate() {
                                                let combined =
                                                    format!("{} {}", stream.name, stream.title);
                                                if !filter_q.is_empty()
                                                    && !stream_matches_filter(stream, &filter_q)
                                                {
                                                    continue;
                                                }
                                                let active = self.active_stream_idx == Some(idx)
                                                    && self.view == View::Player;
                                                let is_last = last_idx == Some(idx);
                                                let highlighted = active || is_last;
                                                let lines: Vec<String> = stream
                                                    .title
                                                    .lines()
                                                    .map(|l| clean_display_text(l))
                                                    .filter(|l| !l.is_empty())
                                                    .collect();
                                                let headline = lines
                                                    .first()
                                                    .cloned()
                                                    .unwrap_or_else(|| {
                                                        clean_display_text(&stream.name)
                                                    });
                                                let meta_line =
                                                    lines.get(1).cloned().unwrap_or_default();

                                                let mut prepared = egui::Frame::none()
                                                    .fill(if highlighted {
                                                        BG_CARD_HOVER
                                                    } else {
                                                        BG_CARD
                                                    })
                                                    .stroke(Stroke::new(
                                                        1.0_f32,
                                                        if highlighted {
                                                            Color32::WHITE
                                                        } else {
                                                            BORDER_SUBTLE
                                                        },
                                                    ))
                                                    .rounding(Rounding::ZERO)
                                                    .inner_margin(Margin::symmetric(14.0, 12.0))
                                                    .outer_margin(Margin {
                                                        left: 0.0,
                                                        right: 0.0,
                                                        top: 0.0,
                                                        bottom: 10.0,
                                                    })
                                                    .begin(ui);
                                                let play_box;
                                                let copy_box;
                                                {
                                                    let ui = &mut prepared.content_ui;
                                                    let content_w = (row_w - 28.0).max(260.0);
                                                    ui.set_width(content_w);
                                                    let mut pb = Rect::NOTHING;
                                                    let mut cb = Rect::NOTHING;
                                                    ui.horizontal(|ui| {
                                                        ui.spacing_mut().item_spacing.x = 14.0;
                                                        let (p_rect, _) = ui.allocate_exact_size(
                                                            Vec2::splat(36.0),
                                                            egui::Sense::hover(),
                                                        );
                                                        pb = p_rect;

                                                        let mid_w =
                                                            (content_w - 36.0 - 58.0 - 28.0)
                                                                .max(120.0);
                                                        ui.vertical(|ui| {
                                                            ui.set_width(mid_w);
                                                            ui.set_max_width(mid_w);
                                                            ui.label(
                                                                RichText::new(truncate_text(
                                                                    &headline, 76,
                                                                ))
                                                                .size(14.0)
                                                                .strong()
                                                                .color(Color32::WHITE),
                                                            );
                                                            if !meta_line.is_empty() {
                                                                ui.label(
                                                                    RichText::new(truncate_text(
                                                                        &meta_line, 76,
                                                                    ))
                                                                    .size(12.5)
                                                                    .color(TEXT_MUTED),
                                                                );
                                                            }
                                                            ui.add_space(6.0);
                                                            ui.horizontal_wrapped(|ui| {
                                                                ui.spacing_mut().item_spacing =
                                                                    Vec2::new(6.0, 6.0);
                                                                if is_last {
                                                                    badge(
                                                                        ui,
                                                                        "Ultima versione",
                                                                        ACCENT_RED,
                                                                    );
                                                                }
                                                                draw_aiostreams_badges_with_pref(
                                                                    ui,
                                                                    stream,
                                                                    &combined,
                                                                    &self.default_sub_lang,
                                                                );
                                                            });
                                                        });

                                                        // Allocate with Sense::hover() inside content_ui;
                                                        // click interaction is registered AFTER card_rect
                                                        // below so Copia always wins egui's hit test.
                                                        let (c_rect, _) = ui.allocate_exact_size(
                                                            Vec2::new(56.0, 32.0),
                                                            egui::Sense::hover(),
                                                        );
                                                        cb = c_rect;
                                                    });
                                                    play_box = pb;
                                                    copy_box = cb;
                                                }
                                                let card_rect = prepared
                                                    .content_ui
                                                    .min_rect()
                                                    .expand2(Vec2::new(14.0, 12.0));
                                                let resp = ui.interact(
                                                    card_rect,
                                                    egui::Id::new(("stream_row", idx)),
                                                    egui::Sense::click(),
                                                );
                                                let copy_resp = ui.interact(
                                                    copy_box,
                                                    egui::Id::new(("stream_copy", idx)),
                                                    egui::Sense::click(),
                                                );
                                                let copy_hovered = copy_resp.hovered();
                                                let hovered = resp.hovered() && !copy_hovered;
                                                if hovered || highlighted {
                                                    prepared.frame.fill = BG_CARD_HOVER;
                                                    prepared.frame.stroke =
                                                        Stroke::new(1.0_f32, Color32::WHITE);
                                                }
                                                prepared.end(ui);
                                                if scroll_pending
                                                    && !ui.is_sizing_pass()
                                                    && idx == scroll_target
                                                {
                                                    ui.scroll_to_rect_animation(
                                                        card_rect,
                                                        Some(Align::Center),
                                                        egui::style::ScrollAnimation::none(),
                                                    );
                                                }

                                                // Paint Play icon box and Copia button after frame background.
                                                ui.painter().rect_filled(
                                                    play_box,
                                                    Rounding::ZERO,
                                                    if hovered {
                                                        ACCENT_RED
                                                    } else {
                                                        Color32::from_rgb(42, 48, 60)
                                                    },
                                                );
                                                let c = play_box.center();
                                                ui.painter().add(egui::Shape::convex_polygon(
                                                    vec![
                                                        Pos2::new(c.x - 5.0, c.y - 7.0),
                                                        Pos2::new(c.x - 5.0, c.y + 7.0),
                                                        Pos2::new(c.x + 7.0, c.y),
                                                    ],
                                                    Color32::WHITE,
                                                    Stroke::NONE,
                                                ));

                                                ui.painter().rect_filled(
                                                    copy_box,
                                                    Rounding::ZERO,
                                                    if copy_hovered {
                                                        Color32::from_rgb(56, 64, 80)
                                                    } else {
                                                        Color32::from_rgb(32, 36, 46)
                                                    },
                                                );
                                                ui.painter().rect_stroke(
                                                    copy_box,
                                                    Rounding::ZERO,
                                                    Stroke::new(1.0_f32, BORDER_SUBTLE),
                                                );
                                                ui.painter().text(
                                                    copy_box.center(),
                                                    egui::Align2::CENTER_CENTER,
                                                    "Copia",
                                                    FontId::proportional(11.5),
                                                    Color32::WHITE,
                                                );

                                                if copy_resp
                                                    .on_hover_cursor(CursorIcon::PointingHand)
                                                    .clicked()
                                                {
                                                    ctx.copy_text(stream.url.clone());
                                                    self.status_text = "Link copiato".to_string();
                                                } else if resp
                                                    .on_hover_cursor(CursorIcon::PointingHand)
                                                    .clicked()
                                                {
                                                    chosen = Some((idx, stream.clone()));
                                                }
                                            }
                                            if scroll_pending && !ui.is_sizing_pass() {
                                                self.versions_scroll_pending = false;
                                            }
                                        });
                                },
                            );
                        }
                    });
            });

        if do_refresh {
            self.refresh_versions(ctx);
        }
        if close {
            self.show_versions_modal = false;
            self.selected_episode_id = None;
            self.selected_episode_label = None;
        }
        if let Some((idx, s)) = chosen {
            self.open_and_play(&s, Some(idx));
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
            .frame(egui::Frame::none().fill(Color32::BLACK))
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
                        Color32::WHITE,
                    );
                    if let Some(e) = err_msg {
                        let banner_rect = Rect::from_center_size(
                            Pos2::new(outer.center().x, outer.top() + 54.0),
                            Vec2::new((outer.width() - 120.0).clamp(240.0, 620.0), 42.0),
                        );
                        let mut banner_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(banner_rect)
                                .layout(Layout::top_down(Align::Center)),
                        );
                        egui::Frame::none()
                            .fill(Color32::from_rgba_unmultiplied(36, 12, 16, 232))
                            .stroke(Stroke::new(1.0_f32, ACCENT_RED))
                            .inner_margin(Margin::symmetric(12.0, 8.0))
                            .show(&mut banner_ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(e)
                                            .size(13.5)
                                            .color(Color32::from_rgb(255, 132, 132)),
                                    )
                                    .wrap(),
                                );
                            });
                    }
                } else if !has_gl || err_msg.is_some() || status.state == PlaybackState::Loading {
                    let msg_rect = Rect::from_center_size(
                        outer.center(),
                        Vec2::new((outer.width() - 80.0).clamp(280.0, 660.0), 170.0),
                    );
                    #[allow(deprecated)]
                    ui.allocate_ui_at_rect(msg_rect, |ui| {
                        ui.vertical_centered(|ui| {
                            if let Some(e) = err_msg {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(e)
                                            .size(15.0)
                                            .color(Color32::from_rgb(255, 118, 118)),
                                    )
                                    .wrap(),
                                );
                                if !self.streams.is_empty() {
                                    ui.add_space(16.0);
                                    ui.horizontal(|ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Scegli un'altra versione")
                                                        .strong()
                                                        .color(Color32::BLACK),
                                                )
                                                .fill(Color32::WHITE)
                                                .stroke(Stroke::NONE)
                                                .rounding(Rounding::ZERO)
                                                .min_size(Vec2::new(200.0, 38.0)),
                                            )
                                            .on_hover_cursor(CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            self.show_versions_modal = true;
                                        }
                                        if self.player.capabilities().backend_name != "libmpv"
                                            && !self.libmpv_installing
                                        {
                                            ui.add_space(10.0);
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new("Installa libmpv")
                                                            .strong()
                                                            .color(Color32::WHITE),
                                                    )
                                                    .fill(ACCENT_RED)
                                                    .stroke(Stroke::NONE)
                                                    .rounding(Rounding::ZERO)
                                                    .min_size(Vec2::new(150.0, 38.0)),
                                                )
                                                .on_hover_cursor(CursorIcon::PointingHand)
                                                .clicked()
                                            {
                                                trigger_install_mpv = true;
                                            }
                                        }
                                    });
                                }
                            } else {
                                ui.spinner();
                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new("Caricamento video...")
                                        .size(15.0)
                                        .color(TEXT_MUTED),
                                );
                            }
                        });
                    });
                }

                // Floating top & bottom overlays (auto-hide after 3s during playback)
                if show_controls {
                let top_grad = Rect::from_min_max(
                    outer.min,
                    Pos2::new(outer.right(), outer.top() + 72.0),
                );
                paint_vertical_gradient(
                    ui.painter(),
                    top_grad,
                    Color32::from_black_alpha(175),
                    Color32::TRANSPARENT,
                );
                let top_ui_rect = Rect::from_min_max(
                    outer.min + Vec2::new(20.0, 14.0),
                    Pos2::new(outer.right() - 20.0, outer.top() + 56.0),
                );
                #[allow(deprecated)]
                ui.allocate_ui_at_rect(top_ui_rect, |ui| {
                    ui.horizontal(|ui| {
                        let (back_r, back_resp) =
                            ui.allocate_exact_size(Vec2::splat(34.0), egui::Sense::click());
                        draw_icon_back(
                            ui.painter(),
                            back_r.center(),
                            if back_resp.hovered() {
                                ACCENT_RED
                            } else {
                                Color32::WHITE
                            },
                        );
                        if back_resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            exit_player = true;
                        }
                    });
                });

                // Floating bottom gradient overlay (Netflix style with app colors)
                let bot_h = 98.0_f32;
                let bot_rect = Rect::from_min_max(
                    Pos2::new(outer.left(), outer.bottom() - bot_h),
                    outer.right_bottom(),
                );
                paint_vertical_gradient(
                    ui.painter(),
                    bot_rect,
                    Color32::TRANSPARENT,
                    Color32::from_rgba_unmultiplied(10, 12, 16, 232),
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
                let _ = bar_resp.on_hover_cursor(CursorIcon::PointingHand);

                let progress = if dur > 0.0 {
                    (pos / dur).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };
                ui.painter()
                    .rect_filled(bar_rect, Rounding::ZERO, Color32::from_rgb(72, 76, 88));
                let filled_w = bar_rect.width() * progress;
                let filled = Rect::from_min_max(
                    bar_rect.min,
                    Pos2::new(bar_rect.left() + filled_w, bar_rect.bottom()),
                );
                ui.painter().rect_filled(filled, Rounding::ZERO, ACCENT_RED);
                ui.painter().circle_filled(
                    Pos2::new(bar_rect.left() + filled_w, bar_rect.center().y),
                    7.0,
                    ACCENT_RED,
                );
                let remaining_label = if dur.is_finite() && dur > 0.0 {
                    let remaining = (dur - pos).max(0.0);
                    format!("-{}", format_time(remaining))
                } else {
                    "--:--".to_string()
                };
                ui.painter().text(
                    Pos2::new(outer.right() - 24.0, bar_rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    remaining_label,
                    FontId::monospace(13.0),
                    Color32::WHITE,
                );

                // Bottom control row with vector icons, volume, fullscreen
                let ctrl_rect = Rect::from_min_max(
                    Pos2::new(outer.left() + 24.0, outer.bottom() - 44.0),
                    Pos2::new(outer.right() - 24.0, outer.bottom() - 10.0),
                );
                #[allow(deprecated)]
                ui.allocate_ui_at_rect(ctrl_rect, |ui| {
                    ui.horizontal(|ui| {
                        let is_playing = status.state == PlaybackState::Playing;
                        let (pp_r, pp_resp) =
                            ui.allocate_exact_size(Vec2::splat(30.0), egui::Sense::click());
                        let pp_col = if pp_resp.hovered() {
                            ACCENT_RED
                        } else {
                            Color32::WHITE
                        };
                        if is_playing {
                            draw_icon_pause(ui.painter(), pp_r.center(), pp_col);
                        } else {
                            draw_icon_play(ui.painter(), pp_r.center(), pp_col);
                        }
                        if pp_resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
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

                        ui.add_space(4.0);
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("-10s").size(12.5).color(Color32::WHITE),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .rounding(Rounding::ZERO),
                            )
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            seek_delta = Some(-10.0);
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("+10s").size(12.5).color(Color32::WHITE),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .rounding(Rounding::ZERO),
                            )
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            seek_delta = Some(10.0);
                        }

                        ui.add_space(8.0);
                        let (vol_r, vol_resp) =
                            ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::click());
                        draw_icon_volume(
                            ui.painter(),
                            vol_r.center(),
                            self.muted || self.volume <= 0.1,
                            if vol_resp.hovered() {
                                ACCENT_RED
                            } else {
                                Color32::WHITE
                            },
                        );
                        if vol_resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            self.muted = !self.muted;
                            if !self.muted && self.volume <= 0.1 {
                                self.volume = 80.0;
                                self.player.set_volume(self.volume as f64);
                            }
                            self.player.set_muted(self.muted);
                        }
                        ui.spacing_mut().slider_width = 64.0;
                        if ui
                            .add(
                                egui::Slider::new(&mut self.volume, 0.0..=100.0).show_value(false),
                            )
                            .changed()
                        {
                            self.muted = self.volume <= 0.1;
                            self.player.set_volume(self.volume as f64);
                            self.player.set_muted(self.muted);
                        }

                        let left_end = ui.cursor().left() + 12.0;
                        let right_start = ui
                            .with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let (fs_r, fs_resp) =
                                    ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::click());
                                draw_icon_fullscreen(
                                    ui.painter(),
                                    fs_r.center(),
                                    if fs_resp.hovered() {
                                        ACCENT_RED
                                    } else {
                                        Color32::WHITE
                                    },
                                );
                                if fs_resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    toggle_fullscreen = true;
                                }

                                ui.add_space(8.0);
                                if !self.streams.is_empty()
                                    && ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Versioni")
                                                    .size(12.5)
                                                    .color(Color32::WHITE),
                                            )
                                            .fill(if self.show_versions_modal {
                                                ACCENT_RED
                                            } else {
                                                BG_CARD
                                            })
                                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                            .rounding(Rounding::ZERO),
                                        )
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .clicked()
                                {
                                    self.show_versions_modal = !self.show_versions_modal;
                                }

                                ui.add_space(8.0);
                                let sub_tracks = self.player.sub_tracks();
                                let active_sub_label = sub_tracks
                                    .iter()
                                    .find(|t| t.selected)
                                    .map(|t| truncate_text(&t.label, 12))
                                    .unwrap_or_else(|| truncate_text(&self.selected_sub, 12));
                                let mut pick_sub: Option<i64> = None;
                                egui::ComboBox::from_id_salt("player_sub_lang")
                                    .selected_text(format!("Sub: {active_sub_label}"))
                                    .width(104.0)
                                    .show_ui(ui, |ui| {
                                        if sub_tracks.is_empty() {
                                            for lang in SUB_LANG_OPTIONS {
                                                if ui
                                                    .selectable_value(
                                                        &mut self.selected_sub,
                                                        (*lang).to_string(),
                                                        *lang,
                                                    )
                                                    .on_hover_cursor(CursorIcon::PointingHand)
                                                    .clicked()
                                                    && *lang == "Nessuno"
                                                {
                                                    pick_sub = Some(0);
                                                }
                                            }
                                        } else {
                                            let none_sel = !sub_tracks.iter().any(|t| t.selected);
                                            if ui
                                                .selectable_label(none_sel, "Nessuno")
                                                .on_hover_cursor(CursorIcon::PointingHand)
                                                .clicked()
                                            {
                                                pick_sub = Some(0);
                                                self.selected_sub = "Nessuno".to_string();
                                            }
                                            for t in &sub_tracks {
                                                if ui
                                                    .selectable_label(t.selected, &t.label)
                                                    .on_hover_cursor(CursorIcon::PointingHand)
                                                    .clicked()
                                                {
                                                    pick_sub = Some(t.id);
                                                    self.selected_sub = t.label.clone();
                                                }
                                            }
                                        }
                                    });
                                if let Some(id) = pick_sub {
                                    self.player.set_sub_track(id);
                                }

                                ui.add_space(8.0);
                                let audio_tracks = self.player.audio_tracks();
                                let active_audio_label = audio_tracks
                                    .iter()
                                    .find(|t| t.selected)
                                    .map(|t| truncate_text(&t.label, 12))
                                    .unwrap_or_else(|| truncate_text(&self.selected_audio, 12));
                                let mut pick_audio: Option<i64> = None;
                                let audio_resp = egui::ComboBox::from_id_salt("player_audio_lang")
                                    .selected_text(format!("Audio: {active_audio_label}"))
                                    .width(114.0)
                                    .show_ui(ui, |ui| {
                                        if audio_tracks.is_empty() {
                                            for lang in AUDIO_LANG_OPTIONS {
                                                ui.selectable_value(
                                                    &mut self.selected_audio,
                                                    (*lang).to_string(),
                                                    *lang,
                                                )
                                                .on_hover_cursor(CursorIcon::PointingHand);
                                            }
                                        } else {
                                            for t in &audio_tracks {
                                                if ui
                                                    .selectable_label(t.selected, &t.label)
                                                    .on_hover_cursor(CursorIcon::PointingHand)
                                                    .clicked()
                                                {
                                                    pick_audio = Some(t.id);
                                                    self.selected_audio = t.label.clone();
                                                }
                                            }
                                        }
                                    });
                                if let Some(id) = pick_audio {
                                    self.player.set_audio_track(id);
                                }
                                audio_resp.response.rect.left()
                            })
                            .inner;

                        let title_right = (right_start - 8.0).max(left_end);
                        let max_title_px = (title_right - left_end).max(0.0);
                        if let Some(ref title) = self.active_stream_title {
                            if max_title_px >= 60.0 {
                                let title_rect = Rect::from_min_max(
                                    Pos2::new(left_end, ctrl_rect.top()),
                                    Pos2::new(title_right, ctrl_rect.bottom()),
                                );
                                let mut title_ui = ui.new_child(
                                    egui::UiBuilder::new()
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
                                            .size(13.5)
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .truncate(),
                                );
                            }
                        }
                    });
                });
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
            paint_notice(
                ctx,
                text,
                *until,
                Color32::from_rgb(255, 120, 120),
            );
        } else if let Some((text, until)) = &self.info_notice {
            paint_notice(ctx, text, *until, TEXT_MUTED);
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
                    if let Some(it) = self.items_by_id.get_mut(&item_id) {
                        it.progress_percent = None;
                    }
                }
                if matches!(action, ItemAction::Played(_))
                    && profile_id == self.active_profile_id
                {
                    self.resume_positions.remove(&item_id);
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

    fn draw_frame(&mut self, ctx: &egui::Context) {
        self.process_messages(ctx);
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
            let (item_id, title, opened) = {
                let ss = self.start_screen.as_ref().unwrap();
                (ss.item_id.clone(), ss.title.clone(), ss.opened)
            };
            let picture = self.start_screen_picture(&item_id);
            let mut annulla_clicked = false;
            {
                let player = &mut self.player;
                egui::CentralPanel::default()
                    .frame(egui::Frame::none().fill(Color32::BLACK))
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
                self.render_player(ctx, &status);
            } else {
                self.render_top_bar(ctx);
                let current_view = self.view.clone();
                egui::CentralPanel::default()
                    .frame(egui::Frame::none().fill(BG_DARK))
                    .show(ctx, |ui| match current_view {
                        View::Login => self.render_login(ui, ctx),
                        View::Profiles => self.render_profiles(ui, ctx),
                        View::Browse => self.render_browse(ui, ctx),
                        View::Player => {}
                    });
            }

            self.render_catalog_modal(ctx);
            self.render_detail_modal(ctx);
            self.render_versions_modal(ctx);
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

        self.render_notice(ctx);
        self.run_pending_item_action(ctx);
        self.search_missing_pictures(ctx);
        self.load_wanted_images(ctx);
        if self.images.had_gap()
            && self.tmdb_key == TmdbKeyState::Missing
            && !self.tmdb_notice_shown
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
                cache::clear_catalogs_in(dir);
            }
        }
        if self.active_playback_item_id.is_some() {
            let status = self.player.status();
            self.close_playback_and_report(&status, false, None);
        }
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

// A non-Area layer is painted after Areas of the same order, so Order::Debug
// keeps the notice over the versions list too; a painter takes no clicks.
fn paint_notice(ctx: &egui::Context, text: &str, until: Instant, border: Color32) {
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Debug,
        egui::Id::new("action_notice"),
    ));
    let screen = ctx.screen_rect();
    let wrap_width = (screen.width() - 80.0).clamp(160.0, 600.0);
    let galley = painter.layout(
        text.to_string(),
        FontId::proportional(14.0),
        TEXT_PRIMARY,
        wrap_width,
    );
    let box_size = galley.size() + Vec2::splat(32.0);
    let box_rect = Rect::from_min_size(
        Pos2::new(
            screen.center().x - box_size.x / 2.0,
            screen.bottom() - 24.0 - box_size.y,
        ),
        box_size,
    );
    painter.rect_filled(box_rect, Rounding::ZERO, BG_SURFACE);
    painter.rect_stroke(box_rect, Rounding::ZERO, Stroke::new(1.0_f32, border));
    painter.galley(box_rect.min + Vec2::splat(16.0), galley, TEXT_PRIMARY);
    ctx.request_repaint_after(until.saturating_duration_since(Instant::now()));
}

fn draw_load_error(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(24.0);
        ui.set_max_width(ui.available_width() - 24.0);
        // Explicit wrap: labels in a horizontal layout do not wrap by default and
        // long errors would be cut at the window's edge.
        ui.add(
            egui::Label::new(RichText::new(text).color(Color32::from_rgb(255, 120, 120))).wrap(),
        );
    });
}

fn near_rect(ui: &egui::Ui) -> Rect {
    let clip = ui.clip_rect();
    clip.expand2(Vec2::new(NEAR_CARDS_W, clip.height() * 0.5))
}

fn draw_landscape_row(
    ui: &mut egui::Ui,
    row_id: &str,
    title: &str,
    items: &[CatalogItem],
    images: &mut ImageShelf,
    offsets: &mut HashMap<String, f32>,
) -> Option<String> {
    let mut clicked = None;
    let mut delta = 0.0_f32;

    ui.horizontal(|ui| {
        ui.add_space(24.0);
        ui.label(
            RichText::new(title)
                .size(21.0)
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(24.0);
            if ui
                .add(
                    egui::Button::new(RichText::new(">").size(14.0).strong().color(Color32::WHITE))
                        .fill(BG_CARD)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .rounding(Rounding::ZERO)
                        .min_size(Vec2::splat(28.0)),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                delta = 640.0;
            }
            ui.add_space(6.0);
            if ui
                .add(
                    egui::Button::new(RichText::new("<").size(14.0).strong().color(Color32::WHITE))
                        .fill(BG_CARD)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .rounding(Rounding::ZERO)
                        .min_size(Vec2::splat(28.0)),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                delta = -640.0;
            }
        });
    });
    ui.add_space(12.0);

    let step_offset = offsets.get(row_id).copied().unwrap_or(0.0);
    let max_offset =
        ((items.len() as f32 * (LANDSCAPE_W + 14.0)) - (ui.available_width() - 48.0)).max(0.0);
    let new_offset = (step_offset + delta).clamp(0.0, max_offset);
    if delta != 0.0 {
        offsets.insert(row_id.to_string(), new_offset);
    }

    let near = near_rect(ui);
    let mut sa = egui::ScrollArea::horizontal()
        .id_salt(format!("row_{row_id}"))
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
    if delta != 0.0 {
        sa = sa.horizontal_scroll_offset(new_offset);
    }
    let out = sa.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            for item in items {
                if draw_poster_card(
                    ui,
                    item,
                    images,
                    ImageKind::Landscape,
                    Priority::Visible,
                    near,
                    LANDSCAPE_W,
                    LANDSCAPE_H,
                ) {
                    clicked = Some(item.id.clone());
                }
                ui.add_space(14.0);
            }
            ui.add_space(18.0);
        });
    });
    if delta == 0.0 {
        offsets.insert(row_id.to_string(), out.state.offset.x);
    }
    clicked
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

#[allow(clippy::too_many_arguments)]
fn draw_catalog_row(
    ui: &mut egui::Ui,
    row_id: &str,
    title: &str,
    items: Option<&[CatalogItem]>,
    images: &mut ImageShelf,
    offsets: &mut HashMap<String, f32>,
    show_top10: bool,
    open_catalog: &mut bool,
) -> Option<String> {
    let mut clicked = None;
    let mut delta = 0.0_f32;
    let loaded = items.is_some();

    ui.horizontal(|ui| {
        ui.add_space(24.0);
        let family = title_font_family(ui.ctx());
        let galley = ui.painter().layout_no_wrap(
            title.to_string(),
            egui::FontId::new(21.0, family.clone()),
            Color32::PLACEHOLDER,
        );
        let hovered = loaded
            && ui.rect_contains_pointer(egui::Rect::from_min_size(
                ui.cursor().min,
                galley.size(),
            ));
        let mut text = RichText::new(title)
            .size(21.0)
            .strong()
            .family(family)
            .color(if hovered { Color32::WHITE } else { TEXT_PRIMARY });
        if hovered {
            text = text.underline();
        }
        if loaded {
            let header_resp = ui
                .add(egui::Label::new(text).sense(egui::Sense::click()))
                .on_hover_cursor(CursorIcon::PointingHand);
            if header_resp.clicked() {
                *open_catalog = true;
            }
        } else {
            ui.add(egui::Label::new(text));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(24.0);
            let next_resp = ui.add(
                egui::Button::new(RichText::new(">").size(14.0).strong().color(Color32::WHITE))
                    .fill(BG_CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(ROUND_SM)
                    .min_size(Vec2::splat(28.0)),
            );
            if loaded && next_resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                delta = 680.0;
            }
            ui.add_space(6.0);
            let prev_resp = ui.add(
                egui::Button::new(RichText::new("<").size(14.0).strong().color(Color32::WHITE))
                    .fill(BG_CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(ROUND_SM)
                    .min_size(Vec2::splat(28.0)),
            );
            if loaded && prev_resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                delta = -680.0;
            }
        });
    });
    ui.add_space(12.0);

    ui.scope(|ui| {
        let block_size = Vec2::new(ui.available_width(), POSTER_H + 28.0);
        let body_top = ui.cursor().top();
        let body_left = ui.cursor().left();
        let body_rect = Rect::from_min_size(Pos2::new(body_left, body_top), block_size);
        let near = near_rect(ui);
        let near_body = body_rect.intersects(near);
        let Some(items) = items else {
            let (rect, _) = ui.allocate_exact_size(block_size, egui::Sense::hover());
            if !near_body {
                return;
            }
            let painter = ui.painter();
            let mut x = rect.left() + 24.0;
            while x + POSTER_W <= rect.right() {
                let card_rect =
                    Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(POSTER_W, POSTER_H));
                painter.rect_filled(card_rect, Rounding::ZERO, BG_CARD);
                x += POSTER_W + 14.0;
            }
            return;
        };
        if !near_body {
            let _ = ui.allocate_exact_size(block_size, egui::Sense::hover());
            return;
        }

        let rank_pad = if show_top10 { 76.0_f32 } else { 0.0_f32 };
        let shown_items = if show_top10 {
            &items[..items.len().min(10)]
        } else {
            items
        };
        let step_offset = offsets.get(row_id).copied().unwrap_or(0.0);
        let max_offset = ((shown_items.len() as f32 * (POSTER_W + rank_pad + 14.0))
            - (ui.available_width() - 48.0))
            .max(0.0);
        let new_offset = (step_offset + delta).clamp(0.0, max_offset);
        if delta != 0.0 {
            offsets.insert(row_id.to_string(), new_offset);
        }

        let mut sa = egui::ScrollArea::horizontal()
            .id_salt(format!("row_{row_id}"))
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
        if delta != 0.0 {
            sa = sa.horizontal_scroll_offset(new_offset);
        }
        let out = sa.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(24.0);
                for (idx, item) in shown_items.iter().enumerate() {
                    if show_top10 {
                        let (slot_rect, _) = ui.allocate_exact_size(
                            Vec2::new(POSTER_W + rank_pad, POSTER_H + 28.0),
                            egui::Sense::hover(),
                        );
                        let slot_near = slot_rect.intersects(near);
                        if slot_near {
                            let rank_str = (idx + 1).to_string();
                            let rank_size = if idx >= 9 { 155.0_f32 } else { 205.0_f32 };
                            let num_pos =
                                Pos2::new(slot_rect.left() - 6.0, slot_rect.top() + POSTER_H + 4.0);
                            // Hollow outline effect using tiny painter offsets + dark interior fill.
                            {
                                let outline = Color32::from_rgb(108, 114, 128);
                                let p = ui.painter();
                                for (dx, dy) in [
                                    (-2.0, 0.0),
                                    (2.0, 0.0),
                                    (0.0, -2.0),
                                    (0.0, 2.0),
                                    (-1.5, -1.5),
                                    (1.5, -1.5),
                                    (-1.5, 1.5),
                                    (1.5, 1.5),
                                ] {
                                    p.text(
                                        Pos2::new(num_pos.x + dx, num_pos.y + dy),
                                        egui::Align2::LEFT_BOTTOM,
                                        &rank_str,
                                        FontId::proportional(rank_size),
                                        outline,
                                    );
                                }
                                p.text(
                                    num_pos,
                                    egui::Align2::LEFT_BOTTOM,
                                    &rank_str,
                                    FontId::proportional(rank_size),
                                    BG_DARK,
                                );
                            }
                        }
                        let poster_rect = Rect::from_min_size(
                            Pos2::new(slot_rect.left() + rank_pad, slot_rect.top()),
                            Vec2::new(POSTER_W, POSTER_H + 28.0),
                        );
                        #[allow(deprecated)]
                        ui.allocate_ui_at_rect(poster_rect, |ui| {
                            if draw_poster_card(
                                ui,
                                item,
                                images,
                                ImageKind::Poster,
                                Priority::Visible,
                                near,
                                POSTER_W,
                                POSTER_H,
                            ) {
                                clicked = Some(item.id.clone());
                            }
                        });
                        if slot_near {
                            // Crisp red "TOP 10" badge on top-right corner of the poster.
                            let badge_rect = Rect::from_min_size(
                                Pos2::new(poster_rect.right() - 40.0, poster_rect.top() + 8.0),
                                Vec2::new(32.0, 32.0),
                            );
                            let p = ui.painter();
                            p.rect_filled(badge_rect, Rounding::same(4.0), ACCENT_RED);
                            p.text(
                                Pos2::new(badge_rect.center().x, badge_rect.top() + 10.0),
                                egui::Align2::CENTER_CENTER,
                                "TOP",
                                FontId::proportional(9.5),
                                Color32::WHITE,
                            );
                            p.text(
                                Pos2::new(badge_rect.center().x, badge_rect.top() + 22.0),
                                egui::Align2::CENTER_CENTER,
                                "10",
                                FontId::proportional(11.5),
                                Color32::WHITE,
                            );
                        }
                    } else if draw_poster_card(
                        ui,
                        item,
                        images,
                        ImageKind::Poster,
                        Priority::Visible,
                        near,
                        POSTER_W,
                        POSTER_H,
                    ) {
                        clicked = Some(item.id.clone());
                    }
                    ui.add_space(14.0);
                }
                ui.add_space(18.0);
            });
        });
        if delta == 0.0 {
            offsets.insert(row_id.to_string(), out.state.offset.x);
        }
    });
    clicked
}

fn draw_poster_grid(
    ui: &mut egui::Ui,
    items: &[CatalogItem],
    images: &mut ImageShelf,
) -> Option<String> {
    let mut clicked = None;
    let pad_x = 24.0_f32;
    let gap = 16.0_f32;
    let avail = (ui.available_width() - pad_x * 2.0).max(240.0);
    let cols = ((avail + gap) / (196.0 + gap)).round().max(2.0) as usize;
    let card_w = ((avail - gap * (cols.saturating_sub(1) as f32)) / cols as f32)
        .floor()
        .clamp(140.0, 260.0);
    let poster_h = (card_w * (POSTER_H / POSTER_W)).round();
    for chunk in items.chunks(cols) {
        let line_w = pad_x
            + chunk.len() as f32 * card_w
            + gap * (chunk.len().saturating_sub(1) as f32);
        let near = near_rect(ui);
        let line_rect = Rect::from_min_size(ui.cursor().min, Vec2::new(line_w, poster_h + 28.0));
        let line_near = line_rect.intersects(near);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if !line_near {
                let _ = ui.allocate_space(Vec2::new(line_w, poster_h + 28.0));
                return;
            }
            ui.add_space(pad_x);
            for (i, item) in chunk.iter().enumerate() {
                if i > 0 {
                    ui.add_space(gap);
                }
                if draw_poster_card(
                    ui,
                    item,
                    images,
                    ImageKind::Poster,
                    Priority::Visible,
                    near,
                    card_w,
                    poster_h,
                ) {
                    clicked = Some(item.id.clone());
                }
            }
        });
        ui.add_space(20.0);
    }
    clicked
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

fn draw_poster_card(
    ui: &mut egui::Ui,
    item: &CatalogItem,
    images: &mut ImageShelf,
    kind: ImageKind,
    view_priority: Priority,
    near: Rect,
    card_w: f32,
    poster_h: f32,
) -> bool {
    let (id, card_rect) = ui.allocate_space(Vec2::new(card_w, poster_h + 28.0));
    if !card_rect.intersects(near) {
        return false;
    }
    let resp = ui.interact(card_rect, id, egui::Sense::click());
    let p_rect = Rect::from_min_size(card_rect.min, Vec2::new(card_w, poster_h));
    let hovered = resp.hovered();
    let priority = if card_rect.intersects(ui.clip_rect()) {
        view_priority
    } else {
        Priority::Near
    };
    if kind == ImageKind::Landscape {
        images.want(
            ImageKind::Landscape,
            &item.id,
            item.landscape.as_slice(),
            priority,
        );
        if priority != Priority::Near {
            images.note_missing(ImageKind::Landscape, &item.id, item.landscape.as_slice());
        }
    } else {
        images.want(
            ImageKind::Poster,
            &item.id,
            item.poster.as_slice(),
            priority,
        );
    }
    let tex = if kind == ImageKind::Landscape {
        images.get(ImageKind::Landscape, &item.id)
    } else {
        images.get(ImageKind::Poster, &item.id)
    };
    let painter = ui.painter();
    let title_max_chars = (card_w / 7.5).floor().max(10.0) as usize;
    if let Some(tex) = tex {
        let uv = cover_uv(tex.size_vec2(), p_rect.size());
        painter.image(
            tex.id(),
            p_rect,
            uv,
            if hovered {
                Color32::WHITE
            } else {
                Color32::from_gray(236)
            },
        );
    } else {
        painter.rect_filled(p_rect, Rounding::ZERO, BG_CARD);
        painter.with_clip_rect(p_rect).text(
            p_rect.center(),
            egui::Align2::CENTER_CENTER,
            truncate_text(&item.name, title_max_chars),
            FontId::proportional(13.0),
            TEXT_MUTED,
        );
    }
    painter.rect_stroke(
        p_rect,
        Rounding::ZERO,
        if hovered {
            Stroke::new(2.0_f32, Color32::WHITE)
        } else {
            Stroke::new(1.0_f32, Color32::from_rgb(32, 36, 46))
        },
    );
    if let Some(pct) = item.progress_percent {
        let frac = (pct / 100.0).clamp(0.0, 1.0);
        let bg_bar = Rect::from_min_max(
            Pos2::new(p_rect.left(), p_rect.bottom() - 4.0),
            p_rect.right_bottom(),
        );
        let fg_bar = Rect::from_min_max(
            bg_bar.min,
            Pos2::new(bg_bar.left() + bg_bar.width() * frac, bg_bar.bottom()),
        );
        painter.rect_filled(bg_bar, Rounding::ZERO, Color32::from_black_alpha(180));
        painter.rect_filled(fg_bar, Rounding::ZERO, ACCENT_RED);
    }
    painter.with_clip_rect(card_rect).text(
        Pos2::new(card_rect.left() + 2.0, p_rect.bottom() + 6.0),
        egui::Align2::LEFT_TOP,
        truncate_text(&item.name, title_max_chars),
        FontId::proportional(13.5),
        if hovered { Color32::WHITE } else { TEXT_MUTED },
    );
    let item_id_ctx = item.id.clone();
    let has_progress = item.progress_percent.is_some();
    resp.context_menu(|ui| {
        let mut chosen: Option<ItemAction> = None;
        if ui.button("Aggiungi ai preferiti").clicked() {
            chosen = Some(ItemAction::Favorite(true));
        }
        if ui.button("Rimuovi dai preferiti").clicked() {
            chosen = Some(ItemAction::Favorite(false));
        }
        ui.separator();
        if ui.button("Mi piace").clicked() {
            chosen = Some(ItemAction::Like(Some(true)));
        }
        if ui.button("Non mi piace").clicked() {
            chosen = Some(ItemAction::Like(Some(false)));
        }
        if ui.button("Rimuovi voto").clicked() {
            chosen = Some(ItemAction::Like(None));
        }
        ui.separator();
        if ui.button("Segna come visto").clicked() {
            chosen = Some(ItemAction::Played(true));
        }
        if ui.button("Segna come non visto").clicked() {
            chosen = Some(ItemAction::Played(false));
        }
        if has_progress {
            ui.separator();
            if ui.button("Rimuovi da Continua a guardare").clicked() {
                chosen = Some(ItemAction::RemoveResume);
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
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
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

fn title_font_family(ctx: &egui::Context) -> egui::FontFamily {
    let inter_bold = egui::FontFamily::Name("inter_bold".into());
    if ctx.fonts(|f| f.families().iter().any(|fam| *fam == inter_bold)) {
        inter_bold
    } else {
        egui::FontFamily::Proportional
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
    for l in &stream.probed_audio_langs {
        hay.push(' ');
        hay.push_str(l);
    }
    for l in &stream.probed_sub_langs {
        hay.push_str(" sub ");
        hay.push_str(l);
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

#[cfg(test)]
fn draw_aiostreams_badges(ui: &mut egui::Ui, stream: &StreamVersion, raw: &str) {
    draw_aiostreams_badges_with_pref(ui, stream, raw, "IT");
}

fn draw_aiostreams_badges_with_pref(
    ui: &mut egui::Ui,
    stream: &StreamVersion,
    raw: &str,
    preferred_sub: &str,
) {
    let up = raw.to_ascii_uppercase();

    // Languages & channels:
    //   GREEN  = probed directly from AIOStreams/Jellyfin MediaStreams
    //   YELLOW = parsed heuristically from the stream title
    let probed_col = Color32::from_rgb(28, 128, 72);
    let title_col = Color32::from_rgb(176, 126, 20);
    if !stream.probed_audio_langs.is_empty() {
        for lang in &stream.probed_audio_langs {
            badge(ui, lang, probed_col);
        }
    } else if !stream.has_probed_media_streams {
        let audio_slice = match find_sub_section_pos(raw) {
            Some(pos) if pos > 0 => &raw[..pos],
            _ => raw,
        };
        for lang in detect_languages(audio_slice) {
            badge(ui, &lang, title_col);
        }
    }

    if !stream.probed_sub_langs.is_empty() {
        let (shown, extra) = prioritize_sub_langs(&stream.probed_sub_langs, preferred_sub);
        for lang in shown {
            badge(ui, &format!("SUB {lang}"), probed_col);
        }
        if extra > 0 {
            badge(ui, &format!("+{extra}"), probed_col);
        }
    } else if !stream.has_probed_media_streams {
        let sub_slice = find_sub_section(raw);
        if let Some(sub_text) = sub_slice {
            let sub_up = sub_text.to_ascii_uppercase();
            let mut found_sub = false;
            for (badge_lbl, code2, keys) in [
                ("SUB IT", "IT", &["SUBITA", "ITA", "ITALIAN", "ITALIANO"][..]),
                ("SUB EN", "EN", &["SUBENG", "ENG", "ENGLISH", "INGLESE"][..]),
                ("SUB ES", "ES", &["SUBSPA", "SUBESP", "SPA", "ESP", "SPANISH"][..]),
                ("SUB FR", "FR", &["SUBFRA", "SUBFRE", "FRA", "FRE", "FRENCH"][..]),
                ("SUB DE", "DE", &["SUBDEU", "SUBGER", "DEU", "GER", "GERMAN"][..]),
                ("SUB JA", "JA", &["SUBJPN", "SUBJAP", "JPN", "JAP", "JAPANESE"][..]),
            ] {
                if keys.iter().any(|k| contains_word(&sub_up, k))
                    || contains_explicit_lang_tag(sub_text, code2)
                {
                    badge(ui, badge_lbl, title_col);
                    found_sub = true;
                }
            }
            if !found_sub {
                badge(ui, "SUB", title_col);
            }
        }
    }

    // Resolution
    if let Some(ref res) = stream.resolution {
        let lbl = if res == "2160p" { "4K UHD" } else { res.as_str() };
        badge(ui, lbl, Color32::from_rgb(48, 56, 72));
    }

    // Source (distinct slate-blue so green stays reserved for probed MediaStreams)
    for (needle, lbl) in [
        ("REMUX", "REMUX"),
        ("WEB-DL", "WEB-DL"),
        ("WEBDL", "WEB-DL"),
        ("WEBRIP", "WEBRip"),
        ("BLURAY", "BluRay"),
        ("BLU-RAY", "BluRay"),
        ("BDRIP", "BDRip"),
    ] {
        if up.contains(needle) {
            badge(ui, lbl, Color32::from_rgb(38, 76, 118));
            break;
        }
    }

    // Dynamic range / HDR / Dolby Vision
    if stream.dynamic_range != DynamicRange::Sdr {
        let (lbl, col) = match stream.dynamic_range {
            DynamicRange::DolbyVision => ("DOLBY VISION", Color32::from_rgb(154, 72, 24)),
            DynamicRange::Hdr10Plus => ("HDR10+", Color32::from_rgb(154, 72, 24)),
            DynamicRange::Hdr10 => ("HDR10", Color32::from_rgb(138, 74, 28)),
            DynamicRange::Hlg => ("HLG", Color32::from_rgb(112, 74, 34)),
            DynamicRange::Sdr => ("SDR", Color32::from_gray(64)),
        };
        badge(ui, lbl, col);
    }

    // Audio
    if stream.dolby_atmos {
        badge(ui, "DOLBY ATMOS", Color32::from_rgb(112, 48, 146));
    }
    if let Some(ref ac) = stream.audio_codec {
        let lbl = match ac {
            AudioCodec::Eac3 => "DOLBY DIGITAL+",
            AudioCodec::Ac3 => "DD",
            AudioCodec::TrueHd => "TrueHD",
            AudioCodec::Dts => "DTS",
            AudioCodec::Flac => "FLAC",
            AudioCodec::Opus => "Opus",
            AudioCodec::Aac => "AAC",
            AudioCodec::Unknown(s) => s.as_str(),
        };
        badge(ui, lbl, Color32::from_rgb(44, 60, 82));
    }
    if let Some(ch) = stream.probed_audio_channels {
        let lbl = audio_channel_label(ch);
        if !lbl.is_empty() {
            badge(ui, lbl, probed_col);
        }
    } else if !stream.has_probed_media_streams {
        if let Some(lbl) = detect_audio_channels_from_title(raw) {
            badge(ui, lbl, title_col);
        }
    }

    // Video codec
    if let Some(ref vc) = stream.video_codec {
        badge(ui, video_codec_label(vc), Color32::from_rgb(56, 62, 76));
    }

    // Size & cache
    if let Some(ref sz) = stream.size_label {
        badge(ui, sz, Color32::from_gray(54));
    }
    if stream.is_cached {
        badge(ui, "Cache", Color32::from_rgb(24, 96, 114));
    }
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

fn find_word_pos(haystack_upper: &str, token: &str) -> Option<usize> {
    let bytes = haystack_upper.as_bytes();
    let t_bytes = token.as_bytes();
    if t_bytes.is_empty() || bytes.len() < t_bytes.len() {
        return None;
    }
    let mut start = 0;
    while let Some(pos) = haystack_upper[start..].find(token) {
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

pub(crate) fn cover_uv(tex_size: Vec2, rect_size: Vec2) -> Rect {
    cover_uv_biased(tex_size, rect_size, 0.5)
}

fn cover_uv_biased(tex_size: Vec2, rect_size: Vec2, v_bias: f32) -> Rect {
    if tex_size.x <= 0.0 || tex_size.y <= 0.0 || rect_size.x <= 0.0 || rect_size.y <= 0.0 {
        return Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    }
    let tex_aspect = tex_size.x / tex_size.y;
    let rect_aspect = rect_size.x / rect_size.y;
    if tex_aspect > rect_aspect {
        let frac = rect_aspect / tex_aspect;
        let pad = (1.0 - frac) * 0.5;
        Rect::from_min_max(Pos2::new(pad, 0.0), Pos2::new(1.0 - pad, 1.0))
    } else {
        let frac = tex_aspect / rect_aspect;
        let excess = 1.0 - frac;
        let top = excess * v_bias.clamp(0.0, 1.0);
        Rect::from_min_max(Pos2::new(0.0, top), Pos2::new(1.0, top + frac))
    }
}

fn paint_horizontal_gradient(painter: &egui::Painter, rect: Rect, left: Color32, right: Color32) {
    let mut mesh = Mesh::default();
    let idx = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_top(), left);
    mesh.colored_vertex(rect.right_top(), right);
    mesh.colored_vertex(rect.right_bottom(), right);
    mesh.colored_vertex(rect.left_bottom(), left);
    mesh.add_triangle(idx, idx + 1, idx + 2);
    mesh.add_triangle(idx, idx + 2, idx + 3);
    painter.add(egui::Shape::mesh(mesh));
}

fn paint_vertical_gradient(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    let idx = mesh.vertices.len() as u32;
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(idx, idx + 1, idx + 2);
    mesh.add_triangle(idx, idx + 2, idx + 3);
    painter.add(egui::Shape::mesh(mesh));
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

fn contains_word(haystack_upper: &str, token: &str) -> bool {
    find_word_pos(haystack_upper, token).is_some()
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
    let upper = text.to_ascii_uppercase();
    let mut out = Vec::new();
    for (code, code2, flags, tokens) in [
        ("IT", "IT", &["🇮🇹"][..], &["ITA", "ITALIAN", "ITALIANO"][..]),
        ("EN", "EN", &["🇬🇧", "🇺🇸"][..], &["ENG", "ENGLISH", "INGLESE"][..]),
        (
            "ES",
            "ES",
            &["🇪🇸", "🇲🇽"][..],
            &["SPA", "ESP", "SPANISH", "SPAGNOLO", "LATINO"][..],
        ),
        ("FR", "FR", &["🇫🇷"][..], &["FRA", "FRE", "FRENCH", "FRANCESE"][..]),
        ("DE", "DE", &["🇩🇪"][..], &["DEU", "GER", "GERMAN", "DEUTSCH", "TEDESCO"][..]),
        ("JA", "JA", &["🇯🇵"][..], &["JPN", "JAP", "JAPANESE", "GIAPPONESE"][..]),
        ("PT", "PT", &["🇵🇹", "🇧🇷"][..], &["POR", "PORTUGUESE", "PORTOGHESE"][..]),
        ("RU", "RU", &["🇷🇺"][..], &["RUS", "RUSSIAN", "RUSSO"][..]),
        ("KO", "KO", &["🇰🇷"][..], &["KOR", "KOREAN", "COREANO"][..]),
        ("ZH", "ZH", &["🇨🇳"][..], &["CHI", "ZHO", "CHINESE", "MANDARIN"][..]),
    ] {
        let matched = flags.iter().any(|f| text.contains(f))
            || tokens.iter().any(|k| contains_word(&upper, k))
            || contains_explicit_lang_tag(text, code2);
        if matched {
            out.push(code.to_string());
        }
    }
    out
}

/// Tries the addresses in order, one at a time; the first success wins, shrunk to the kind's max size.
fn fetch_first_image(client: &AioStreamsClient, job: &ImageJob) -> Option<ImageRgba> {
    for url in &job.urls {
        if let Ok(image) = client.fetch_image(url.as_str()) {
            if job.key.kind == ImageKind::Landscape && image.height > image.width {
                continue;
            }
            let image = if job.key.kind == ImageKind::Logo {
                match crate::title_logo::prepare_logo(image) {
                    Some(prepared) => prepared,
                    None => continue,
                }
            } else {
                image
            };
            return Some(shrink_to_fit(image, job.key.kind.max_size()));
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

/// Renders an indivisible single-line badge using `layout_no_wrap` + `allocate_exact_size`.
/// Strips newlines so even untrusted codec strings can NEVER wrap vertically.
fn badge(ui: &mut egui::Ui, label: &str, bg: Color32) {
    let clean: String = label
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect();
    let clean = truncate_text(&clean, 32);
    let border = Color32::from_rgba_unmultiplied(
        bg.r().saturating_add(48),
        bg.g().saturating_add(48),
        bg.b().saturating_add(48),
        170,
    );
    let galley = ui
        .painter()
        .layout_no_wrap(clean, FontId::proportional(11.0), Color32::WHITE);
    let pad_x = 8.0_f32;
    let pad_y = 3.5_f32;
    let size = Vec2::new(
        (galley.size().x + pad_x * 2.0).ceil(),
        (galley.size().y + pad_y * 2.0).ceil(),
    );
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::ZERO, bg);
    painter.rect_stroke(rect, Rounding::ZERO, Stroke::new(1.0_f32, border));
    let text_pos = Pos2::new(
        rect.left() + (rect.width() - galley.size().x) * 0.5,
        rect.top() + (rect.height() - galley.size().y) * 0.5,
    );
    painter.galley(text_pos, galley, Color32::WHITE);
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

fn draw_icon_back(painter: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(2.2_f32, color);
    painter.line_segment([Pos2::new(c.x - 8.0, c.y), Pos2::new(c.x + 8.0, c.y)], s);
    painter.line_segment([Pos2::new(c.x - 8.0, c.y), Pos2::new(c.x - 2.0, c.y - 6.0)], s);
    painter.line_segment([Pos2::new(c.x - 8.0, c.y), Pos2::new(c.x - 2.0, c.y + 6.0)], s);
}

fn draw_icon_play(painter: &egui::Painter, c: Pos2, color: Color32) {
    painter.add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(c.x - 6.0, c.y - 8.0),
            Pos2::new(c.x - 6.0, c.y + 8.0),
            Pos2::new(c.x + 8.0, c.y),
        ],
        color,
        Stroke::NONE,
    ));
}

fn draw_icon_pause(painter: &egui::Painter, c: Pos2, color: Color32) {
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(c.x - 6.0, c.y - 8.0), Pos2::new(c.x - 2.0, c.y + 8.0)),
        Rounding::ZERO,
        color,
    );
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(c.x + 2.0, c.y - 8.0), Pos2::new(c.x + 6.0, c.y + 8.0)),
        Rounding::ZERO,
        color,
    );
}

fn draw_icon_volume(painter: &egui::Painter, c: Pos2, muted: bool, color: Color32) {
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(c.x - 7.0, c.y - 3.0), Pos2::new(c.x - 3.0, c.y + 3.0)),
        Rounding::ZERO,
        color,
    );
    painter.add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(c.x - 3.0, c.y - 3.0),
            Pos2::new(c.x + 2.0, c.y - 7.0),
            Pos2::new(c.x + 2.0, c.y + 7.0),
            Pos2::new(c.x - 3.0, c.y + 3.0),
        ],
        color,
        Stroke::NONE,
    ));
    let s = Stroke::new(1.8_f32, color);
    if muted {
        painter.line_segment([Pos2::new(c.x + 4.0, c.y - 4.0), Pos2::new(c.x + 9.0, c.y + 4.0)], s);
        painter.line_segment([Pos2::new(c.x + 9.0, c.y - 4.0), Pos2::new(c.x + 4.0, c.y + 4.0)], s);
    } else {
        painter.line_segment([Pos2::new(c.x + 5.0, c.y - 3.0), Pos2::new(c.x + 6.0, c.y)], s);
        painter.line_segment([Pos2::new(c.x + 6.0, c.y), Pos2::new(c.x + 5.0, c.y + 3.0)], s);
        painter.line_segment([Pos2::new(c.x + 8.0, c.y - 5.0), Pos2::new(c.x + 9.5, c.y)], s);
        painter.line_segment([Pos2::new(c.x + 9.5, c.y), Pos2::new(c.x + 8.0, c.y + 5.0)], s);
    }
}

fn draw_icon_fullscreen(painter: &egui::Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(2.0_f32, color);
    let r = 7.0_f32;
    let l = 4.0_f32;
    painter.line_segment([Pos2::new(c.x - r, c.y - r), Pos2::new(c.x - r + l, c.y - r)], s);
    painter.line_segment([Pos2::new(c.x - r, c.y - r), Pos2::new(c.x - r, c.y - r + l)], s);
    painter.line_segment([Pos2::new(c.x + r, c.y - r), Pos2::new(c.x + r - l, c.y - r)], s);
    painter.line_segment([Pos2::new(c.x + r, c.y - r), Pos2::new(c.x + r, c.y - r + l)], s);
    painter.line_segment([Pos2::new(c.x - r, c.y + r), Pos2::new(c.x - r + l, c.y + r)], s);
    painter.line_segment([Pos2::new(c.x - r, c.y + r), Pos2::new(c.x - r, c.y + r - l)], s);
    painter.line_segment([Pos2::new(c.x + r, c.y + r), Pos2::new(c.x + r - l, c.y + r)], s);
    painter.line_segment([Pos2::new(c.x + r, c.y + r), Pos2::new(c.x + r, c.y + r - l)], s);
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
            latest_search: Arc::new(AtomicU64::new(0)),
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
            manifest: None,
            resume_items: Vec::new(),
            resume_error: None,
            resume_positions: HashMap::new(),
            resume_removing: HashSet::new(),
            notice: None,
            info_notice: None,
            catalog_rows: HashMap::new(),
            page_titles: PageTitles::default(),
            page_errors_h: HashMap::new(),
            catalogs_dir: None,
            image_cache: None,
            catalogs_dirty: false,
            catalogs_saver: None,
            catalogs_discard: false,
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
            .find(|r| r.fill == BG_SURFACE && r.rect.width() > 500.0)
            .expect("modal surface rect")
            .rect;

        let mut ep_cards: Vec<Rect> = rects
            .iter()
            .filter(|r| r.fill == BG_CARD && r.rect.width() > 400.0 && r.rect.height() >= 80.0)
            .map(|r| r.rect)
            .collect();
        ep_cards.sort_by(|a, b| a.top().total_cmp(&b.top()));
        assert_eq!(ep_cards.len(), 3, "expected 3 episode cards, got {}", ep_cards.len());

        for (i, card) in ep_cards.iter().enumerate() {
            assert!(
                card.right() <= modal_rect.right() + 0.5,
                "episode card {i} overflows modal right edge: {} > {}",
                card.right(),
                modal_rect.right()
            );
            if i > 0 {
                let gap = card.top() - ep_cards[i - 1].bottom();
                assert!(
                    gap >= 12.0,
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
            "runtime label pushed outside ep card: {} > {}",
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
        let expected_aspect = POSTER_W / POSTER_H;

        for (w, h, _must_fit_height) in [
            (1280.0, 720.0, true),
            (1366.0, 768.0, true),
            (1920.0, 1080.0, true),
            (900.0, 560.0, false),
        ] {
            let ctx = egui::Context::default();
            let out = run_settled_frame(&ctx, Vec2::new(w, h), |ctx| app.render_detail_modal(ctx));
            let (rects, _) = collect_output(&out);

            let modal = rects
                .iter()
                .find(|r| r.fill == BG_SURFACE && r.rect.width() > 300.0)
                .expect("detail modal surface")
                .rect;
            let cards: Vec<Rect> = rects
                .iter()
                .filter(|r| {
                    r.fill == BG_CARD
                        && r.rect.width() >= 80.0
                        && r.rect.width() <= 240.0
                        && r.rect.height() >= 120.0
                })
                .map(|r| r.rect)
                .collect();
            assert_eq!(cards.len(), 5, "expected 5 similar movie cards at {w}x{h}, got {}", cards.len());
            for c in &cards {
                let aspect = c.width() / c.height();
                assert!(
                    (aspect - expected_aspect).abs() < 0.05,
                    "similar poster aspect ratio wrong at {w}x{h}: {aspect:.3} vs {expected_aspect:.3}"
                );
                assert!(
                    c.right() <= modal.right() + 0.5,
                    "similar card overflows modal width at {w}x{h}"
                );
            }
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
        r.fill == BG_CARD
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
            .find(|r| r.fill == BG_SURFACE && r.rect.width() > 300.0)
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
                        if r.fill == SCRIM_COLOR || r.fill == BG_SURFACE {
                            continue;
                        }
                        if r.fill == BG_CARD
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
        let expected_aspect = POSTER_W / POSTER_H;
        let size = Vec2::new(360.0, 640.0);
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        let mut app = detail_app_with_8_similar();
        let ctx = egui::Context::default();
        let out = run_settled_frame(&ctx, size, |ctx| app.render_detail_modal(ctx));
        let (rects, _) = collect_output(&out);
        let modal = rects
            .iter()
            .find(|r| r.fill == BG_SURFACE && r.rect.width() > 300.0)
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
                    let _ = draw_poster_grid(ui, &items, &mut images);
                });
            });
            let (rects, _) = collect_output(&out);
            let cards: Vec<Rect> = rects
                .iter()
                .filter(|r| r.fill == BG_CARD && r.rect.height() > 150.0)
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
            assert!((min_left - 24.0).abs() <= 1.0, "left margin mismatch at {w}: {min_left}");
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

        let probed_col = Color32::from_rgb(28, 128, 72);
        let title_col = Color32::from_rgb(176, 126, 20);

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
        assert!(t_anime.iter().any(|t| t == "JA"), "missing audio JA: {t_anime:?}");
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
            .find(|r| r.fill == BG_SURFACE && r.rect.width() > 300.0)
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
                    res: Err("bad credentials".into()),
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
        let card_text = format!("{}...", long_title.chars().take(40).collect::<String>());
        click_text(&ctx, click_size, &card_text, |ctx| app.draw_frame(ctx));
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
            .find(|r| r.fill == Color32::WHITE && r.rect.contains(annulla.rect.center()))
            .expect("Annulla button background not painted");
        assert!(
            screen.contains_rect(button.rect),
            "button outside screen: {:?}",
            button.rect
        );
        assert!(button.rect.width() >= 199.0 && button.rect.height() >= 37.0);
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
        app.trigger_search(&ctx);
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
        app.trigger_search(&ctx);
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
        app.trigger_search(&ctx);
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
        app.tx
            .send(WorkerMsg::SeasonsLoaded {
                gen: app.generation,
                series_id: series_id.to_string(),
                res,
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
        let ctx = egui::Context::default();

        send_catalog(
            &mut app,
            &ctx,
            "movies",
            Ok(vec![make_resume_card_item("m1", "movie", "Film Uno")]),
        );
        assert!(app.catalogs_saver.is_none(), "no save while catalogs load");
        assert!(app.catalogs_dirty);
        assert!(!dir.join("catalogs.json").exists());

        send_catalog(
            &mut app,
            &ctx,
            "new",
            Ok(vec![make_resume_card_item("m2", "movie", "Film Due")]),
        );
        assert!(app.catalogs_saver.is_none(), "no save while catalogs load");
        assert!(app.catalogs_dirty);
        assert!(!dir.join("catalogs.json").exists());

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
        let (manifest, rows) = cache::load_catalogs_in(&dir).expect("catalogs.json written");
        assert_eq!(manifest.catalogs.len(), 3);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows["movies"][0].name, "Film Uno");
        assert_eq!(rows["new"][0].name, "Film Due");
        assert_eq!(rows["series"][0].name, "Serie Uno");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_catalogs_saved_when_last_answer_is_an_error() {
        let dir = catalogs_temp_dir("last_error");
        let mut app = make_catalogs_app();
        app.catalogs_dir = Some(dir.clone());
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
        assert!(!dir.join("catalogs.json").exists());

        send_catalog(&mut app, &ctx, "series", Err("Il server non risponde.".into()));
        assert!(
            app.catalogs_saver.is_some(),
            "the error as last answer must start the save"
        );
        assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.catalogs_saver.is_none()
        }));
        let (_, rows) = cache::load_catalogs_in(&dir).expect("catalogs.json written");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows["movies"][0].name, "Film Uno");
        assert_eq!(rows["new"][0].name, "Film Due");
        assert!(!rows.contains_key("series"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_catalog_arrival_during_save_starts_no_second_and_saves_newest() {
        let dir = catalogs_temp_dir("arrival_during_save");
        let mut app = make_catalogs_app();
        app.catalogs_dir = Some(dir.clone());
        let ctx = egui::Context::default();

        send_three_catalogs(&mut app, &ctx);
        assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.catalogs_saver.is_none()
        }));
        let path = dir.join("catalogs.json");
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
        let (_, rows) = cache::load_catalogs_in(&dir).expect("catalogs.json written");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows["movies"][0].name, "Film Nuovo");
        assert_eq!(rows["new"][0].name, "Film Due");
        assert_eq!(rows["series"][0].name, "Serie Uno");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_forget_saved_catalogs_deletes_file_when_save_ends() {
        let dir = catalogs_temp_dir("forget_during_save");
        let mut app = make_catalogs_app();
        app.catalogs_dir = Some(dir.clone());
        let ctx = egui::Context::default();

        send_three_catalogs(&mut app, &ctx);
        assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.catalogs_saver.is_none()
        }));
        let path = dir.join("catalogs.json");
        assert!(path.exists());

        // A save in progress that writes the file when released.
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let tx_done = app.tx.clone();
        let dir_w = dir.clone();
        let manifest_w = app.manifest.clone().unwrap();
        let rows_w = app.catalog_rows.clone();
        app.catalogs_saver = Some(thread::spawn(move || {
            let _ = release_rx.recv();
            cache::save_catalogs_in(&dir_w, &manifest_w, &rows_w);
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
        let ctx = egui::Context::default();

        send_three_catalogs(&mut app, &ctx);
        assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.catalogs_saver.is_none()
        }));
        let path = dir.join("catalogs.json");
        assert!(path.exists());

        let (release_tx, release_rx) = mpsc::channel::<()>();
        let tx_done = app.tx.clone();
        let dir_w = dir.clone();
        let manifest_w = app.manifest.clone().unwrap();
        let rows_w = app.catalog_rows.clone();
        app.catalogs_saver = Some(thread::spawn(move || {
            let _ = release_rx.recv();
            cache::save_catalogs_in(&dir_w, &manifest_w, &rows_w);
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
        let msg = app
            .rx
            .recv_timeout(Duration::from_secs(10))
            .expect("action answer did not arrive");
        assert!(
            matches!(msg, WorkerMsg::ItemActionDone { .. }),
            "expected ItemActionDone"
        );
        app.tx.send(msg).unwrap();
        app.process_messages(ctx);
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
        let (rects, texts) = collect_output(&out);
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

        let bars: Vec<Rect> = rects
            .iter()
            .filter(|r| r.fill == ACCENT_RED && (r.rect.height() - 4.0).abs() < 0.01)
            .map(|r| r.rect)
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
                        if r.fill == BG_SURFACE && r.rect.width() < 700.0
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
                        if r.fill == BG_SURFACE && r.rect.width() > 700.0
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
        assert_eq!(
            out.shapes.len() - first_notice_i,
            3,
            "notice layer must be painted after every other shape"
        );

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

    #[test]
    fn test_posters_a_home_draws_and_wants_only_titles_near_the_view() {
        let mut app = make_36_catalogs_app(None);
        app.nav = NavFilter::Home;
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
        let wanted = wanted_ids(&app);
        assert!(
            wanted.len() <= titles.len(),
            "wanted {} > painted titles {}",
            wanted.len(),
            titles.len()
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
            assert!(wanted_ids(&app).len() <= titles.len());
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
                let wanted = wanted_ids(&app);
                assert!(wanted.len() <= titles.len());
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
        let pos = texts
            .iter()
            .find(|t| t.text == ">")
            .expect("row > button not painted")
            .rect
            .center();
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
                let _ = draw_poster_grid(ui, &items, &mut shelf);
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
            assert!(app.images.in_flight() <= 6, "open downloads exceeded cap");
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
        app.images = ImageShelf::with_limits(max_bytes, 6);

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
            assert!(app.images.in_flight() <= 6);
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
                "{}/Items/{}/Images/Primary?maxWidth=300&quality=78",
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
    mod title_logo;
    mod wide_pictures;
    mod tmdb_key;
    mod tmdb_fallback;
}
