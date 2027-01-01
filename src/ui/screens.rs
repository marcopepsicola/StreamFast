//! Screenshot album of the app, compiled only with the `screens` feature.
//! `streamfast --screens <dir> [--only name,name] [--size WxH[,WxH...]]` visits each scene at
//! 1240x760 and 900x560 (or only at the sizes given with `--size`), checks the expected text,
//! and writes `<dir>/<scene>-<W>.png`.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Pos2, Rect, Vec2};
use eframe::glow::{self, HasContext};

use super::{AppMode, DemoServer, NavFilter, StreamFastApp, View};
use crate::fixtures;
use crate::mock_jellyfin::{self, MockJellyfinServer, SERIES_WITH_LOGO};
use crate::player::{MediaPlayer, TrackOption};
use crate::poster_labels::PosterLabel;
use crate::posters::ImageKind;
use crate::start_screen::StartScreen;
use crate::theme;
use crate::types::{
    AudioCodec, CodecCapabilities, DynamicRange, LastVersion, MediaTrackInfo,
    PlaybackState, PlayerStatus, StreamVersion, VideoCodec, VideoFrame,
};
use crate::updater::UpdateInfo;
use crate::version_badges::{language_choices, BadgeGroup, BadgeKind, LanguageList, VersionBadge};
use crate::widgets::{
    missing_image_card, poster_card_texture, poster_label, version_badge,
};

const ACCESS_ERROR: &str = "Connessione non riuscita: il server non risponde.";
const NOTICE_INFO: &str = "Alcune immagini di copertina verranno caricate più tardi.";
const NOTICE_ERROR: &str =
    "Impossibile completare l'operazione: il server ha rifiutato la richiesta.";
const PLAYER_ERROR: &str = "Errore di riproduzione: formato del video non supportato.";
const UPDATE_STATUS: &str = "Scaricamento v9.9.9...";
const BASE_URL_FIXED: &str = "http://127.0.0.1:8096/jellyfin";
const CATALOG_ERROR: &str = "Il server non ha risposto in tempo.";
const AUDIO_UNSELECTED: &str = "Inglese";
const SUB_FORCED: &str = "Italiano (forzati)";
const EP_TENTH: &str = "Capitolo 10 - La Svolta";
const EXTRA_NAMES: [&str; 6] = [
    "Capitolo 9 - Il Segreto",
    "Capitolo 10 - La Svolta",
    "Capitolo 11 - Il Ritorno",
    "Capitolo 12 - L'Addio",
    "Capitolo 13 - La Verità",
    "Capitolo 14 - L'Alba",
];

const SCENE_TIMEOUT: Duration = Duration::from_secs(20);
const SETTLE_FRAMES: u32 = 20;
const FIXED_FRAMES: i32 = 30;

struct SceneDef {
    name: &'static str,
    expected: &'static str,
    expected_narrow: &'static str,
    connect: bool,
    loading: bool,
}

// Scene table in album order. `expected` is matched as an exact text or a prefix
// of a painted, visible text shape; `expected_narrow` is used at 900x560.
const SCENES: &[SceneDef] = &[
    SceneDef {
        name: "accesso",
        expected: "Connetti",
        expected_narrow: "Connetti",
        connect: false,
        loading: false,
    },
    SceneDef {
        name: "accesso-errore",
        expected: ACCESS_ERROR,
        expected_narrow: ACCESS_ERROR,
        connect: false,
        loading: false,
    },
    SceneDef {
        name: "profili",
        expected: "Chi sta guardando?",
        expected_narrow: "Chi sta guardando?",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "tendina-profilo",
        expected: "Cambia profilo",
        expected_narrow: "Cambia profilo",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "home",
        expected: "Continua a guardare",
        expected_narrow: "Continua a guardare",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "film",
        expected: "Film",
        expected_narrow: "Film",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "serie",
        expected: "Serie TV",
        expected_narrow: "Serie TV",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "pagina-caricamento",
        expected: "Caricamento cataloghi...",
        expected_narrow: "Caricamento cataloghi...",
        connect: false,
        loading: true,
    },
    SceneDef {
        name: "pagina-errore",
        expected: "Impossibile caricare i cataloghi",
        expected_narrow: "Impossibile caricare i cataloghi",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "ricerca",
        expected: "Risultati per",
        expected_narrow: "Risultati per",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "ricerca-vuota",
        expected: "Nessun risultato trovato.",
        expected_narrow: "Nessun risultato trovato.",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "catalogo",
        expected: "Film d'Azione",
        expected_narrow: "Film d'Azione",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "menu-destro",
        expected: "Mi piace",
        expected_narrow: "Mi piace",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "scheda-film",
        expected: "Riproduci",
        expected_narrow: "Riproduci",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "scheda-serie",
        expected: "Episodi",
        expected_narrow: "Episodi",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "scheda-serie-scorsa",
        expected: EP_TENTH,
        expected_narrow: EP_TENTH,
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "versioni",
        expected: "Copia",
        expected_narrow: "Copia",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "versioni-player",
        expected: "Copia",
        expected_narrow: "Copia",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "versioni-caricamento",
        expected: "Ricerca stream su AIOStreams...",
        expected_narrow: "Ricerca stream su AIOStreams...",
        connect: true,
        loading: true,
    },
    SceneDef {
        name: "versioni-vuote",
        expected: "Nessuna versione trovata.",
        expected_narrow: "Nessuna versione trovata.",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "badge",
        expected: "Badge delle versioni",
        expected_narrow: "Badge delle versioni",
        connect: false,
        loading: false,
    },
    SceneDef {
        name: "etichette",
        expected: "Etichette sui poster",
        expected_narrow: "Etichette sui poster",
        connect: false,
        loading: false,
    },
    SceneDef {
        name: "etichette-mouse",
        expected: "Etichette sui poster",
        expected_narrow: "Etichette sui poster",
        connect: false,
        loading: false,
    },
    SceneDef {
        name: "impostazioni-0-riproduzione",
        expected: "Riproduci automaticamente la prima versione",
        expected_narrow: "Riproduci automaticamente la prima versione",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "impostazioni-1-lettore",
        expected: "Volume iniziale: 100%",
        expected_narrow: "Volume iniziale: 100%",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "impostazioni-2-audio",
        expected: "IT",
        expected_narrow: "IT",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "impostazioni-3-sottotitoli",
        expected: "Nessuno",
        expected_narrow: "Nessuno",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "impostazioni-4-esplorazione",
        expected: "Voto medio minimo",
        expected_narrow: "Voto medio minimo",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "impostazioni-4-filtri-aperti",
        expected: "Tutte le lingue indiane",
        expected_narrow: "Voto medio minimo",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "impostazioni-5-account",
        expected: "Profilo attivo: Marco",
        expected_narrow: "Profilo attivo: Marco",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "impostazioni-6-cache",
        expected: "Svuota cache",
        expected_narrow: "Svuota cache",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "impostazioni-7-informazioni",
        expected: "Server: http://127.0.0.1:8096/jellyfin",
        expected_narrow: "Server: http://127.0.0.1:8096/jellyfin",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "impostazioni-8-badge",
        expected: "Scelta iniziale",
        expected_narrow: "Scelta iniziale",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "impostazioni-8-lingue-aperte",
        expected: "Lingue audio: 2 di 53",
        expected_narrow: "Scelta iniziale",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "avviso",
        expected: NOTICE_INFO,
        expected_narrow: NOTICE_INFO,
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "avviso-errore",
        expected: NOTICE_ERROR,
        expected_narrow: NOTICE_ERROR,
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "aggiornamento",
        expected: UPDATE_STATUS,
        expected_narrow: UPDATE_STATUS,
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "avvio",
        expected: "Avvio del video...",
        expected_narrow: "Avvio del video...",
        connect: true,
        loading: false,
    },
    SceneDef {
        name: "player",
        expected: "Audio:",
        expected_narrow: "Audio:",
        connect: false,
        loading: false,
    },
    SceneDef {
        name: "player-audio",
        expected: AUDIO_UNSELECTED,
        expected_narrow: AUDIO_UNSELECTED,
        connect: false,
        loading: false,
    },
    SceneDef {
        name: "player-sottotitoli",
        expected: SUB_FORCED,
        expected_narrow: SUB_FORCED,
        connect: false,
        loading: false,
    },
    SceneDef {
        name: "player-errore",
        expected: "Installa libmpv",
        expected_narrow: "Installa libmpv",
        connect: false,
        loading: false,
    },
];

fn scene_def(scene: &str) -> &'static SceneDef {
    SCENES
        .iter()
        .find(|s| s.name == scene)
        .expect("scene in table")
}

fn expected_for(scene: &str, width: u32) -> &'static str {
    let def = scene_def(scene);
    if width <= 900 {
        def.expected_narrow
    } else {
        def.expected
    }
}

fn scene_is_loading(scene: &str) -> bool {
    scene_def(scene).loading
}

#[derive(Clone)]
struct Job {
    scene: &'static str,
    width: u32,
    height: u32,
    label: String,
    file_name: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Running,
    Fixed,
    ShotPending,
}

impl Phase {
    fn name(self) -> &'static str {
        match self {
            Phase::Running => "running",
            Phase::Fixed => "fixed",
            Phase::ShotPending => "shot-pending",
        }
    }
}

#[derive(Default)]
struct SceneState {
    connected: bool,
    stage: u32,
    wheel_steps: u32,
    episodi_baseline_y: Option<f32>,
    pointer_pos: Option<Pos2>,
}

struct Album {
    dir: PathBuf,
    jobs: Vec<Job>,
    job_idx: usize,
    app: Option<StreamFastApp>,
    state: SceneState,
    scan: Scan,
    next_events: Vec<egui::Event>,
    reset_memory: bool,
    reset_armed: bool,
    resize_cooldown: u32,
    zoom_initialized: bool,
    clock: f64,
    jump_clock: bool,
    jump_target: f64,
    phase: Phase,
    settled_frames: u32,
    fixed_left: i32,
    scene_started: Instant,
    shot_started: Option<Instant>,
    done_count: usize,
    written: usize,
    failures: Vec<String>,
    finished: bool,
    outcome: Arc<Mutex<Option<i32>>>,
}

// ---------------------------------------------------------------------------
// Scene player: fills the video rect with six grey bands through a real GL callback.

struct ScenePlayer {
    caps: CodecCapabilities,
    status: PlayerStatus,
    audio: Vec<TrackOption>,
    subs: Vec<TrackOption>,
}

impl ScenePlayer {
    fn new(scene: &str) -> Self {
        let backend = if scene == "player-errore" {
            "Media Foundation"
        } else {
            "libmpv"
        };
        let audio = vec![
            TrackOption {
                id: 1,
                lang: "ita".to_string(),
                title: "DTS-HD MA 5.1".to_string(),
                codec: "ac3".to_string(),
                channels: 6,
                selected: true,
                ..Default::default()
            },
            TrackOption {
                id: 2,
                lang: "ita".to_string(),
                codec: "aac".to_string(),
                channels: 2,
                ..Default::default()
            },
            TrackOption {
                id: 3,
                lang: "eng".to_string(),
                codec: "eac3".to_string(),
                channels: 6,
                ..Default::default()
            },
            TrackOption {
                id: 4,
                lang: "fra".to_string(),
                codec: "ac3".to_string(),
                channels: 6,
                ..Default::default()
            },
        ];
        let subs = vec![
            TrackOption {
                id: 1,
                lang: "ita".to_string(),
                codec: "subrip".to_string(),
                selected: true,
                ..Default::default()
            },
            TrackOption {
                id: 2,
                lang: "ita".to_string(),
                codec: "subrip".to_string(),
                forced: true,
                ..Default::default()
            },
            TrackOption {
                id: 3,
                lang: "eng".to_string(),
                title: "SDH".to_string(),
                codec: "subrip".to_string(),
                ..Default::default()
            },
            TrackOption {
                id: 4,
                lang: "spa".to_string(),
                codec: "subrip".to_string(),
                ..Default::default()
            },
        ];
        let mut status = PlayerStatus {
            state: PlaybackState::Playing,
            position_secs: 42.0 * 60.0,
            duration_secs: 118.0 * 60.0,
            tracks: MediaTrackInfo::default(),
        };
        if scene == "player-errore" {
            status.state = PlaybackState::Error(PLAYER_ERROR.to_string());
            status.position_secs = 0.0;
        }
        Self {
            caps: CodecCapabilities {
                backend_name: backend,
                ..CodecCapabilities::default()
            },
            status,
            audio,
            subs,
        }
    }
}

fn paint_bands(info: egui::PaintCallbackInfo, gl: &glow::Context) {
    unsafe {
        let scissor_enabled = gl.is_enabled(glow::SCISSOR_TEST);
        let mut old_scissor = [0i32; 4];
        gl.get_parameter_i32_slice(glow::SCISSOR_BOX, &mut old_scissor);
        let mut old_clear = [0f32; 4];
        gl.get_parameter_f32_slice(glow::COLOR_CLEAR_VALUE, &mut old_clear);
        let vp = info.viewport_in_pixels();
        gl.enable(glow::SCISSOR_TEST);
        let bands = [0.02f32, 0.21, 0.40, 0.60, 0.79, 0.98];
        for (i, v) in bands.iter().enumerate() {
            let x0 = vp.left_px + (i as i32) * vp.width_px / 6;
            let x1 = vp.left_px + ((i as i32) + 1) * vp.width_px / 6;
            gl.scissor(x0, vp.from_bottom_px, (x1 - x0).max(0), vp.height_px);
            gl.clear_color(*v, *v, *v, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
        gl.clear_color(old_clear[0], old_clear[1], old_clear[2], old_clear[3]);
        gl.scissor(
            old_scissor[0],
            old_scissor[1],
            old_scissor[2],
            old_scissor[3],
        );
        if !scissor_enabled {
            gl.disable(glow::SCISSOR_TEST);
        }
    }
}

impl MediaPlayer for ScenePlayer {
    fn capabilities(&self) -> &CodecCapabilities {
        &self.caps
    }
    fn inspect_media(&self, _url: &str) -> Result<MediaTrackInfo, String> {
        Ok(MediaTrackInfo::default())
    }
    fn open(&mut self, _url: &str) -> Result<(), String> {
        Ok(())
    }
    fn play(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn pause(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn seek(&mut self, _position_secs: f64) -> Result<(), String> {
        Ok(())
    }
    fn stop(&mut self) {}
    fn status(&mut self) -> PlayerStatus {
        self.status.clone()
    }
    fn poll_video_frame(&mut self) -> Option<VideoFrame> {
        None
    }
    fn audio_tracks(&mut self) -> Vec<TrackOption> {
        self.audio.clone()
    }
    fn sub_tracks(&mut self) -> Vec<TrackOption> {
        self.subs.clone()
    }
    fn gl_paint_callback(&mut self, rect: egui::Rect) -> Option<egui::PaintCallback> {
        if !rect.is_positive() {
            return None;
        }
        Some(egui::PaintCallback {
            rect,
            callback: Arc::new(eframe::egui_glow::CallbackFn::new(|info, painter| {
                paint_bands(info, painter.gl());
            })),
        })
    }
}

// ---------------------------------------------------------------------------
// Painted shape scan

#[derive(Default)]
struct Scan {
    texts: Vec<TextInfo>,
    circles: Vec<CircleInfo>,
    rects: Vec<RectInfo>,
}

struct TextInfo {
    text: String,
    rect: Rect,
    fully: bool,
    visible: bool,
}

struct CircleInfo {
    radius: f32,
    fully_inside: bool,
}

struct RectInfo {
    rect: Rect,
    visible: bool,
    is_picture: bool,
    is_surface: bool,
}

fn rect_inside(inner: Rect, outer: Rect) -> bool {
    inner.min.x >= outer.min.x
        && inner.min.y >= outer.min.y
        && inner.max.x <= outer.max.x
        && inner.max.y <= outer.max.y
}

fn visible_in(rect: Rect, clip: Rect, screen: Rect) -> bool {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return false;
    }
    let inter = rect.intersect(clip).intersect(screen);
    inter.width() >= rect.width() * 0.5 && inter.height() >= rect.height() * 0.5
}

fn scan_shape(shape: &egui::Shape, clip: Rect, screen: Rect, out: &mut Scan) {
    match shape {
        egui::Shape::Vec(shapes) => {
            for s in shapes {
                scan_shape(s, clip, screen, out);
            }
        }
        egui::Shape::Text(t) => {
            let rect = Rect::from_min_size(t.pos, t.galley.size());
            out.texts.push(TextInfo {
                text: t.galley.text().to_string(),
                rect,
                fully: rect_inside(rect, clip) && rect_inside(rect, screen),
                visible: visible_in(rect, clip, screen),
            });
        }
        egui::Shape::Circle(c) => {
            let box_rect = Rect::from_center_size(c.center, Vec2::splat(c.radius * 2.0));
            out.circles.push(CircleInfo {
                radius: c.radius,
                fully_inside: rect_inside(box_rect, clip) && rect_inside(box_rect, screen),
            });
        }
        egui::Shape::Rect(r) => {
            out.rects.push(RectInfo {
                rect: r.rect,
                visible: visible_in(r.rect, clip, screen),
                is_picture: r.fill_texture_id != egui::TextureId::default(),
                is_surface: r.fill == theme::SURFACE,
            });
        }
        _ => {}
    }
}

fn collect_scan(ctx: &egui::Context) -> Scan {
    let screen = ctx.screen_rect();
    let layers: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    let mut scan = Scan::default();
    ctx.graphics(|g| {
        for layer in &layers {
            if let Some(list) = g.get(*layer) {
                for cs in list.all_entries() {
                    scan_shape(&cs.shape, cs.clip_rect, screen, &mut scan);
                }
            }
        }
    });
    scan
}

fn text_matches(text: &str, expected: &str) -> bool {
    text == expected || text.starts_with(expected)
}

fn scan_text_visible(scan: &Scan, expected: &str) -> bool {
    scan.texts
        .iter()
        .any(|t| t.visible && text_matches(&t.text, expected))
}

fn find_visible_text<'a>(scan: &'a Scan, expected: &str) -> Option<&'a TextInfo> {
    scan.texts
        .iter()
        .find(|t| t.visible && text_matches(&t.text, expected))
}

fn find_any_text_rect(scan: &Scan, expected: &str) -> Option<Rect> {
    scan.texts
        .iter()
        .find(|t| text_matches(&t.text, expected))
        .map(|t| t.rect)
}

fn text_fully_visible(scan: &Scan, expected: &str) -> bool {
    scan.texts
        .iter()
        .any(|t| t.fully && text_matches(&t.text, expected))
}

fn first_poster_rect(scan: &Scan) -> Option<Rect> {
    let mut best: Option<Rect> = None;
    for r in &scan.rects {
        if !r.visible || !(r.is_picture || r.is_surface) {
            continue;
        }
        let w = r.rect.width();
        let h = r.rect.height();
        if w < theme::POSTER_W - 1.0 || w > theme::POSTER_MAX_W * 2.0 {
            continue;
        }
        let ratio = theme::POSTER_W / theme::POSTER_H;
        if (w / h - ratio).abs() > 0.02 {
            continue;
        }
        best = match best {
            None => Some(r.rect),
            Some(b) => {
                if r.rect.top() < b.top()
                    || (r.rect.top() == b.top() && r.rect.left() < b.left())
                {
                    Some(r.rect)
                } else {
                    Some(b)
                }
            }
        };
    }
    best
}

fn scan_has_poster(scan: &Scan) -> bool {
    first_poster_rect(scan).is_some()
}

fn expand_visible(scan: &Scan) -> bool {
    scan.circles
        .iter()
        .any(|c| (c.radius - 16.0).abs() <= 1.0 && c.fully_inside)
}

// ---------------------------------------------------------------------------
// Scenes

fn push_wheel(events: &mut Vec<egui::Event>) {
    // Four small negative steps; |delta| < 8 keeps egui from smoothing across frames.
    for _ in 0..4 {
        events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, -7.5),
            modifiers: egui::Modifiers::NONE,
        });
    }
}

fn heading_moved(st: &SceneState, scan: &Scan) -> bool {
    match (st.episodi_baseline_y, find_any_text_rect(scan, "Episodi")) {
        (Some(base), Some(rect)) => rect.top() < base - 5.0,
        (Some(_), None) => true,
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn version(
    name: &str,
    title: &str,
    url: &str,
    resolution: &str,
    video: VideoCodec,
    audio: AudioCodec,
    range: DynamicRange,
    atmos: bool,
    size: &str,
    cached: bool,
    audio_langs: &[&str],
    sub_langs: &[&str],
    channels: Option<u32>,
    probed: bool,
    version_id: &str,
    release: &str,
) -> StreamVersion {
    StreamVersion {
        name: name.to_string(),
        title: title.to_string(),
        url: url.to_string(),
        resolution: Some(resolution.to_string()),
        video_codec: Some(video),
        audio_codec: Some(audio),
        dynamic_range: range,
        dolby_atmos: atmos,
        size_label: Some(size.to_string()),
        is_cached: cached,
        probed_audio_langs: audio_langs.iter().map(|s| s.to_string()).collect(),
        probed_sub_langs: sub_langs.iter().map(|s| s.to_string()).collect(),
        probed_audio_channels: channels,
        has_probed_media_streams: probed,
        version_id: Some(version_id.to_string()),
        release: Some(release.to_string()),
        server_cached: None,
        from_aiostreams: false,
        quality: None,
        editions: Vec::new(),
        service: None,
        visual_tags: Vec::new(),
        audio_tags: Vec::new(),
        media_info_quality: None,
    }
}

fn scene_versions() -> Vec<StreamVersion> {
    let mut versions = vec![
        version(
            "4K HDR DV Atmos Remux",
            "4K HDR Dolby Vision\nAtmos · Remux · 61.2 GB",
            "https://stream.invalido/valdoro/4k-hdr-dv-atmos-remux",
            "2160p",
            VideoCodec::Hevc,
            AudioCodec::TrueHd,
            DynamicRange::DolbyVision,
            true,
            "61.2 GB",
            true,
            &["IT", "EN"],
            &["IT", "EN", "FR", "ES", "DE", "PT", "NL", "PL"],
            Some(8),
            true,
            "v-4k",
            "r-4k",
        ),
        version(
            "1080p WEB-DL",
            "1080p WEB-DL\nH.264 · DD+ · 8.4 GB",
            "https://stream.invalido/valdoro/1080p-web-dl",
            "1080p",
            VideoCodec::H264,
            AudioCodec::Eac3,
            DynamicRange::Sdr,
            false,
            "8.4 GB",
            false,
            &["IT", "EN"],
            &["IT"],
            Some(6),
            true,
            "v-1080",
            "r-1080",
        ),
        version(
            "1080p Remux Italiano Inglese",
            "1080p Remux\nH.264 · AC3 · 14.1 GB · SUB Italiano",
            "https://stream.invalido/valdoro/1080p-remux",
            "1080p",
            VideoCodec::H264,
            AudioCodec::Ac3,
            DynamicRange::Sdr,
            false,
            "14.1 GB",
            true,
            &["IT", "EN"],
            &["IT"],
            Some(6),
            false,
            "v-ricordata",
            "r-ricordata",
        ),
        version(
            "720p HDTV",
            "720p HDTV\nH.264 · AAC · 2.1 GB",
            "https://stream.invalido/valdoro/720p-hdtv",
            "720p",
            VideoCodec::H264,
            AudioCodec::Aac,
            DynamicRange::Sdr,
            false,
            "2.1 GB",
            true,
            &["IT"],
            &[],
            Some(2),
            true,
            "v-720",
            "r-720",
        ),
        version(
            "4K SDR WEB-DL",
            "4K SDR WEB-DL\nHEVC · EAC3 · 18.7 GB",
            "https://stream.invalido/valdoro/4k-sdr-web-dl",
            "2160p",
            VideoCodec::Hevc,
            AudioCodec::Eac3,
            DynamicRange::Sdr,
            false,
            "18.7 GB",
            false,
            &["IT", "EN"],
            &["IT"],
            Some(6),
            true,
            "v-attiva",
            "r-attiva",
        ),
        version(
            "1080p CAM",
            "1080p CAM\nH.264 · AAC · 1.6 GB",
            "https://stream.invalido/valdoro/720p-web-rip",
            "1080p",
            VideoCodec::H264,
            AudioCodec::Aac,
            DynamicRange::Sdr,
            false,
            "1.6 GB",
            true,
            &["IT"],
            &[],
            Some(2),
            false,
            "v-720-rip",
            "r-720-rip",
        ),
        version(
            "1080p HDR10 WEB-DL Multi Audio Italiano Inglese Francese Spagnolo Tedesco Sottotitoli Italiani Inglesi Francesi Spagnoli Tedeschi Completi",
            "",
            "https://stream.invalido/valdoro/1080p-hdr10-web-dl",
            "1080p",
            VideoCodec::H264,
            AudioCodec::Dts,
            DynamicRange::Hdr10,
            false,
            "9.9 GB",
            false,
            &["IT", "EN", "FR"],
            &["IT", "EN"],
            Some(6),
            true,
            "v-hdr-1080",
            "r-hdr-1080",
        ),
        version(
            "720p HDR",
            "720p HDR\nH.264 · AAC · 1.9 GB",
            "https://stream.invalido/valdoro/720p-hdr",
            "720p",
            VideoCodec::H264,
            AudioCodec::Aac,
            DynamicRange::Hdr10,
            false,
            "1.9 GB",
            true,
            &[],
            &[],
            None,
            false,
            "v-720-hdr",
            "r-720-hdr",
        ),
    ];
    // Badge fields the version(..) helper leaves empty.
    versions[0].quality = Some("BluRay REMUX".to_string());
    versions[0].service = Some("torbox".to_string());
    versions[0].visual_tags = vec!["DV".to_string(), "HDR10".to_string()];
    versions[0].audio_tags = vec!["Atmos".to_string(), "TrueHD".to_string()];
    versions[0].media_info_quality = Some("probe".to_string());

    versions[1].quality = Some("WEB-DL".to_string());
    versions[1].service = Some("torbox".to_string());
    versions[1].media_info_quality = Some("probe".to_string());

    versions[2].quality = Some("BluRay REMUX".to_string());
    versions[2].media_info_quality = Some("indexer".to_string());

    versions[3].quality = Some("HDTV".to_string());
    versions[3].media_info_quality = Some("probe".to_string());

    versions[4].quality = Some("WEB-DL".to_string());
    versions[4].media_info_quality = Some("probe".to_string());

    // CAM: media_info_quality stays None, so its media info is deduced.
    versions[5].quality = Some("CAM".to_string());

    versions[6].quality = Some("BluRay".to_string());
    versions[6].editions = vec!["Extended".to_string()];
    versions[6].visual_tags = vec!["HDR10".to_string()];
    versions[6].media_info_quality = Some("probe".to_string());

    versions[7].quality = Some("WEBRip".to_string());
    versions[7].visual_tags = vec!["HDR".to_string()];
    versions[7].media_info_quality = Some("indexer".to_string());

    for v in &mut versions {
        v.from_aiostreams = true;
    }
    versions
}

fn apply_versions_modal(app: &mut StreamFastApp, scene: &str) {
    let id = mock_jellyfin::MOVIE_LOGO_WIDE.to_string();
    let (title, year) = match app.items_by_id.get(mock_jellyfin::MOVIE_LOGO_WIDE) {
        Some(item) => (
            item.name.clone(),
            item.release_info.clone().unwrap_or_default(),
        ),
        None => (String::new(), String::new()),
    };
    app.versions_item_id = Some(id.clone());
    app.versions_modal_title = title;
    app.versions_modal_year = year;
    app.versions_filter.clear();
    app.versions_scroll_pending = true;
    app.streams_error = None;
    match scene {
        "versioni" | "versioni-player" => {
            app.streams = scene_versions();
            app.streams_loading = false;
            app.active_stream_idx = if scene == "versioni-player" {
                Some(4)
            } else {
                None
            };
            if let Some(pid) = app.active_profile_id.clone() {
                app.last_versions.entry(pid).or_default().insert(
                    id.clone(),
                    LastVersion {
                        version_id: Some("v-ricordata".to_string()),
                        release: Some("r-ricordata".to_string()),
                    },
                );
            }
            app.show_versions_modal = true;
            if scene == "versioni-player" {
                app.selected_item_id = Some(id);
                app.show_detail_modal = false;
                app.view = View::Player;
                app.active_stream_title = Some("Versione 4K SDR · WEB-DL".to_string());
            } else {
                app.show_detail_modal = true;
                app.view = View::Browse;
            }
        }
        "versioni-caricamento" => {
            app.streams.clear();
            app.streams_loading = true;
            app.show_versions_modal = true;
            app.view = View::Browse;
        }
        _ => {
            app.streams.clear();
            app.streams_loading = false;
            app.show_versions_modal = true;
            app.view = View::Browse;
        }
    }
}

fn manifest_loaded(app: &StreamFastApp) -> bool {
    // Profiles come from the same connect; waiting for them keeps the top-bar avatar stable.
    app.manifest.is_some() && app.client.is_some() && !app.profiles.is_empty()
}

fn home_ready(app: &StreamFastApp) -> bool {
    manifest_loaded(app)
        && !app.is_loading()
        && !app.catalog_rows.is_empty()
        && !app.resume_items.is_empty()
        && app.resume_error.is_none()
}

fn normalize_page_titles(app: &mut StreamFastApp) {
    // Catalog replies arrive in thread-finish order; order the Film/Serie pages by the
    // manifest so the visible title order is the same on every run.
    let Some(manifest) = app.manifest.as_ref() else {
        return;
    };
    let mut ordered: Vec<Vec<crate::types::CatalogItem>> = Vec::new();
    for cat in &manifest.catalogs {
        if let Some(items) = app.catalog_rows.get(&cat.id) {
            ordered.push(items.clone());
        }
    }
    if ordered.is_empty() {
        return;
    }
    app.page_titles.clear();
    for items in &ordered {
        app.page_titles.add(items);
    }
}

fn settings_tab_of(scene: &str) -> Option<usize> {
    match scene {
        "impostazioni-0-riproduzione" => Some(0),
        "impostazioni-1-lettore" => Some(1),
        "impostazioni-2-audio" => Some(2),
        "impostazioni-3-sottotitoli" => Some(3),
        "impostazioni-4-esplorazione" => Some(4),
        "impostazioni-4-filtri-aperti" => Some(4),
        "impostazioni-5-account" => Some(5),
        "impostazioni-6-cache" => Some(6),
        "impostazioni-7-informazioni" => Some(7),
        "impostazioni-8-badge" => Some(8),
        "impostazioni-8-lingue-aperte" => Some(8),
        _ => None,
    }
}

fn configure_initial(scene: &str, app: &mut StreamFastApp) {
    if let Some(tab) = settings_tab_of(scene) {
        app.settings_tab = tab;
        app.nav = NavFilter::Home;
        app.view = View::Browse;
        if scene == "impostazioni-4-filtri-aperti" {
            app.tmdb_languages_open = true;
            app.tmdb_genres_open = true;
        }
        if scene == "impostazioni-8-lingue-aperte" {
            app.badge_audio_open = true;
            for (code, _) in language_choices(LanguageList::Audio) {
                if code != "IT" && code != "EN" {
                    app.badge_languages.hidden_audio.insert(code.to_string());
                }
            }
        }
        return;
    }
    match scene {
        "accesso" => {
            app.view = View::Login;
            app.base_url.clear();
            app.uuid.clear();
            app.password.clear();
            app.active_profile_id = None;
            app.client = None;
            app.error_text = None;
            app.profiles.clear();
            app.profile_textures.clear();
            app.manifest = None;
            app.manifest_loading = false;
            app.nav = NavFilter::Home;
        }
        "accesso-errore" => {
            app.view = View::Login;
            app.base_url = BASE_URL_FIXED.to_string();
            app.uuid = "utente-dimostrazione".to_string();
            app.password = "parola-inventata".to_string();
            app.error_text = Some(ACCESS_ERROR.to_string());
            app.client = None;
            app.profiles.clear();
            app.profile_textures.clear();
            app.manifest = None;
            app.manifest_loading = false;
        }
        "home" => {
            app.nav = NavFilter::Home;
        }
        "film" => {
            app.nav = NavFilter::Movies;
        }
        "serie" => {
            app.nav = NavFilter::Series;
        }
        "pagina-caricamento" => {
            app.nav = NavFilter::Movies;
            app.view = View::Browse;
            app.manifest_loading = true;
            app.client = None;
            app.manifest = None;
            app.catalog_rows.clear();
            app.catalog_errors.clear();
            app.page_titles.clear();
            app.catalog_queue.clear();
            app.items_by_id.clear();
        }
        "pagina-errore" => {
            app.nav = NavFilter::Movies;
        }
        "menu-destro" => {
            app.nav = NavFilter::Movies;
        }
        "player" | "player-audio" | "player-sottotitoli" => {
            app.view = View::Player;
            app.streams = player_streams();
            app.active_stream_title = Some("Versione 1080p · Remux".to_string());
        }
        "player-errore" => {
            app.view = View::Player;
            app.streams = player_streams();
            app.player_error = Some(PLAYER_ERROR.to_string());
        }
        // The album sets the version list itself; preparing ahead would ask the server on open
        // and its reply would replace that list.
        "versioni" | "versioni-caricamento" | "versioni-vuote" | "versioni-player" => {
            app.prepare_ahead = false;
        }
        _ => {}
    }
}

fn player_streams() -> Vec<StreamVersion> {
    vec![
        version(
            "1080p Remux",
            "1080p Remux\nH.264 · AC3 · 14.1 GB",
            "https://stream.invalido/valdoro/player-1080p-remux",
            "1080p",
            VideoCodec::H264,
            AudioCodec::Ac3,
            DynamicRange::Sdr,
            false,
            "14.1 GB",
            true,
            &[],
            &[],
            None,
            false,
            "v-player-1",
            "r-player-1",
        ),
        version(
            "1080p WEB-DL",
            "1080p WEB-DL\nH.264 · AAC · 8.4 GB",
            "https://stream.invalido/valdoro/player-1080p-web-dl",
            "1080p",
            VideoCodec::H264,
            AudioCodec::Aac,
            DynamicRange::Sdr,
            false,
            "8.4 GB",
            false,
            &["Italiano"],
            &["Italiano"],
            Some(2),
            true,
            "v-player-2",
            "r-player-2",
        ),
        version(
            "720p HDTV",
            "720p HDTV\nH.264 · AAC · 2.1 GB",
            "https://stream.invalido/valdoro/player-720p-hdtv",
            "720p",
            VideoCodec::H264,
            AudioCodec::Aac,
            DynamicRange::Sdr,
            false,
            "2.1 GB",
            true,
            &[],
            &[],
            None,
            false,
            "v-player-3",
            "r-player-3",
        ),
    ]
}

fn tick_scene(
    app: &mut StreamFastApp,
    scene: &str,
    ctx: &egui::Context,
    st: &mut SceneState,
    prev: &Scan,
    next_events: &mut Vec<egui::Event>,
) {
    let def = scene_def(scene);
    if def.connect && !st.connected {
        st.connected = true;
        app.connect(ctx);
    }
    if matches!(
        scene,
        "player" | "player-audio" | "player-sottotitoli" | "player-errore" | "versioni-player"
    ) {
        app.last_mouse_move = Instant::now();
    }
    if matches!(scene, "film" | "serie" | "menu-destro") {
        normalize_page_titles(app);
    }
    match scene {
        "home" => {}
        "profili" => {
            if st.stage == 0 && manifest_loaded(app) && !app.profiles.is_empty() {
                app.view = View::Profiles;
                st.stage = 1;
            }
        }
        "tendina-profilo" => {
            if st.stage == 0 && manifest_loaded(app) && !app.profiles.is_empty() {
                app.show_profile_menu = true;
                st.stage = 1;
            }
        }
        "pagina-errore" => {
            if st.stage == 0
                && app.manifest.is_some()
                && !app.manifest_loading
                && !app.profiles.is_empty()
            {
                let ids: Vec<String> = app
                    .manifest
                    .as_ref()
                    .map(|m| m.catalogs.iter().map(|c| c.id.clone()).collect())
                    .unwrap_or_default();
                app.generation = app.generation.wrapping_add(1);
                app.client = None;
                app.manifest_loading = false;
                app.catalog_queue.clear();
                app.catalog_rows.clear();
                app.page_titles.clear();
                app.catalog_pages.clear();
                app.page_errors_h.clear();
                app.catalog_errors.clear();
                app.items_by_id.clear();
                for id in ids {
                    app.catalog_errors.insert(id, CATALOG_ERROR.to_string());
                }
                app.show_detail_modal = false;
                app.show_versions_modal = false;
                app.start_screen = None;
                app.streams_loading = false;
                st.stage = 1;
            }
        }
        "ricerca" => {
            if st.stage == 0 && manifest_loaded(app) {
                app.search_query = "Valdoro".to_string();
                app.trigger_search(ctx, true);
                st.stage = 1;
            }
        }
        "ricerca-vuota" => {
            if st.stage == 0 && manifest_loaded(app) {
                app.search_query = "Zzqnessunotitolo".to_string();
                app.trigger_search(ctx, true);
                st.stage = 1;
            }
        }
        "catalogo" => {
            if st.stage == 0 && manifest_loaded(app) {
                let found = app.manifest.as_ref().and_then(|m| {
                    m.catalogs
                        .iter()
                        .find(|c| c.media_type.eq_ignore_ascii_case("movie"))
                        .map(|c| (c.id.clone(), c.name.clone()))
                });
                if let Some((id, name)) = found {
                    if app.catalog_rows.contains_key(&id) {
                        app.catalog_modal = Some((id, name));
                        st.stage = 1;
                    }
                }
            }
        }
        "menu-destro" => {
            if st.stage == 0 {
                if manifest_loaded(app)
                    && !app.is_loading()
                    && !app.catalog_rows.is_empty()
                    && app.images.in_flight() == 0
                {
                    if let Some(rect) = first_poster_rect(prev) {
                        let pos = rect.center();
                        st.pointer_pos = Some(pos);
                        next_events.push(egui::Event::PointerMoved(pos));
                        st.stage = 1;
                    }
                }
            } else if st.stage == 1 {
                let pos = st.pointer_pos.unwrap();
                next_events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                });
                st.stage = 2;
            } else if st.stage == 2 {
                let pos = st.pointer_pos.unwrap();
                next_events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                });
                st.stage = 3;
            }
        }
        "scheda-film" => {
            if st.stage == 0
                && manifest_loaded(app)
                && app.items_by_id.contains_key(mock_jellyfin::MOVIE_LOGO_WIDE)
            {
                app.open_detail(mock_jellyfin::MOVIE_LOGO_WIDE.to_string(), ctx);
                st.stage = 1;
            }
        }
        "scheda-serie" | "scheda-serie-scorsa" => {
            if st.stage == 0
                && manifest_loaded(app)
                && app.items_by_id.contains_key(SERIES_WITH_LOGO)
            {
                app.open_detail(SERIES_WITH_LOGO.to_string(), ctx);
                st.stage = 1;
            } else if st.stage == 1
                && app.episodes.len() == 8
                && !app.episodes_loading
                && app.episodes_error.is_none()
                && app.seasons_series_id.as_deref() == Some(SERIES_WITH_LOGO)
            {
                let base = app.episodes.clone();
                for i in 0..6usize {
                    let template = &base[i % base.len()];
                    let mut ep = template.clone();
                    ep.id = format!("{}-estensione-{}", template.id, 9 + i);
                    ep.episode_number = 9 + i as u32;
                    ep.name = EXTRA_NAMES[i].to_string();
                    app.episodes.push(ep);
                }
                st.stage = 2;
            }
            if scene == "scheda-serie-scorsa" {
                if st.stage == 2 {
                    if find_any_text_rect(prev, "Episodi").is_some() {
                        next_events
                            .push(egui::Event::PointerMoved(ctx.screen_rect().center()));
                        st.stage = 3;
                    }
                } else if st.stage == 3 {
                    if let Some(rect) = find_any_text_rect(prev, "Episodi") {
                        st.episodi_baseline_y = Some(rect.top());
                        push_wheel(next_events);
                        st.stage = 4;
                    }
                } else if st.stage == 4 {
                    let moved = heading_moved(st, prev);
                    if moved && text_fully_visible(prev, EP_TENTH) && expand_visible(prev) {
                        st.stage = 5;
                    } else {
                        st.wheel_steps += 1;
                        if st.wheel_steps < 300 {
                            push_wheel(next_events);
                        }
                    }
                }
            }
        }
        "versioni" | "versioni-caricamento" | "versioni-vuote" => {
            if st.stage == 0
                && manifest_loaded(app)
                && app.items_by_id.contains_key(mock_jellyfin::MOVIE_LOGO_WIDE)
            {
                app.open_detail(mock_jellyfin::MOVIE_LOGO_WIDE.to_string(), ctx);
                st.stage = 1;
            } else if st.stage == 1
                && app.streams_fetching_id.as_deref() != Some(mock_jellyfin::MOVIE_LOGO_WIDE)
            {
                apply_versions_modal(app, scene);
                st.stage = 2;
            }
        }
        "versioni-player" => {
            if st.stage == 0
                && manifest_loaded(app)
                && app.items_by_id.contains_key(mock_jellyfin::MOVIE_LOGO_WIDE)
            {
                apply_versions_modal(app, scene);
                st.stage = 2;
            }
        }
        _ if settings_tab_of(scene).is_some() => {
            if st.stage == 0 && home_ready(app) && !app.profiles.is_empty() {
                let tab = settings_tab_of(scene).unwrap_or(0);
                app.base_url = BASE_URL_FIXED.to_string();
                app.settings_tab = tab;
                if tab == 4 {
                    app.top10_mode = "manual".to_string();
                    if let Some(manifest) = app.manifest.as_ref() {
                        app.top10_catalog_ids = manifest
                            .catalogs
                            .iter()
                            .take(2)
                            .map(|c| c.id.clone())
                            .collect();
                    }
                }
                app.show_settings_modal = true;
                st.stage = 1;
            }
        }
        "avviso" => {
            if st.stage == 0 && home_ready(app) {
                app.info_notice = Some((
                    NOTICE_INFO.to_string(),
                    Instant::now() + Duration::from_secs(3600),
                ));
                app.notice = None;
                st.stage = 1;
            }
        }
        "avviso-errore" => {
            if st.stage == 0 && home_ready(app) {
                app.notice = Some((
                    NOTICE_ERROR.to_string(),
                    Instant::now() + Duration::from_secs(3600),
                ));
                app.info_notice = None;
                st.stage = 1;
            }
        }
        "aggiornamento" => {
            if st.stage == 0 && home_ready(app) {
                app.available_update = Some(UpdateInfo {
                    version: "9.9.9".to_string(),
                    download_url: String::new(),
                    asset_name: String::new(),
                    digest: None,
                });
                app.update_status = Some(UPDATE_STATUS.to_string());
                app.update_in_progress = false;
                st.stage = 1;
            }
        }
        "avvio" => {
            if st.stage == 0
                && manifest_loaded(app)
                && app.items_by_id.contains_key(mock_jellyfin::MOVIE_LOGO_WIDE)
            {
                if let Some(item) = app
                    .items_by_id
                    .get(mock_jellyfin::MOVIE_LOGO_WIDE)
                    .cloned()
                {
                    app.start_screen = Some(StartScreen::new(
                        mock_jellyfin::MOVIE_LOGO_WIDE.to_string(),
                        item.name,
                    ));
                    app.view = View::Browse;
                    app.nav = NavFilter::Home;
                    st.stage = 1;
                }
            }
        }
        "player" | "player-errore" => {}
        "player-audio" | "player-sottotitoli" => match st.stage {
            0 => {
                let prefix = if scene == "player-audio" { "Audio:" } else { "Sub: " };
                if let Some(text) = find_visible_text(prev, prefix) {
                    let pos = text.rect.center();
                    st.pointer_pos = Some(pos);
                    next_events.push(egui::Event::PointerMoved(pos));
                    st.stage = 1;
                }
            }
            1 => {
                let pos = st.pointer_pos.unwrap();
                next_events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                });
                st.stage = 2;
            }
            2 => {
                let pos = st.pointer_pos.unwrap();
                next_events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                });
                st.stage = 3;
            }
            _ => {}
        },
        "etichette" => {}
        "etichette-mouse" => {
            if st.stage == 0 {
                if let Some(rect) = label_card_rect(prev, 2) {
                    let pos = rect.center();
                    st.pointer_pos = Some(pos);
                    next_events.push(egui::Event::PointerMoved(pos));
                    st.stage = 1;
                }
            }
        }
        _ => {}
    }
}

fn scene_ready(app: &StreamFastApp, scene: &str, st: &SceneState, scan: &Scan) -> bool {
    if let Some(tab) = settings_tab_of(scene) {
        return st.stage >= 1
            && app.show_settings_modal
            && app.settings_tab == tab
            && app.base_url == BASE_URL_FIXED
            && (tab != 4
                || (app.top10_mode == "manual"
                    && app.top10_catalog_ids.len() == 2
                    && (scene != "impostazioni-4-filtri-aperti"
                        || (app.tmdb_languages_open && app.tmdb_genres_open))))
            && (scene != "impostazioni-8-lingue-aperte" || app.badge_audio_open);
    }
    match scene {
        "accesso" => {
            app.view == View::Login
                && app.client.is_none()
                && app.base_url.is_empty()
                && app.error_text.is_none()
        }
        "accesso-errore" => {
            app.view == View::Login
                && app.base_url == BASE_URL_FIXED
                && app.uuid == "utente-dimostrazione"
                && app.password == "parola-inventata"
                && app.error_text.as_deref() == Some(ACCESS_ERROR)
                && app.client.is_none()
        }
        "profili" => st.stage >= 1 && app.view == View::Profiles && !app.profiles.is_empty(),
        "tendina-profilo" => st.stage >= 1 && app.show_profile_menu,
        "home" => home_ready(app),
        "film" | "serie" => manifest_loaded(app) && !app.catalog_rows.is_empty(),
        "pagina-caricamento" => {
            app.manifest_loading
                && app.client.is_none()
                && app.manifest.is_none()
                && app.catalog_rows.is_empty()
                && app.view == View::Browse
                && app.nav == NavFilter::Movies
        }
        "pagina-errore" => {
            st.stage >= 1
                && app.manifest.is_some()
                && app.client.is_none()
                && app.catalog_rows.is_empty()
                && !app.catalog_errors.is_empty()
                && !app.profiles.is_empty()
                && app.nav == NavFilter::Movies
        }
        "ricerca" => {
            st.stage >= 1
                && app.search_submitted == "Valdoro"
                && !app.search_loading
                && !app.search_results.is_empty()
                && app.search_error.is_none()
                && scan_has_poster(scan)
        }
        "ricerca-vuota" => {
            st.stage >= 1
                && app.search_submitted == "Zzqnessunotitolo"
                && !app.search_loading
                && app.search_results.is_empty()
                && app.search_error.is_none()
        }
        "catalogo" => st.stage >= 1 && app.catalog_modal.is_some(),
        "menu-destro" => st.stage >= 3 && manifest_loaded(app),
        "scheda-film" => {
            st.stage >= 1
                && app.show_detail_modal
                && app.selected_item_id.as_deref() == Some(mock_jellyfin::MOVIE_LOGO_WIDE)
        }
        "scheda-serie" => {
            st.stage >= 2 && app.episodes.len() == 14 && !app.episodes_loading && app.show_detail_modal
        }
        "scheda-serie-scorsa" => {
            st.stage >= 5
                && app.episodes.len() == 14
                && app.show_detail_modal
                && heading_moved(st, scan)
                && expand_visible(scan)
                && text_fully_visible(scan, EP_TENTH)
        }
        "versioni" => {
            st.stage >= 2
                && app.show_versions_modal
                && app.streams.len() == 8
                && !app.streams_loading
                && app.versions_item_id.as_deref() == Some(mock_jellyfin::MOVIE_LOGO_WIDE)
                && app.show_detail_modal
                && app.view == View::Browse
        }
        "versioni-player" => {
            st.stage >= 2
                && app.view == View::Player
                && app.show_versions_modal
                && app.streams.len() == 8
                && !app.streams_loading
                && app.versions_item_id.as_deref() == Some(mock_jellyfin::MOVIE_LOGO_WIDE)
                && app.active_stream_idx == Some(4)
                && app.active_stream_title.is_some()
        }
        "versioni-caricamento" => {
            st.stage >= 2
                && app.show_versions_modal
                && app.streams_loading
                && app.streams.is_empty()
                && app.streams_error.is_none()
                && app.show_detail_modal
                && manifest_loaded(app)
                && !app.is_loading()
                && app.images.in_flight() == 0
        }
        "versioni-vuote" => {
            st.stage >= 2
                && app.show_versions_modal
                && !app.streams_loading
                && app.streams.is_empty()
                && app.streams_error.is_none()
                && app.show_detail_modal
        }
        "avviso" => st.stage >= 1 && app.info_notice.is_some(),
        "avviso-errore" => st.stage >= 1 && app.notice.is_some(),
        "aggiornamento" => {
            st.stage >= 1
                && app.available_update.is_some()
                && app.update_status.as_deref() == Some(UPDATE_STATUS)
        }
        "avvio" => {
            st.stage >= 1
                && app.start_screen.is_some()
                && app.view == View::Browse
                && (app
                    .images
                    .get(ImageKind::Backdrop, mock_jellyfin::MOVIE_LOGO_WIDE)
                    .is_some()
                    || app
                        .images
                        .get(ImageKind::Landscape, mock_jellyfin::MOVIE_LOGO_WIDE)
                        .is_some())
        }
        "player" => {
            app.view == View::Player
                && app.streams.len() == 3
                && app.active_stream_title.is_some()
        }
        "player-audio" | "player-sottotitoli" => st.stage >= 3 && app.view == View::Player,
        "player-errore" => {
            app.view == View::Player && app.player_error.is_some() && !app.streams.is_empty()
        }
        "badge" => true,
        "etichette" => true,
        "etichette-mouse" => scan
            .texts
            .iter()
            .any(|t| t.visible && t.text == ETICHETTE_CARD3_TITLE),
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Badge sheet scene

fn badge_samples() -> Vec<VersionBadge> {
    use BadgeKind::*;
    let sample = |kind: BadgeKind, text: &str, inferred: bool| VersionBadge {
        kind,
        text: text.to_string(),
        inferred,
    };
    vec![
        sample(Language, "IT", false),
        sample(Language, "EN", false),
        sample(Language, "JA", true),
        sample(Language, "FR", true),
        sample(Subtitle, "SUB IT", false),
        sample(Subtitle, "SUB EN", true),
        sample(Subtitle, "SUB", true),
        sample(MoreSubtitles, "+3", false),
        sample(MoreSubtitles, "+3", true),
        sample(Uhd, "4K UHD", false),
        sample(Resolution, "1080p", false),
        sample(Resolution, "720p", false),
        sample(Resolution, "SD", false),
        sample(Remux, "REMUX", false),
        sample(BluRay, "BluRay", false),
        sample(WebDl, "WEB-DL", false),
        sample(WebRip, "WEBRip", false),
        sample(Hdtv, "HDTV", false),
        sample(Cam, "CAM", false),
        sample(Cam, "TS", false),
        sample(OtherSource, "HDRip", false),
        sample(Edition, "EXTENDED", false),
        sample(Edition, "DIRECTOR'S CUT", false),
        sample(Edition, "FINAL CUT", false),
        sample(Edition, "REMASTERED", false),
        sample(Edition, "UNRATED", false),
        sample(DolbyVision, "DOLBY VISION", false),
        sample(Hdr10Plus, "HDR10+", false),
        sample(Hdr10, "HDR10", false),
        sample(Hdr, "HDR", false),
        sample(Hlg, "HLG", false),
        sample(Imax, "IMAX", false),
        sample(ThreeD, "3D", false),
        sample(Atmos, "DOLBY ATMOS", false),
        sample(TrueHd, "TrueHD", false),
        sample(DtsX, "DTS:X", false),
        sample(DtsHdMa, "DTS-HD MA", false),
        sample(Dts, "DTS", false),
        sample(DolbyDigitalPlus, "DOLBY DIGITAL+", false),
        sample(DolbyDigital, "DD", false),
        sample(OtherAudio, "AAC", false),
        sample(OtherAudio, "FLAC", false),
        sample(OtherAudio, "Opus", false),
        sample(Channels, "7.1", false),
        sample(Channels, "5.1", false),
        sample(Channels, "2.0", true),
        sample(Codec, "HEVC", false),
        sample(Codec, "AVC", false),
        sample(Codec, "AV1", false),
        sample(Size, "18.4 GB", false),
        sample(Service, "TorBox", false),
        sample(Cache, "Cache", false),
    ]
}

/// Group name in a fixed 120 wide column, `FONT_META` `TEXT_MUTED`.
fn badge_label(ui: &mut egui::Ui, name: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(120.0, theme::BADGE_H), egui::Sense::hover());
    ui.painter().text(
        Pos2::new(rect.left(), rect.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        egui::FontId::new(theme::FONT_META, egui::FontFamily::Proportional),
        theme::TEXT_MUTED,
    );
}

/// One badge group row: the group label then its badges in a wrapped row with
/// `VERSION_BADGE_GAP` both ways.
fn badge_row(ui: &mut egui::Ui, name: &str, badges: &[VersionBadge]) {
    ui.horizontal(|ui| {
        badge_label(ui, name);
        ui.spacing_mut().item_spacing =
            Vec2::new(theme::VERSION_BADGE_GAP, theme::VERSION_BADGE_GAP);
        ui.horizontal_wrapped(|ui| {
            for badge in badges {
                version_badge(ui, badge);
            }
        });
    });
}

/// The "badge" scene: every badge sample grouped by kind group, then a narrow line with a cut
/// badge.
fn draw_badge_sheet(ctx: &egui::Context) {
    const GROUPS: [(BadgeGroup, &str); 10] = [
        (BadgeGroup::Languages, "Lingue"),
        (BadgeGroup::Subtitles, "Sottotitoli"),
        (BadgeGroup::Resolution, "Risoluzione"),
        (BadgeGroup::Source, "Sorgente"),
        (BadgeGroup::Hdr, "HDR"),
        (BadgeGroup::Audio, "Audio"),
        (BadgeGroup::Channels, "Canali"),
        (BadgeGroup::Codec, "Codec"),
        (BadgeGroup::Size, "Dimensione"),
        (BadgeGroup::Service, "Servizio"),
    ];
    let samples = badge_samples();
    egui::CentralPanel::default()
        .frame(
            egui::Frame::none()
                .fill(theme::SURFACE)
                .inner_margin(egui::Margin::same(20.0)),
        )
        .show(ctx, |ui| {
            ui.label(
                egui::RichText::new("Badge delle versioni")
                    .size(theme::FONT_SECTION)
                    .family(theme::bold_family(ctx))
                    .color(theme::TEXT_PRIMARY),
            );
            ui.add_space(12.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            for (group, name) in GROUPS {
                let group_badges: Vec<VersionBadge> = samples
                    .iter()
                    .filter(|b| b.group() == group)
                    .cloned()
                    .collect();
                badge_row(ui, name, &group_badges);
            }
            let cut = VersionBadge {
                kind: BadgeKind::Edition,
                text: "DIRECTOR'S CUT".to_string(),
                inferred: false,
            };
            ui.horizontal(|ui| {
                badge_label(ui, "Riga stretta");
                ui.allocate_ui_with_layout(
                    Vec2::new(100.0, theme::BADGE_H),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        version_badge(ui, &cut);
                    },
                );
            });
        });
}

// ---------------------------------------------------------------------------
// Poster label sheet scenes

const ETICHETTE_TITLE: &str = "Etichette sui poster";
const ETICHETTE_CARD3_TITLE: &str =
    "La lunga estate dei fratelli che non tornarono mai a casa";

/// Solid colour texture of 2 x 3 pixels, created once per app and kept in the egui data store.
fn solid_texture(ctx: &egui::Context, key: &str, rgb: [u8; 3]) -> egui::TextureHandle {
    let id = egui::Id::new(key);
    if let Some(handle) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return handle;
    }
    let mut pixels = Vec::with_capacity(2 * 3 * 3);
    for _ in 0..2 * 3 {
        pixels.extend_from_slice(&rgb);
    }
    let image = egui::ColorImage::from_rgb([2, 3], &pixels);
    let handle = ctx.load_texture(key, image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, handle.clone()));
    handle
}

/// Busy texture of 8 x 12 pixels of mixed bright colours, created once per app and kept in
/// the egui data store.
fn busy_texture(ctx: &egui::Context, key: &str) -> egui::TextureHandle {
    let id = egui::Id::new(key);
    if let Some(handle) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return handle;
    }
    const W: usize = 8;
    const H: usize = 12;
    const PALETTE: [[u8; 3]; 8] = [
        [255, 70, 70],
        [255, 160, 40],
        [255, 230, 70],
        [90, 220, 90],
        [50, 210, 230],
        [70, 120, 255],
        [190, 90, 255],
        [255, 90, 200],
    ];
    let mut pixels = Vec::with_capacity(W * H * 3);
    for y in 0..H {
        for x in 0..W {
            pixels.extend_from_slice(&PALETTE[(x + y * 3) % PALETTE.len()]);
        }
    }
    let image = egui::ColorImage::from_rgb([W, H], &pixels);
    let handle = ctx.load_texture(key, image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, handle.clone()));
    handle
}

/// The "etichette" scenes: nine poster cards in two rows, one per label rule.
fn draw_label_sheet(ctx: &egui::Context) {
    let light = solid_texture(ctx, "screens_etichette_light", [245, 245, 240]);
    let dark = solid_texture(ctx, "screens_etichette_dark", [12, 12, 16]);
    let busy = busy_texture(ctx, "screens_etichette_busy");
    let sheet: [(&str, Option<&egui::TextureHandle>, PosterLabel); 9] = [
        ("Il giardino d'inverno", Some(&light), PosterLabel::NewRelease),
        ("Porto sepolto", Some(&dark), PosterLabel::NewSeason),
        (ETICHETTE_CARD3_TITLE, Some(&busy), PosterLabel::NewEpisodes),
        ("Quarta parete", Some(&light), PosterLabel::OscarWinner),
        ("Senza immagine", None, PosterLabel::OscarNominee),
        ("Candidato", Some(&dark), PosterLabel::Trending),
        (
            "La notte dei sogni perduti",
            Some(&light),
            PosterLabel::ByDirector(
                "Florian Maria Georg Christian Henckel von Donnersmarck".to_string(),
            ),
        ),
        (
            "Il silenzio delle onde",
            Some(&dark),
            PosterLabel::WithActor("Margot Robbie".to_string()),
        ),
        ("L'ultima fermata", Some(&busy), PosterLabel::Miniseries),
    ];
    egui::CentralPanel::default()
        .frame(
            egui::Frame::none()
                .fill(theme::SURFACE)
                .inner_margin(egui::Margin::same(20.0)),
        )
        .show(ctx, |ui| {
            ui.label(
                egui::RichText::new(ETICHETTE_TITLE)
                    .size(theme::FONT_SECTION)
                    .family(theme::bold_family(ctx))
                    .color(theme::TEXT_PRIMARY),
            );
            ui.add_space(12.0);
            let gap = theme::POSTER_GAP_DESKTOP;
            let max_size = theme::poster_size(ui.ctx().screen_rect().size());
            let avail_w = ui.available_width();
            let avail_h = ui.available_height();
            let width_by_row = (avail_w - 4.0 * gap) / 5.0;
            let height_by_rows = (avail_h - gap) / 2.0;
            let width_by_height = height_by_rows * theme::POSTER_W / theme::POSTER_H;
            let mut width = width_by_row
                .min(width_by_height)
                .min(max_size.x)
                .floor()
                .max(0.0);
            loop {
                let height = (width * theme::POSTER_H / theme::POSTER_W).round();
                if width <= 0.0 || 2.0 * height + gap <= avail_h {
                    break;
                }
                width -= 1.0;
            }
            let card_size = Vec2::new(
                width,
                (width * theme::POSTER_H / theme::POSTER_W).round(),
            );
            ui.spacing_mut().item_spacing = Vec2::new(gap, gap);
            let draw_card = |ui: &mut egui::Ui,
                             title: &str,
                             tex: Option<&egui::TextureHandle>,
                             label: &PosterLabel| {
                let response = match tex {
                    Some(tex) => poster_card_texture(ui, card_size, tex, title),
                    None => missing_image_card(ui, card_size, title),
                };
                poster_label(ui, response.rect, label.icon(), &label.text());
            };
            for row in [&sheet[..5], &sheet[5..]] {
                ui.horizontal(|ui| {
                    for (title, tex, label) in row {
                        draw_card(ui, *title, *tex, label);
                    }
                });
            }
        });
}

/// Rect of the `index`-th textured poster card in row-major order (top, then left) in the
/// previous scan.
fn label_card_rect(scan: &Scan, index: usize) -> Option<Rect> {
    let ratio = theme::POSTER_W / theme::POSTER_H;
    let mut rects: Vec<Rect> = Vec::new();
    for r in &scan.rects {
        if !r.visible
            || !r.is_picture
            || r.rect.height() <= 0.0
            || (r.rect.width() / r.rect.height() - ratio).abs() > 0.02
        {
            continue;
        }
        if rects
            .iter()
            .any(|seen| (seen.center() - r.rect.center()).length() < 1.0)
        {
            continue;
        }
        rects.push(r.rect);
    }
    rects.sort_by(|a, b| {
        a.top()
            .total_cmp(&b.top())
            .then_with(|| a.left().total_cmp(&b.left()))
    });
    rects.get(index).copied()
}

// ---------------------------------------------------------------------------
// Album runner

impl Album {
    fn start_job(&mut self, job: &Job) {
        let server = match MockJellyfinServer::start() {
            Ok(s) => s,
            Err(e) => {
                self.finish_job(job, Some(format!("mock server: {e}")));
                return;
            }
        };
        let mut app = StreamFastApp::build(
            AppMode::MockDemo,
            Some(DemoServer::Jellyfin(server)),
            None,
        );
        app.profile_picked = true;
        app.tmdb_notice_shown = true;
        app.player = Box::new(ScenePlayer::new(job.scene));
        configure_initial(job.scene, &mut app);
        self.app = Some(app);
        self.state = SceneState::default();
        self.scan = Scan::default();
        self.next_events.clear();
        self.phase = Phase::Running;
        self.settled_frames = 0;
        self.fixed_left = 0;
        self.scene_started = Instant::now();
        self.shot_started = None;
    }

    fn finish_job(&mut self, job: &Job, error: Option<String>) {
        match error {
            Some(reason) => {
                println!("FAIL {}-{}: {}", job.scene, job.label, reason);
                self.failures
                    .push(format!("{}-{}: {}", job.scene, job.label, reason));
            }
            None => {
                self.written += 1;
            }
        }
        self.done_count += 1;
        println!("PROGRESS: schermate {}/{}", self.done_count, self.jobs.len());
        let _ = std::io::stdout().flush();
        self.app = None;
        self.state = SceneState::default();
        self.phase = Phase::Running;
        self.settled_frames = 0;
        self.fixed_left = 0;
        self.jump_clock = false;
        self.next_events.clear();
        self.job_idx += 1;
    }

    fn poll_screenshot(&mut self, ctx: &egui::Context) -> bool {
        let job = self.jobs[self.job_idx].clone();
        let shot = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = shot {
            if image.size != [job.width as usize, job.height as usize] {
                let reason = format!(
                    "screenshot {}x{}, wanted {}x{}",
                    image.size[0], image.size[1], job.width, job.height
                );
                self.finish_job(&job, Some(reason));
                return true;
            }
            let png = fixtures::encode_png_rgba(job.width, job.height, image.as_raw());
            let path = self.dir.join(&job.file_name);
            match std::fs::write(&path, &png) {
                Ok(()) => self.finish_job(&job, None),
                Err(e) => {
                    self.finish_job(&job, Some(format!("write {}: {e}", path.display())));
                }
            }
            true
        } else if self
            .shot_started
            .map(|t| t.elapsed() >= SCENE_TIMEOUT)
            .unwrap_or(false)
        {
            self.finish_job(&job, Some("screenshot timeout".to_string()));
            true
        } else {
            false
        }
    }

    fn timeout_reason(&self, job: &Job) -> String {
        match self.app.as_ref() {
            Some(app) => {
                let expected = expected_for(&job.scene, job.width);
                let expected_visible = scan_text_visible(&self.scan, expected);
                let ready = scene_ready(app, &job.scene, &self.state, &self.scan);
                format!(
                    "timeout 20s: stage {} phase {} settled {} ready {} expected '{}' visible {} loading {} images_in_flight {} view {:?} nav {:?}",
                    self.state.stage,
                    self.phase.name(),
                    self.settled_frames,
                    ready,
                    expected,
                    expected_visible,
                    app.is_loading(),
                    app.images.in_flight(),
                    app.view,
                    app.nav,
                )
            }
            None => "timeout before app".to_string(),
        }
    }

    fn finish(&mut self, ctx: &egui::Context) {
        let code = if self.failures.is_empty() && self.written == self.jobs.len() {
            0
        } else {
            1
        };
        *self.outcome.lock().unwrap() = Some(code);
        println!(
            "Screens: {}/{} written, {} failed",
            self.written,
            self.jobs.len(),
            self.failures.len()
        );
        let _ = std::io::stdout().flush();
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        self.finished = true;
    }
}

impl eframe::App for Album {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint();

        // One point is one physical pixel, whatever the display scaling.
        let native = ctx.native_pixels_per_point().unwrap_or(1.0);
        if !self.zoom_initialized {
            self.zoom_initialized = true;
            if native > 0.0 {
                ctx.set_zoom_factor(1.0 / native);
            }
            return;
        }
        if (ctx.pixels_per_point() - 1.0).abs() > 0.01 {
            if let Some(n) = ctx.native_pixels_per_point() {
                if n > 0.0 {
                    ctx.set_zoom_factor(1.0 / n);
                }
            }
            return;
        }

        if self.finished {
            return;
        }
        // eframe takes the screenshot at the end of the frame after the request,
        // so keep drawing the scene until the capture arrives.
        if self.phase == Phase::ShotPending && self.poll_screenshot(ctx) {
            return;
        }
        if self.job_idx >= self.jobs.len() {
            self.finish(ctx);
            return;
        }

        let job = self.jobs[self.job_idx].clone();
        let want = Vec2::new(job.width as f32, job.height as f32);
        let screen = ctx.screen_rect().size();
        let window_ok = (ctx.pixels_per_point() - 1.0).abs() < 0.01
            && (screen.x - want.x).abs() < 0.5
            && (screen.y - want.y).abs() < 0.5;

        if self.app.is_none() {
            if !window_ok {
                if self.resize_cooldown > 0 {
                    self.resize_cooldown -= 1;
                    return;
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(want));
                self.resize_cooldown = 20;
                return;
            }
            if !self.reset_armed {
                self.reset_memory = true;
                self.reset_armed = true;
                return;
            }
            self.reset_armed = false;
            self.start_job(&job);
            if self.app.is_none() {
                return;
            }
        }

        if self.phase != Phase::ShotPending
            && self.scene_started.elapsed() >= SCENE_TIMEOUT
        {
            let reason = self.timeout_reason(&job);
            self.finish_job(&job, Some(reason));
            return;
        }

        let mut app = self.app.take().expect("app started above");
        tick_scene(
            &mut app,
            job.scene,
            ctx,
            &mut self.state,
            &self.scan,
            &mut self.next_events,
        );
        app.apply_theme(ctx);
        if job.scene == "badge" {
            draw_badge_sheet(ctx);
        } else if matches!(job.scene, "etichette" | "etichette-mouse") {
            draw_label_sheet(ctx);
        } else {
            app.draw_frame(ctx);
        }

        self.scan = collect_scan(ctx);
        let scan = &self.scan;

        let expected = expected_for(job.scene, job.width);
        let expected_visible = scan_text_visible(scan, expected);
        let ready = scene_ready(&app, job.scene, &self.state, scan);
        let settled_now = window_ok
            && ready
            && expected_visible
            && (scene_is_loading(job.scene)
                || (!app.is_loading() && app.images.in_flight() == 0));

        if self.phase == Phase::Running {
            if settled_now {
                self.settled_frames += 1;
            } else {
                self.settled_frames = 0;
            }
            if self.settled_frames >= SETTLE_FRAMES {
                self.phase = Phase::Fixed;
                self.fixed_left = FIXED_FRAMES;
                // Land the shot at sin(time) ~= 1 so the spinner shows its full arc:
                // the fixed phase runs FIXED_FRAMES at 60 fps before the capture.
                let base =
                    (1_000_000.0 + self.job_idx as f64 * 100_000.0).max(self.clock);
                let phase = std::f64::consts::FRAC_PI_2 - FIXED_FRAMES as f64 / 60.0;
                let turn = ((base - phase) / std::f64::consts::TAU).ceil();
                self.jump_target = turn * std::f64::consts::TAU + phase;
                self.jump_clock = true;
            }
        } else if self.phase == Phase::Fixed {
            if self.fixed_left > 0 {
                self.fixed_left -= 1;
            }
            if self.fixed_left == 0 && window_ok && expected_visible {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
                self.phase = Phase::ShotPending;
                self.shot_started = Some(Instant::now());
            }
        }
        self.app = Some(app);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        raw.events
            .retain(|e| matches!(e, egui::Event::Screenshot { .. }));
        raw.focused = true;
        if self.reset_memory {
            self.reset_memory = false;
            let options = ctx.memory(|m| m.options.clone());
            ctx.memory_mut(|m| {
                *m = egui::Memory::default();
                m.options = options;
            });
            raw.events.push(egui::Event::PointerGone);
            // egui keeps the font glyph atlas in its Context across jobs, so glyph order
            // would depend on earlier scenes and --only pictures would differ from the album.
            // Altering the definitions forces a fresh font atlas for this scene.
            if self.job_idx > 0 {
                let mut defs = ctx.fonts(|f| f.lock().fonts.definitions().clone());
                defs.families
                    .insert(egui::FontFamily::Name("__album_reset".into()), Vec::new());
                ctx.set_fonts(defs);
            }
        }
        if self.jump_clock {
            self.clock = self.clock.max(self.jump_target);
            self.jump_clock = false;
        } else {
            self.clock += 1.0 / 60.0;
        }
        raw.time = Some(self.clock);
        raw.events.extend(self.next_events.drain(..));
    }
}

pub fn run(dir: String, only: Vec<String>, sizes: Vec<(u32, u32)>) -> i32 {
    let selected: Vec<&SceneDef> = if only.is_empty() {
        SCENES.iter().collect()
    } else {
        let mut picked = Vec::new();
        for name in &only {
            match SCENES.iter().find(|s| s.name == name) {
                Some(def) => picked.push(def),
                None => {
                    eprintln!("Unknown scene: {name}");
                    return 1;
                }
            }
        }
        picked
    };
    let dir_path = PathBuf::from(&dir);
    if let Err(e) = std::fs::create_dir_all(&dir_path) {
        eprintln!("Cannot create {}: {e}", dir_path.display());
        return 1;
    }
    let sizes = if sizes.is_empty() {
        vec![(1240, 760), (900, 560)]
    } else {
        sizes
    };
    let mut jobs = Vec::new();
    for (width, height) in sizes {
        for def in &selected {
            jobs.push(Job {
                scene: def.name,
                width,
                height,
                label: width.to_string(),
                file_name: format!("{}-{}.png", def.name, width),
            });
        }
    }
    let outcome = Arc::new(Mutex::new(None));
    let album = Album {
        dir: dir_path,
        jobs,
        job_idx: 0,
        app: None,
        state: SceneState::default(),
        scan: Scan::default(),
        next_events: Vec::new(),
        reset_memory: false,
        reset_armed: false,
        resize_cooldown: 0,
        zoom_initialized: false,
        clock: 0.0,
        jump_clock: false,
        jump_target: 0.0,
        phase: Phase::Running,
        settled_frames: 0,
        fixed_left: 0,
        scene_started: Instant::now(),
        shot_started: None,
        done_count: 0,
        written: 0,
        failures: Vec::new(),
        finished: false,
        outcome: Arc::clone(&outcome),
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1240.0, 760.0])
            // Without a maximum winit leaves WM_GETMINMAXINFO to DefWindowProc, which clamps
            // a window to the monitor it starts on (1920x1080 here), so 2560x1440 could not
            // be reached; a large maximum overrides that track size.
            .with_max_inner_size([4096.0, 4096.0])
            .with_resizable(false)
            .with_active(false),
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(
        "StreamFast (Screens)",
        options,
        Box::new(move |_cc| Ok(Box::new(album))),
    ) {
        eprintln!("screens window failed: {e}");
        return 1;
    }
    let code = outcome.lock().unwrap().take().unwrap_or(1);
    code
}
