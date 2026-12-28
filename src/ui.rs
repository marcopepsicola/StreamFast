use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, ColorImage, RichText, TextureHandle, TextureOptions, Vec2};

use crate::aiostreams::AioStreamsClient;
use crate::mock_server::MockAioStreamsServer;
use crate::player::{create_player, MediaPlayer};
use crate::types::{
    AioConfig, AudioCodec, CatalogItem, CodecCapabilities, DynamicRange, ImageRgba, Manifest,
    PlaybackState, Profile, StreamVersion, VideoCodec,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    Normal,
    MockDemo,
    SmokeTest,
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
        catalog_idx: usize,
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
    base_url: String,
    uuid: String,
    password: String,
    active_profile_id: Option<String>,
    status_text: String,
    is_loading: bool,

    mock_server: Option<MockAioStreamsServer>,
    profiles: Vec<Profile>,
    profile_textures: HashMap<String, TextureHandle>,
    manifest: Option<Manifest>,
    selected_catalog_idx: usize,
    catalog_items: Vec<CatalogItem>,
    poster_textures: HashMap<String, TextureHandle>,
    posters_requested: HashSet<String>,
    selected_item_id: Option<String>,
    streams: Vec<StreamVersion>,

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
            (
                "http://127.0.0.1:3000".to_string(),
                String::new(),
                String::new(),
                None,
            )
        };

        let (tx, rx) = mpsc::channel();
        let smoke = smoke_outcome.map(|outcome| SmokeState {
            started_at: Instant::now(),
            triggered_connect: false,
            triggered_streams: false,
            triggered_play: false,
            outcome,
        });

        Self {
            mode,
            base_url,
            uuid,
            password,
            active_profile_id,
            status_text: "Disconnected".to_string(),
            is_loading: false,
            mock_server,
            profiles: Vec::new(),
            profile_textures: HashMap::new(),
            manifest: None,
            selected_catalog_idx: 0,
            catalog_items: Vec::new(),
            poster_textures: HashMap::new(),
            posters_requested: HashSet::new(),
            selected_item_id: None,
            streams: Vec::new(),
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
                    self.status_text = format!("Mock start failed: {e}");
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
        self.generation += 1;
        let gen = self.generation;
        self.is_loading = true;
        self.status_text = "Connecting...".to_string();
        self.active_profile_id = None;
        self.profiles.clear();
        self.profile_textures.clear();
        self.manifest = None;
        self.selected_catalog_idx = 0;
        self.catalog_items.clear();
        self.poster_textures.clear();
        self.posters_requested.clear();
        self.selected_item_id = None;
        self.streams.clear();

        let cfg = self.current_config();
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        thread::spawn(move || {
            let client = AioStreamsClient::new(cfg);
            let profiles_res = client.fetch_profiles();
            let _ = tx.send(WorkerMsg::ProfilesLoaded {
                gen,
                res: profiles_res,
            });
            ctx.request_repaint();

            let manifest_res = client.fetch_manifest();
            let first_cat = manifest_res
                .as_ref()
                .ok()
                .and_then(|m| m.catalogs.first().cloned());
            let _ = tx.send(WorkerMsg::ManifestLoaded {
                gen,
                res: manifest_res,
            });
            ctx.request_repaint();

            if let Some(cat) = first_cat {
                let cat_res = client.fetch_catalog(&cat.media_type, &cat.id);
                let _ = tx.send(WorkerMsg::CatalogLoaded {
                    gen,
                    catalog_idx: 0,
                    res: cat_res,
                });
                ctx.request_repaint();
            }
        });
    }

    fn reload_manifest_and_catalog(&mut self, ctx: &egui::Context) {
        self.generation += 1;
        let gen = self.generation;
        self.is_loading = true;
        self.status_text = "Switching profile...".to_string();
        self.manifest = None;
        self.selected_catalog_idx = 0;
        self.catalog_items.clear();
        self.poster_textures.clear();
        self.posters_requested.clear();
        self.selected_item_id = None;
        self.streams.clear();

        let cfg = self.current_config();
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        thread::spawn(move || {
            let client = AioStreamsClient::new(cfg);
            let manifest_res = client.fetch_manifest();
            let first_cat = manifest_res
                .as_ref()
                .ok()
                .and_then(|m| m.catalogs.first().cloned());
            let _ = tx.send(WorkerMsg::ManifestLoaded {
                gen,
                res: manifest_res,
            });
            ctx.request_repaint();

            if let Some(cat) = first_cat {
                let cat_res = client.fetch_catalog(&cat.media_type, &cat.id);
                let _ = tx.send(WorkerMsg::CatalogLoaded {
                    gen,
                    catalog_idx: 0,
                    res: cat_res,
                });
                ctx.request_repaint();
            }
        });
    }

    fn load_catalog(&mut self, catalog_idx: usize, ctx: &egui::Context) {
        let Some(cat) = self
            .manifest
            .as_ref()
            .and_then(|m| m.catalogs.get(catalog_idx))
            .cloned()
        else {
            return;
        };
        self.selected_catalog_idx = catalog_idx;
        self.catalog_items.clear();
        self.poster_textures.clear();
        self.posters_requested.clear();
        self.selected_item_id = None;
        self.streams.clear();
        self.is_loading = true;
        self.status_text = format!("Loading catalog '{}'...", cat.name);

        let gen = self.generation;
        let cfg = self.current_config();
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        thread::spawn(move || {
            let client = AioStreamsClient::new(cfg);
            let res = client.fetch_catalog(&cat.media_type, &cat.id);
            let _ = tx.send(WorkerMsg::CatalogLoaded {
                gen,
                catalog_idx,
                res,
            });
            ctx.request_repaint();
        });
    }

    fn load_posters(&mut self, ctx: &egui::Context) {
        let jobs: Vec<(String, String)> = self
            .catalog_items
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
        let cfg = self.current_config();
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        thread::spawn(move || {
            let client = AioStreamsClient::new(cfg);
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

    fn load_streams(&mut self, media_type: &str, item_id: &str, ctx: &egui::Context) {
        self.selected_item_id = Some(item_id.to_string());
        self.streams.clear();
        self.is_loading = true;
        self.status_text = format!("Fetching streams for {item_id}...");

        let gen = self.generation;
        let cfg = self.current_config();
        let media_type = media_type.to_string();
        let item_id = item_id.to_string();
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        thread::spawn(move || {
            let client = AioStreamsClient::new(cfg);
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
        self.active_stream_title = Some(stream.title.clone());

        if let Err(e) = self.player.open(&stream.url) {
            self.player_error = Some(e.clone());
            self.status_text = format!("Open failed: {e}");
            return;
        }
        if let Err(e) = self.player.play() {
            self.player_error = Some(e.clone());
            self.status_text = format!("Play failed: {e}");
        }
    }

    fn process_messages(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                WorkerMsg::ProfilesLoaded { gen, res } if gen == self.generation => match res {
                    Ok(profiles) => {
                        for p in &profiles {
                            if let Some(ref img) = p.avatar_rgba {
                                let tex = texture_from_rgba(
                                    ctx,
                                    &format!("avatar_{}", p.id),
                                    img,
                                );
                                self.profile_textures.insert(p.id.clone(), tex);
                            }
                        }
                        if self.active_profile_id.is_none() {
                            self.active_profile_id = profiles.first().map(|p| p.id.clone());
                        }
                        self.profiles = profiles;
                        self.status_text =
                            format!("Loaded {} profile(s)", self.profiles.len());
                    }
                    Err(e) => {
                        self.is_loading = false;
                        self.status_text = format!("Profiles error: {e}");
                        self.fail_smoke(format!("Profiles error: {e}"), ctx);
                    }
                },
                WorkerMsg::ManifestLoaded { gen, res } if gen == self.generation => match res {
                    Ok(manifest) => {
                        let empty_cats = manifest.catalogs.is_empty();
                        self.status_text = format!(
                            "Connected: {} ({} catalogs)",
                            manifest.name,
                            manifest.catalogs.len()
                        );
                        self.manifest = Some(manifest);
                        if empty_cats {
                            self.is_loading = false;
                        }
                    }
                    Err(e) => {
                        self.is_loading = false;
                        self.status_text = format!("Manifest error: {e}");
                        self.fail_smoke(format!("Manifest error: {e}"), ctx);
                    }
                },
                WorkerMsg::CatalogLoaded {
                    gen,
                    catalog_idx,
                    res,
                } if gen == self.generation => {
                    self.is_loading = false;
                    match res {
                        Ok(items) => {
                            self.selected_catalog_idx = catalog_idx;
                            self.status_text = format!("Loaded {} item(s)", items.len());
                            self.catalog_items = items;
                            self.load_posters(ctx);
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
                    self.is_loading = false;
                    match res {
                        Ok(streams) => {
                            self.status_text =
                                format!("{} stream(s) for {item_id}", streams.len());
                            self.streams = streams;
                        }
                        Err(e) => {
                            self.status_text = format!("Streams error: {e}");
                            self.fail_smoke(format!("Streams error: {e}"), ctx);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn poll_player(&mut self, ctx: &egui::Context) -> crate::types::PlayerStatus {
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
                        self.video_texture =
                            Some(ctx.load_texture("video_frame", color_img, TextureOptions::LINEAR));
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

    fn step_smoke(&mut self, status: &crate::types::PlayerStatus, ctx: &egui::Context) {
        let Some(ref mut smoke) = self.smoke else {
            return;
        };
        if smoke.outcome.lock().unwrap().is_some() {
            return;
        }
        if smoke.started_at.elapsed() > Duration::from_secs(8) {
            let err = format!(
                "Smoke test timed out after 8s (profiles={}, avatars={}, items={}, posters={}, streams={}, state={:?}, frames={})",
                self.profiles.len(),
                self.profile_textures.len(),
                self.catalog_items.len(),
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
            if let Some(first_item) = self.catalog_items.first().cloned() {
                smoke.triggered_streams = true;
                self.load_streams(&first_item.media_type, &first_item.id, ctx);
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
            && !self.catalog_items.is_empty()
            && !self.poster_textures.is_empty()
            && !self.streams.is_empty()
            && playback_ready
        {
            let summary = format!(
                "SMOKE TEST PASSED: backend={}, profiles={} (avatars={}), items={} (posters={}), streams={}, state={:?}, frames={}, track={}x{} ({:?})",
                self.player.capabilities().backend_name,
                self.profiles.len(),
                avatars_ready,
                self.catalog_items.len(),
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
        egui::TopBottomPanel::top("top_connection_bar").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Base URL:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.base_url)
                        .desired_width(210.0)
                        .hint_text("http://127.0.0.1:3000"),
                );
                ui.label("UUID:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.uuid)
                        .desired_width(130.0)
                        .hint_text("uuid"),
                );
                ui.label("Password:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.password)
                        .password(true)
                        .desired_width(120.0),
                );
                if ui.button("Connect").clicked() {
                    self.connect(ctx);
                }
                if ui.button("Start Mock").clicked() {
                    self.start_mock_and_connect(ctx);
                }
                if self.is_loading {
                    ui.spinner();
                }
                ui.label(RichText::new(&self.status_text).weak());
            });

            if !self.profiles.is_empty() {
                ui.separator();
                let mut clicked_profile: Option<Profile> = None;
                egui::ScrollArea::horizontal()
                    .id_salt("profile_strip")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Profiles:").strong());
                            for p in &self.profiles {
                                let selected =
                                    self.active_profile_id.as_deref() == Some(p.id.as_str());
                                let resp = ui.group(|ui| {
                                    ui.horizontal(|ui| {
                                        if let Some(tex) = self.profile_textures.get(&p.id) {
                                            ui.image((tex.id(), Vec2::splat(22.0)));
                                        }
                                        ui.selectable_label(selected, &p.name)
                                    })
                                    .inner
                                });
                                if resp.inner.clicked() {
                                    clicked_profile = Some(p.clone());
                                }
                            }
                        });
                    });
                if let Some(p) = clicked_profile {
                    self.active_profile_id = Some(p.id);
                    if !p.uuid.is_empty() {
                        self.uuid = p.uuid;
                    }
                    if let Some(pw) = p.password {
                        self.password = pw;
                    }
                    self.reload_manifest_and_catalog(ctx);
                }
            }
            ui.add_space(2.0);
        });
    }

    fn render_catalog_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("catalog_panel")
            .default_width(270.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.heading("Catalogs");
                if let Some(manifest) = self.manifest.clone() {
                    if manifest.catalogs.is_empty() {
                        ui.label("No catalogs in manifest.");
                    } else {
                        let current_label = manifest
                            .catalogs
                            .get(self.selected_catalog_idx)
                            .map(|c| c.name.as_str())
                            .unwrap_or("Select catalog");
                        let mut next_cat_idx = None;
                        egui::ComboBox::from_id_salt("catalog_selector")
                            .selected_text(current_label)
                            .width(ui.available_width() - 8.0)
                            .show_ui(ui, |ui| {
                                for (idx, cat) in manifest.catalogs.iter().enumerate() {
                                    if ui
                                        .selectable_label(
                                            idx == self.selected_catalog_idx,
                                            format!("{} ({})", cat.name, cat.media_type),
                                        )
                                        .clicked()
                                    {
                                        next_cat_idx = Some(idx);
                                    }
                                }
                            });
                        if let Some(idx) = next_cat_idx {
                            self.load_catalog(idx, ctx);
                        }
                    }
                } else {
                    ui.label(RichText::new("Connect to load catalogs.").weak());
                }

                ui.separator();
                let mut clicked_item: Option<(String, String)> = None;
                egui::ScrollArea::vertical()
                    .id_salt("catalog_items_scroll")
                    .show(ui, |ui| {
                        for item in &self.catalog_items {
                            let selected =
                                self.selected_item_id.as_deref() == Some(item.id.as_str());
                            let frame = egui::Frame::group(ui.style()).fill(if selected {
                                ui.visuals().selection.bg_fill
                            } else {
                                ui.visuals().faint_bg_color
                            });
                            let resp = frame
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        if let Some(tex) = self.poster_textures.get(&item.id) {
                                            ui.image((tex.id(), Vec2::new(48.0, 72.0)));
                                        } else {
                                            let (rect, _) = ui.allocate_exact_size(
                                                Vec2::new(48.0, 72.0),
                                                egui::Sense::hover(),
                                            );
                                            ui.painter().rect_filled(
                                                rect,
                                                4.0,
                                                Color32::from_gray(40),
                                            );
                                        }
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(&item.name).strong());
                                            let mut meta_parts = Vec::new();
                                            if let Some(ref yr) = item.release_info {
                                                meta_parts.push(yr.clone());
                                            }
                                            if let Some(ref rating) = item.imdb_rating {
                                                meta_parts.push(format!("★ {rating}"));
                                            }
                                            if !meta_parts.is_empty() {
                                                ui.label(
                                                    RichText::new(meta_parts.join("  •  ")).small(),
                                                );
                                            }
                                            ui.label(
                                                RichText::new(&item.media_type).small().weak(),
                                            );
                                        });
                                    });
                                })
                                .response
                                .interact(egui::Sense::click());

                            if resp.clicked() {
                                clicked_item = Some((item.media_type.clone(), item.id.clone()));
                            }
                            ui.add_space(4.0);
                        }
                    });
                if let Some((media_type, item_id)) = clicked_item {
                    self.load_streams(&media_type, &item_id, ctx);
                }
            });
    }

    fn render_streams_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("streams_panel")
            .default_width(360.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.heading("Stream Versions");
                if let Some(ref id) = self.selected_item_id {
                    ui.label(RichText::new(format!("Item: {id}")).small().weak());
                } else {
                    ui.label(RichText::new("Select a catalog item to fetch streams.").weak());
                }
                ui.separator();

                let mut play_target: Option<StreamVersion> = None;
                egui::ScrollArea::vertical()
                    .id_salt("streams_scroll")
                    .show(ui, |ui| {
                        for stream in &self.streams {
                            egui::Frame::group(ui.style()).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new(&stream.name).strong());
                                        if !stream.title.is_empty() {
                                            ui.label(RichText::new(&stream.title).small());
                                        }
                                        ui.horizontal_wrapped(|ui| {
                                            if let Some(ref res) = stream.resolution {
                                                badge(ui, res, Color32::from_rgb(45, 95, 160));
                                            }
                                            if let Some(ref vc) = stream.video_codec {
                                                badge(
                                                    ui,
                                                    video_codec_label(vc),
                                                    Color32::from_rgb(65, 80, 100),
                                                );
                                            }
                                            if stream.dynamic_range != DynamicRange::Sdr {
                                                badge(
                                                    ui,
                                                    dynamic_range_label(stream.dynamic_range),
                                                    Color32::from_rgb(150, 90, 20),
                                                );
                                            }
                                            if let Some(ref ac) = stream.audio_codec {
                                                badge(
                                                    ui,
                                                    audio_codec_label(ac),
                                                    Color32::from_rgb(55, 105, 85),
                                                );
                                            }
                                            if stream.dolby_atmos {
                                                badge(ui, "Atmos", Color32::from_rgb(115, 55, 145));
                                            }
                                            if let Some(ref sz) = stream.size_label {
                                                badge(ui, sz, Color32::from_gray(70));
                                            }
                                            if stream.is_cached {
                                                badge(ui, "Cached", Color32::from_rgb(35, 125, 65));
                                            }
                                        });
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.button("Play").clicked() {
                                                play_target = Some(stream.clone());
                                            }
                                        },
                                    );
                                });
                            });
                            ui.add_space(4.0);
                        }
                    });

                if let Some(stream) = play_target {
                    self.open_and_play(&stream);
                }
            });
    }

    fn render_player_panel(&mut self, ctx: &egui::Context, status: &crate::types::PlayerStatus) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Native Player");
                ui.separator();
                ui.label(RichText::new(format_state(&status.state)).strong());
                if let Some(ref title) = self.active_stream_title {
                    ui.label(RichText::new(format!("— {title}")).small().weak());
                }
            });
            if let Some(ref err) = self.player_error {
                ui.colored_label(Color32::LIGHT_RED, err);
            }
            ui.separator();

            // Live video viewport
            let avail_w = ui.available_width().max(160.0);
            let max_h = (ui.available_height() - 170.0).max(160.0);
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
                ui.centered_and_justified(|ui| {
                    ui.set_max_size(Vec2::new(avail_w, max_h));
                    ui.image((tex.id(), Vec2::new(draw_w, draw_h)));
                });
            } else {
                let box_h = max_h.min(avail_w * 9.0 / 16.0);
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(avail_w, box_h), egui::Sense::hover());
                ui.painter().rect_filled(rect, 6.0, Color32::from_gray(18));
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    if self.active_stream_url.is_some() {
                        "Waiting for decoded video frames..."
                    } else {
                        "Select a stream and click Play"
                    },
                    egui::FontId::proportional(14.0),
                    Color32::from_gray(160),
                );
            }

            ui.add_space(6.0);

            // Transport controls & seek bar
            ui.horizontal(|ui| {
                if ui.button("Play").clicked() {
                    if let Err(e) = self.player.play() {
                        self.player_error = Some(e);
                    }
                }
                if ui.button("Pause").clicked() {
                    if let Err(e) = self.player.pause() {
                        self.player_error = Some(e);
                    }
                }
                if ui.button("Stop").clicked() {
                    self.player.stop();
                    self.video_texture = None;
                    self.seek_drag_secs = None;
                    self.active_stream_url = None;
                    self.active_stream_title = None;
                    self.video_frames_received = 0;
                    self.player_error = None;
                }

                let dur = status.duration_secs.max(0.0);
                let mut pos = self.seek_drag_secs.unwrap_or(status.position_secs).clamp(0.0, dur.max(0.01));
                let slider_w = (ui.available_width() - 110.0).max(80.0);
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

            ui.separator();

            // Active track readout
            let tracks = &status.tracks;
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Active Tracks:").strong());
                ui.label(format!(
                    "Video: {} ({}x{})",
                    tracks.video_codec.as_deref().unwrap_or("-"),
                    tracks.width,
                    tracks.height
                ));
                ui.label("•");
                ui.label(format!(
                    "Range: {}",
                    dynamic_range_label(tracks.dynamic_range)
                ));
                ui.label("•");
                ui.label(format!(
                    "Audio: {}{}",
                    tracks.audio_codec.as_deref().unwrap_or("-"),
                    if tracks.dolby_atmos { " (Atmos)" } else { "" }
                ));
                ui.label("•");
                ui.label(format!("Frames: {}", self.video_frames_received));
            });

            ui.add_space(4.0);
            render_capabilities_strip(ui, self.player.capabilities());
        });
    }
}

impl eframe::App for StreamFastApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.mode == AppMode::MockDemo && self.generation == 0 {
            self.connect(ctx);
        }

        self.process_messages(ctx);
        let status = self.poll_player(ctx);
        if self.mode == AppMode::SmokeTest {
            self.step_smoke(&status, ctx);
        }

        self.render_top_bar(ctx);
        self.render_catalog_panel(ctx);
        self.render_streams_panel(ctx);
        self.render_player_panel(ctx, &status);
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
        .rounding(4.0)
        .inner_margin(egui::Margin::symmetric(5.0, 1.5))
        .show(ui, |ui| {
            ui.label(RichText::new(label).small().color(Color32::WHITE));
        });
}

fn render_capabilities_strip(ui: &mut egui::Ui, caps: &CodecCapabilities) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(format!("Capabilities [{}]:", caps.backend_name)).small().strong());
        let flags = [
            ("H.264", caps.h264),
            ("HEVC", caps.hevc),
            ("AV1", caps.av1),
            ("VP9", caps.vp9),
            ("HDR10", caps.hdr10),
            ("HLG", caps.hlg),
            ("DV", caps.dolby_vision),
            ("AAC", caps.aac),
            ("Opus", caps.opus),
            ("FLAC", caps.flac),
            ("AC-3", caps.dolby_digital_ac3),
            ("E-AC-3", caps.dolby_digital_plus_eac3),
            ("Atmos", caps.dolby_atmos),
            ("HW Accel", caps.hardware_accelerated),
            ("HDR Display", caps.hdr_display_eligible),
        ];
        for (name, supported) in flags {
            let color = if supported {
                Color32::from_rgb(35, 115, 70)
            } else {
                Color32::from_gray(60)
            };
            badge(ui, name, color);
        }
    });
}

fn format_state(state: &PlaybackState) -> String {
    match state {
        PlaybackState::Idle => "Idle".to_string(),
        PlaybackState::Loading => "Loading".to_string(),
        PlaybackState::Playing => "Playing".to_string(),
        PlaybackState::Paused => "Paused".to_string(),
        PlaybackState::Ended => "Ended".to_string(),
        PlaybackState::Error(e) => format!("Error: {e}"),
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
