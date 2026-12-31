use std::cmp::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui::{self, Pos2, Vec2};

use crate::types::{AudioCodec, DynamicRange, VideoCodec};
use crate::version_badges::BadgePrefs;

use super::*;

const WINDOW_W: f32 = 1240.0;
const WINDOW_H: f32 = 760.0;
const POINTER_POS: Pos2 = Pos2::new(620.0, 380.0);
const WARMUP_FRAMES: usize = 60;
const MEASURED_FRAMES: usize = 300;
const SCROLL_STEP: f32 = 15.0;

fn window_size() -> Vec2 {
    Vec2::new(WINDOW_W, WINDOW_H)
}

fn wheel(dy: f32) -> egui::Event {
    egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, dy),
        modifiers: egui::Modifiers::NONE,
    }
}

fn median_f64(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 0 {
        (sorted[mid - 1] + sorted[mid]) / 2.0
    } else {
        sorted[mid]
    }
}

fn percentile_95(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    let index = ((sorted.len() as f64) * 0.95).ceil() as usize;
    sorted[index.saturating_sub(1).min(sorted.len() - 1)]
}

fn speed_streams(count: usize) -> Vec<StreamVersion> {
    (1..=count)
        .map(|i| {
            if i % 2 == 0 {
                let title = format!(
                    "Versione {i} Film.2024.ITA.ENG.2160p.WEB-DL.DV.Atmos.TrueHD.7.1.H265.SUB.ITA.ENG.FR.ES.DE.PT.NL.PL\nseconda riga"
                );
                let mut s = sample_stream("Jellyfin", &title);
                s.title = title;
                s.version_id = Some(format!("v{i}"));
                s.release = Some(format!("r{i}"));
                s.has_probed_media_streams = true;
                s.probed_audio_langs = vec!["IT".into(), "EN".into()];
                s.probed_sub_langs = vec![
                    "IT".into(),
                    "EN".into(),
                    "FR".into(),
                    "ES".into(),
                    "DE".into(),
                    "PT".into(),
                    "NL".into(),
                    "PL".into(),
                ];
                s.probed_audio_channels = Some(8);
                s.resolution = Some("2160p".into());
                s.video_codec = Some(VideoCodec::Hevc);
                s.audio_codec = Some(AudioCodec::TrueHd);
                s.dynamic_range = DynamicRange::DolbyVision;
                s.dolby_atmos = true;
                s.size_label = Some("61.2 GB".into());
                s.is_cached = true;
                s
            } else {
                let title = format!(
                    "Versione {i} Film.2024.ITA.ENG.1080p.WEB-DL.DDP5.1.H264.SUB.ITA.ENG\nseconda riga"
                );
                let mut s = sample_stream("Jellyfin", &title);
                s.title = title;
                s.version_id = Some(format!("v{i}"));
                s.release = Some(format!("r{i}"));
                s.has_probed_media_streams = false;
                s.probed_audio_langs = Vec::new();
                s.probed_sub_langs = Vec::new();
                s.probed_audio_channels = None;
                s.resolution = Some("1080p".into());
                s.video_codec = Some(VideoCodec::H264);
                s.audio_codec = Some(AudioCodec::Eac3);
                s.dynamic_range = DynamicRange::Sdr;
                s.dolby_atmos = false;
                s.size_label = Some("8.4 GB".into());
                s.is_cached = false;
                s
            }
        })
        .collect()
}

fn versions_speed_app() -> StreamFastApp {
    let log = MockLog::default();
    let status = Arc::new(Mutex::new(PlayerStatus::default()));
    let nf = Arc::new(Mutex::new(None));
    let mut app = make_test_app(Box::new(MockPlayer::new(log.clone(), status, nf)));
    app.active_profile_id = Some("p1".into());
    app.versions_item_id = Some("m1".into());
    app.versions_modal_title = "Film".into();
    app.versions_modal_year = "2024".into();
    app.streams = speed_streams(100);
    app.show_versions_modal = true;
    app.badge_prefs = BadgePrefs::all();
    app
}

fn measure_scene(name: &str, scrolling: bool) {
    let mut app = versions_speed_app();
    let ctx = egui::Context::default();
    let size = window_size();
    let _ = run_settled_frame(&ctx, size, |ctx| app.render_versions_modal(ctx));
    if scrolling {
        let _ = run_frame(&ctx, size, vec![egui::Event::PointerMoved(POINTER_POS)], |ctx| {
            app.render_versions_modal(ctx)
        });
    }

    let events = || {
        if scrolling {
            vec![wheel(-SCROLL_STEP)]
        } else {
            Vec::new()
        }
    };
    for _ in 0..WARMUP_FRAMES {
        let _ = run_frame(&ctx, size, events(), |ctx| app.render_versions_modal(ctx));
    }

    let mut draw_ms = Vec::with_capacity(MEASURED_FRAMES);
    let mut tess_ms = Vec::with_capacity(MEASURED_FRAMES);
    let mut last_shapes = 0;
    let mut last_vertices = 0;
    for _ in 0..MEASURED_FRAMES {
        let mut frame_draw_ms = 0.0_f64;
        let out = run_frame(&ctx, size, events(), |ctx| {
            let start = Instant::now();
            app.render_versions_modal(ctx);
            frame_draw_ms += start.elapsed().as_secs_f64() * 1000.0;
        });
        let shapes = out.shapes.len();
        let start = Instant::now();
        let meshes = ctx.tessellate(out.shapes, out.pixels_per_point);
        let frame_tess_ms = start.elapsed().as_secs_f64() * 1000.0;
        let vertices: usize = meshes
            .iter()
            .map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(mesh) => mesh.vertices.len(),
                _ => 0,
            })
            .sum();
        draw_ms.push(frame_draw_ms);
        tess_ms.push(frame_tess_ms);
        last_shapes = shapes;
        last_vertices = vertices;
    }

    let draw_max = draw_ms.iter().copied().fold(0.0_f64, f64::max);
    println!(
        "SPEED versions_window {name}: disegno mediana {:.3} ms, 95° percentile {:.3}, massimo {:.3}; triangoli mediana {:.3} ms; forme {}, vertici {}",
        median_f64(&draw_ms),
        percentile_95(&draw_ms),
        draw_max,
        median_f64(&tess_ms),
        last_shapes,
        last_vertices
    );
}

/// By-hand timing of one versions-window frame with 100 versions,
/// in two scenes: still and scrolling.
#[test]
#[ignore = "timing: run by hand, see HOW_WE_WORK.md"]
fn speed_versions_window() {
    measure_scene("ferma", false);
    measure_scene("scorrendo", true);
}
