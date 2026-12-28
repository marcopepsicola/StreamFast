use std::collections::{HashMap, HashSet};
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
use crate::mock_server::MockAioStreamsServer;
use crate::player::{create_player, MediaPlayer};
use crate::types::{
    AioConfig, AudioCodec, CatalogItem, DynamicRange, Episode, ImageRgba, Manifest, PlaybackState,
    PlayerStatus, Profile, Season, StreamVersion, VideoCodec,
};
use crate::updater::{self, UpdateInfo};

const BG_DARK: Color32 = Color32::from_rgb(10, 12, 16);
const BG_HERO: Color32 = Color32::from_rgb(16, 18, 25);
const BG_SURFACE: Color32 = Color32::from_rgb(18, 21, 28);
const BG_CARD: Color32 = Color32::from_rgb(24, 28, 36);
const BG_CARD_HOVER: Color32 = Color32::from_rgb(36, 42, 54);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(44, 50, 62);
const ACCENT_RED: Color32 = Color32::from_rgb(229, 9, 20);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(244, 245, 248);
const TEXT_MUTED: Color32 = Color32::from_rgb(156, 163, 176);
const PLACEHOLDER_COLOR: Color32 = Color32::from_rgb(102, 110, 124);

const POSTER_W: f32 = 212.0;
const POSTER_H: f32 = 312.0;
const LANDSCAPE_W: f32 = 304.0;
const LANDSCAPE_H: f32 = 171.0;
const HERO_H: f32 = 460.0;
const SCRIM_COLOR: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 128);
const UPDATE_CHECK_INTERVAL: Duration = Duration::from_secs(90);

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

const AUDIO_LANG_OPTIONS: &[&str] = &["Default", "IT", "EN", "ES", "FR", "DE", "JA"];
const SUB_LANG_OPTIONS: &[&str] = &["Nessuno", "IT", "EN", "ES", "FR", "DE", "JA"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    Normal,
    MockDemo,
    SmokeTest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
        res: Result<Vec<CatalogItem>, String>,
    },
    SearchLoaded {
        gen: u64,
        query: String,
        res: Result<Vec<CatalogItem>, String>,
    },
    PosterLoaded {
        gen: u64,
        item_id: String,
        image: ImageRgba,
    },
    BackdropLoaded {
        gen: u64,
        item_id: String,
        image: ImageRgba,
    },
    SeasonsLoaded {
        gen: u64,
        series_id: String,
        res: Result<Vec<Season>, String>,
    },
    EpisodesLoaded {
        gen: u64,
        series_id: String,
        res: Result<Vec<Episode>, String>,
    },
    EpisodeThumbLoaded {
        gen: u64,
        episode_id: String,
        image: ImageRgba,
    },
    StreamsLoaded {
        gen: u64,
        item_id: String,
        res: Result<Vec<StreamVersion>, String>,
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
    is_loading: bool,

    // Updater state
    available_update: Option<UpdateInfo>,
    update_in_progress: bool,
    update_status: Option<String>,
    last_update_check: Instant,
    libmpv_installing: bool,
    libmpv_status: Option<String>,

    client: Option<Arc<AioStreamsClient>>,
    mock_server: Option<MockAioStreamsServer>,
    profiles: Vec<Profile>,
    profile_textures: HashMap<String, TextureHandle>,
    manifest: Option<Manifest>,
    resume_items: Vec<CatalogItem>,
    catalog_rows: HashMap<String, Vec<CatalogItem>>,
    row_scroll_offsets: HashMap<String, f32>,
    items_by_id: HashMap<String, CatalogItem>,
    poster_textures: HashMap<String, TextureHandle>,
    posters_requested: HashSet<String>,
    backdrop_textures: HashMap<String, TextureHandle>,
    backdrops_requested: HashSet<String>,

    // Series seasons & episodes state (cached in memory for instant reopening)
    seasons: Vec<Season>,
    seasons_cache: HashMap<String, Vec<Season>>,
    episodes_cache: HashMap<String, Vec<Episode>>,
    seasons_series_id: Option<String>,
    selected_season_idx: usize,
    episodes: Vec<Episode>,
    episodes_loading: bool,
    episode_textures: HashMap<String, TextureHandle>,
    episode_thumbs_requested: HashSet<String>,
    selected_episode_id: Option<String>,
    selected_episode_label: Option<String>,

    selected_item_id: Option<String>,
    streams: Vec<StreamVersion>,
    streams_loading: bool,
    active_stream_idx: Option<usize>,

    player: Box<dyn MediaPlayer>,
    video_texture: Option<TextureHandle>,
    active_stream_url: Option<String>,
    active_stream_title: Option<String>,
    active_playback_item_id: Option<String>,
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
        Self::build(AppMode::MockDemo, Some(server), None)
    }

    pub fn new_smoke_test(
        _cc: &eframe::CreationContext<'_>,
        server: MockAioStreamsServer,
        outcome: Arc<Mutex<Option<Result<String, String>>>>,
    ) -> Self {
        Self::build(AppMode::SmokeTest, Some(server), Some(outcome))
    }

    fn build(
        mode: AppMode,
        mock_server: Option<MockAioStreamsServer>,
        smoke_outcome: Option<Arc<Mutex<Option<Result<String, String>>>>>,
    ) -> Self {
        let mut selected_instance_idx = 0usize;
        let mut auto_login_pending = false;
        let mut default_audio_lang = "IT".to_string();
        let mut default_sub_lang = "Nessuno".to_string();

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
                auto_login_pending = true;
                (saved.base_url, saved.uuid, saved.password, saved.active_profile_id)
            } else {
                (String::new(), String::new(), String::new(), None)
            }
        } else {
            (String::new(), String::new(), String::new(), None)
        };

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
            show_profile_menu: false,
            show_settings_modal: false,
            show_detail_modal: false,
            show_versions_modal: false,
            versions_modal_title: String::new(),
            versions_modal_year: String::new(),
            versions_filter: String::new(),
            default_audio_lang: default_audio_lang.clone(),
            default_sub_lang: default_sub_lang.clone(),
            selected_instance_idx,
            base_url,
            uuid,
            password,
            active_profile_id,
            profile_picked: mode == AppMode::SmokeTest,
            auto_login_pending,
            status_text: String::new(),
            error_text: None,
            is_loading: false,
            available_update: None,
            update_in_progress: false,
            update_status: None,
            last_update_check: Instant::now(),
            libmpv_installing: false,
            libmpv_status: None,
            client: None,
            mock_server,
            profiles: if auto_login_pending {
                cache::load_profiles()
            } else {
                Vec::new()
            },
            profile_textures: HashMap::new(),
            manifest: cached_manifest,
            resume_items: Vec::new(),
            catalog_rows: cached_rows,
            row_scroll_offsets: HashMap::new(),
            items_by_id: initial_items,
            poster_textures: HashMap::new(),
            posters_requested: HashSet::new(),
            backdrop_textures: HashMap::new(),
            backdrops_requested: HashSet::new(),
            seasons: Vec::new(),
            seasons_cache: HashMap::new(),
            episodes_cache: HashMap::new(),
            seasons_series_id: None,
            selected_season_idx: 0,
            episodes: Vec::new(),
            episodes_loading: false,
            episode_textures: HashMap::new(),
            episode_thumbs_requested: HashSet::new(),
            selected_episode_id: None,
            selected_episode_label: None,
            selected_item_id: None,
            streams: Vec::new(),
            streams_loading: false,
            active_stream_idx: None,
            player: create_player(),
            video_texture: None,
            active_stream_url: None,
            active_stream_title: None,
            active_playback_item_id: None,
            video_frames_received: 0,
            player_error: None,
            seek_drag_secs: None,
            selected_audio: default_audio_lang,
            selected_sub: default_sub_lang,
            applied_default_tracks: false,
            volume: 100.0,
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
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG_DARK;
        visuals.window_fill = BG_SURFACE;
        visuals.extreme_bg_color = Color32::from_rgb(12, 14, 20);
        visuals.faint_bg_color = BG_CARD;
        visuals.window_rounding = Rounding::ZERO;
        visuals.menu_rounding = Rounding::ZERO;
        visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
        visuals.window_shadow = egui::epaint::Shadow::NONE;
        visuals.popup_shadow = egui::epaint::Shadow::NONE;

        visuals.widgets.noninteractive.rounding = Rounding::ZERO;
        visuals.widgets.noninteractive.bg_fill = BG_SURFACE;
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

        visuals.widgets.inactive.rounding = Rounding::ZERO;
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(28, 32, 42);
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

        visuals.widgets.hovered.rounding = Rounding::ZERO;
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(44, 50, 64);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(130, 140, 160));
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);

        visuals.widgets.active.rounding = Rounding::ZERO;
        visuals.widgets.active.bg_fill = Color32::from_rgb(58, 66, 84);
        visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);

        visuals.widgets.open.rounding = Rounding::ZERO;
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
        }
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
                Ok(srv) => self.mock_server = Some(srv),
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
        self.is_loading = true;
        self.error_text = None;
        self.status_text = "Connessione...".to_string();
        if self.mode != AppMode::Normal {
            self.profiles.clear();
            self.profile_textures.clear();
        }
        self.manifest = None;
        self.resume_items.clear();
        self.catalog_rows.clear();
        self.items_by_id.clear();
        self.poster_textures.clear();
        self.posters_requested.clear();
        self.backdrop_textures.clear();
        self.backdrops_requested.clear();
        self.search_results.clear();
        self.search_submitted.clear();
        self.search_error = None;
        self.search_loading = false;
        self.clear_series_state();
        self.selected_item_id = None;
        self.streams.clear();
        self.show_detail_modal = false;
        self.show_versions_modal = false;

        let active_pid = cfg.active_profile_id.clone();
        let client = Arc::new(AioStreamsClient::new(cfg));
        self.client = Some(Arc::clone(&client));
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        // Launch Profiles, Manifest->Catalogs, and Continue Watching ALL in parallel!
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
                let res = c.fetch_continue_watching(active_pid.as_deref());
                let _ = tx_r.send(WorkerMsg::ResumeLoaded { gen, res });
                ctx_r.request_repaint();
            });
        }
        {
            let c = Arc::clone(&client);
            let tx_m = tx.clone();
            let ctx_m = ctx.clone();
            thread::spawn(move || {
                let manifest_res = c.fetch_manifest();
                let catalogs = manifest_res
                    .as_ref()
                    .ok()
                    .map(|m| m.catalogs.clone())
                    .unwrap_or_default();
                let _ = tx_m.send(WorkerMsg::ManifestLoaded {
                    gen,
                    res: manifest_res,
                });
                ctx_m.request_repaint();

                for cat in catalogs.into_iter().take(6) {
                    let cc = Arc::clone(&c);
                    let tx_c = tx_m.clone();
                    let ctx_c = ctx_m.clone();
                    thread::spawn(move || {
                        let res = cc.fetch_catalog(&cat.media_type, &cat.id);
                        let _ = tx_c.send(WorkerMsg::CatalogLoaded {
                            gen,
                            catalog_id: cat.id,
                            res,
                        });
                        ctx_c.request_repaint();
                    });
                }
            });
        }
    }

    fn load_continue_watching(&mut self, ctx: &egui::Context) {
        let Some(ref client) = self.client else {
            return;
        };
        let gen = self.generation;
        let client = Arc::clone(client);
        let pid = self.active_profile_id.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let res = client.fetch_continue_watching(pid.as_deref());
            let _ = tx.send(WorkerMsg::ResumeLoaded { gen, res });
            ctx.request_repaint();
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
            .map(|m| m.catalogs.clone())
            .unwrap_or_default();

        self.search_gen += 1;
        let sgen = self.search_gen;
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
        thread::spawn(move || {
            let res = client.search(&q, &catalogs);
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
        self.episodes.clear();
        self.episodes_loading = false;
        self.episode_textures.clear();
        self.episode_thumbs_requested.clear();
        self.selected_episode_id = None;
        self.selected_episode_label = None;
    }

    fn open_detail(&mut self, item_id: String, ctx: &egui::Context) {
        self.selected_item_id = Some(item_id.clone());
        self.show_detail_modal = true;
        self.show_versions_modal = false;
        self.streams.clear();
        self.active_stream_idx = None;
        self.clear_series_state();

        if let Some(item) = self.items_by_id.get(&item_id).cloned() {
            self.load_backdrop(&item, ctx);
            if is_series(&item.media_type) {
                self.load_seasons(&item.id, ctx);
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
            let _ = tx.send(WorkerMsg::SeasonsLoaded {
                gen,
                series_id,
                res,
            });
            ctx.request_repaint();
        });
    }

    fn load_episodes(&mut self, series_id: &str, season: Season, ctx: &egui::Context) {
        let cache_key = format!("{series_id}:{}", season.id);
        if let Some(cached) = self.episodes_cache.get(&cache_key).cloned() {
            self.episodes = cached;
            self.episodes_loading = false;
            self.selected_episode_id = None;
            self.selected_episode_label = None;
            self.streams.clear();
            return;
        }
        let Some(ref client) = self.client else {
            return;
        };
        self.episodes.clear();
        self.episodes_loading = true;
        self.selected_episode_id = None;
        self.selected_episode_label = None;
        self.streams.clear();

        let gen = self.generation;
        let client = Arc::clone(client);
        let series_id = series_id.to_string();
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        thread::spawn(move || {
            let res = client.fetch_episodes(&series_id, &season);
            let _ = tx.send(WorkerMsg::EpisodesLoaded {
                gen,
                series_id,
                res,
            });
            ctx.request_repaint();
        });
    }

    fn load_episode_thumbs(&mut self, episodes: &[Episode], ctx: &egui::Context) {
        let Some(ref client) = self.client else {
            return;
        };
        let jobs: Vec<(String, String)> = episodes
            .iter()
            .filter_map(|ep| {
                let url = ep.image_url.as_ref()?.clone();
                if self.episode_thumbs_requested.insert(ep.id.clone()) {
                    Some((ep.id.clone(), url))
                } else {
                    None
                }
            })
            .collect();
        spawn_parallel_image_jobs(jobs, Arc::clone(client), self.tx.clone(), ctx.clone(), self.generation, false);
    }

    fn reload_for_profile(&mut self, profile: Profile, ctx: &egui::Context) {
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
            self.resume_items.clear();
            self.load_continue_watching(ctx);
            self.view = View::Browse;
        } else {
            self.connect(ctx);
        }
    }

    fn load_posters(&mut self, items: &[CatalogItem], ctx: &egui::Context) {
        let Some(ref client) = self.client else {
            return;
        };
        let jobs: Vec<(String, String)> = items
            .iter()
            .filter_map(|item| {
                let url = item.poster.as_ref()?.clone();
                if self.posters_requested.insert(item.id.clone()) {
                    Some((item.id.clone(), url))
                } else {
                    None
                }
            })
            .collect();
        spawn_parallel_image_jobs(jobs, Arc::clone(client), self.tx.clone(), ctx.clone(), self.generation, true);
    }

    fn load_backdrop(&mut self, item: &CatalogItem, ctx: &egui::Context) {
        let Some(ref client) = self.client else {
            return;
        };
        let Some(url) = item.backdrop.as_ref().cloned() else {
            return;
        };
        if !self.backdrops_requested.insert(item.id.clone()) {
            return;
        }
        let gen = self.generation;
        let client = Arc::clone(client);
        let item_id = item.id.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            if let Ok(image) = client.fetch_image(&url) {
                let _ = tx.send(WorkerMsg::BackdropLoaded {
                    gen,
                    item_id,
                    image,
                });
                ctx.request_repaint();
            }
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
        let Some(ref client) = self.client else {
            return;
        };
        self.streams.clear();
        self.streams_loading = true;
        self.show_versions_modal = true;
        self.versions_modal_title = label.to_string();
        self.versions_modal_year = year.to_string();
        self.versions_filter.clear();
        self.status_text = format!("Caricamento versioni: {label}...");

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

    fn open_and_play(&mut self, stream: &StreamVersion, idx: Option<usize>) {
        self.player_error = None;
        self.video_frames_received = 0;
        self.video_texture = None;
        self.seek_drag_secs = None;
        self.show_versions_modal = false;
        self.show_detail_modal = false;
        self.applied_default_tracks = false;
        self.active_stream_idx = idx;
        self.active_stream_url = Some(stream.url.clone());
        self.active_playback_item_id = self
            .selected_episode_id
            .clone()
            .or_else(|| self.selected_item_id.clone());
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

        if let Err(e) = self.player.open(&stream.url) {
            self.player_error = Some(e.clone());
            self.status_text = format!("Errore apertura: {e}");
            return;
        }
        if let Err(e) = self.player.play() {
            self.player_error = Some(e.clone());
            self.status_text = format!("Errore riproduzione: {e}");
        }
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

        if self.default_audio_lang != "Default" {
            let target = self.default_audio_lang.to_ascii_uppercase();
            if let Some(t) = audio_tracks.iter().find(|t| t.label.to_ascii_uppercase().contains(&target)) {
                self.player.set_audio_track(t.id);
                self.selected_audio = t.label.clone();
            }
        }
        if self.default_sub_lang == "Nessuno" {
            self.player.set_sub_track(0);
            self.selected_sub = "Nessuno".to_string();
        } else {
            let target = self.default_sub_lang.to_ascii_uppercase();
            if let Some(t) = sub_tracks.iter().find(|t| t.label.to_ascii_uppercase().contains(&target)) {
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
                        self.is_loading = false;
                        self.view = View::Login;
                        self.fail_smoke(format!("Profiles error: {e}"), ctx);
                    }
                },
                WorkerMsg::ManifestLoaded { gen, res } if gen == self.generation => match res {
                    Ok(manifest) => {
                        self.error_text = None;
                        self.status_text = format!("{} cataloghi", manifest.catalogs.len());
                        self.save_preferences();
                        let empty = manifest.catalogs.is_empty();
                        self.manifest = Some(manifest);
                        if self.mode == AppMode::SmokeTest || self.profile_picked {
                            self.view = View::Browse;
                        } else if !self.profiles.is_empty() {
                            self.view = View::Profiles;
                        }
                        if empty {
                            self.is_loading = false;
                        }
                    }
                    Err(e) => {
                        self.is_loading = false;
                        self.error_text = Some(format!("Errore connessione: {e}"));
                        self.status_text = format!("Errore: {e}");
                        self.view = View::Login;
                        self.fail_smoke(format!("Manifest error: {e}"), ctx);
                    }
                },
                WorkerMsg::ResumeLoaded { gen, res } if gen == self.generation => {
                    if let Ok(items) = res {
                        for it in &items {
                            self.items_by_id.insert(it.id.clone(), it.clone());
                        }
                        self.load_posters(&items, ctx);
                        self.resume_items = items;
                    }
                }
                WorkerMsg::CatalogLoaded {
                    gen,
                    catalog_id,
                    res,
                } if gen == self.generation => {
                    self.is_loading = false;
                    match res {
                        Ok(items) => {
                            if let Some(first) = items.first().cloned() {
                                self.load_backdrop(&first, ctx);
                            }
                            for it in &items {
                                self.items_by_id.insert(it.id.clone(), it.clone());
                            }
                            self.load_posters(&items, ctx);
                            self.catalog_rows.insert(catalog_id, items);
                            if self.mode == AppMode::Normal {
                                if let Some(ref m) = self.manifest {
                                    cache::save_catalogs(m, &self.catalog_rows);
                                }
                            }
                        }
                        Err(e) => {
                            self.status_text = format!("Catalog error: {e}");
                            self.fail_smoke(format!("Catalog error: {e}"), ctx);
                        }
                    }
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
                            self.load_posters(&items, ctx);
                            self.search_error = None;
                        }
                        Err(e) => {
                            self.search_error = Some(format!("Errore ricerca '{query}': {e}"));
                        }
                    }
                }
                WorkerMsg::PosterLoaded {
                    gen,
                    item_id,
                    image,
                } if gen == self.generation => {
                    let tex = texture_from_rgba(ctx, &format!("poster_{item_id}"), &image);
                    self.poster_textures.insert(item_id, tex);
                }
                WorkerMsg::BackdropLoaded {
                    gen,
                    item_id,
                    image,
                } if gen == self.generation => {
                    let tex = texture_from_rgba(ctx, &format!("bd_{item_id}"), &image);
                    self.backdrop_textures.insert(item_id, tex);
                }
                WorkerMsg::SeasonsLoaded {
                    gen,
                    series_id,
                    res,
                } if gen == self.generation && self.seasons_series_id.as_deref() == Some(&series_id) => {
                    match res {
                        Ok(seasons) => {
                            self.seasons_cache.insert(series_id.clone(), seasons.clone());
                            self.seasons = seasons;
                            self.selected_season_idx = 0;
                            if let Some(first) = self.seasons.first().cloned() {
                                self.load_episodes(&series_id, first, ctx);
                            } else {
                                self.episodes_loading = false;
                            }
                        }
                        Err(e) => {
                            self.episodes_loading = false;
                            self.status_text = format!("Errore stagioni: {e}");
                        }
                    }
                }
                WorkerMsg::EpisodesLoaded {
                    gen,
                    series_id,
                    res,
                } if gen == self.generation && self.seasons_series_id.as_deref() == Some(&series_id) => {
                    self.episodes_loading = false;
                    match res {
                        Ok(eps) => {
                            if let Some(season) = self.seasons.get(self.selected_season_idx) {
                                let cache_key = format!("{series_id}:{}", season.id);
                                self.episodes_cache.insert(cache_key, eps.clone());
                            }
                            self.load_episode_thumbs(&eps, ctx);
                            self.episodes = eps;
                        }
                        Err(e) => {
                            self.status_text = format!("Errore episodi: {e}");
                        }
                    }
                }
                WorkerMsg::EpisodeThumbLoaded {
                    gen,
                    episode_id,
                    image,
                } if gen == self.generation => {
                    let tex = texture_from_rgba(ctx, &format!("ep_{episode_id}"), &image);
                    self.episode_textures.insert(episode_id, tex);
                }
                WorkerMsg::StreamsLoaded { gen, item_id, res } if gen == self.generation => {
                    self.streams_loading = false;
                    match res {
                        Ok(streams) => {
                            self.status_text = format!("{} versioni", streams.len());
                            self.streams = streams;
                        }
                        Err(e) => {
                            self.error_text = Some(format!("Errore versioni ({item_id}): {e}"));
                            self.fail_smoke(format!("Streams error: {e}"), ctx);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn poll_player(&mut self, ctx: &egui::Context) -> PlayerStatus {
        while let Some(frame) = self.player.poll_video_frame() {
            if frame.width > 0 && frame.height > 0 && !frame.rgba.is_empty() {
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
        let status = self.player.status();
        if status.state == PlaybackState::Playing {
            self.try_apply_default_tracks();
        }
        if matches!(status.state, PlaybackState::Loading | PlaybackState::Playing) {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        status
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
                self.poster_textures.len(),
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
            && !self.poster_textures.is_empty()
            && !self.streams.is_empty()
            && playback_ready
        {
            let summary = format!(
                "SMOKE TEST PASSED: backend={}, profiles={} (avatars={}), items={} (posters={}), streams={}, state={:?}, frames={}, track={}x{} ({:?})",
                self.player.capabilities().backend_name,
                self.profiles.len(),
                avatars_ready,
                item_count,
                self.poster_textures.len(),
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
            .exact_height(56.0)
            .frame(
                egui::Frame::none()
                    .fill(Color32::from_rgba_unmultiplied(10, 12, 16, 248))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(24, 28, 36)))
                    .inner_margin(Margin::symmetric(24.0, 8.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let logo_resp = ui
                        .add(
                            egui::Label::new(
                                RichText::new("STREAMFAST")
                                    .size(20.0)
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
                                            .size(14.5)
                                            .color(if active { Color32::WHITE } else { TEXT_MUTED })
                                            .strong(),
                                    )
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
                                    .rounding(Rounding::ZERO),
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
                                    Vec2::splat(30.0),
                                    egui::Sense::click(),
                                );
                                let uv = cover_uv(tex.size_vec2(), rect.size());
                                ui.painter().image(tex.id(), rect, uv, Color32::WHITE);
                                if resp.hovered() {
                                    ui.painter().rect_stroke(
                                        rect,
                                        Rounding::ZERO,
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
                                    .rounding(Rounding::ZERO),
                                )
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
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
                                .rounding(Rounding::ZERO);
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

                        if self.is_loading || self.search_loading {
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
                self.show_settings_modal = true;
            }
            if logout {
                self.show_profile_menu = false;
                self.profile_picked = false;
                if self.mode == AppMode::Normal {
                    config::clear_config();
                    cache::clear_profiles();
                    cache::clear_catalogs();
                }
                self.view = View::Login;
            }
        }
    }

    fn render_settings_modal(&mut self, ctx: &egui::Context) {
        if !self.show_settings_modal {
            return;
        }
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut changed = false;
        let screen = ctx.screen_rect();

        egui::Area::new(egui::Id::new("settings_backdrop"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(rect, Rounding::ZERO, SCRIM_COLOR);
                if resp.clicked() {
                    close = true;
                }
            });

        egui::Area::new(egui::Id::new("settings_box"))
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(BG_SURFACE)
                    .rounding(Rounding::ZERO)
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(80, 88, 104)))
                    .inner_margin(Margin::same(24.0))
                    .show(ui, |ui| {
                        ui.set_width(420.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Impostazioni")
                                    .size(20.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new(" X ").strong())
                                            .fill(BG_CARD)
                                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                            .rounding(Rounding::ZERO),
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
                        ui.add_space(16.0);

                        ui.label(
                            RichText::new("Lingua audio predefinita")
                                .size(13.0)
                                .color(TEXT_MUTED),
                        );
                        ui.add_space(6.0);
                        egui::ComboBox::from_id_salt("pref_audio_lang")
                            .width(ui.available_width())
                            .selected_text(&self.default_audio_lang)
                            .show_ui(ui, |ui| {
                                for lang in AUDIO_LANG_OPTIONS {
                                    if ui
                                        .selectable_value(
                                            &mut self.default_audio_lang,
                                            (*lang).to_string(),
                                            *lang,
                                        )
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        changed = true;
                                    }
                                }
                            });

                        ui.add_space(16.0);
                        ui.label(
                            RichText::new("Lingua sottotitoli predefinita")
                                .size(13.0)
                                .color(TEXT_MUTED),
                        );
                        ui.add_space(6.0);
                        egui::ComboBox::from_id_salt("pref_sub_lang")
                            .width(ui.available_width())
                            .selected_text(&self.default_sub_lang)
                            .show_ui(ui, |ui| {
                                for lang in SUB_LANG_OPTIONS {
                                    if ui
                                        .selectable_value(
                                            &mut self.default_sub_lang,
                                            (*lang).to_string(),
                                            *lang,
                                        )
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        changed = true;
                                    }
                                }
                            });

                        ui.add_space(20.0);
                        let backend_name = self.player.capabilities().backend_name;
                        ui.label(
                            RichText::new(format!(
                                "Motore video attivo: {backend_name}   |   StreamFast v{}",
                                updater::CURRENT_VERSION
                            ))
                            .size(12.0)
                            .color(PLACEHOLDER_COLOR),
                        );

                        if backend_name != "libmpv" {
                            ui.add_space(12.0);
                            if self.libmpv_installing {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(
                                        RichText::new("Installazione libmpv in corso...")
                                            .size(12.5)
                                            .color(TEXT_MUTED),
                                    );
                                });
                            } else if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Installa libmpv (codec universali)")
                                            .size(13.0)
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(ACCENT_RED)
                                    .stroke(Stroke::NONE)
                                    .rounding(Rounding::ZERO)
                                    .min_size(Vec2::new(240.0, 34.0)),
                                )
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.install_libmpv_async(ctx);
                            }
                        }
                        if let Some(ref st) = self.libmpv_status {
                            ui.add_space(6.0);
                            ui.label(RichText::new(st).size(12.0).color(TEXT_MUTED));
                        }
                    });
            });

        if changed {
            self.save_preferences();
        }
        if close {
            self.show_settings_modal = false;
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

                            if self.is_loading {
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

    fn render_browse(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let catalogs = self.filtered_catalogs();
        let search_active = !self.search_submitted.is_empty();

        let hero_item: Option<CatalogItem> = if !search_active && self.nav == NavFilter::Home {
            catalogs
                .iter()
                .find_map(|c| self.catalog_rows.get(&c.id).and_then(|items| items.first().cloned()))
        } else {
            None
        };

        let mut open_detail_id: Option<String> = None;
        let mut play_item: Option<CatalogItem> = None;

        egui::ScrollArea::vertical()
            .id_salt("browse_scroll")
            .auto_shrink([false, false])
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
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
                        if let Some(id) = draw_poster_grid(ui, &results, &self.poster_textures) {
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

                        if let Some(tex) = self.backdrop_textures.get(&hero.id) {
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
                        } else if let Some(tex) = self.poster_textures.get(&hero.id) {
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

                        p.rect_stroke(rect, Rounding::ZERO, Stroke::new(1.0_f32, BORDER_SUBTLE));

                        let text_rect = Rect::from_min_max(
                            rect.left_top() + Vec2::new(44.0, 96.0),
                            Pos2::new(rect.left() + (w * 0.50).max(340.0), rect.bottom() - 36.0),
                        );
                        #[allow(deprecated)]
                        ui.allocate_ui_at_rect(text_rect, |ui| {
                            ui.vertical(|ui| {
                                ui.set_max_width(text_rect.width());
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&hero.name)
                                            .size(42.0)
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .wrap(),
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
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(truncate_text(desc, 260))
                                                .size(15.0)
                                                .color(Color32::from_rgb(224, 228, 236)),
                                        )
                                        .wrap(),
                                    );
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

                // Continue Watching row (16:9 landscape cards, synced per profile, opens versions directly)
                if self.nav == NavFilter::Home && !self.resume_items.is_empty() {
                    let resume_copy = self.resume_items.clone();
                    if let Some(id) = draw_landscape_row(
                        ui,
                        "resume_row",
                        "Continua a guardare",
                        &resume_copy,
                        &self.poster_textures,
                        &self.backdrop_textures,
                        &mut self.row_scroll_offsets,
                    ) {
                        if let Some(it) = self.items_by_id.get(&id).cloned() {
                            play_item = Some(it);
                        }
                    }
                    ui.add_space(30.0);
                }

                // Film / Serie page: full grid; Home: big horizontal rows with hidden scrollbars + arrows
                if self.nav != NavFilter::Home {
                    let mut all_items: Vec<CatalogItem> = Vec::new();
                    let mut seen = HashSet::new();
                    for cat in &catalogs {
                        if let Some(items) = self.catalog_rows.get(&cat.id) {
                            for it in items {
                                if seen.insert(it.id.clone()) {
                                    all_items.push(it.clone());
                                }
                            }
                        }
                    }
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
                    if let Some(id) = draw_poster_grid(ui, &all_items, &self.poster_textures) {
                        open_detail_id = Some(id);
                    }
                } else {
                    for cat in &catalogs {
                        let Some(items) = self.catalog_rows.get(&cat.id) else {
                            continue;
                        };
                        if items.is_empty() {
                            continue;
                        }
                        if let Some(id) = draw_catalog_row(
                            ui,
                            &cat.id,
                            &cat.name,
                            items,
                            &self.poster_textures,
                            &mut self.row_scroll_offsets,
                        ) {
                            open_detail_id = Some(id);
                        }
                        ui.add_space(30.0);
                    }
                }

                if self.catalog_rows.is_empty() && self.is_loading {
                    ui.vertical_centered(|ui| {
                        ui.add_space(80.0);
                        ui.spinner();
                        ui.label(RichText::new("Caricamento cataloghi...").color(TEXT_MUTED));
                    });
                }
            });

        if let Some(id) = open_detail_id {
            self.open_detail(id, ctx);
        }
        if let Some(item) = play_item {
            // Direct versions modal (works for Movies AND Continue Watching Episodes without opening Series detail!)
            let yr = item.release_info.as_deref().unwrap_or("");
            self.selected_item_id = Some(item.id.clone());
            self.load_streams(&item.media_type, &item.id, &item.name, yr, ctx);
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

        let modal_w = (screen.width() - 96.0).clamp(520.0, 860.0);
        let modal_h = (screen.height() - 64.0).clamp(440.0, 740.0);
        let bd_h = 220.0_f32;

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

                        egui::ScrollArea::vertical()
                            .id_salt("detail_modal_scroll")
                            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                            .max_height(modal_h)
                            .show(ui, |ui| {
                                // Top backdrop header with smooth fade
                                let (top_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(modal_w, bd_h),
                                    egui::Sense::hover(),
                                );
                                let p = ui.painter();
                                p.rect_filled(top_rect, Rounding::ZERO, BG_HERO);

                                if let Some(tex) = self
                                    .backdrop_textures
                                    .get(&item.id)
                                    .or_else(|| self.poster_textures.get(&item.id))
                                {
                                    let uv = cover_uv(tex.size_vec2(), top_rect.size());
                                    p.image(tex.id(), top_rect, uv, Color32::WHITE);
                                }
                                paint_vertical_gradient(
                                    p,
                                    Rect::from_min_max(
                                        Pos2::new(top_rect.left(), top_rect.bottom() - 180.0),
                                        top_rect.right_bottom(),
                                    ),
                                    Color32::from_rgba_unmultiplied(BG_SURFACE.r(), BG_SURFACE.g(), BG_SURFACE.b(), 0),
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
                                    Pos2::new(top_rect.left() + 28.0, top_rect.bottom() - 110.0),
                                    Pos2::new(top_rect.right() - 28.0, top_rect.bottom() - 10.0),
                                );
                                #[allow(deprecated)]
                                ui.allocate_ui_at_rect(cta_rect, |ui| {
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(&item.name)
                                                .size(30.0)
                                                .strong()
                                                .color(Color32::WHITE),
                                        );
                                        ui.add_space(10.0);
                                        if !series_mode {
                                            let btn = egui::Button::new(
                                                RichText::new("Riproduci")
                                                    .size(14.5)
                                                    .strong()
                                                    .color(Color32::BLACK),
                                            )
                                            .fill(Color32::WHITE)
                                            .stroke(Stroke::NONE)
                                            .rounding(Rounding::ZERO)
                                            .min_size(Vec2::new(140.0, 38.0));
                                            if ui
                                                .add(btn)
                                                .on_hover_cursor(CursorIcon::PointingHand)
                                                .clicked()
                                            {
                                                fetch_movie_versions = true;
                                            }
                                        }
                                    });
                                });

                                // Meta + overview
                                ui.add_space(8.0);
                                egui::Frame::none()
                                    .inner_margin(Margin::symmetric(28.0, 8.0))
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
                                        ui.add_space(10.0);
                                        if let Some(ref desc) = item.description {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(desc)
                                                        .size(14.0)
                                                        .color(Color32::from_rgb(220, 224, 232)),
                                                )
                                                .wrap(),
                                            );
                                        }
                                        if !item.genres.is_empty() || !item.cast.is_empty() {
                                            ui.add_space(10.0);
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
                                            ui.add_space(22.0);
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
                                            } else if self.episodes.is_empty() {
                                                ui.label(
                                                    RichText::new("Nessun episodio disponibile.")
                                                        .color(TEXT_MUTED),
                                                );
                                            } else {
                                                for ep in &self.episodes {
                                                    let row_w = ui.available_width();
                                                    ui.vertical(|ui| {
                                                    let (row_rect, resp) = ui.allocate_exact_size(
                                                        Vec2::new(row_w, 96.0),
                                                        egui::Sense::click(),
                                                    );
                                                    let hovered = resp.hovered();
                                                    ui.painter().rect_filled(
                                                        row_rect,
                                                        Rounding::ZERO,
                                                        if hovered { BG_CARD_HOVER } else { BG_CARD },
                                                    );
                                                    ui.painter().rect_stroke(
                                                        row_rect,
                                                        Rounding::ZERO,
                                                        Stroke::new(
                                                            1.0_f32,
                                                            if hovered {
                                                                Color32::WHITE
                                                            } else {
                                                                BORDER_SUBTLE
                                                            },
                                                        ),
                                                    );

                                                    ui.painter().text(
                                                        Pos2::new(
                                                            row_rect.left() + 20.0,
                                                            row_rect.center().y,
                                                        ),
                                                        egui::Align2::CENTER_CENTER,
                                                        format!("{}", ep.episode_number),
                                                        FontId::proportional(18.0),
                                                        TEXT_MUTED,
                                                    );

                                                    let thumb_rect = Rect::from_min_size(
                                                        Pos2::new(
                                                            row_rect.left() + 42.0,
                                                            row_rect.top() + 10.0,
                                                        ),
                                                        Vec2::new(134.0, 76.0),
                                                    );
                                                    if let Some(tex) =
                                                        self.episode_textures.get(&ep.id)
                                                    {
                                                        ui.painter().image(
                                                            tex.id(),
                                                            thumb_rect,
                                                            cover_uv(
                                                                tex.size_vec2(),
                                                                thumb_rect.size(),
                                                            ),
                                                            Color32::WHITE,
                                                        );
                                                    } else {
                                                        ui.painter().rect_filled(
                                                            thumb_rect,
                                                            Rounding::ZERO,
                                                            Color32::from_gray(30),
                                                        );
                                                    }

                                                    let t_rect = Rect::from_min_max(
                                                        Pos2::new(
                                                            thumb_rect.right() + 16.0,
                                                            row_rect.top() + 12.0,
                                                        ),
                                                        Pos2::new(
                                                            row_rect.right() - 14.0,
                                                            row_rect.bottom() - 10.0,
                                                        ),
                                                    );
                                                    #[allow(deprecated)]
                                                    ui.allocate_ui_at_rect(t_rect, |ui| {
                                                        ui.vertical(|ui| {
                                                            ui.horizontal(|ui| {
                                                                ui.label(
                                                                    RichText::new(&ep.name)
                                                                        .size(14.5)
                                                                        .strong()
                                                                        .color(Color32::WHITE),
                                                                );
                                                                if let Some(m) = ep.runtime_minutes
                                                                {
                                                                    ui.with_layout(
                                                                        Layout::right_to_left(
                                                                            Align::Center,
                                                                        ),
                                                                        |ui| {
                                                                            ui.label(
                                                                                RichText::new(
                                                                                    format!(
                                                                                        "{m} min"
                                                                                    ),
                                                                                )
                                                                                .size(12.5)
                                                                                .color(TEXT_MUTED),
                                                                            );
                                                                        },
                                                                    );
                                                                }
                                                            });
                                                            ui.add_space(4.0);
                                                            if let Some(ref d) = ep.description {
                                                                ui.add(
                                                                    egui::Label::new(
                                                                        RichText::new(
                                                                            truncate_text(d, 175),
                                                                        )
                                                                        .size(12.5)
                                                                        .color(TEXT_MUTED),
                                                                    )
                                                                    .wrap(),
                                                                );
                                                            }
                                                        });
                                                    });

                                                    if resp
                                                        .on_hover_cursor(CursorIcon::PointingHand)
                                                        .clicked()
                                                    {
                                                        clicked_ep = Some(ep.clone());
                                                    }
                                                    });
                                                    ui.add_space(10.0);
                                                }
                                            }
                                        } else {
                                            // Movie "Altri titoli simili" section so Movie modal feels rich
                                            let similar: Vec<CatalogItem> = self
                                                .items_by_id
                                                .values()
                                                .filter(|it| {
                                                    it.id != item.id && !is_series(&it.media_type)
                                                })
                                                .take(4)
                                                .cloned()
                                                .collect();
                                            if !similar.is_empty() {
                                                ui.add_space(22.0);
                                                ui.label(
                                                    RichText::new("Altri titoli simili")
                                                        .size(18.0)
                                                        .strong()
                                                        .color(Color32::WHITE),
                                                );
                                                ui.add_space(12.0);
                                                ui.horizontal(|ui| {
                                                    let sim_w = ((modal_w - 56.0 - 36.0) / 4.0)
                                                        .clamp(120.0, 190.0);
                                                    let sim_h = (sim_w * 1.42).min(210.0);
                                                    for sim in &similar {
                                                        if draw_poster_card(
                                                            ui,
                                                            sim,
                                                            self.poster_textures.get(&sim.id),
                                                            sim_w,
                                                            sim_h,
                                                        ) {
                                                            switch_detail_id = Some(sim.id.clone());
                                                        }
                                                        ui.add_space(12.0);
                                                    }
                                                });
                                            }
                                        }
                                        ui.add_space(28.0);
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
        }
        if fetch_movie_versions {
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
            return;
        }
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

        let modal_w = (screen.width() - 96.0).clamp(560.0, 860.0);
        let modal_h = (screen.height() - 90.0).clamp(460.0, 740.0);
        let scroll_h = (modal_h - 150.0).max(340.0);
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
                            egui::TextEdit::singleline(&mut self.versions_filter).hint_text(
                                RichText::new("Filtra versioni (es. 4K, 1080p, IT, DV, Atmos)...")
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
                                ui.label(
                                    RichText::new("Nessuna versione trovata.").color(TEXT_MUTED),
                                );
                                ui.add_space(60.0);
                            });
                        } else {
                            ui.allocate_ui_with_layout(
                                Vec2::new(ui.available_width(), scroll_h),
                                Layout::top_down(Align::LEFT),
                                |ui| {
                                    egui::ScrollArea::vertical()
                                        .id_salt("versions_modal_scroll")
                                        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                                        .max_height(scroll_h)
                                        .show(ui, |ui| {
                                            ui.set_min_height(scroll_h);
                                            for (idx, stream) in self.streams.iter().enumerate() {
                                        let combined = format!("{} {}", stream.name, stream.title);
                                        if !filter_q.is_empty()
                                            && !combined.to_ascii_lowercase().contains(&filter_q)
                                        {
                                            continue;
                                        }
                                        let active = self.active_stream_idx == Some(idx)
                                            && self.view == View::Player;
                                        let lines: Vec<String> = stream
                                            .title
                                            .lines()
                                            .map(|l| clean_display_text(l))
                                            .filter(|l| !l.is_empty())
                                            .collect();
                                        let headline = lines
                                            .first()
                                            .cloned()
                                            .unwrap_or_else(|| clean_display_text(&stream.name));
                                        let meta_line = lines.get(1).cloned().unwrap_or_default();

                                        let row_w = ui.available_width();
                                        let (row_rect, resp) = ui.allocate_exact_size(
                                            Vec2::new(row_w, 86.0),
                                            egui::Sense::click(),
                                        );
                                        let hovered = resp.hovered();
                                        ui.painter().rect_filled(
                                            row_rect,
                                            Rounding::ZERO,
                                            if hovered || active {
                                                BG_CARD_HOVER
                                            } else {
                                                BG_CARD
                                            },
                                        );
                                        ui.painter().rect_stroke(
                                            row_rect,
                                            Rounding::ZERO,
                                            Stroke::new(
                                                1.0_f32,
                                                if hovered || active {
                                                    Color32::WHITE
                                                } else {
                                                    BORDER_SUBTLE
                                                },
                                            ),
                                        );

                                        // Play icon box on left (AIOStreams style)
                                        let play_box = Rect::from_min_size(
                                            Pos2::new(row_rect.left() + 14.0, row_rect.top() + 24.0),
                                            Vec2::splat(36.0),
                                        );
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

                                        let inner = Rect::from_min_max(
                                            Pos2::new(play_box.right() + 16.0, row_rect.top() + 10.0),
                                            Pos2::new(row_rect.right() - 78.0, row_rect.bottom() - 8.0),
                                        );
                                        #[allow(deprecated)]
                                        ui.allocate_ui_at_rect(inner, |ui| {
                                            ui.vertical(|ui| {
                                                ui.label(
                                                    RichText::new(truncate_text(&headline, 76))
                                                        .size(14.0)
                                                        .strong()
                                                        .color(Color32::WHITE),
                                                );
                                                if !meta_line.is_empty() {
                                                    ui.label(
                                                        RichText::new(truncate_text(&meta_line, 76))
                                                            .size(12.5)
                                                            .color(TEXT_MUTED),
                                                    );
                                                }
                                                ui.add_space(5.0);
                                                ui.horizontal_wrapped(|ui| {
                                                    draw_aiostreams_badges(ui, stream, &combined);
                                                });
                                            });
                                        });

                                        // Copy stream URL button on right
                                        let copy_rect = Rect::from_min_size(
                                            Pos2::new(row_rect.right() - 68.0, row_rect.top() + 26.0),
                                            Vec2::new(56.0, 32.0),
                                        );
                                        let copy_resp = ui.interact(
                                            copy_rect,
                                            egui::Id::new(("copy_stream", idx)),
                                            egui::Sense::click(),
                                        );
                                        ui.painter().rect_filled(
                                            copy_rect,
                                            Rounding::ZERO,
                                            if copy_resp.hovered() {
                                                Color32::from_rgb(56, 64, 80)
                                            } else {
                                                Color32::from_rgb(32, 36, 46)
                                            },
                                        );
                                        ui.painter().rect_stroke(
                                            copy_rect,
                                            Rounding::ZERO,
                                            Stroke::new(1.0_f32, BORDER_SUBTLE),
                                        );
                                        ui.painter().text(
                                            copy_rect.center(),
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
                                        ui.add_space(10.0);
                                    }
                                });
                                },
                            );
                        }
                    });
            });

        if do_refresh {
            if let Some(ep_id) = self.selected_episode_id.clone() {
                let lbl = self.selected_episode_label.clone().unwrap_or_default();
                let yr = self.versions_modal_year.clone();
                self.load_streams("series", &ep_id, &lbl, &yr, ctx);
            } else if let Some(id) = self.selected_item_id.clone() {
                if let Some(item) = self.items_by_id.get(&id).cloned() {
                    let yr = item.release_info.as_deref().unwrap_or("");
                    self.load_streams(&item.media_type, &item.id, &item.name, yr, ctx);
                }
            }
        }
        if close {
            self.show_versions_modal = false;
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

        // Track mouse activity for 3s auto-hide
        let pointer_pos = ctx.input(|i| i.pointer.hover_pos());
        if pointer_pos != self.last_pointer_pos {
            self.last_pointer_pos = pointer_pos;
            self.last_mouse_move = Instant::now();
        }
        let show_controls = status.state != PlaybackState::Playing
            || self.player_error.is_some()
            || self.show_versions_modal
            || self.last_mouse_move.elapsed() < Duration::from_secs(3);
        if show_controls && status.state == PlaybackState::Playing {
            ctx.request_repaint_after(Duration::from_millis(250));
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Color32::BLACK))
            .show(ctx, |ui| {
                let outer = ui.max_rect();

                // Video frame filling the entire window
                if let Some(ref tex) = self.video_texture {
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
                } else {
                    let err_msg = self.player_error.as_deref().or(match &status.state {
                        PlaybackState::Error(e) => Some(e.as_str()),
                        _ => None,
                    });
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
                let dur = status.duration_secs.max(0.0);
                let mut pos = self
                    .seek_drag_secs
                    .unwrap_or(status.position_secs)
                    .clamp(0.0, dur.max(0.01));
                let bar_y = outer.bottom() - 58.0;
                let bar_rect = Rect::from_min_max(
                    Pos2::new(outer.left() + 24.0, bar_y - 3.0),
                    Pos2::new(outer.right() - 94.0, bar_y + 3.0),
                );
                let bar_resp = ui.interact(
                    bar_rect.expand2(Vec2::new(0.0, 10.0)),
                    egui::Id::new("player_seek_bar"),
                    egui::Sense::click_and_drag(),
                );
                if (bar_resp.clicked() || bar_resp.dragged()) && dur > 0.0 {
                    if let Some(pointer) = bar_resp.interact_pointer_pos() {
                        let frac =
                            ((pointer.x - bar_rect.left()) / bar_rect.width()).clamp(0.0, 1.0);
                        pos = frac as f64 * dur;
                        self.seek_drag_secs = Some(pos);
                        if bar_resp.clicked() {
                            let _ = self.player.seek(pos);
                            self.seek_drag_secs = None;
                        }
                    }
                }
                if bar_resp.drag_stopped() {
                    if let Err(e) = self.player.seek(pos) {
                        self.player_error = Some(e);
                    }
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
                let remaining = (dur - pos).max(0.0);
                ui.painter().text(
                    Pos2::new(outer.right() - 24.0, bar_rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    format_time(remaining),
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

                        ui.add_space(14.0);
                        if let Some(ref title) = self.active_stream_title {
                            ui.label(
                                RichText::new(truncate_text(title, 44))
                                    .size(13.5)
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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
                                .unwrap_or_else(|| self.selected_sub.clone());
                            let mut pick_sub: Option<i64> = None;
                            egui::ComboBox::from_id_salt("player_sub_lang")
                                .selected_text(format!("Sub: {active_sub_label}"))
                                .width(104.0)
                                .show_ui(ui, |ui| {
                                    if sub_tracks.is_empty() {
                                        for lang in SUB_LANG_OPTIONS {
                                            ui.selectable_value(
                                                &mut self.selected_sub,
                                                (*lang).to_string(),
                                                *lang,
                                            )
                                            .on_hover_cursor(CursorIcon::PointingHand);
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
                                .unwrap_or_else(|| self.selected_audio.clone());
                            let mut pick_audio: Option<i64> = None;
                            egui::ComboBox::from_id_salt("player_audio_lang")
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
                        });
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
            let target = (status.position_secs + delta).max(0.0);
            let _ = self.player.seek(target);
        }

        if exit_player {
            let stop_pos = status.position_secs;
            if let (Some(ref client), Some(item_id)) =
                (&self.client, self.active_playback_item_id.take())
            {
                let c = Arc::clone(client);
                thread::spawn(move || c.report_playback_stopped(&item_id, stop_pos));
            }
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
    }
}

impl eframe::App for StreamFastApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.apply_theme(ctx);

        if !self.startup_done {
            self.startup_done = true;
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
            && self.last_update_check.elapsed() >= UPDATE_CHECK_INTERVAL
        {
            self.last_update_check = Instant::now();
            self.check_update_async(ctx);
        }

        self.process_messages(ctx);
        let status = self.poll_player(ctx);
        if self.mode == AppMode::SmokeTest {
            self.step_smoke(&status, ctx);
        }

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

        self.render_detail_modal(ctx);
        self.render_versions_modal(ctx);
        self.render_settings_modal(ctx);
    }
}

fn spawn_parallel_image_jobs(
    jobs: Vec<(String, String)>,
    client: Arc<AioStreamsClient>,
    tx: Sender<WorkerMsg>,
    ctx: egui::Context,
    gen: u64,
    is_poster: bool,
) {
    if jobs.is_empty() {
        return;
    }
    let queue = Arc::new(Mutex::new(jobs));
    let workers = 6.min(queue.lock().unwrap().len());
    for _ in 0..workers {
        let q = Arc::clone(&queue);
        let c = Arc::clone(&client);
        let tx = tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || loop {
            let job = q.lock().unwrap().pop();
            let Some((id, url)) = job else {
                break;
            };
            if let Ok(image) = c.fetch_image(&url) {
                let msg = if is_poster {
                    WorkerMsg::PosterLoaded {
                        gen,
                        item_id: id,
                        image,
                    }
                } else {
                    WorkerMsg::EpisodeThumbLoaded {
                        gen,
                        episode_id: id,
                        image,
                    }
                };
                let _ = tx.send(msg);
                ctx.request_repaint();
            }
        });
    }
}

fn draw_landscape_row(
    ui: &mut egui::Ui,
    row_id: &str,
    title: &str,
    items: &[CatalogItem],
    poster_textures: &HashMap<String, TextureHandle>,
    backdrop_textures: &HashMap<String, TextureHandle>,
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
                let tex = backdrop_textures
                    .get(&item.id)
                    .or_else(|| poster_textures.get(&item.id));
                if draw_poster_card(ui, item, tex, LANDSCAPE_W, LANDSCAPE_H) {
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

fn draw_catalog_row(
    ui: &mut egui::Ui,
    row_id: &str,
    title: &str,
    items: &[CatalogItem],
    textures: &HashMap<String, TextureHandle>,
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
                delta = 680.0;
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
                delta = -680.0;
            }
        });
    });
    ui.add_space(12.0);

    let step_offset = offsets.get(row_id).copied().unwrap_or(0.0);
    let max_offset = ((items.len() as f32 * (POSTER_W + 14.0)) - (ui.available_width() - 48.0)).max(0.0);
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
            for item in items {
                if draw_poster_card(ui, item, textures.get(&item.id), POSTER_W, POSTER_H) {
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

fn draw_poster_grid(
    ui: &mut egui::Ui,
    items: &[CatalogItem],
    textures: &HashMap<String, TextureHandle>,
) -> Option<String> {
    let mut clicked = None;
    let avail = (ui.available_width() - 48.0).max(240.0);
    let gap = 16.0;
    let cols = ((avail + gap) / (POSTER_W + gap)).floor().max(2.0) as usize;
    for chunk in items.chunks(cols) {
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            for item in chunk {
                if draw_poster_card(ui, item, textures.get(&item.id), POSTER_W, POSTER_H) {
                    clicked = Some(item.id.clone());
                }
                ui.add_space(gap);
            }
        });
        ui.add_space(20.0);
    }
    clicked
}

fn draw_poster_card(
    ui: &mut egui::Ui,
    item: &CatalogItem,
    tex: Option<&TextureHandle>,
    card_w: f32,
    poster_h: f32,
) -> bool {
    let (card_rect, resp) =
        ui.allocate_exact_size(Vec2::new(card_w, poster_h + 28.0), egui::Sense::click());
    let p_rect = Rect::from_min_size(card_rect.min, Vec2::new(card_w, poster_h));
    let hovered = resp.hovered();
    let painter = ui.painter();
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
        painter.text(
            p_rect.center(),
            egui::Align2::CENTER_CENTER,
            truncate_text(&item.name, 22),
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
    painter.text(
        Pos2::new(card_rect.left() + 2.0, p_rect.bottom() + 6.0),
        egui::Align2::LEFT_TOP,
        truncate_text(&item.name, 26),
        FontId::proportional(13.5),
        if hovered { Color32::WHITE } else { TEXT_MUTED },
    );
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn draw_aiostreams_badges(ui: &mut egui::Ui, stream: &StreamVersion, raw: &str) {
    let up = raw.to_ascii_uppercase();

    // Languages: GREEN when probed from real stream metadata, YELLOW when parsed from title
    let probed_col = Color32::from_rgb(28, 128, 72);
    let title_col = Color32::from_rgb(168, 128, 24);
    if !stream.probed_audio_langs.is_empty() {
        for lang in &stream.probed_audio_langs {
            badge(ui, lang, probed_col);
        }
    } else {
        for lang in detect_languages(raw) {
            badge(ui, &lang, title_col);
        }
    }
    if !stream.probed_sub_langs.is_empty() {
        for lang in stream.probed_sub_langs.iter().take(4) {
            badge(ui, &format!("SUB {lang}"), probed_col);
        }
    } else if up.contains("SUB") {
        let mut found_sub = false;
        for (code, keys) in [
            ("SUB IT", &["ITA", " IT"][..]),
            ("SUB EN", &["ENG", " EN"][..]),
            ("SUB ES", &["SPA", "ESP", " ES"][..]),
            ("SUB FR", &["FRA", "FRE", " FR"][..]),
            ("SUB DE", &["DEU", "GER", " DE"][..]),
            ("SUB JA", &["JPN", "JAP", " JA"][..]),
        ] {
            if keys.iter().any(|k| up.contains(k)) {
                badge(ui, code, title_col);
                found_sub = true;
            }
        }
        if !found_sub {
            badge(ui, "SUB", title_col);
        }
    }

    // Resolution
    if let Some(ref res) = stream.resolution {
        let lbl = if res == "2160p" { "4K UHD" } else { res.as_str() };
        badge(ui, lbl, Color32::from_rgb(48, 56, 72));
    }

    // Source
    for (needle, lbl) in [
        ("REMUX", "REMUX"),
        ("WEB-DL", "WEB-DL"),
        ("WEBDL", "WEB-DL"),
        ("WEBRIP", "WEBRip"),
        ("BLURAY", "BluRay"),
        ("BDRIP", "BDRip"),
    ] {
        if up.contains(needle) {
            badge(ui, lbl, Color32::from_rgb(32, 108, 66));
            break;
        }
    }

    // Dynamic range / HDR / Dolby Vision
    if stream.dynamic_range != DynamicRange::Sdr {
        let (lbl, col) = match stream.dynamic_range {
            DynamicRange::DolbyVision => ("DOLBY VISION", Color32::from_rgb(168, 96, 20)),
            DynamicRange::Hdr10Plus => ("HDR10+", Color32::from_rgb(168, 96, 20)),
            DynamicRange::Hdr10 => ("HDR10", Color32::from_rgb(150, 90, 24)),
            DynamicRange::Hlg => ("HLG", Color32::from_rgb(120, 90, 36)),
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
        let lbl = match ch {
            8 => "7.1",
            6 => "5.1",
            2 => "2.0",
            1 => "1.0",
            _ => "",
        };
        if !lbl.is_empty() {
            badge(ui, lbl, probed_col);
        }
    } else if up.contains("7.1") {
        badge(ui, "7.1", title_col);
    } else if up.contains("5.1") {
        badge(ui, "5.1", title_col);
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
        badge(ui, "In libreria", Color32::from_rgb(28, 118, 62));
    }
}

fn cover_uv(tex_size: Vec2, rect_size: Vec2) -> Rect {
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
        let pad = (1.0 - frac) * 0.5;
        Rect::from_min_max(Pos2::new(0.0, pad), Pos2::new(1.0, 1.0 - pad))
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

fn is_series(media_type: &str) -> bool {
    media_type.eq_ignore_ascii_case("series") || media_type.eq_ignore_ascii_case("tv")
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

fn detect_languages(text: &str) -> Vec<String> {
    let upper = text.to_ascii_uppercase();
    let mut out = Vec::new();
    for (code, keys) in [
        ("IT", &["ITA", " IT ", "|IT|", "IT·", "IT "][..]),
        ("EN", &["ENG", " EN ", "|EN|", "EN·", "EN "][..]),
        ("ES", &["SPA", "ESP", " ES "][..]),
        ("FR", &["FRA", "FRE", " FR "][..]),
        ("DE", &["DEU", "GER", " DE "][..]),
        ("JA", &["JPN", "JAP", " JA "][..]),
    ] {
        if keys.iter().any(|k| upper.contains(k)) {
            out.push(code.to_string());
        }
    }
    out
}

fn texture_from_rgba(ctx: &egui::Context, name: &str, img: &ImageRgba) -> TextureHandle {
    let color = ColorImage::from_rgba_unmultiplied(
        [img.width as usize, img.height as usize],
        &img.pixels,
    );
    ctx.load_texture(name, color, TextureOptions::LINEAR)
}

fn badge(ui: &mut egui::Ui, label: &str, bg: Color32) {
    let border = Color32::from_rgba_unmultiplied(
        bg.r().saturating_add(48),
        bg.g().saturating_add(48),
        bg.b().saturating_add(48),
        160,
    );
    egui::Frame::none()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .rounding(Rounding::ZERO)
        .inner_margin(Margin::symmetric(8.0, 3.0))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(label)
                        .size(11.0)
                        .strong()
                        .color(Color32::WHITE),
                )
                .wrap_mode(egui::TextWrapMode::Extend),
            );
        });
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
    let total = secs.max(0.0) as u64;
    format!("{:02}:{:02}", total / 60, total % 60)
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
