use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Color32, ColorImage, FontId, Layout, Margin, Rect, RichText, Rounding, Stroke,
    TextureHandle, TextureOptions, Vec2,
};

use crate::aiostreams::AioStreamsClient;
use crate::mock_server::MockAioStreamsServer;
use crate::player::{create_player, MediaPlayer};
use crate::types::{
    AioConfig, AudioCodec, CatalogItem, DynamicRange, ImageRgba, Manifest, PlaybackState,
    PlayerStatus, Profile, StreamVersion, VideoCodec,
};

const BG_DARK: Color32 = Color32::from_rgb(12, 14, 18);
const BG_SURFACE: Color32 = Color32::from_rgb(20, 23, 29);
const BG_CARD: Color32 = Color32::from_rgb(24, 28, 36);
const ACCENT_RED: Color32 = Color32::from_rgb(229, 9, 20);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(244, 245, 247);
const TEXT_MUTED: Color32 = Color32::from_rgb(160, 166, 178);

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
    PosterLoaded {
        gen: u64,
        item_id: String,
        image: ImageRgba,
    },
    StreamsLoaded {
        gen: u64,
        item_id: String,
        res: Result<Vec<StreamVersion>, String>,
    },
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
    search_query: String,
    show_profile_menu: bool,
    show_versions: bool,
    style_applied: bool,

    base_url: String,
    uuid: String,
    password: String,
    active_profile_id: Option<String>,
    status_text: String,
    error_text: Option<String>,
    is_loading: bool,

    client: Option<Arc<AioStreamsClient>>,
    mock_server: Option<MockAioStreamsServer>,
    profiles: Vec<Profile>,
    profile_textures: HashMap<String, TextureHandle>,
    manifest: Option<Manifest>,
    catalog_rows: HashMap<String, Vec<CatalogItem>>,
    items_by_id: HashMap<String, CatalogItem>,
    poster_textures: HashMap<String, TextureHandle>,
    posters_requested: HashSet<String>,

    selected_item_id: Option<String>,
    streams: Vec<StreamVersion>,
    streams_loading: bool,

    player: Box<dyn MediaPlayer>,
    video_texture: Option<TextureHandle>,
    active_stream_url: Option<String>,
    active_stream_title: Option<String>,
    video_frames_received: usize,
    player_error: Option<String>,
    seek_drag_secs: Option<f64>,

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
        let (base_url, uuid, password, active_profile_id) = if let Some(ref srv) = mock_server {
            let cfg = srv.default_config();
            (cfg.base_url, cfg.uuid, cfg.password, cfg.active_profile_id)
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
            search_query: String::new(),
            show_profile_menu: false,
            show_versions: false,
            style_applied: false,
            base_url,
            uuid,
            password,
            active_profile_id,
            status_text: String::new(),
            error_text: None,
            is_loading: false,
            client: None,
            mock_server,
            profiles: Vec::new(),
            profile_textures: HashMap::new(),
            manifest: None,
            catalog_rows: HashMap::new(),
            items_by_id: HashMap::new(),
            poster_textures: HashMap::new(),
            posters_requested: HashSet::new(),
            selected_item_id: None,
            streams: Vec::new(),
            streams_loading: false,
            player: create_player(),
            video_texture: None,
            active_stream_url: None,
            active_stream_title: None,
            video_frames_received: 0,
            player_error: None,
            seek_drag_secs: None,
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
        visuals.extreme_bg_color = BG_DARK;
        visuals.faint_bg_color = BG_CARD;
        visuals.widgets.noninteractive.bg_fill = BG_SURFACE;
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(36, 40, 50);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(52, 58, 72);
        visuals.widgets.active.bg_fill = Color32::from_rgb(66, 74, 92);
        visuals.override_text_color = Some(TEXT_PRIMARY);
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
        self.connect(ctx);
    }

    fn connect(&mut self, ctx: &egui::Context) {
        let cfg = self.current_config();
        if cfg.base_url.is_empty() {
            self.error_text = Some("Inserisci l'URL dell'istanza AIOStreams.".to_string());
            return;
        }
        self.generation += 1;
        let gen = self.generation;
        self.is_loading = true;
        self.error_text = None;
        self.status_text = "Connessione...".to_string();
        self.active_profile_id = None;
        self.profiles.clear();
        self.profile_textures.clear();
        self.manifest = None;
        self.catalog_rows.clear();
        self.items_by_id.clear();
        self.poster_textures.clear();
        self.posters_requested.clear();
        self.selected_item_id = None;
        self.streams.clear();
        self.show_versions = false;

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

            // Fetch catalogs in parallel (capped to 8 initial rows for speed)
            for cat in catalogs.into_iter().take(8) {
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

    fn reload_for_profile(&mut self, profile: Profile, ctx: &egui::Context) {
        self.active_profile_id = Some(profile.id);
        if !profile.uuid.is_empty() {
            self.uuid = profile.uuid;
        }
        if let Some(pw) = profile.password {
            self.password = pw;
        }
        self.show_profile_menu = false;
        self.connect(ctx);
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

    fn load_streams(&mut self, item: &CatalogItem, ctx: &egui::Context) {
        let Some(ref client) = self.client else {
            return;
        };
        self.selected_item_id = Some(item.id.clone());
        self.streams.clear();
        self.streams_loading = true;
        self.show_versions = true;
        self.status_text = format!("Caricamento versioni: {}...", item.name);

        let gen = self.generation;
        let client = Arc::clone(client);
        let media_type = item.media_type.clone();
        let item_id = item.id.clone();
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

    fn open_and_play(&mut self, stream: &StreamVersion) {
        self.player_error = None;
        self.video_frames_received = 0;
        self.video_texture = None;
        self.seek_drag_secs = None;
        self.active_stream_url = Some(stream.url.clone());
        self.active_stream_title = Some(if stream.title.is_empty() {
            stream.name.clone()
        } else {
            stream.title.clone()
        });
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

    fn process_messages(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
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
                        let empty = manifest.catalogs.is_empty();
                        self.manifest = Some(manifest);
                        self.view = View::Browse;
                        if empty {
                            self.is_loading = false;
                        }
                    }
                    Err(e) => {
                        self.is_loading = false;
                        self.error_text = Some(format!("Errore connessione: {e}"));
                        self.status_text = format!("Errore: {e}");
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
                WorkerMsg::PosterLoaded {
                    gen,
                    item_id,
                    image,
                } if gen == self.generation => {
                    let tex = texture_from_rgba(ctx, &format!("poster_{item_id}"), &image);
                    self.poster_textures.insert(item_id, tex);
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
                self.load_streams(&first_item, ctx);
                return;
            }
        }

        if !smoke.triggered_play && !self.streams.is_empty() {
            smoke.triggered_play = true;
            let chosen = self
                .streams
                .iter()
                .find(|s| s.url.contains("sample.mp4"))
                .or_else(|| self.streams.first())
                .cloned();
            if let Some(stream) = chosen {
                self.open_and_play(&stream);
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
        egui::TopBottomPanel::top("navbar")
            .exact_height(54.0)
            .frame(
                egui::Frame::none()
                    .fill(Color32::from_rgba_unmultiplied(12, 14, 18, 240))
                    .inner_margin(Margin::symmetric(24.0, 8.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Label::new(
                                RichText::new("STREAMFAST")
                                    .size(20.0)
                                    .strong()
                                    .color(ACCENT_RED),
                            )
                            .sense(egui::Sense::click()),
                        )
                        .clicked()
                    {
                        if self.manifest.is_some() {
                            self.view = View::Browse;
                            self.nav = NavFilter::Home;
                        }
                    }

                    ui.add_space(28.0);
                    if self.manifest.is_some() {
                        for (label, filter) in [
                            ("Home", NavFilter::Home),
                            ("Film", NavFilter::Movies),
                            ("Serie", NavFilter::Series),
                        ] {
                            let active = self.nav == filter && self.view == View::Browse;
                            let text = RichText::new(label)
                                .size(14.5)
                                .color(if active { TEXT_PRIMARY } else { TEXT_MUTED })
                                .strong();
                            if ui
                                .add(egui::Button::new(text).fill(if active {
                                    Color32::from_rgb(42, 46, 56)
                                } else {
                                    Color32::TRANSPARENT
                                }).rounding(Rounding::same(14.0)))
                                .clicked()
                            {
                                self.nav = filter;
                                self.view = View::Browse;
                            }
                            ui.add_space(4.0);
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // Profile / connection button
                        let active_profile = self
                            .profiles
                            .iter()
                            .find(|p| self.active_profile_id.as_deref() == Some(p.id.as_str()))
                            .cloned();

                        if let Some(ref p) = active_profile {
                            if let Some(tex) = self.profile_textures.get(&p.id) {
                                let img = egui::Image::new((tex.id(), Vec2::splat(30.0)))
                                    .rounding(Rounding::same(6.0));
                                if ui.add(egui::ImageButton::new(img).frame(false)).clicked() {
                                    self.show_profile_menu = !self.show_profile_menu;
                                }
                            } else if ui.button(&p.name).clicked() {
                                self.show_profile_menu = !self.show_profile_menu;
                            }
                        } else if ui.button("Connetti").clicked() {
                            self.view = View::Login;
                        }

                        if self.manifest.is_some() {
                            ui.add_space(10.0);
                            ui.add(
                                egui::TextEdit::singleline(&mut self.search_query)
                                    .desired_width(170.0)
                                    .hint_text("Cerca..."),
                            );
                        }

                        if self.is_loading {
                            ui.add_space(8.0);
                            ui.spinner();
                        }
                    });
                });
            });

        if self.show_profile_menu {
            let mut chosen: Option<Profile> = None;
            let mut open_login = false;
            egui::Window::new("Profilo")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::RIGHT_TOP, Vec2::new(-20.0, 58.0))
                .show(ctx, |ui| {
                    for p in &self.profiles {
                        let selected =
                            self.active_profile_id.as_deref() == Some(p.id.as_str());
                        ui.horizontal(|ui| {
                            if let Some(tex) = self.profile_textures.get(&p.id) {
                                ui.image((tex.id(), Vec2::splat(24.0)));
                            }
                            if ui.selectable_label(selected, &p.name).clicked() {
                                chosen = Some(p.clone());
                            }
                        });
                    }
                    ui.separator();
                    if ui.button("Cambia istanza / Login").clicked() {
                        open_login = true;
                    }
                });
            if let Some(p) = chosen {
                self.reload_for_profile(p, ctx);
            }
            if open_login {
                self.show_profile_menu = false;
                self.view = View::Login;
            }
        }
    }

    fn render_login(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.16).max(32.0));
            egui::Frame::none()
                .fill(BG_SURFACE)
                .rounding(Rounding::same(14.0))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(44, 48, 60)))
                .inner_margin(Margin::same(32.0))
                .show(ui, |ui| {
                    ui.set_width(400.0);
                    ui.label(
                        RichText::new("STREAMFAST")
                            .size(26.0)
                            .strong()
                            .color(ACCENT_RED),
                    );
                    ui.label(
                        RichText::new("Collega la tua istanza AIOStreams (Standard o /jellyfin)")
                            .size(13.0)
                            .color(TEXT_MUTED),
                    );
                    ui.add_space(20.0);

                    ui.label(RichText::new("URL Istanza").size(12.5).color(TEXT_MUTED));
                    ui.add_sized(
                        [ui.available_width(), 34.0],
                        egui::TextEdit::singleline(&mut self.base_url)
                            .hint_text("https://.../jellyfin"),
                    );
                    ui.add_space(12.0);

                    ui.label(RichText::new("UUID").size(12.5).color(TEXT_MUTED));
                    ui.add_sized(
                        [ui.available_width(), 34.0],
                        egui::TextEdit::singleline(&mut self.uuid).hint_text("tuo-uuid"),
                    );
                    ui.add_space(12.0);

                    ui.label(RichText::new("Password").size(12.5).color(TEXT_MUTED));
                    ui.add_sized(
                        [ui.available_width(), 34.0],
                        egui::TextEdit::singleline(&mut self.password)
                            .password(true)
                            .hint_text("password"),
                    );

                    if let Some(ref err) = self.error_text {
                        ui.add_space(12.0);
                        ui.label(RichText::new(err).color(Color32::from_rgb(255, 110, 110)).size(12.5));
                    }

                    ui.add_space(20.0);
                    ui.horizontal(|ui| {
                        let connect_btn = egui::Button::new(
                            RichText::new("  Connetti  ").strong().color(Color32::WHITE),
                        )
                        .fill(ACCENT_RED)
                        .rounding(Rounding::same(8.0))
                        .min_size(Vec2::new(140.0, 38.0));
                        if ui.add(connect_btn).clicked() {
                            self.connect(ctx);
                        }

                        ui.add_space(8.0);
                        let mock_btn = egui::Button::new(
                            RichText::new("  Demo Mock  ").color(TEXT_PRIMARY),
                        )
                        .fill(Color32::from_rgb(44, 48, 58))
                        .rounding(Rounding::same(8.0))
                        .min_size(Vec2::new(120.0, 38.0));
                        if ui.add(mock_btn).clicked() {
                            self.start_mock_and_connect(ctx);
                        }

                        if self.is_loading {
                            ui.add_space(8.0);
                            ui.spinner();
                        }
                    });
                });
        });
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
                NavFilter::Series => {
                    c.media_type.eq_ignore_ascii_case("series")
                        || c.media_type.eq_ignore_ascii_case("tv")
                }
            })
            .cloned()
            .collect()
    }

    fn render_browse(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let catalogs = self.filtered_catalogs();
        let query = self.search_query.trim().to_ascii_lowercase();

        // Pick hero item (first available item across filtered catalogs)
        let hero_item: Option<CatalogItem> = catalogs
            .iter()
            .find_map(|c| {
                self.catalog_rows.get(&c.id).and_then(|items| {
                    items
                        .iter()
                        .find(|it| {
                            query.is_empty() || it.name.to_ascii_lowercase().contains(&query)
                        })
                        .cloned()
                })
            });

        let mut open_detail: Option<String> = None;
        let mut play_item: Option<CatalogItem> = None;

        egui::ScrollArea::vertical()
            .id_salt("browse_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(10.0);

                // Hero Banner
                if let Some(ref hero) = hero_item {
                    if query.is_empty() {
                        let w = (ui.available_width() - 48.0).max(400.0);
                        let h = 340.0;
                        ui.horizontal(|ui| {
                            ui.add_space(24.0);
                            let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::hover());
                            let p = ui.painter();
                            p.rect_filled(rect, Rounding::same(16.0), Color32::from_rgb(16, 18, 24));

                            // Right-side hero artwork
                            if let Some(tex) = self.poster_textures.get(&hero.id) {
                                let art_w = (w * 0.46).max(240.0);
                                let art_rect = Rect::from_min_max(
                                    egui::pos2(rect.right() - art_w, rect.top()),
                                    rect.right_bottom(),
                                );
                                p.image(
                                    tex.id(),
                                    art_rect,
                                    Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 225),
                                );
                                // Smooth dark fade from left onto artwork
                                let steps = 18;
                                for i in 0..steps {
                                    let t = i as f32 / steps as f32;
                                    let x0 = art_rect.left() + t * (art_w * 0.55);
                                    let x1 = art_rect.left() + (i + 1) as f32 / steps as f32 * (art_w * 0.55);
                                    let alpha = ((1.0 - t) * (1.0 - t) * 255.0) as u8;
                                    p.rect_filled(
                                        Rect::from_min_max(
                                            egui::pos2(x0, rect.top()),
                                            egui::pos2(x1 + 1.0, rect.bottom()),
                                        ),
                                        Rounding::ZERO,
                                        Color32::from_rgba_unmultiplied(16, 18, 24, alpha),
                                    );
                                }
                            }

                            // Hero text & buttons overlay (left)
                            let text_rect = Rect::from_min_max(
                                rect.left_top() + Vec2::new(40.0, 62.0),
                                egui::pos2(rect.left() + (w * 0.56).max(320.0), rect.bottom() - 28.0),
                            );
                            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(text_rect), |ui| {
                                ui.label(
                                    RichText::new(&hero.name)
                                        .size(38.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                );
                                ui.add_space(6.0);
                                let mut meta = Vec::new();
                                meta.push(if hero.media_type == "series" { "Serie" } else { "Film" }.to_string());
                                if let Some(ref yr) = hero.release_info {
                                    meta.push(yr.clone());
                                }
                                if let Some(ref r) = hero.imdb_rating {
                                    meta.push(format!("★ {r}"));
                                }
                                ui.label(RichText::new(meta.join("  •  ")).size(14.0).color(TEXT_MUTED));
                                ui.add_space(12.0);
                                if let Some(ref desc) = hero.description {
                                    let short = truncate_text(desc, 220);
                                    ui.label(
                                        RichText::new(short)
                                            .size(14.5)
                                            .color(Color32::from_rgb(220, 224, 232)),
                                    );
                                }
                                ui.add_space(22.0);
                                ui.horizontal(|ui| {
                                    let play_btn = egui::Button::new(
                                        RichText::new("▶  Riproduci")
                                            .size(15.0)
                                            .strong()
                                            .color(Color32::BLACK),
                                    )
                                    .fill(Color32::WHITE)
                                    .rounding(Rounding::same(8.0))
                                    .min_size(Vec2::new(142.0, 42.0));
                                    if ui.add(play_btn).clicked() {
                                        play_item = Some(hero.clone());
                                    }

                                    ui.add_space(10.0);
                                    let info_btn = egui::Button::new(
                                        RichText::new("Info")
                                            .size(15.0)
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(Color32::from_rgba_unmultiplied(80, 86, 100, 180))
                                    .rounding(Rounding::same(8.0))
                                    .min_size(Vec2::new(96.0, 42.0));
                                    if ui.add(info_btn).clicked() {
                                        open_detail = Some(hero.id.clone());
                                    }
                                });
                            });
                        });
                        ui.add_space(28.0);
                    }
                } else if self.is_loading {
                    ui.vertical_centered(|ui| {
                        ui.add_space(80.0);
                        ui.spinner();
                        ui.label(RichText::new("Caricamento cataloghi...").color(TEXT_MUTED));
                    });
                }

                // Poster rows
                for cat in &catalogs {
                    let Some(items) = self.catalog_rows.get(&cat.id) else {
                        continue;
                    };
                    let visible: Vec<&CatalogItem> = items
                        .iter()
                        .filter(|it| {
                            query.is_empty() || it.name.to_ascii_lowercase().contains(&query)
                        })
                        .collect();
                    if visible.is_empty() {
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
                    ui.add_space(8.0);

                    egui::ScrollArea::horizontal()
                        .id_salt(format!("row_{}", cat.id))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.add_space(24.0);
                                for item in visible {
                                    let card_w = 152.0;
                                    let poster_h = 224.0;
                                    let (card_rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(card_w, poster_h + 30.0),
                                        egui::Sense::click(),
                                    );
                                    let p_rect = Rect::from_min_size(
                                        card_rect.min,
                                        Vec2::new(card_w, poster_h),
                                    );
                                    let hovered = resp.hovered();
                                    let painter = ui.painter();
                                    if let Some(tex) = self.poster_textures.get(&item.id) {
                                        painter.image(
                                            tex.id(),
                                            p_rect,
                                            Rect::from_min_max(
                                                egui::pos2(0.0, 0.0),
                                                egui::pos2(1.0, 1.0),
                                            ),
                                            Color32::WHITE,
                                        );
                                    } else {
                                        painter.rect_filled(p_rect, Rounding::same(10.0), BG_CARD);
                                        painter.text(
                                            p_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            truncate_text(&item.name, 22),
                                            FontId::proportional(12.5),
                                            TEXT_MUTED,
                                        );
                                    }
                                    if hovered {
                                        painter.rect_stroke(
                                            p_rect,
                                            Rounding::same(10.0),
                                            Stroke::new(2.0_f32, Color32::WHITE),
                                        );
                                    }
                                    painter.text(
                                        egui::pos2(card_rect.left() + 2.0, p_rect.bottom() + 6.0),
                                        egui::Align2::LEFT_TOP,
                                        truncate_text(&item.name, 22),
                                        FontId::proportional(13.0),
                                        if hovered { Color32::WHITE } else { TEXT_MUTED },
                                    );
                                    if resp.clicked() {
                                        open_detail = Some(item.id.clone());
                                    }
                                    ui.add_space(12.0);
                                }
                                ui.add_space(16.0);
                            });
                        });
                    ui.add_space(26.0);
                }
            });

        if let Some(id) = open_detail {
            self.selected_item_id = Some(id.clone());
            self.show_versions = false;
            self.streams.clear();
            self.view = View::Detail(id);
        }
        if let Some(item) = play_item {
            self.view = View::Detail(item.id.clone());
            self.load_streams(&item, ctx);
        }
    }

    fn render_detail(&mut self, item_id: &str, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(item) = self.items_by_id.get(item_id).cloned() else {
            self.view = View::Browse;
            return;
        };
        let mut go_back = false;
        let mut fetch_versions = false;
        let mut play_stream: Option<StreamVersion> = None;

        egui::ScrollArea::vertical()
            .id_salt("detail_scroll")
            .show(ui, |ui| {
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    ui.add_space(28.0);
                    if ui
                        .add(
                            egui::Button::new(RichText::new("← Indietro").size(14.0))
                                .fill(Color32::from_rgb(32, 36, 46))
                                .rounding(Rounding::same(8.0)),
                        )
                        .clicked()
                    {
                        go_back = true;
                    }
                });
                ui.add_space(20.0);

                ui.horizontal_top(|ui| {
                    ui.add_space(28.0);
                    // Poster
                    let poster_size = Vec2::new(240.0, 355.0);
                    if let Some(tex) = self.poster_textures.get(&item.id) {
                        ui.add(
                            egui::Image::new((tex.id(), poster_size))
                                .rounding(Rounding::same(12.0)),
                        );
                    } else {
                        let (rect, _) = ui.allocate_exact_size(poster_size, egui::Sense::hover());
                        ui.painter().rect_filled(rect, Rounding::same(12.0), BG_CARD);
                    }

                    ui.add_space(32.0);
                    ui.vertical(|ui| {
                        ui.set_max_width((ui.available_width() - 40.0).max(260.0));
                        ui.label(
                            RichText::new(&item.name)
                                .size(34.0)
                                .strong()
                                .color(Color32::WHITE),
                        );
                        ui.add_space(8.0);
                        let mut meta = Vec::new();
                        meta.push(
                            if item.media_type == "series" {
                                "Serie"
                            } else {
                                "Film"
                            }
                            .to_string(),
                        );
                        if let Some(ref yr) = item.release_info {
                            meta.push(yr.clone());
                        }
                        if let Some(ref r) = item.imdb_rating {
                            meta.push(format!("★ {r}"));
                        }
                        ui.label(RichText::new(meta.join("  •  ")).size(14.5).color(TEXT_MUTED));
                        ui.add_space(16.0);

                        if let Some(ref desc) = item.description {
                            ui.label(
                                RichText::new(desc)
                                    .size(15.0)
                                    .color(Color32::from_rgb(222, 226, 234)),
                            );
                        } else {
                            ui.label(
                                RichText::new("Nessuna trama disponibile.")
                                    .size(14.0)
                                    .color(TEXT_MUTED),
                            );
                        }

                        ui.add_space(24.0);
                        let play_btn = egui::Button::new(
                            RichText::new("▶  Riproduci")
                                .size(16.0)
                                .strong()
                                .color(Color32::BLACK),
                        )
                        .fill(Color32::WHITE)
                        .rounding(Rounding::same(8.0))
                        .min_size(Vec2::new(160.0, 44.0));
                        if ui.add(play_btn).clicked() {
                            fetch_versions = true;
                        }

                        if self.show_versions {
                            ui.add_space(24.0);
                            ui.label(
                                RichText::new("Scegli versione")
                                    .size(17.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.add_space(8.0);
                            if self.streams_loading {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(RichText::new("Ricerca stream...").color(TEXT_MUTED));
                                });
                            } else if self.streams.is_empty() {
                                ui.label(
                                    RichText::new("Nessuna versione trovata.").color(TEXT_MUTED),
                                );
                            } else {
                                for stream in &self.streams {
                                    let frame = egui::Frame::none()
                                        .fill(BG_CARD)
                                        .rounding(Rounding::same(10.0))
                                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(44, 50, 62)))
                                        .inner_margin(Margin::symmetric(14.0, 10.0));
                                    let resp = frame
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.vertical(|ui| {
                                                    let title = if stream.title.is_empty() {
                                                        &stream.name
                                                    } else {
                                                        &stream.title
                                                    };
                                                    ui.label(
                                                        RichText::new(title)
                                                            .size(14.0)
                                                            .strong()
                                                            .color(TEXT_PRIMARY),
                                                    );
                                                    ui.add_space(4.0);
                                                    ui.horizontal_wrapped(|ui| {
                                                        if let Some(ref res) = stream.resolution {
                                                            badge(ui, res, Color32::from_rgb(40, 92, 160));
                                                        }
                                                        if let Some(ref vc) = stream.video_codec {
                                                            badge(
                                                                ui,
                                                                video_codec_label(vc),
                                                                Color32::from_rgb(60, 72, 92),
                                                            );
                                                        }
                                                        if stream.dynamic_range != DynamicRange::Sdr {
                                                            badge(
                                                                ui,
                                                                dynamic_range_label(stream.dynamic_range),
                                                                Color32::from_rgb(168, 96, 20),
                                                            );
                                                        }
                                                        if let Some(ref ac) = stream.audio_codec {
                                                            badge(
                                                                ui,
                                                                audio_codec_label(ac),
                                                                Color32::from_rgb(42, 108, 86),
                                                            );
                                                        }
                                                        if stream.dolby_atmos {
                                                            badge(
                                                                ui,
                                                                "Atmos",
                                                                Color32::from_rgb(122, 52, 152),
                                                            );
                                                        }
                                                        if let Some(ref sz) = stream.size_label {
                                                            badge(ui, sz, Color32::from_gray(64));
                                                        }
                                                        if stream.is_cached {
                                                            badge(
                                                                ui,
                                                                "Cached",
                                                                Color32::from_rgb(32, 128, 66),
                                                            );
                                                        }
                                                    });
                                                });
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        if ui
                                                            .add(
                                                                egui::Button::new(
                                                                    RichText::new("▶")
                                                                        .strong()
                                                                        .color(Color32::BLACK),
                                                                )
                                                                .fill(Color32::WHITE)
                                                                .rounding(Rounding::same(16.0))
                                                                .min_size(Vec2::splat(32.0)),
                                                            )
                                                            .clicked()
                                                        {
                                                            play_stream = Some(stream.clone());
                                                        }
                                                    },
                                                );
                                            });
                                        })
                                        .response
                                        .interact(egui::Sense::click());
                                    if resp.clicked() {
                                        play_stream = Some(stream.clone());
                                    }
                                    ui.add_space(6.0);
                                }
                            }
                        }
                    });
                });
                ui.add_space(36.0);
            });

        if go_back {
            self.view = View::Browse;
            self.show_versions = false;
        }
        if fetch_versions {
            self.load_streams(&item, ctx);
        }
        if let Some(s) = play_stream {
            self.open_and_play(&s);
        }
    }

    fn render_player(&mut self, ui: &mut egui::Ui, status: &PlayerStatus) {
        let mut exit_player = false;
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            if ui
                .add(
                    egui::Button::new(RichText::new("← Indietro").size(14.0))
                        .fill(Color32::from_rgb(32, 36, 46))
                        .rounding(Rounding::same(8.0)),
                )
                .clicked()
            {
                exit_player = true;
            }
            ui.add_space(12.0);
            if let Some(ref title) = self.active_stream_title {
                ui.label(RichText::new(title).size(15.0).strong().color(Color32::WHITE));
            }
            if let Some(ref err) = self.player_error {
                ui.add_space(12.0);
                ui.label(RichText::new(err).color(Color32::from_rgb(255, 110, 110)));
            }
        });
        ui.add_space(6.0);

        let avail_w = ui.available_width().max(200.0);
        let max_h = (ui.available_height() - 62.0).max(180.0);
        if let Some(ref tex) = self.video_texture {
            let tex_size = tex.size_vec2();
            let aspect = if tex_size.y > 0.0 {
                tex_size.x / tex_size.y
            } else {
                16.0 / 9.0
            };
            let mut draw_w = avail_w;
            let mut draw_h = draw_w / aspect;
            if draw_h > max_h {
                draw_h = max_h;
                draw_w = draw_h * aspect;
            }
            let (outer, _) = ui.allocate_exact_size(Vec2::new(avail_w, max_h), egui::Sense::hover());
            ui.painter().rect_filled(outer, Rounding::ZERO, Color32::BLACK);
            let vid_rect = Rect::from_center_size(outer.center(), Vec2::new(draw_w, draw_h));
            ui.painter().image(
                tex.id(),
                vid_rect,
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, max_h), egui::Sense::hover());
            ui.painter().rect_filled(rect, Rounding::ZERO, Color32::BLACK);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Caricamento video...",
                FontId::proportional(15.0),
                TEXT_MUTED,
            );
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            let is_playing = status.state == PlaybackState::Playing;
            let toggle_lbl = if is_playing { "❚❚" } else { "▶" };
            if ui
                .add(
                    egui::Button::new(RichText::new(toggle_lbl).size(15.0).color(Color32::BLACK))
                        .fill(Color32::WHITE)
                        .rounding(Rounding::same(16.0))
                        .min_size(Vec2::new(38.0, 32.0)),
                )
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

            let dur = status.duration_secs.max(0.0);
            let mut pos = self
                .seek_drag_secs
                .unwrap_or(status.position_secs)
                .clamp(0.0, dur.max(0.01));
            let slider_w = (ui.available_width() - 135.0).max(80.0);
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
        });

        if exit_player {
            self.player.stop();
            self.video_texture = None;
            self.seek_drag_secs = None;
            self.active_stream_url = None;
            self.active_stream_title = None;
            self.video_frames_received = 0;
            self.player_error = None;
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

        if self.mode == AppMode::MockDemo && self.generation == 0 {
            self.connect(ctx);
        }

        self.process_messages(ctx);
        let status = self.poll_player(ctx);
        if self.mode == AppMode::SmokeTest {
            self.step_smoke(&status, ctx);
        }

        if self.view != View::Player {
            self.render_top_bar(ctx);
        }

        let current_view = self.view.clone();
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG_DARK))
            .show(ctx, |ui| match current_view {
                View::Login => self.render_login(ui, ctx),
                View::Browse => self.render_browse(ui, ctx),
                View::Detail(id) => self.render_detail(&id, ui, ctx),
                View::Player => self.render_player(ui, &status),
            });
    }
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
        .rounding(Rounding::same(4.0))
        .inner_margin(Margin::symmetric(6.0, 2.0))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(11.5).color(Color32::WHITE));
        });
}

fn truncate_text(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let out: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{out}…")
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
