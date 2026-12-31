use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, TextureOptions, Vec2};

use crate::home_view::continue_texts;
use crate::posters::{ImageKey, ImageKind};
use crate::theme;
use crate::types::{CatalogItem, EpisodeOf};

use super::*;

fn home_ctx() -> egui::Context {
    let ctx = egui::Context::default();
    theme::load_fonts(&ctx);
    ctx
}

fn continue_item(
    id: &str,
    name: &str,
    media_type: &str,
    episode: Option<(Option<u32>, Option<u32>)>,
    resume: Option<f64>,
    percent: Option<f32>,
) -> CatalogItem {
    CatalogItem {
        id: id.into(),
        media_type: media_type.into(),
        name: name.into(),
        episode_of: episode.map(|(season, number)| EpisodeOf {
            series_id: "s".into(),
            season,
            number,
        }),
        resume_position_secs: resume,
        progress_percent: percent,
        ..Default::default()
    }
}

fn app_with_resume(items: Vec<CatalogItem>) -> StreamFastApp {
    let mut app = make_home_app(vec![], vec![]);
    app.manifest = None;
    app.resume_items = items.clone();
    for item in items {
        app.items_by_id.insert(item.id.clone(), item);
    }
    app
}

fn preload_landscape(app: &mut StreamFastApp, ctx: &egui::Context, id: &str) -> egui::TextureId {
    let key = ImageKey::new(ImageKind::Landscape, id);
    let tex = ctx.load_texture(
        key.texture_name(),
        ColorImage::new([560, 315], Color32::from_rgb(40, 80, 120)),
        TextureOptions::LINEAR,
    );
    let id_tex = tex.id();
    app.images.arrived(key, tex);
    id_tex
}

#[derive(Clone, Debug)]
struct TextShape {
    text: String,
    rect: Rect,
    size: f32,
    rows: usize,
}

fn text_shapes(out: &egui::FullOutput) -> Vec<TextShape> {
    fn walk(shape: &egui::epaint::Shape, out: &mut Vec<TextShape>) {
        match shape {
            egui::epaint::Shape::Text(t) => {
                let size = t
                    .galley
                    .job
                    .sections
                    .first()
                    .map(|s| s.format.font_id.size)
                    .unwrap_or(0.0);
                out.push(TextShape {
                    text: t.galley.job.text.clone(),
                    rect: Rect::from_min_size(t.pos, t.galley.size()),
                    size,
                    rows: t.galley.rows.len(),
                });
            }
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, out);
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, &mut found);
    }
    found
}

#[derive(Clone, Copy, Debug)]
struct PicShape {
    id: egui::TextureId,
    rect: Rect,
    rounding: egui::Rounding,
}

fn picture_shapes(out: &egui::FullOutput) -> Vec<PicShape> {
    fn walk(shape: &egui::epaint::Shape, out: &mut Vec<PicShape>) {
        match shape {
            egui::epaint::Shape::Rect(r)
                if r.fill_texture_id != egui::TextureId::default() =>
            {
                out.push(PicShape {
                    id: r.fill_texture_id,
                    rect: r.rect,
                    rounding: r.rounding,
                });
            }
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, out);
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, &mut found);
    }
    found
}

fn inside(inner: Rect, outer: Rect) -> bool {
    inner.min.x >= outer.min.x - 0.5
        && inner.min.y >= outer.min.y - 0.5
        && inner.max.x <= outer.max.x + 0.5
        && inner.max.y <= outer.max.y + 0.5
}

fn picture_height() -> f32 {
    theme::LANDSCAPE_W * 9.0 / 16.0
}

fn picture_rect_from_title(title: &TextShape) -> Rect {
    Rect::from_min_size(
        Pos2::new(
            title.rect.left(),
            title.rect.top() - theme::CARD_TEXT_GAP - picture_height(),
        ),
        Vec2::new(theme::LANDSCAPE_W, picture_height()),
    )
}

fn card_rect_from_title(ctx: &egui::Context, title: &TextShape) -> Rect {
    let title_font = egui::FontId::new(theme::FONT_CARD_TITLE, theme::semi_family(ctx));
    let sub_font = egui::FontId::proportional(theme::FONT_META);
    let (title_h, sub_h) =
        ctx.fonts(|f| (f.row_height(&title_font), f.row_height(&sub_font)));
    let height = picture_height() + theme::CARD_TEXT_GAP + title_h + theme::CARD_LINE_GAP + sub_h;
    Rect::from_min_size(
        Pos2::new(
            title.rect.left(),
            title.rect.top() - theme::CARD_TEXT_GAP - picture_height(),
        ),
        Vec2::new(theme::LANDSCAPE_W, height),
    )
}

fn gold_text<'a>(shapes: &'a [TextShape], wanted: &str) -> Vec<&'a TextShape> {
    shapes.iter().filter(|t| t.text == wanted).collect()
}

fn header_text(shapes: &[TextShape]) -> TextShape {
    shapes
        .iter()
        .find(|t| t.text == "Continua a guardare")
        .cloned()
        .expect("row header not painted")
}

fn arrow_positions(out: &egui::FullOutput, size: Vec2) -> (Pos2, Pos2) {
    let shapes = text_shapes(out);
    let header = header_text(&shapes);
    let pad = theme::page_padding(size.x);
    let cy = header.rect.center().y;
    let back = Pos2::new(
        size.x - pad - 2.0 * theme::MIN_HIT - theme::ROW_ARROW_GAP + theme::MIN_HIT * 0.5,
        cy,
    );
    let forward = Pos2::new(size.x - pad - theme::MIN_HIT * 0.5, cy);
    (back, forward)
}

fn arrow_painted(out: &egui::FullOutput, pos: Pos2) -> bool {
    let area = Rect::from_center_size(pos, Vec2::splat(theme::MIN_HIT));
    fn walk(shape: &egui::epaint::Shape, area: Rect) -> bool {
        match shape {
            egui::epaint::Shape::Text(_) => false,
            egui::epaint::Shape::Vec(v) => v.iter().any(|inner| walk(inner, area)),
            other => {
                let bounds = other.visual_bounding_rect();
                bounds.is_positive() && inside(bounds, area)
            }
        }
    }
    out.shapes.iter().any(|cs| walk(&cs.shape, area))
}

fn warm_and_draw(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
) -> egui::FullOutput {
    let _ = run_frame(ctx, size, vec![], |ctx| app.draw_frame(ctx));
    run_frame(ctx, size, vec![], |ctx| app.draw_frame(ctx))
}

fn settle_frames(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    frames: usize,
) -> egui::FullOutput {
    let mut out = run_frame(ctx, size, vec![], |ctx| app.draw_frame(ctx));
    for _ in 1..frames {
        out = run_frame(ctx, size, vec![], |ctx| app.draw_frame(ctx));
    }
    out
}

fn press_release_at(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    pos: Pos2,
    button: egui::PointerButton,
) {
    for pressed in [true, false] {
        let _ = run_frame(
            ctx,
            size,
            vec![egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.draw_frame(ctx),
        );
    }
}

fn click_at(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    pos: Pos2,
    button: egui::PointerButton,
) {
    let _ = run_frame(
        ctx,
        size,
        vec![egui::Event::PointerMoved(pos)],
        |ctx| app.draw_frame(ctx),
    );
    press_release_at(app, ctx, size, pos, button);
}

fn card_item(id: &str, index: usize) -> CatalogItem {
    let mut item = continue_item(
        id,
        &format!("Card {index:02}"),
        "movie",
        None,
        None,
        None,
    );
    item.landscape = vec![format!("/l/{id}.png")];
    item
}

fn wanted_landscape_ids(app: &StreamFastApp) -> Vec<String> {
    app.images
        .wanted()
        .iter()
        .filter(|job| job.key.kind == ImageKind::Landscape)
        .map(|job| job.key.id.clone())
        .collect()
}

#[test]
fn test_continue_texts_title_episode_and_minutes() {
    // Episode with season and number: exact suffix removed.
    let item = continue_item(
        "e1",
        "Serie · S1E4",
        "series",
        Some((Some(1), Some(4))),
        None,
        None,
    );
    assert_eq!(
        continue_texts(&item),
        ("Serie".to_string(), "S1 E4".to_string())
    );

    // Suffix absent: whole name kept.
    let item = continue_item(
        "e2",
        "Altra Cosa",
        "series",
        Some((Some(1), Some(4))),
        None,
        None,
    );
    assert_eq!(
        continue_texts(&item),
        ("Altra Cosa".to_string(), "S1 E4".to_string())
    );

    // Empty title after removing the suffix: whole name.
    let item = continue_item(
        "e3",
        " · S2E3",
        "series",
        Some((Some(2), Some(3))),
        None,
        None,
    );
    assert_eq!(
        continue_texts(&item),
        (" · S2E3".to_string(), "S2 E3".to_string())
    );

    // Only number.
    let item = continue_item(
        "e4",
        "Serie · E4",
        "series",
        Some((None, Some(4))),
        None,
        None,
    );
    assert_eq!(
        continue_texts(&item),
        ("Serie".to_string(), "E4".to_string())
    );
    let item = continue_item(
        "e5",
        "Nessuna Coda",
        "series",
        Some((None, Some(4))),
        None,
        None,
    );
    assert_eq!(
        continue_texts(&item),
        ("Nessuna Coda".to_string(), "E4".to_string())
    );

    // No number: split at the last " · ".
    let item = continue_item(
        "e6",
        "Serie · nome episodio",
        "series",
        Some((Some(1), None)),
        None,
        None,
    );
    assert_eq!(
        continue_texts(&item),
        ("Serie".to_string(), "nome episodio".to_string())
    );
    let item = continue_item(
        "e7",
        "A · B · C",
        "series",
        Some((None, None)),
        None,
        None,
    );
    assert_eq!(
        continue_texts(&item),
        ("A · B".to_string(), "C".to_string())
    );
    let item = continue_item(
        "e8",
        "Solo Nome",
        "series",
        Some((None, None)),
        None,
        None,
    );
    assert_eq!(
        continue_texts(&item),
        ("Solo Nome".to_string(), "Serie".to_string())
    );
    let item = continue_item(
        "e9",
        " · Episodio",
        "series",
        Some((None, None)),
        None,
        None,
    );
    assert_eq!(
        continue_texts(&item),
        (" · Episodio".to_string(), "Episodio".to_string())
    );

    // Not an episode.
    let item = continue_item("m1", "Un Film", "movie", None, None, None);
    assert_eq!(
        continue_texts(&item),
        ("Un Film".to_string(), "Film".to_string())
    );
    let item = continue_item("s1", "Una Serie", "series", None, None, None);
    assert_eq!(
        continue_texts(&item),
        ("Una Serie".to_string(), "Serie".to_string())
    );

    // Minutes left wording.
    for (position, percent, expected) in [
        (60.0, 50.0, "Film   1 min rimasto"),
        (1320.0, 50.0, "Film   22 min rimasti"),
        (3720.0, 50.0, "Film   1 h 02 min rimasti"),
        (7200.0, 50.0, "Film   2 h rimasti"),
        (3600.0, 50.0, "Film   1 h rimasta"),
        (1.0, 99.0, "Film   1 min rimasto"),
        (86400.0, 50.0, "Film   24 h rimasti"),
        (90000.0, 50.0, "Film"),
    ] {
        let item = continue_item(
            "m",
            "Film",
            "movie",
            None,
            Some(position),
            Some(percent),
        );
        assert_eq!(
            continue_texts(&item).1,
            expected,
            "position {position} percent {percent}"
        );
    }

    // Missing or unusable values: no minutes.
    let cases = [
        continue_item("m", "Film", "movie", None, None, Some(50.0)),
        continue_item("m", "Film", "movie", None, Some(600.0), None),
        continue_item("m", "Film", "movie", None, Some(600.0), Some(0.0)),
        continue_item("m", "Film", "movie", None, Some(600.0), Some(100.0)),
        continue_item("m", "Film", "movie", None, Some(600.0), Some(f32::NAN)),
        continue_item("m", "Film", "movie", None, Some(0.0), Some(50.0)),
        continue_item("m", "Film", "movie", None, Some(f64::NAN), Some(50.0)),
        continue_item("m", "Film", "movie", None, Some(600.0), Some(f32::INFINITY)),
        continue_item("m", "Film", "movie", None, Some(f64::INFINITY), Some(50.0)),
        continue_item("m", "Film", "movie", None, Some(86401.0), Some(50.0)),
    ];
    for item in cases {
        assert_eq!(
            continue_texts(&item),
            ("Film".to_string(), "Film".to_string()),
            "position {:?} percent {:?}",
            item.resume_position_secs,
            item.progress_percent
        );
    }
}

#[test]
fn test_painted_continue_card_shows_split_title_and_starts_from_resume_point() {
    let size = Vec2::new(1240.0, 760.0);
    let ctx = home_ctx();
    let joined = "Serie · S1E4";
    let item = continue_item(
        "ep_row",
        joined,
        "series",
        Some((Some(1), Some(4))),
        Some(1980.0),
        Some(60.0),
    );
    let mut app = app_with_resume(vec![item]);
    app.auto_play_first_stream = true;
    app.resume_positions.insert("ep_row".into(), 1980.0);
    app.streams_cache.insert("ep_row".into(), make_versions(3));
    let out = warm_and_draw(&mut app, &ctx, size);
    let shapes = text_shapes(&out);
    let titles = gold_text(&shapes, "Serie");
    assert_eq!(titles.len(), 1, "title painted {} times", titles.len());
    let subtitles = gold_text(&shapes, "S1 E4   22 min rimasti");
    assert_eq!(
        subtitles.len(),
        1,
        "subtitle painted {} times",
        subtitles.len()
    );
    assert!(
        !shapes.iter().any(|t| t.text == joined),
        "joined name painted on the card: {:?}",
        shapes.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
    );
    assert!((titles[0].size - theme::FONT_CARD_TITLE).abs() < 0.1);
    assert_eq!(titles[0].rows, 1);
    assert!(
        (subtitles[0].rect.top() - titles[0].rect.bottom()).abs() < 20.0,
        "subtitle not under the title: {:?} vs {:?}",
        subtitles[0].rect,
        titles[0].rect
    );

    click_text(&ctx, size, "Serie", |ctx| app.draw_frame(ctx));
    assert_eq!(app.view, View::Player, "click did not start the video");
    assert_eq!(
        app.pending_start_secs,
        Some(1980.0),
        "video did not start from the resume point"
    );
    assert!(is_opened_for(&app, "ep_row"));
    let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    let shapes = text_shapes(&out);
    assert!(
        shapes.iter().any(|t| t.text == joined),
        "start screen does not show the whole joined name: {:?}",
        shapes.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
    );
}

#[test]
fn test_continue_card_picture_bar_and_missing_progress() {
    for size in [Vec2::new(1240.0, 760.0), Vec2::new(900.0, 560.0)] {
        // Picture rounded and inside the card; bar inside the picture.
        let ctx = home_ctx();
        let item = continue_item(
            "pic1",
            "Film Foto",
            "movie",
            None,
            Some(600.0),
            Some(40.0),
        );
        let mut with_landscape = item.clone();
        with_landscape.landscape = vec!["/l/pic1.png".into()];
        let mut app = app_with_resume(vec![with_landscape]);
        let tex_id = preload_landscape(&mut app, &ctx, "pic1");
        let out = warm_and_draw(&mut app, &ctx, size);
        let shapes = text_shapes(&out);
        let titles = gold_text(&shapes, "Film Foto");
        assert_eq!(titles.len(), 1, "title missing");
        let title = titles[0];
        assert!((title.size - theme::FONT_CARD_TITLE).abs() < 0.1);
        let p_rect = picture_rect_from_title(title);
        assert!(
            (title.rect.top() - (p_rect.bottom() + theme::CARD_TEXT_GAP)).abs() < 0.5,
            "title is not 9 below the picture: {:?} vs {:?}",
            title.rect,
            p_rect
        );
        let card = card_rect_from_title(&ctx, title);
        let pics = picture_shapes(&out);
        let pic = pics
            .iter()
            .find(|p| p.id == tex_id)
            .unwrap_or_else(|| panic!("picture not painted: {pics:?}"));
        assert!(
            (pic.rect.width() - theme::LANDSCAPE_W).abs() < 0.5
                && (pic.rect.height() - picture_height()).abs() < 0.5,
            "picture size {:?}",
            pic.rect
        );
        assert!(
            inside(pic.rect, card),
            "picture {:?} outside card {card:?}",
            pic.rect
        );
        assert_eq!(
            pic.rounding,
            egui::Rounding::same(theme::RADIUS_CARD),
            "picture radius"
        );
        let clipped = collect_clipped_rects(&out);
        let track: Vec<_> = clipped
            .iter()
            .filter(|(clip, r)| {
                r.fill == theme::BAR_TRACK
                    && (clip.height() - theme::PROGRESS_HEIGHT).abs() < 0.01
            })
            .collect();
        assert_eq!(track.len(), 1, "progress track: {track:?}");
        assert!(inside(track[0].0, p_rect), "track outside picture");
        assert!((track[0].0.width() - theme::LANDSCAPE_W).abs() < 0.5);
        let fill: Vec<_> = clipped
            .iter()
            .filter(|(clip, r)| {
                r.fill == theme::ACCENT
                    && (clip.height() - theme::PROGRESS_HEIGHT).abs() < 0.01
            })
            .collect();
        assert_eq!(fill.len(), 1, "progress fill: {fill:?}");
        let clip = fill[0].0;
        assert!(inside(clip, p_rect), "fill outside picture: {clip:?}");
        assert!(
            (clip.width() - theme::LANDSCAPE_W * 0.4).abs() < 0.5,
            "fill width {}",
            clip.width()
        );
        assert!((clip.left() - p_rect.left()).abs() < 0.5);
        assert!((clip.bottom() - p_rect.bottom()).abs() < 0.5);
        assert!(inside(fill[0].1.rect, card), "fill rect outside card");

        // No progress: no bar at all.
        for percent in [None, Some(f32::NAN)] {
            let ctx = home_ctx();
            let mut item = continue_item("nobar", "Senza Barra", "movie", None, Some(600.0), percent);
            item.landscape = vec!["/l/nobar.png".into()];
            let mut app = app_with_resume(vec![item]);
            let tex_id = preload_landscape(&mut app, &ctx, "nobar");
            let out = warm_and_draw(&mut app, &ctx, size);
            let pics = picture_shapes(&out);
            assert!(pics.iter().any(|p| p.id == tex_id), "picture missing");
            let clipped = collect_clipped_rects(&out);
            let bars: Vec<_> = clipped
                .iter()
                .filter(|(clip, r)| {
                    (r.fill == theme::BAR_TRACK || r.fill == theme::ACCENT)
                        && (clip.height() - theme::PROGRESS_HEIGHT).abs() < 0.01
                })
                .collect();
            assert!(
                bars.is_empty(),
                "bar painted without progress at {size:?}: {bars:?}"
            );
        }
    }
}

#[test]
fn test_continue_row_arrows_none_move_add_and_reach_end() {
    for size in [Vec2::new(1240.0, 760.0), Vec2::new(900.0, 560.0)] {
        // All cards fit: no arrows.
        {
            let ctx = home_ctx();
            let items: Vec<CatalogItem> = (0..2).map(|i| card_item(&format!("fit{i}"), i)).collect();
            let mut app = app_with_resume(items);
            let out = warm_and_draw(&mut app, &ctx, size);
            let (back, forward) = arrow_positions(&out, size);
            assert!(!arrow_painted(&out, back), "back arrow when all fit at {size:?}");
            assert!(!arrow_painted(&out, forward), "forward arrow when all fit at {size:?}");
        }

        // Right arrow moves by 0.8 of the view width and settles.
        {
            let ctx = home_ctx();
            let items: Vec<CatalogItem> = (0..12)
                .map(|i| card_item(&format!("step{i}"), i))
                .collect();
            let mut app = app_with_resume(items);
            let out = warm_and_draw(&mut app, &ctx, size);
            let (back, forward) = arrow_positions(&out, size);
            assert!(arrow_painted(&out, forward), "forward arrow missing before start");
            assert!(!arrow_painted(&out, back), "back arrow at start");
            let before = wanted_landscape_ids(&app);
            let prefetched_id = "step4";
            assert!(
                before.iter().any(|id| id == prefetched_id),
                "card about to come into view was not asked before: {before:?}"
            );
            click_at(&mut app, &ctx, size, forward, egui::PointerButton::Primary);
            let out = settle_frames(&mut app, &ctx, size, 10);
            let offset = app.row_scroll_offsets.get("resume_row").copied().unwrap_or(0.0);
            let expected = 0.8 * size.x;
            assert!(
                (offset - expected).abs() < 0.6,
                "one step offset {offset} expected {expected}"
            );
            let shapes = text_shapes(&out);
            assert_eq!(
                gold_text(&shapes, "Card 04").len(),
                1,
                "prefetched card not painted after the step"
            );
            let after = wanted_landscape_ids(&app);
            assert!(
                after.iter().any(|id| id == prefetched_id),
                "prefetched card not wanted after the step: {after:?}"
            );

            // Two quick clicks add up: second click starts from the running target.
            let ctx = home_ctx();
            let items: Vec<CatalogItem> = (0..12)
                .map(|i| card_item(&format!("quick{i}"), i))
                .collect();
            let mut app = app_with_resume(items);
            let out = warm_and_draw(&mut app, &ctx, size);
            let (_, forward) = arrow_positions(&out, size);
            click_at(&mut app, &ctx, size, forward, egui::PointerButton::Primary);
            let _ = settle_frames(&mut app, &ctx, size, 2);
            let midway = app.row_scroll_offsets.get("resume_row").copied().unwrap_or(0.0);
            assert!(
                midway > 0.0 && midway < 0.8 * size.x,
                "animation was not running before the second click: {midway}"
            );
            press_release_at(
                &mut app,
                &ctx,
                size,
                forward,
                egui::PointerButton::Primary,
            );
            let _ = settle_frames(&mut app, &ctx, size, 12);
            let offset = app.row_scroll_offsets.get("resume_row").copied().unwrap_or(0.0);
            let expected = 1.6 * size.x;
            assert!(
                (offset - expected).abs() < 0.6,
                "two quick steps offset {offset} expected {expected}"
            );
        }

        // At the end the right arrow is gone and the left one is there.
        {
            let ctx = home_ctx();
            let items: Vec<CatalogItem> = (0..4).map(|i| card_item(&format!("end{i}"), i)).collect();
            let mut app = app_with_resume(items);
            let out = warm_and_draw(&mut app, &ctx, size);
            let (_, forward) = arrow_positions(&out, size);
            click_at(&mut app, &ctx, size, forward, egui::PointerButton::Primary);
            let _ = settle_frames(&mut app, &ctx, size, 12);
            let out = run_frame(
                &ctx,
                size,
                vec![egui::Event::PointerGone],
                |ctx| app.draw_frame(ctx),
            );
            let (back, forward) = arrow_positions(&out, size);
            assert!(
                !arrow_painted(&out, forward),
                "forward arrow still painted at the end at {size:?}"
            );
            assert!(
                arrow_painted(&out, back),
                "back arrow missing at the end at {size:?}"
            );
            let offset = app.row_scroll_offsets.get("resume_row").copied().unwrap_or(0.0);
            let content_w = 2.0 * theme::page_padding(size.x)
                + 4.0 * theme::LANDSCAPE_W
                + 3.0 * theme::CW_GAP;
            let max_offset = (content_w - size.x).max(0.0);
            assert!(
                (offset - max_offset).abs() < 0.6,
                "did not reach the end: offset {offset}, max {max_offset}"
            );
        }
    }
}

const MENU_ENTRIES: [&str; 8] = [
    "Aggiungi ai preferiti",
    "Mi piace",
    "Non mi piace",
    "Segna come visto",
    "Segna come non visto",
    "Rimuovi da Continua a guardare",
    "Rimuovi dai preferiti",
    "Rimuovi voto",
];

fn open_context_menu(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    pos: Pos2,
) -> egui::FullOutput {
    let _ = run_frame(
        ctx,
        size,
        vec![egui::Event::PointerMoved(pos)],
        |ctx| app.draw_frame(ctx),
    );
    press_release_at(app, ctx, size, pos, egui::PointerButton::Secondary);
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut out = loop {
        let out = run_frame(ctx, size, vec![], |ctx| app.draw_frame(ctx));
        if text_shapes(&out)
            .iter()
            .any(|t| t.text == "Aggiungi ai preferiti")
        {
            break out;
        }
        assert!(
            Instant::now() < deadline,
            "context menu missing: {:?}",
            text_shapes(&out).iter().map(|t| t.text.clone()).collect::<Vec<_>>()
        );
        thread::sleep(Duration::from_millis(10));
    };
    for _ in 0..2 {
        out = run_frame(ctx, size, vec![], |ctx| app.draw_frame(ctx));
    }
    out
}

fn inset_stroke_on(out: &egui::FullOutput, card: Rect) -> bool {
    collect_clipped_rects(out).iter().any(|(_, r)| {
        r.stroke.width == 2.0
            && r.stroke.color == theme::TEXT_PRIMARY
            && (r.rect.min - (card.min + Vec2::splat(1.0))).length() <= 0.6
            && (r.rect.max - (card.max - Vec2::splat(1.0))).length() <= 0.6
    })
}

fn poster_card_rect(out: &egui::FullOutput) -> Rect {
    collect_output(out)
        .0
        .iter()
        .filter(|r| {
            r.fill == theme::SURFACE
                && r.rect.height() >= 120.0
                && r.rect.width() >= 80.0
                && (r.rect.width() / r.rect.height() - 2.0 / 3.0).abs() < 0.05
        })
        .map(|r| r.rect)
        .next()
        .expect("missing poster card not painted")
}

#[test]
fn test_card_highlight_stays_while_context_menu_is_open() {
    let size = Vec2::new(1240.0, 760.0);
    for case in ["poster_picture", "poster_missing", "continue"] {
        let ctx = home_ctx();
        let (mut app, stroke_rect) = match case {
            "continue" => {
                let (mut app, _rx) = make_action_app(200);
                app.item_marks.insert(
                    (app.active_profile_id.clone(), "r1".into()),
                    ItemMarks {
                        favorite: true,
                        voted: true,
                    },
                );
                let out = warm_and_draw(&mut app, &ctx, size);
                let shapes = text_shapes(&out);
                let title = gold_text(&shapes, "Film Uno")
                    .into_iter()
                    .next()
                    .expect("continue card title not painted")
                    .clone();
                let rect = picture_rect_from_title(&title);
                (app, rect)
            }
            _ => {
                let with_picture = case == "poster_picture";
                let mut app = make_home_app(vec![], vec![]);
                app.nav = NavFilter::Movies;
                let mut item = make_resume_card_item("hl0", "movie", "Film Evidenziato");
                item.poster = Some("/p/hl0.png".into());
                item.progress_percent = Some(40.0);
                app.page_titles.add(&[item.clone()]);
                app.items_by_id.insert(item.id.clone(), item);
                let tex_id = if with_picture {
                    let key = ImageKey::new(ImageKind::Poster, "hl0");
                    let tex = ctx.load_texture(
                        key.texture_name(),
                        ColorImage::new([300, 450], Color32::from_rgb(20, 70, 110)),
                        TextureOptions::LINEAR,
                    );
                    let id = tex.id();
                    app.images.arrived(key, tex);
                    Some(id)
                } else {
                    None
                };
                let out = settle_frames(&mut app, &ctx, size, 2);
                let rect = match tex_id {
                    Some(id) => picture_shapes(&out)
                        .iter()
                        .find(|p| p.id == id)
                        .map(|p| p.rect)
                        .expect("poster picture not painted"),
                    None => poster_card_rect(&out),
                };
                (app, rect)
            }
        };
        let pos = stroke_rect.center();
        let menu_out = open_context_menu(&mut app, &ctx, size, pos);
        let entry = text_shapes(&menu_out)
            .iter()
            .find(|t| t.text == "Aggiungi ai preferiti")
            .expect("menu entry not painted")
            .rect
            .center();
        let _ = run_frame(
            &ctx,
            size,
            vec![egui::Event::PointerMoved(entry)],
            |ctx| app.draw_frame(ctx),
        );
        let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        assert!(
            text_shapes(&out)
                .iter()
                .any(|t| t.text == "Aggiungi ai preferiti"),
            "{case}: menu closed while moving onto an entry"
        );
        assert!(
            inset_stroke_on(&out, stroke_rect),
            "{case}: card highlight gone while its menu is open"
        );
        let away = Pos2::new(size.x - 4.0, size.y - 4.0);
        let _ = run_frame(
            &ctx,
            size,
            vec![egui::Event::PointerMoved(away)],
            |ctx| app.draw_frame(ctx),
        );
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
            |ctx| app.draw_frame(ctx),
        );
        let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        assert!(
            !text_shapes(&out)
                .iter()
                .any(|t| t.text == "Aggiungi ai preferiti"),
            "{case}: menu still open after Escape"
        );
        assert!(
            !inset_stroke_on(&out, stroke_rect),
            "{case}: card still highlighted after the menu closed"
        );
    }
}

#[test]
fn test_continue_row_removes_card_without_progress() {
    let size = Vec2::new(1240.0, 760.0);
    let ctx = home_ctx();
    let (mut app, _rx) = make_action_app(200);
    app.item_marks.insert(
        (app.active_profile_id.clone(), "r1".into()),
        ItemMarks {
            favorite: true,
            voted: true,
        },
    );
    for item in app.resume_items.iter_mut() {
        item.progress_percent = None;
        app.items_by_id.insert(item.id.clone(), item.clone());
    }
    let out = warm_and_draw(&mut app, &ctx, size);
    let shapes = text_shapes(&out);
    let title = gold_text(&shapes, "Film Uno")
        .into_iter()
        .next()
        .expect("resume card title not painted")
        .rect;
    let menu_out = open_context_menu(&mut app, &ctx, size, title.center());
    assert!(
        text_shapes(&menu_out)
            .iter()
            .any(|t| t.text == "Rimuovi da Continua a guardare"),
        "continue card without progress has no remove entry"
    );
    click_text(&ctx, size, "Rimuovi da Continua a guardare", |ctx| {
        app.draw_frame(ctx)
    });
    wait_action(&mut app, &ctx);
    let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    let shapes = text_shapes(&out);
    assert!(
        gold_text(&shapes, "Film Uno").is_empty(),
        "removed card still painted: {:?}",
        shapes.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
    );
    let ids: Vec<&str> = app.resume_items.iter().map(|it| it.id.as_str()).collect();
    assert_eq!(ids, vec!["r2", "r3"]);
}

fn menu_entries(out: &egui::FullOutput) -> Vec<(String, Rect)> {
    let shapes = text_shapes(out);
    let mut entries: Vec<(String, Rect)> = MENU_ENTRIES
        .iter()
        .filter_map(|label| {
            shapes
                .iter()
                .find(|t| t.text == *label)
                .map(|t| (label.to_string(), t.rect))
        })
        .collect();
    entries.sort_by(|a, b| a.1.top().partial_cmp(&b.1.top()).unwrap_or(std::cmp::Ordering::Equal));
    entries
}

#[test]
fn test_continue_card_menu_matches_poster_menu_and_removes_card() {
    let size = Vec2::new(1240.0, 760.0);
    let ctx = home_ctx();

    // Poster card menu on a search result.
    let mut poster_app = make_home_app(vec![], vec![]);
    poster_app.manifest = None;
    poster_app.search_submitted = "x".into();
    let mut poster = continue_item("p_card", "Film Poster", "movie", None, None, Some(40.0));
    poster.progress_percent = Some(40.0);
    poster_app.item_marks.insert(
        (poster_app.active_profile_id.clone(), "p_card".into()),
        ItemMarks {
            favorite: true,
            voted: true,
        },
    );
    poster_app.resume_items = vec![poster.clone()];
    poster_app.search_results = vec![poster];
    let out = warm_and_draw(&mut poster_app, &ctx, size);
    let (rects, _) = collect_output(&out);
    let poster_rect = rects
        .iter()
        .filter(|r| {
            r.fill == theme::SURFACE && r.rect.width() > 100.0 && r.rect.height() > 100.0
        })
        .map(|r| r.rect)
        .next()
        .expect("poster card not painted");
    let poster_menu_out =
        open_context_menu(&mut poster_app, &ctx, size, poster_rect.center());

    // Continue card menu and removal.
    let ctx = home_ctx();
    let (mut app, _rx) = make_action_app(200);
    app.item_marks.insert(
        (app.active_profile_id.clone(), "r1".into()),
        ItemMarks {
            favorite: true,
            voted: true,
        },
    );
    let out = warm_and_draw(&mut app, &ctx, size);
    let shapes = text_shapes(&out);
    let title = gold_text(&shapes, "Film Uno")
        .into_iter()
        .next()
        .expect("resume card title not painted")
        .rect;
    let resume_menu_out = open_context_menu(&mut app, &ctx, size, title.center());

    let poster_entries = menu_entries(&poster_menu_out);
    let resume_entries = menu_entries(&resume_menu_out);
    let poster_order: Vec<&str> = poster_entries.iter().map(|(l, _)| l.as_str()).collect();
    let resume_order: Vec<&str> = resume_entries.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(poster_order, MENU_ENTRIES.to_vec(), "poster menu entries/order");
    assert_eq!(resume_order, MENU_ENTRIES.to_vec(), "resume menu entries/order");
    assert_eq!(poster_order, resume_order);
    let poster_gaps: Vec<f32> = poster_entries
        .windows(2)
        .map(|w| w[1].1.top() - w[0].1.top())
        .collect();
    let resume_gaps: Vec<f32> = resume_entries
        .windows(2)
        .map(|w| w[1].1.top() - w[0].1.top())
        .collect();
    assert_eq!(poster_gaps.len(), 7);
    for (i, (p, r)) in poster_gaps.iter().zip(resume_gaps.iter()).enumerate() {
        assert!(
            (p - r).abs() < 0.5,
            "menu entry spacing differs at {i}: poster {p} resume {r}"
        );
    }

    click_text(&ctx, size, "Rimuovi da Continua a guardare", |ctx| {
        app.draw_frame(ctx)
    });
    wait_action(&mut app, &ctx);
    let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    let shapes = text_shapes(&out);
    assert!(
        gold_text(&shapes, "Film Uno").is_empty(),
        "removed card still painted: {:?}",
        shapes.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
    );
    let ids: Vec<&str> = app.resume_items.iter().map(|it| it.id.as_str()).collect();
    assert_eq!(ids, vec!["r2", "r3"]);
}

#[test]
fn test_home_gaps_banner_header_cards_and_left_edges() {
    for size in [Vec2::new(1240.0, 760.0), Vec2::new(900.0, 560.0)] {
        let ctx = home_ctx();
        let banner_item = CatalogItem {
            id: "banner".into(),
            media_type: "movie".into(),
            name: "Titolo Banner".into(),
            description: Some("Descrizione banner.".into()),
            ..Default::default()
        };
        let resume = continue_item("riga", "Film Continua", "movie", None, None, None);
        let mut app = make_home_app(
            vec![("c0", "Film")],
            vec![("c0", vec![banner_item])],
        );
        app.resume_items = vec![resume.clone()];
        app.items_by_id.insert(resume.id.clone(), resume);
        let out = warm_and_draw(&mut app, &ctx, size);
        let hero_h = theme::hero_height(size.y);
        let (rects, _) = collect_output(&out);
        let banner = rects
            .iter()
            .filter(|r| {
                r.fill == theme::BG
                    && (r.rect.width() - size.x).abs() < 1.0
                    && (r.rect.height() - hero_h).abs() < 1.0
            })
            .map(|r| r.rect)
            .max_by(|a, b| a.width().partial_cmp(&b.width()).unwrap())
            .expect("banner background rect not painted");
        let shapes = text_shapes(&out);
        let title = shapes
            .iter()
            .find(|t| t.text == "Titolo Banner")
            .expect("banner text not painted");
        let header = header_text(&shapes);
        let header_top = header.rect.center().y - theme::MIN_HIT * 0.5;
        let header_bottom = header.rect.center().y + theme::MIN_HIT * 0.5;
        let card_pic = rects
            .iter()
            .find(|r| {
                r.fill == theme::SURFACE
                    && (r.rect.width() - theme::LANDSCAPE_W).abs() < 0.5
                    && (r.rect.height() - picture_height()).abs() < 0.5
            })
            .map(|r| r.rect)
            .expect("first card picture not painted");
        let pad = theme::page_padding(size.x);
        assert!(
            (title.rect.left() - pad).abs() < 0.5,
            "banner text left {} != {pad} at {size:?}",
            title.rect.left()
        );
        assert!(
            (header.rect.left() - pad).abs() < 0.5,
            "header left {} != {pad} at {size:?}",
            header.rect.left()
        );
        assert!(
            (card_pic.left() - pad).abs() < 0.5,
            "first card left {} != {pad} at {size:?}",
            card_pic.left()
        );
        assert!(
            (title.rect.left() - header.rect.left()).abs() < 0.5
                && (header.rect.left() - card_pic.left()).abs() < 0.5,
            "left edges differ at {size:?}: banner {}, header {}, card {}",
            title.rect.left(),
            header.rect.left(),
            card_pic.left()
        );
        let gap_banner_header = header_top - banner.bottom();
        assert!(
            (gap_banner_header - (theme::SECTION_GAP - 8.0)).abs() < 0.5,
            "banner to header gap {gap_banner_header} at {size:?}"
        );
        let gap_header_cards = card_pic.top() - header_bottom;
        assert!(
            (gap_header_cards - theme::ROW_TITLE_GAP).abs() < 0.5,
            "header to cards gap {gap_header_cards} at {size:?}"
        );
    }
}

#[test]
fn test_out_of_near_card_asks_no_image_and_takes_its_room() {
    for size in [Vec2::new(1240.0, 760.0), Vec2::new(900.0, 560.0)] {
        let ctx = home_ctx();
        let items: Vec<CatalogItem> = (0..9)
            .map(|i| card_item(&format!("near{i}"), i))
            .collect();
        let mut app = app_with_resume(items);
        let out = warm_and_draw(&mut app, &ctx, size);
        let wanted = wanted_landscape_ids(&app);
        assert!(
            !wanted.iter().any(|id| id == "near8"),
            "card out of the near rect asked its image at {size:?}: {wanted:?}"
        );
        assert!(
            !app.images
                .wanted()
                .iter()
                .any(|job| job.key.kind != ImageKind::Landscape),
            "continue row asked a non-landscape picture: {:?}",
            app.images.wanted().iter().map(|j| (j.key.kind, j.key.id.clone())).collect::<Vec<_>>()
        );
        let shapes = text_shapes(&out);
        assert!(
            gold_text(&shapes, "Card 08").is_empty(),
            "out-of-near card painted text"
        );

        // Scroll to the end: the far card had its room, so it is now painted in place.
        let pad = theme::page_padding(size.x);
        let content_w =
            2.0 * pad + 9.0 * theme::LANDSCAPE_W + 8.0 * theme::CW_GAP;
        let max_offset = (content_w - size.x).max(0.0);
        let mut out = out;
        for _ in 0..5 {
            if app
                .row_scroll_offsets
                .get("resume_row")
                .copied()
                .unwrap_or(0.0)
                >= max_offset - 0.5
            {
                break;
            }
            let (_, forward) = arrow_positions(&out, size);
            click_at(&mut app, &ctx, size, forward, egui::PointerButton::Primary);
            out = settle_frames(&mut app, &ctx, size, 10);
        }
        let offset = app.row_scroll_offsets.get("resume_row").copied().unwrap_or(0.0);
        assert!(
            (offset - max_offset).abs() < 0.6,
            "did not reach the row end at {size:?}: {offset} vs {max_offset}"
        );
        let shapes = text_shapes(&out);
        let far_titles = gold_text(&shapes, "Card 08");
        assert_eq!(far_titles.len(), 1, "far card not painted after scrolling at {size:?}");
        let expected_left = -offset + pad + 8.0 * (theme::LANDSCAPE_W + theme::CW_GAP);
        assert!(
            (far_titles[0].rect.left() - expected_left).abs() < 1.0,
            "far card left {} expected {expected_left} at {size:?}",
            far_titles[0].rect.left()
        );
        let wanted = wanted_landscape_ids(&app);
        assert!(
            wanted.iter().any(|id| id == "near8"),
            "far card did not ask its image once in view: {wanted:?}"
        );
        assert!(!wanted_landscape_ids(&app).is_empty());
    }
}

#[test]
fn test_resume_error_lines_up_with_the_row_and_wraps_inside_the_page() {
    let ctx = home_ctx();
    let size = Vec2::new(900.0, 560.0);
    let mut app = app_with_resume(vec![card_item("c0", 0)]);
    let error = "Il server non risponde e la lista non si aggiorna. ".repeat(6);
    app.resume_error = Some(error.clone());
    let shapes = text_shapes(&warm_and_draw(&mut app, &ctx, size));
    let shown = gold_text(&shapes, &error);
    assert_eq!(shown.len(), 1, "error not painted once");
    let header = header_text(&shapes);
    assert!(
        (shown[0].rect.left() - header.rect.left()).abs() < 0.5,
        "error at {:?}, row header at {:?}",
        shown[0].rect,
        header.rect
    );
    assert!(shown[0].rect.height() > 25.0, "long error did not wrap");
    assert!(shown[0].rect.right() <= size.x - theme::page_padding(size.x) + 0.5);
    assert!(shown[0].rect.bottom() < header.rect.top());
}
