use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Color32, ColorImage, CursorIcon, FontId, Layout, Margin, Mesh, Pos2, Rect,
    RichText, Rounding, Stroke, TextureHandle, TextureOptions, Vec2,
};

use crate::aiostreams::AioStreamsClient;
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
    Detail(String),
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
    show_versions_modal: bool,
    versions_modal_title: String,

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

    client: Option<Arc<AioStreamsClient>>,
    mock_server: Option<MockAioStreamsServer>,
    profiles: Vec<Profile>,
    profile_textures: HashMap<String, TextureHandle>,
    manifest: Option<Manifest>,
    catalog_rows: HashMap<String, Vec<CatalogItem>>,
    items_by_id: HashMap<String, CatalogItem>,
    poster_textures: HashMap<String, TextureHandle>,
    posters_requested: HashSet<String>,

    // Series seasons & episodes state
    seasons: Vec<Season>,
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
    video_frames_received: usize,
    player_error: Option<String>,
    seek_drag_secs: Option<f64>,
    selected_audio: String,
    selected_sub: String,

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

        let (base_url, uuid, password, active_profile_id) = if let Some(ref srv) = mock_server {
            let cfg = srv.default_config();
            (cfg.base_url, cfg.uuid, cfg.password, cfg.active_profile_id)
        } else if mode == AppMode::Normal {
            if let Some(saved) = config::load_config() {
                if let Some((idx, _)) = PUBLIC_INSTANCES
                    .iter()
                    .enumerate()
                    .find(|(_, (_, url))| !url.is_empty() && url.eq_ignore_ascii_case(saved.base_url.trim().trim_end_matches('/')))
                {
                    selected_instance_idx = idx;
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

        let initial_view = if matches!(mode, AppMode::MockDemo | AppMode::SmokeTest) {
            View::Browse
        } else {
            View::Login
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
            show_profile_menu: false,
            show_versions_modal: false,
            versions_modal_title: String::new(),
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
            client: None,
            mock_server,
            profiles: Vec::new(),
            profile_textures: HashMap::new(),
            manifest: None,
            catalog_rows: HashMap::new(),
            items_by_id: HashMap::new(),
            poster_textures: HashMap::new(),
            posters_requested: HashSet::new(),
            seasons: Vec::new(),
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
            video_frames_received: 0,
            player_error: None,
            seek_drag_secs: None,
            selected_audio: "Default".to_string(),
            selected_sub: "Off".to_string(),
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
            return;
        }
        self.generation += 1;
        let gen = self.generation;
        self.is_loading = true;
        self.error_text = None;
        self.status_text = "Connessione...".to_string();
        self.profiles.clear();
        self.profile_textures.clear();
        self.manifest = None;
        self.catalog_rows.clear();
        self.items_by_id.clear();
        self.poster_textures.clear();
        self.posters_requested.clear();
        self.search_results.clear();
        self.search_submitted.clear();
        self.search_error = None;
        self.search_loading = false;
        self.clear_series_state();
        self.selected_item_id = None;
        self.streams.clear();
        self.show_versions_modal = false;

        let client = Arc::new(AioStreamsClient::new(cfg));
        self.client = Some(Arc::clone(&client));
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        thread::spawn(move || {
            let profiles_res = client.fetch_profiles();
            let _ = tx.send(WorkerMsg::ProfilesLoaded {
                gen,
                res: profiles_res,
            });
            ctx.request_repaint();

            let manifest_res = client.fetch_manifest();
            let catalogs = manifest_res
                .as_ref()
                .ok()
                .map(|m| m.catalogs.clone())
                .unwrap_or_default();
            let _ = tx.send(WorkerMsg::ManifestLoaded {
                gen,
                res: manifest_res,
            });
            ctx.request_repaint();

            for cat in catalogs.into_iter().take(10) {
                let c = Arc::clone(&client);
                let tx_c = tx.clone();
                let ctx_c = ctx.clone();
                thread::spawn(move || {
                    let res = c.fetch_catalog(&cat.media_type, &cat.id);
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
        self.show_versions_modal = false;
        self.streams.clear();
        self.active_stream_idx = None;
        self.clear_series_state();
        self.view = View::Detail(item_id.clone());

        if let Some(item) = self.items_by_id.get(&item_id).cloned() {
            if is_series(&item.media_type) {
                self.load_seasons(&item.id, ctx);
            }
        }
    }

    fn load_seasons(&mut self, series_id: &str, ctx: &egui::Context) {
        let Some(ref client) = self.client else {
            return;
        };
        self.seasons_series_id = Some(series_id.to_string());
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
        let Some(ref client) = self.client else {
            return;
        };
        self.episodes.clear();
        self.episodes_loading = true;
        self.selected_episode_id = None;
        self.selected_episode_label = None;
        self.streams.clear();
        self.show_versions_modal = false;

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
        if jobs.is_empty() {
            return;
        }
        let gen = self.generation;
        let client = Arc::clone(client);
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        thread::spawn(move || {
            for (ep_id, url) in jobs {
                if let Ok(image) = client.fetch_image(&url) {
                    let _ = tx.send(WorkerMsg::EpisodeThumbLoaded {
                        gen,
                        episode_id: ep_id,
                        image,
                    });
                    ctx.request_repaint();
                }
            }
        });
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
        if self.mode == AppMode::Normal {
            let _ = config::save_config(&self.current_config());
        }
        if self.manifest.is_some() {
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
        if jobs.is_empty() {
            return;
        }
        let gen = self.generation;
        let client = Arc::clone(client);
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        thread::spawn(move || {
            for (item_id, url) in jobs {
                if let Ok(image) = client.fetch_image(&url) {
                    let _ = tx.send(WorkerMsg::PosterLoaded {
                        gen,
                        item_id,
                        image,
                    });
                    ctx.request_repaint();
                }
            }
        });
    }

    fn load_streams(&mut self, media_type: &str, item_id: &str, label: &str, ctx: &egui::Context) {
        let Some(ref client) = self.client else {
            return;
        };
        self.streams.clear();
        self.streams_loading = true;
        self.show_versions_modal = true;
        self.versions_modal_title = label.to_string();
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
        self.active_stream_idx = idx;
        self.active_stream_url = Some(stream.url.clone());
        let raw_title = if stream.title.is_empty() {
            stream.name.clone()
        } else {
            stream.title.clone()
        };
        self.active_stream_title = Some(clean_display_text(&raw_title));
        self.view = View::Player;

        let langs = detect_languages(&raw_title);
        self.selected_audio = langs.first().cloned().unwrap_or_else(|| "Default".to_string());
        self.selected_sub = if raw_title.to_ascii_uppercase().contains("SUB") {
            "IT".to_string()
        } else {
            "Off".to_string()
        };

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
                WorkerMsg::ProfilesLoaded { gen, res } if gen == self.generation => match res {
                    Ok(profiles) => {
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
                        self.fail_smoke(format!("Profiles error: {e}"), ctx);
                    }
                },
                WorkerMsg::ManifestLoaded { gen, res } if gen == self.generation => match res {
                    Ok(manifest) => {
                        self.error_text = None;
                        self.status_text = format!("{} cataloghi", manifest.catalogs.len());
                        if self.mode == AppMode::Normal {
                            let _ = config::save_config(&self.current_config());
                        }
                        let empty = manifest.catalogs.is_empty();
                        self.manifest = Some(manifest);
                        if self.mode == AppMode::SmokeTest || self.profile_picked {
                            self.view = View::Browse;
                        } else if !self.profiles.is_empty() {
                            self.view = View::Profiles;
                        } else {
                            self.view = View::Browse;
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
                WorkerMsg::CatalogLoaded {
                    gen,
                    catalog_id,
                    res,
                } if gen == self.generation => {
                    self.is_loading = false;
                    match res {
                        Ok(items) => {
                            for it in &items {
                                self.items_by_id.insert(it.id.clone(), it.clone());
                            }
                            self.load_posters(&items, ctx);
                            self.catalog_rows.insert(catalog_id, items);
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
                            for it in &items {
                                self.items_by_id.insert(it.id.clone(), it.clone());
                            }
                            self.load_posters(&items, ctx);
                            self.search_results = items;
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
                WorkerMsg::SeasonsLoaded {
                    gen,
                    series_id,
                    res,
                } if gen == self.generation && self.seasons_series_id.as_deref() == Some(&series_id) => {
                    match res {
                        Ok(seasons) => {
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
                self.load_streams(&first_item.media_type, &first_item.id, &first_item.name, ctx);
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
                                    .desired_width(200.0)
                                    .hint_text(
                                        RichText::new("Cerca film o serie...")
                                            .color(PLACEHOLDER_COLOR),
                                    ),
                            );
                            if resp.changed() {
                                self.search_last_change = Some(Instant::now());
                                if self.search_query.trim().is_empty() {
                                    self.search_submitted.clear();
                                    self.search_results.clear();
                                    self.search_error = None;
                                    self.search_loading = false;
                                }
                            }
                            if resp.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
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
            if changed_at.elapsed() >= Duration::from_millis(380) {
                self.search_last_change = None;
                self.trigger_search(ctx);
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }

        if self.show_profile_menu {
            let mut chosen: Option<Profile> = None;
            let mut open_profiles = false;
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
                    ui.set_min_width(180.0);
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
            if logout {
                self.show_profile_menu = false;
                self.profile_picked = false;
                if self.mode == AppMode::Normal {
                    config::clear_config();
                }
                self.view = View::Login;
            }
        }
    }

    fn render_profiles(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut chosen: Option<Profile> = None;
        let avail_w = ui.available_width().max(320.0);
        let avail_h = ui.available_height().max(260.0);
        let count = self.profiles.len().max(1);

        let gap = 22.0_f32;
        let max_tile = 136.0_f32;
        let min_tile = 84.0_f32;
        let ideal_cols = ((avail_w - 64.0) / (max_tile + gap)).floor().max(1.0) as usize;
        let cols = count.min(ideal_cols).max(1);
        let tile_size = (((avail_w - 64.0) - (cols.saturating_sub(1) as f32 * gap)) / cols as f32)
            .clamp(min_tile, max_tile);

        let rows = count.div_ceil(cols);
        let grid_h = rows as f32 * (tile_size + 38.0) + rows.saturating_sub(1) as f32 * gap;
        let top_pad = ((avail_h - grid_h - 90.0) * 0.42).max(24.0);

        egui::ScrollArea::vertical()
            .id_salt("profiles_scroll")
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(top_pad);
                    ui.label(
                        RichText::new("Chi sta guardando?")
                            .size(32.0)
                            .strong()
                            .color(Color32::WHITE),
                    );
                    ui.add_space(30.0);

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
                                let img_rect = Rect::from_min_size(
                                    rect.min,
                                    Vec2::splat(tile_size),
                                );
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
                                if hovered {
                                    ui.painter().rect_stroke(
                                        img_rect,
                                        Rounding::ZERO,
                                        Stroke::new(3.0_f32, Color32::WHITE),
                                    );
                                } else {
                                    ui.painter().rect_stroke(
                                        img_rect,
                                        Rounding::ZERO,
                                        Stroke::new(1.0_f32, BORDER_SUBTLE),
                                    );
                                }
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

                        // Instance preset dropdown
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
                            egui::TextEdit::singleline(&mut self.base_url)
                                .hint_text(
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
                                "StreamFast v{} — Le credenziali vengono salvate automaticamente in locale",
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
            .show(ui, |ui| {
                ui.add_space(12.0);

                // Search results mode (remote via AIOStreams)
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
                    ui.add_space(14.0);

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

                // Hero Banner (sharp edges, smooth GPU vertex gradient, zero image stretch)
                if let Some(ref hero) = hero_item {
                    let w = (ui.available_width() - 48.0).max(520.0);
                    let h = 360.0;
                    ui.horizontal(|ui| {
                        ui.add_space(24.0);
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::hover());
                        let p = ui.painter();
                        p.rect_filled(rect, Rounding::ZERO, BG_HERO);

                        if let Some(tex) = self.poster_textures.get(&hero.id) {
                            let art_w = (w * 0.56).max(300.0);
                            let art_rect = Rect::from_min_max(
                                Pos2::new(rect.right() - art_w, rect.top()),
                                rect.right_bottom(),
                            );
                            let uv = cover_uv(tex.size_vec2(), art_rect.size());
                            p.image(tex.id(), art_rect, uv, Color32::WHITE);

                            // Smooth GPU vertex-colored left fade (no banding, no seam!)
                            let fade_w = art_w * 0.72;
                            paint_horizontal_gradient(
                                p,
                                Rect::from_min_max(
                                    art_rect.left_top(),
                                    Pos2::new(art_rect.left() + fade_w, rect.bottom()),
                                ),
                                BG_HERO,
                                Color32::from_rgba_unmultiplied(BG_HERO.r(), BG_HERO.g(), BG_HERO.b(), 0),
                            );
                            // Smooth GPU vertex-colored bottom fade
                            paint_vertical_gradient(
                                p,
                                Rect::from_min_max(
                                    Pos2::new(art_rect.left(), rect.bottom() - 120.0),
                                    rect.right_bottom(),
                                ),
                                Color32::from_rgba_unmultiplied(BG_HERO.r(), BG_HERO.g(), BG_HERO.b(), 0),
                                BG_HERO,
                            );
                        }

                        p.rect_stroke(rect, Rounding::ZERO, Stroke::new(1.0_f32, BORDER_SUBTLE));

                        let text_rect = Rect::from_min_max(
                            rect.left_top() + Vec2::new(40.0, 56.0),
                            Pos2::new(rect.left() + (w * 0.52).max(320.0), rect.bottom() - 28.0),
                        );
                        #[allow(deprecated)]
                        ui.allocate_ui_at_rect(text_rect, |ui| {
                            ui.vertical(|ui| {
                                ui.set_max_width(text_rect.width());
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&hero.name)
                                            .size(36.0)
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(8.0);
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
                                        .size(13.5)
                                        .color(TEXT_MUTED),
                                );
                                ui.add_space(14.0);
                                if let Some(ref desc) = hero.description {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(truncate_text(desc, 220))
                                                .size(14.0)
                                                .color(Color32::from_rgb(220, 225, 234)),
                                        )
                                        .wrap(),
                                    );
                                }
                                ui.add_space(24.0);
                                ui.horizontal(|ui| {
                                    let play_btn = egui::Button::new(
                                        RichText::new("Riproduci")
                                            .size(15.0)
                                            .strong()
                                            .color(Color32::BLACK),
                                    )
                                    .fill(Color32::WHITE)
                                    .stroke(Stroke::NONE)
                                    .rounding(Rounding::ZERO)
                                    .min_size(Vec2::new(136.0, 42.0));
                                    if ui
                                        .add(play_btn)
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        play_item = Some(hero.clone());
                                    }

                                    ui.add_space(10.0);
                                    let info_btn = egui::Button::new(
                                        RichText::new("Dettagli")
                                            .size(15.0)
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(Color32::from_rgba_unmultiplied(64, 70, 86, 220))
                                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(100, 108, 128)))
                                    .rounding(Rounding::ZERO)
                                    .min_size(Vec2::new(112.0, 42.0));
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
                    ui.add_space(28.0);
                }

                // Film / Serie page: full clean poster grid; Home: horizontal rows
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
                            .size(26.0)
                            .strong()
                            .color(Color32::WHITE),
                        );
                    });
                    ui.add_space(14.0);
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

                        ui.horizontal(|ui| {
                            ui.add_space(24.0);
                            ui.label(
                                RichText::new(&cat.name)
                                    .size(19.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                        });
                        ui.add_space(10.0);

                        egui::ScrollArea::horizontal()
                            .id_salt(format!("row_{}", cat.id))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.add_space(24.0);
                                    for item in items {
                                        if draw_poster_card(
                                            ui,
                                            item,
                                            self.poster_textures.get(&item.id),
                                            154.0,
                                            226.0,
                                        ) {
                                            open_detail_id = Some(item.id.clone());
                                        }
                                        ui.add_space(12.0);
                                    }
                                    ui.add_space(16.0);
                                });
                            });
                        ui.add_space(26.0);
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
            if is_series(&item.media_type) {
                self.open_detail(item.id.clone(), ctx);
            } else {
                self.load_streams(&item.media_type, &item.id, &item.name, ctx);
            }
        }
    }

    fn render_detail(&mut self, item_id: &str, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(item) = self.items_by_id.get(item_id).cloned() else {
            self.view = View::Browse;
            return;
        };
        let series_mode = is_series(&item.media_type);
        let mut go_back = false;
        let mut fetch_movie_versions = false;
        let mut next_season: Option<(usize, Season)> = None;
        let mut clicked_ep: Option<Episode> = None;

        egui::ScrollArea::vertical()
            .id_salt("detail_scroll")
            .show(ui, |ui| {
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    ui.add_space(28.0);
                    if ui
                        .add(
                            egui::Button::new(RichText::new("< Indietro").size(14.0))
                                .fill(BG_CARD)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .rounding(Rounding::ZERO),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        go_back = true;
                    }
                });
                ui.add_space(20.0);

                ui.horizontal_top(|ui| {
                    ui.add_space(28.0);
                    let poster_size = Vec2::new(220.0, 326.0);
                    let (p_rect, _) = ui.allocate_exact_size(poster_size, egui::Sense::hover());
                    if let Some(tex) = self.poster_textures.get(&item.id) {
                        ui.painter().image(
                            tex.id(),
                            p_rect,
                            cover_uv(tex.size_vec2(), p_rect.size()),
                            Color32::WHITE,
                        );
                    } else {
                        ui.painter().rect_filled(p_rect, Rounding::ZERO, BG_CARD);
                    }
                    ui.painter()
                        .rect_stroke(p_rect, Rounding::ZERO, Stroke::new(1.0_f32, BORDER_SUBTLE));

                    ui.add_space(32.0);
                    ui.vertical(|ui| {
                        ui.set_max_width((ui.available_width() - 40.0).max(280.0));
                        ui.label(
                            RichText::new(&item.name)
                                .size(34.0)
                                .strong()
                                .color(Color32::WHITE),
                        );
                        ui.add_space(8.0);
                        let mut meta = Vec::new();
                        meta.push(if series_mode { "Serie TV" } else { "Film" }.to_string());
                        if let Some(ref yr) = item.release_info {
                            meta.push(yr.clone());
                        }
                        if let Some(ref r) = item.imdb_rating {
                            meta.push(format!("IMDb {r}"));
                        }
                        ui.label(RichText::new(meta.join("  |  ")).size(14.0).color(TEXT_MUTED));
                        ui.add_space(14.0);

                        if let Some(ref desc) = item.description {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(desc)
                                        .size(14.5)
                                        .color(Color32::from_rgb(222, 226, 234)),
                                )
                                .wrap(),
                            );
                        } else {
                            ui.label(
                                RichText::new("Nessuna trama disponibile.")
                                    .size(14.0)
                                    .color(TEXT_MUTED),
                            );
                        }

                        if !series_mode {
                            ui.add_space(22.0);
                            let play_btn = egui::Button::new(
                                RichText::new("Riproduci")
                                    .size(15.5)
                                    .strong()
                                    .color(Color32::BLACK),
                            )
                            .fill(Color32::WHITE)
                            .stroke(Stroke::NONE)
                            .rounding(Rounding::ZERO)
                            .min_size(Vec2::new(150.0, 42.0));
                            if ui
                                .add(play_btn)
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                fetch_movie_versions = true;
                            }
                        }
                    });
                });

                // Series Seasons & Episodes Section
                if series_mode {
                    ui.add_space(28.0);
                    ui.horizontal(|ui| {
                        ui.add_space(28.0);
                        ui.label(
                            RichText::new("Episodi")
                                .size(22.0)
                                .strong()
                                .color(Color32::WHITE),
                        );
                        ui.add_space(18.0);
                        for (idx, season) in self.seasons.iter().enumerate() {
                            let active = idx == self.selected_season_idx;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(&season.name)
                                            .size(13.5)
                                            .color(if active { Color32::BLACK } else { TEXT_PRIMARY })
                                            .strong(),
                                    )
                                    .fill(if active {
                                        Color32::WHITE
                                    } else {
                                        BG_CARD
                                    })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if active { Color32::WHITE } else { BORDER_SUBTLE },
                                    ))
                                    .rounding(Rounding::ZERO),
                                )
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                next_season = Some((idx, season.clone()));
                            }
                            ui.add_space(6.0);
                        }
                    });
                    ui.add_space(14.0);

                    if self.episodes_loading {
                        ui.horizontal(|ui| {
                            ui.add_space(28.0);
                            ui.spinner();
                            ui.label(RichText::new("Caricamento episodi...").color(TEXT_MUTED));
                        });
                    } else if self.episodes.is_empty() {
                        ui.horizontal(|ui| {
                            ui.add_space(28.0);
                            ui.label(
                                RichText::new("Nessun episodio disponibile per questa serie.")
                                    .color(TEXT_MUTED),
                            );
                        });
                    } else {
                        for ep in &self.episodes {
                            let selected =
                                self.selected_episode_id.as_deref() == Some(ep.id.as_str());
                            ui.horizontal(|ui| {
                                ui.add_space(28.0);
                                let row_w = (ui.available_width() - 56.0).max(320.0);
                                let (row_rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(row_w, 120.0),
                                    egui::Sense::click(),
                                );
                                let hovered = resp.hovered();
                                ui.painter().rect_filled(
                                    row_rect,
                                    Rounding::ZERO,
                                    if hovered || selected {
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
                                        if hovered || selected {
                                            Color32::WHITE
                                        } else {
                                            BORDER_SUBTLE
                                        },
                                    ),
                                );

                                let thumb_rect = Rect::from_min_size(
                                    row_rect.min + Vec2::new(12.0, 11.0),
                                    Vec2::new(174.0, 98.0),
                                );
                                if let Some(tex) = self.episode_textures.get(&ep.id) {
                                    ui.painter().image(
                                        tex.id(),
                                        thumb_rect,
                                        cover_uv(tex.size_vec2(), thumb_rect.size()),
                                        Color32::WHITE,
                                    );
                                } else {
                                    ui.painter().rect_filled(
                                        thumb_rect,
                                        Rounding::ZERO,
                                        Color32::from_gray(30),
                                    );
                                }

                                let text_rect = Rect::from_min_max(
                                    Pos2::new(thumb_rect.right() + 18.0, row_rect.top() + 14.0),
                                    Pos2::new(row_rect.right() - 16.0, row_rect.bottom() - 12.0),
                                );
                                #[allow(deprecated)]
                                ui.allocate_ui_at_rect(text_rect, |ui| {
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(format!(
                                                    "E{}  {}",
                                                    ep.episode_number, ep.name
                                                ))
                                                .size(16.0)
                                                .strong()
                                                .color(Color32::WHITE),
                                            );
                                            if let Some(mins) = ep.runtime_minutes {
                                                ui.label(
                                                    RichText::new(format!("{mins} min"))
                                                        .size(13.0)
                                                        .color(TEXT_MUTED),
                                                );
                                            }
                                        });
                                        ui.add_space(6.0);
                                        if let Some(ref desc) = ep.description {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(truncate_text(desc, 220))
                                                        .size(13.5)
                                                        .color(TEXT_MUTED),
                                                )
                                                .wrap(),
                                            );
                                        }
                                    });
                                });

                                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    clicked_ep = Some(ep.clone());
                                }
                            });
                            ui.add_space(8.0);
                        }
                    }
                }

                ui.add_space(36.0);
            });

        if go_back {
            self.view = View::Browse;
            self.show_versions_modal = false;
        }
        if fetch_movie_versions {
            self.load_streams(&item.media_type, &item.id, &item.name, ctx);
        }
        if let Some((idx, s)) = next_season {
            self.selected_season_idx = idx;
            self.load_episodes(&item.id, s, ctx);
        }
        if let Some(ep) = clicked_ep {
            let lbl = format!("S{}E{} - {}", ep.season_number, ep.episode_number, ep.name);
            self.selected_episode_id = Some(ep.id.clone());
            self.selected_episode_label = Some(lbl.clone());
            self.load_streams("series", &ep.id, &lbl, ctx);
        }
    }

    fn render_versions_modal(&mut self, ctx: &egui::Context) {
        if !self.show_versions_modal {
            return;
        }
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut chosen: Option<(usize, StreamVersion)> = None;

        // Darkened backdrop covering the whole window
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("versions_modal_backdrop"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter()
                    .rect_filled(rect, Rounding::ZERO, Color32::from_black_alpha(195));
                if resp.clicked() {
                    close = true;
                }
            });

        // Centered modal dialog
        let modal_w = (screen.width() - 80.0).clamp(420.0, 680.0);
        let modal_h = (screen.height() - 120.0).clamp(320.0, 520.0);
        egui::Area::new(egui::Id::new("versions_modal_box"))
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(BG_SURFACE)
                    .rounding(Rounding::ZERO)
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(80, 88, 104)))
                    .inner_margin(Margin::same(20.0))
                    .show(ui, |ui| {
                        ui.set_width(modal_w);
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new("Scegli versione")
                                        .size(19.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                );
                                if !self.versions_modal_title.is_empty() {
                                    ui.label(
                                        RichText::new(truncate_text(&self.versions_modal_title, 62))
                                            .size(12.5)
                                            .color(TEXT_MUTED),
                                    );
                                }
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
                            });
                        });
                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(10.0);

                        if self.streams_loading {
                            ui.vertical_centered(|ui| {
                                ui.add_space(40.0);
                                ui.spinner();
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new("Ricerca stream su AIOStreams...")
                                        .color(TEXT_MUTED),
                                );
                                ui.add_space(40.0);
                            });
                        } else if self.streams.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.add_space(40.0);
                                ui.label(
                                    RichText::new("Nessuna versione trovata.").color(TEXT_MUTED),
                                );
                                ui.add_space(40.0);
                            });
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("versions_modal_scroll")
                                .max_height(modal_h - 110.0)
                                .show(ui, |ui| {
                                    for (idx, stream) in self.streams.iter().enumerate() {
                                        let active = self.active_stream_idx == Some(idx)
                                            && self.view == View::Player;
                                        let title = clean_display_text(if stream.title.is_empty() {
                                            &stream.name
                                        } else {
                                            &stream.title
                                        });
                                        let (row_rect, resp) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width() - 6.0, 68.0),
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

                                        let inner = Rect::from_min_max(
                                            row_rect.min + Vec2::new(14.0, 10.0),
                                            row_rect.max - Vec2::new(14.0, 8.0),
                                        );
                                        #[allow(deprecated)]
                                        ui.allocate_ui_at_rect(inner, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.vertical(|ui| {
                                                    ui.set_max_width(inner.width() - 86.0);
                                                    ui.label(
                                                        RichText::new(truncate_text(&title, 78))
                                                            .size(13.0)
                                                            .strong()
                                                            .color(Color32::WHITE),
                                                    );
                                                    ui.add_space(5.0);
                                                    ui.horizontal_wrapped(|ui| {
                                                        draw_stream_badges(ui, stream);
                                                    });
                                                });
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        if ui
                                                            .add(
                                                                egui::Button::new(
                                                                    RichText::new("Play")
                                                                        .strong()
                                                                        .color(Color32::BLACK),
                                                                )
                                                                .fill(Color32::WHITE)
                                                                .stroke(Stroke::NONE)
                                                                .rounding(Rounding::ZERO)
                                                                .min_size(Vec2::new(64.0, 32.0)),
                                                            )
                                                            .on_hover_cursor(CursorIcon::PointingHand)
                                                            .clicked()
                                                        {
                                                            chosen = Some((idx, stream.clone()));
                                                        }
                                                    },
                                                );
                                            });
                                        });

                                        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                            chosen = Some((idx, stream.clone()));
                                        }
                                        ui.add_space(6.0);
                                    }
                                });
                        }
                    });
            });

        if close {
            self.show_versions_modal = false;
        }
        if let Some((idx, s)) = chosen {
            self.open_and_play(&s, Some(idx));
        }
    }

    fn render_player(&mut self, ctx: &egui::Context, status: &PlayerStatus) {
        let mut exit_player = false;

        // Pinned top bar
        egui::TopBottomPanel::top("player_top")
            .exact_height(50.0)
            .frame(
                egui::Frame::none()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(Margin::symmetric(16.0, 8.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("< Indietro").size(13.5))
                                .fill(BG_CARD)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .rounding(Rounding::ZERO)
                                .min_size(Vec2::new(90.0, 32.0)),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        exit_player = true;
                    }
                    ui.add_space(14.0);
                    if let Some(ref title) = self.active_stream_title {
                        ui.label(
                            RichText::new(truncate_text(title, 78))
                                .size(14.0)
                                .strong()
                                .color(Color32::WHITE),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !self.streams.is_empty()
                            && ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Versione").size(13.5).color(Color32::WHITE),
                                    )
                                    .fill(if self.show_versions_modal {
                                        ACCENT_RED
                                    } else {
                                        BG_CARD
                                    })
                                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                    .rounding(Rounding::ZERO)
                                    .min_size(Vec2::new(86.0, 32.0)),
                                )
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                        {
                            self.show_versions_modal = !self.show_versions_modal;
                        }
                        ui.add_space(10.0);
                        let backend_label = self.player.capabilities().backend_name;
                        badge(
                            ui,
                            backend_label,
                            if backend_label == "libmpv" {
                                Color32::from_rgb(32, 118, 66)
                            } else {
                                Color32::from_rgb(64, 70, 86)
                            },
                        );
                    });
                });
            });

        // Pinned bottom control bar
        egui::TopBottomPanel::bottom("player_bottom")
            .exact_height(58.0)
            .frame(
                egui::Frame::none()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(Margin::symmetric(16.0, 10.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let is_playing = status.state == PlaybackState::Playing;
                    let toggle_lbl = if is_playing { "Pausa" } else { "Play" };
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(toggle_lbl)
                                    .size(13.5)
                                    .strong()
                                    .color(Color32::BLACK),
                            )
                            .fill(Color32::WHITE)
                            .stroke(Stroke::NONE)
                            .rounding(Rounding::ZERO)
                            .min_size(Vec2::new(66.0, 34.0)),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        let res = if is_playing {
                            self.player.pause()
                        } else {
                            self.player.play()
                        };
                        if let Err(e) = res {
                            self.player_error = Some(e);
                        }
                    }

                    ui.add_space(10.0);
                    let dur = status.duration_secs.max(0.0);
                    let mut pos = self
                        .seek_drag_secs
                        .unwrap_or(status.position_secs)
                        .clamp(0.0, dur.max(0.01));
                    let slider_w = (ui.available_width() - 340.0).max(80.0);
                    ui.spacing_mut().slider_width = slider_w;
                    let resp = ui.add_enabled(
                        dur > 0.0,
                        egui::Slider::new(&mut pos, 0.0..=dur.max(0.01)).show_value(false),
                    );
                    if resp.dragged() {
                        self.seek_drag_secs = Some(pos);
                    }
                    if resp.drag_stopped() || (resp.changed() && !resp.dragged()) {
                        if let Err(e) = self.player.seek(pos) {
                            self.player_error = Some(e);
                        }
                        self.seek_drag_secs = None;
                    }
                    ui.monospace(format!("{} / {}", format_time(pos), format_time(dur)));

                    ui.add_space(12.0);
                    let audio_tracks = self.player.audio_tracks();
                    let sub_tracks = self.player.sub_tracks();
                    let active_audio_label = audio_tracks
                        .iter()
                        .find(|t| t.selected)
                        .map(|t| truncate_text(&t.label, 14))
                        .unwrap_or_else(|| self.selected_audio.clone());
                    let active_sub_label = sub_tracks
                        .iter()
                        .find(|t| t.selected)
                        .map(|t| truncate_text(&t.label, 14))
                        .unwrap_or_else(|| self.selected_sub.clone());

                    let mut pick_audio: Option<i64> = None;
                    egui::ComboBox::from_id_salt("player_audio_lang")
                        .selected_text(format!("Audio: {active_audio_label}"))
                        .width(120.0)
                        .show_ui(ui, |ui| {
                            if audio_tracks.is_empty() {
                                for lang in ["Default", "IT", "EN", "ES", "FR", "DE", "JA"] {
                                    ui.selectable_value(
                                        &mut self.selected_audio,
                                        lang.to_string(),
                                        lang,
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

                    let mut pick_sub: Option<i64> = None;
                    egui::ComboBox::from_id_salt("player_sub_lang")
                        .selected_text(format!("Sub: {active_sub_label}"))
                        .width(108.0)
                        .show_ui(ui, |ui| {
                            if sub_tracks.is_empty() {
                                for lang in ["Off", "IT", "EN", "ES", "FR", "DE"] {
                                    ui.selectable_value(
                                        &mut self.selected_sub,
                                        lang.to_string(),
                                        lang,
                                    )
                                    .on_hover_cursor(CursorIcon::PointingHand);
                                }
                            } else {
                                let none_selected = !sub_tracks.iter().any(|t| t.selected);
                                if ui
                                    .selectable_label(none_selected, "Off")
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    pick_sub = Some(0);
                                    self.selected_sub = "Off".to_string();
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
                });
            });

        // Video canvas filling the center cleanly
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Color32::BLACK))
            .show(ctx, |ui| {
                let outer = ui.max_rect();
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
                        Vec2::new((outer.width() - 80.0).clamp(260.0, 620.0), 160.0),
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
            });

        if exit_player {
            self.player.stop();
            self.video_texture = None;
            self.seek_drag_secs = None;
            self.active_stream_url = None;
            self.active_stream_title = None;
            self.video_frames_received = 0;
            self.player_error = None;
            self.show_versions_modal = false;
            self.view = match self.selected_item_id.clone() {
                Some(id) => View::Detail(id),
                None => View::Browse,
            };
        }
    }
}

impl eframe::App for StreamFastApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.apply_theme(ctx);

        if !self.startup_done {
            self.startup_done = true;
            if self.mode == AppMode::Normal {
                self.check_update_async(ctx);
                if self.auto_login_pending {
                    self.auto_login_pending = false;
                    self.connect(ctx);
                }
            } else if self.mode == AppMode::MockDemo && self.generation == 0 {
                self.connect(ctx);
            }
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
                    View::Detail(id) => self.render_detail(&id, ui, ctx),
                    View::Player => {}
                });
        }

        self.render_versions_modal(ctx);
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

fn draw_poster_grid(
    ui: &mut egui::Ui,
    items: &[CatalogItem],
    textures: &HashMap<String, TextureHandle>,
) -> Option<String> {
    let mut clicked = None;
    let avail = (ui.available_width() - 48.0).max(200.0);
    let card_w = 156.0;
    let gap = 14.0;
    let cols = ((avail + gap) / (card_w + gap)).floor().max(2.0) as usize;
    for chunk in items.chunks(cols) {
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            for item in chunk {
                if draw_poster_card(ui, item, textures.get(&item.id), card_w, 230.0) {
                    clicked = Some(item.id.clone());
                }
                ui.add_space(gap);
            }
        });
        ui.add_space(18.0);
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
        ui.allocate_exact_size(Vec2::new(card_w, poster_h + 30.0), egui::Sense::click());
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
            FontId::proportional(12.5),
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
    painter.text(
        Pos2::new(card_rect.left() + 2.0, p_rect.bottom() + 6.0),
        egui::Align2::LEFT_TOP,
        truncate_text(&item.name, 22),
        FontId::proportional(13.0),
        if hovered { Color32::WHITE } else { TEXT_MUTED },
    );
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn draw_stream_badges(ui: &mut egui::Ui, stream: &StreamVersion) {
    if let Some(ref res) = stream.resolution {
        badge(ui, res, Color32::from_rgb(40, 92, 160));
    }
    if let Some(ref vc) = stream.video_codec {
        badge(ui, video_codec_label(vc), Color32::from_rgb(60, 72, 92));
    }
    if stream.dynamic_range != DynamicRange::Sdr {
        badge(
            ui,
            dynamic_range_label(stream.dynamic_range),
            Color32::from_rgb(168, 96, 20),
        );
    }
    if let Some(ref ac) = stream.audio_codec {
        badge(ui, audio_codec_label(ac), Color32::from_rgb(42, 108, 86));
    }
    if stream.dolby_atmos {
        badge(ui, "Atmos", Color32::from_rgb(122, 52, 152));
    }
    if let Some(ref sz) = stream.size_label {
        badge(ui, sz, Color32::from_gray(64));
    }
    if stream.is_cached {
        badge(ui, "Cached", Color32::from_rgb(32, 128, 66));
    }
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
    egui::Frame::none()
        .fill(bg)
        .rounding(Rounding::ZERO)
        .inner_margin(Margin::symmetric(6.0, 2.0))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(11.5).color(Color32::WHITE));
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

fn dynamic_range_label(dr: DynamicRange) -> &'static str {
    match dr {
        DynamicRange::Sdr => "SDR",
        DynamicRange::Hdr10 => "HDR10",
        DynamicRange::Hdr10Plus => "HDR10+",
        DynamicRange::Hlg => "HLG",
        DynamicRange::DolbyVision => "DV",
    }
}

fn video_codec_label(vc: &VideoCodec) -> &str {
    match vc {
        VideoCodec::H264 => "H.264",
        VideoCodec::Hevc => "HEVC",
        VideoCodec::Av1 => "AV1",
        VideoCodec::Vp9 => "VP9",
        VideoCodec::Unknown(s) => s.as_str(),
    }
}

fn audio_codec_label(ac: &AudioCodec) -> &str {
    match ac {
        AudioCodec::Aac => "AAC",
        AudioCodec::Opus => "Opus",
        AudioCodec::Flac => "FLAC",
        AudioCodec::Ac3 => "AC-3",
        AudioCodec::Eac3 => "E-AC-3",
        AudioCodec::TrueHd => "TrueHD",
        AudioCodec::Dts => "DTS",
        AudioCodec::Unknown(s) => s.as_str(),
    }
}
