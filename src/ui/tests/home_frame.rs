use std::cmp::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui;
use eframe::egui::{Color32, ColorImage, Pos2, Rect, TextureOptions, Vec2};

use crate::posters::{ImageKey, ImageKind};
use crate::types::{CatalogRef, Manifest};

use super::*;

const WINDOW_W: f32 = 1240.0;
const WINDOW_H: f32 = 760.0;
const POINTER_POS: Pos2 = Pos2::new(620.0, 380.0);
const WARMUP_FRAMES: usize = 60;
const MEASURED_FRAMES: usize = 600;
const CATALOGS: usize = 36;
const TITLES_PER_CATALOG: usize = 20;
const RESUME_ITEMS: usize = 8;
const POSTER_IMAGE_SIZE: [usize; 2] = [8, 12];
const WIDE_IMAGE_SIZE: [usize; 2] = [16, 9];
const SCROLL_STEP: f32 = 15.0;
const MIDDLE_CATALOG: usize = 18;
const SCROLL_FRAMES_LIMIT: usize = 3000;
const SETTLE_FRAMES_LIMIT: usize = 600;
const BANNER_DESCRIPTION: &str = "Un lungo viaggio tra stelle lontane e citta silenziose, dove ogni scelta cambia il destino di chi resta e di chi parte senza voltarsi mai indietro, fino alla fine.";

fn window_size() -> Vec2 {
    Vec2::new(WINDOW_W, WINDOW_H)
}

fn catalog_id(catalog: usize) -> String {
    format!("hf{catalog:02}")
}

fn title_id(catalog: usize, title: usize) -> String {
    format!("hf{catalog:02}_{title:02}")
}

fn resume_id(item: usize) -> String {
    format!("res{item:02}")
}

fn wheel(dy: f32) -> egui::Event {
    egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, dy),
        modifiers: egui::Modifiers::NONE,
    }
}

fn build_app() -> StreamFastApp {
    let log = MockLog::default();
    let status = Arc::new(Mutex::new(PlayerStatus::default()));
    let nf = Arc::new(Mutex::new(None));
    let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
    app.nav = NavFilter::Home;
    app.view = View::Browse;
    app.profile_picked = true;

    let mut catalogs = Vec::with_capacity(CATALOGS);
    for c in 0..CATALOGS {
        let media_type = if c % 2 == 0 { "movie" } else { "series" };
        let cat_id = catalog_id(c);
        let mut items = Vec::with_capacity(TITLES_PER_CATALOG);
        for t in 0..TITLES_PER_CATALOG {
            let id = title_id(c, t);
            let mut item = poster_test_item(
                &id,
                media_type,
                &format!("Titolo {c:02}-{t:02}"),
                &format!("/p/{id}.png"),
            );
            if c == 0 && t == 0 {
                item.backdrop = Some(format!("/bd/{id}.png"));
                item.description = Some(BANNER_DESCRIPTION.to_string());
                item.release_info = Some("2024".to_string());
                item.imdb_rating = Some("8.2".to_string());
            }
            app.items_by_id.insert(id.clone(), item.clone());
            items.push(item);
        }
        app.catalog_rows.insert(cat_id.clone(), items);
        catalogs.push(CatalogRef {
            media_type: media_type.to_string(),
            id: cat_id,
            name: format!("Catalogo {c:02}"),
        });
    }

    for r in 0..RESUME_ITEMS {
        let id = resume_id(r);
        let mut item = poster_test_item(
            &id,
            "movie",
            &format!("Ripresa {r:02}"),
            &format!("/p/{id}.png"),
        );
        item.landscape = vec![format!("/l/{id}.png")];
        item.progress_percent = Some(35.0);
        item.resume_position_secs = Some(1200.0 + r as f64 * 60.0);
        app.items_by_id.insert(id.clone(), item.clone());
        app.resume_items.push(item);
    }

    app.manifest = Some(Manifest {
        id: "m".into(),
        name: "AIO".into(),
        version: "1.0".into(),
        description: None,
        logo: None,
        types: vec!["movie".into(), "series".into()],
        catalogs,
        search_catalogs: Vec::new(),
    });
    app
}

/// Builds a fresh Home app with every picture ready and returns it with its context.
fn scene_app() -> (StreamFastApp, egui::Context) {
    let ctx = egui::Context::default();
    let size = window_size();
    let mut app = build_app();
    let _ = run_frame(&ctx, size, vec![egui::Event::PointerMoved(POINTER_POS)], |ctx| {
        app.draw_frame(ctx)
    });

    for c in 0..CATALOGS {
        for t in 0..TITLES_PER_CATALOG {
            let id = title_id(c, t);
            let tex = ctx.load_texture(
                format!("poster_{id}"),
                ColorImage::new(POSTER_IMAGE_SIZE, Color32::WHITE),
                TextureOptions::LINEAR,
            );
            app.images
                .arrived(ImageKey::new(ImageKind::Poster, id.as_str()), tex);
        }
    }
    for r in 0..RESUME_ITEMS {
        let id = resume_id(r);
        let tex = ctx.load_texture(
            format!("land_{id}"),
            ColorImage::new(WIDE_IMAGE_SIZE, Color32::WHITE),
            TextureOptions::LINEAR,
        );
        app.images
            .arrived(ImageKey::new(ImageKind::Landscape, id.as_str()), tex);
    }
    let banner_id = title_id(0, 0);
    let banner_tex = ctx.load_texture(
        format!("bd_{banner_id}"),
        ColorImage::new(WIDE_IMAGE_SIZE, Color32::WHITE),
        TextureOptions::LINEAR,
    );
    app.images.arrived(
        ImageKey::new(ImageKind::Backdrop, banner_id.as_str()),
        banner_tex,
    );

    let first_id = title_id(0, 0);
    assert!(
        app.images.get(ImageKind::Poster, first_id.as_str()).is_some(),
        "poster of the first catalog missing"
    );
    let last_id = title_id(CATALOGS - 1, 0);
    assert!(
        app.images.get(ImageKind::Poster, last_id.as_str()).is_some(),
        "poster of the last catalog missing"
    );
    (app, ctx)
}

fn walk_text<'a>(
    shape: &'a egui::epaint::Shape,
    clip: Rect,
    out: &mut Vec<(String, Rect, Rect)>,
) {
    match shape {
        egui::epaint::Shape::Vec(v) => {
            for inner in v {
                walk_text(inner, clip, out);
            }
        }
        egui::epaint::Shape::Text(t) => {
            let rect = Rect::from_min_size(t.pos, t.galley.size());
            out.push((t.galley.job.text.clone(), rect, clip));
        }
        _ => {}
    }
}

fn rect_inside(rect: Rect, clip: Rect) -> bool {
    rect.min.x >= clip.min.x - 0.5
        && rect.min.y >= clip.min.y - 0.5
        && rect.max.x <= clip.max.x + 0.5
        && rect.max.y <= clip.max.y + 0.5
}

/// Texts fully inside their clip rectangle in the last frame.
fn painted_texts(out: &egui::FullOutput) -> Vec<String> {
    let mut all = Vec::new();
    for cs in &out.shapes {
        walk_text(&cs.shape, cs.clip_rect, &mut all);
    }
    all.into_iter()
        .filter(|(_, rect, clip)| rect_inside(*rect, *clip))
        .map(|(text, _, _)| text)
        .collect()
}

fn painted_catalog_number(text: &str) -> Option<usize> {
    let rest = text.strip_prefix("Catalogo ")?;
    if rest.len() == 2 && rest.bytes().all(|b| b.is_ascii_digit()) {
        rest.parse().ok()
    } else {
        None
    }
}

fn is_middle_catalog_text(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("Catalogo ") else {
        return false;
    };
    let bytes = rest.as_bytes();
    bytes.len() == 2 && matches!(bytes[0], b'1' | b'2') && bytes[1].is_ascii_digit()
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene {
    Top,
    Middle,
    Scrolling,
}

fn scroll_to_middle(app: &mut StreamFastApp, ctx: &egui::Context) {
    let size = window_size();
    let mut out = None;
    let mut reached = false;
    for _ in 0..SCROLL_FRAMES_LIMIT {
        let frame = run_frame(ctx, size, vec![wheel(-SCROLL_STEP)], |ctx| {
            app.draw_frame(ctx)
        });
        let at_middle = painted_texts(&frame)
            .iter()
            .filter_map(|t| painted_catalog_number(t))
            .any(|n| n >= MIDDLE_CATALOG);
        out = Some(frame);
        if at_middle {
            reached = true;
            break;
        }
    }
    assert!(reached, "home page did not scroll to the middle");
    // Wait until the smoothed scroll has played out before measuring.
    for _ in 0..SETTLE_FRAMES_LIMIT {
        if ctx.input(|i| i.smooth_scroll_delta) == Vec2::ZERO {
            break;
        }
        out = Some(run_frame(ctx, size, vec![], |ctx| app.draw_frame(ctx)));
    }
    let frame = out.expect("a frame at the middle");
    let texts = painted_texts(&frame);
    assert!(
        texts.iter().any(|t| is_middle_catalog_text(t)),
        "no Catalogo 1x or 2x painted at the middle: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t == "Catalogo 00"),
        "Catalogo 00 still painted at the middle: {texts:?}"
    );
}

fn measure_scene(name: &str, scene: Scene) {
    let (mut app, ctx) = scene_app();
    measure_scene_with(name, scene, &mut app, &ctx);
}

fn measure_scene_with(
    name: &str,
    scene: Scene,
    app: &mut StreamFastApp,
    ctx: &egui::Context,
) {
    let size = window_size();
    if scene == Scene::Middle {
        scroll_to_middle(app, ctx);
    }

    let events = || match scene {
        Scene::Scrolling => vec![wheel(-SCROLL_STEP)],
        Scene::Top | Scene::Middle => Vec::new(),
    };
    for _ in 0..WARMUP_FRAMES {
        let _ = run_frame(ctx, size, events(), |ctx| app.draw_frame(ctx));
    }

    let mut draw_ms = Vec::with_capacity(MEASURED_FRAMES);
    let mut tess_ms = Vec::with_capacity(MEASURED_FRAMES);
    let mut last_shapes = 0;
    let mut last_vertices = 0;
    for _ in 0..MEASURED_FRAMES {
        let mut frame_draw_ms = 0.0_f64;
        let out = run_frame(ctx, size, events(), |ctx| {
            let start = Instant::now();
            app.draw_frame(ctx);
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
        "SPEED home_frame {name}: disegno mediana {:.3} ms, 95° percentile {:.3}, massimo {:.3}; triangoli mediana {:.3} ms; forme {}, vertici {}",
        median_f64(&draw_ms),
        percentile_95(&draw_ms),
        draw_max,
        median_f64(&tess_ms),
        last_shapes,
        last_vertices
    );
}

/// Ten days before today, or eleven when that falls on 1 January.
fn ten_days_ago() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut days = (secs / 86_400) as i64 - 10;
    if crate::tmdb_titles::date_from_days(days).ends_with("-01-01") {
        days -= 1;
    }
    crate::tmdb_titles::date_from_days(days)
}

/// By-hand timing of one Home frame with 36 catalogs of 20 titles and 8 resume cards,
/// in three scenes: still at the top, still at the middle, and scrolling; then the middle
/// again with every title recent, labels off and on (no poster is in view at the top).
#[test]
#[ignore = "timing: run by hand, see HOW_WE_WORK.md"]
fn speed_home_frame() {
    measure_scene("ferma in alto", Scene::Top);
    measure_scene("ferma a metà", Scene::Middle);
    measure_scene("scorrendo", Scene::Scrolling);
    let recent = ten_days_ago();
    for (name, enabled) in [
        ("ferma a metà, etichette spente", false),
        ("ferma a metà, etichetta su ogni poster", true),
    ] {
        let (mut app, ctx) = scene_app();
        app.poster_labels_enabled = enabled;
        for items in app.catalog_rows.values_mut() {
            for item in items {
                item.release_date = Some(recent.clone());
            }
        }
        measure_scene_with(name, Scene::Middle, &mut app, &ctx);
        let out = run_frame(&ctx, window_size(), vec![], |ctx| app.draw_frame(ctx));
        let mut texts = Vec::new();
        for cs in &out.shapes {
            walk_text(&cs.shape, cs.clip_rect, &mut texts);
        }
        let labels = texts.iter().filter(|(text, _, _)| text == "Nuova uscita").count();
        println!("SPEED home_frame {name}: {labels} etichette disegnate");
        assert_eq!(labels > 0, enabled, "labels painted: {labels}");
    }
}
