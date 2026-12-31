use std::collections::{HashMap, HashSet};

use eframe::egui::scroll_area::ScrollBarVisibility;
use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, Rounding, TextureOptions, Vec2};

use crate::home_view::{catalog_row_h, draw_catalog_row, draw_poster_grid, NEAR_CARDS_W};
use crate::posters::{ImageKey, ImageKind, ImageShelf};
use crate::theme;
use crate::types::CatalogItem;

use super::*;

fn sizes() -> [Vec2; 2] {
    [Vec2::new(1240.0, 760.0), Vec2::new(900.0, 560.0)]
}

fn home_ctx() -> egui::Context {
    let ctx = egui::Context::default();
    theme::load_fonts(&ctx);
    ctx
}

fn frame(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    run_frame(ctx, size, events, |ctx| app.draw_frame(ctx))
}

#[derive(Clone, Debug)]
struct ShapeText {
    text: String,
    rect: Rect,
    color: Color32,
}

fn shape_texts(out: &egui::FullOutput) -> Vec<ShapeText> {
    fn walk(shape: &egui::epaint::Shape, out: &mut Vec<ShapeText>) {
        match shape {
            egui::epaint::Shape::Text(t) => {
                let section = t.galley.job.sections.first();
                let color = section
                    .map(|s| s.format.color)
                    .unwrap_or(t.fallback_color);
                out.push(ShapeText {
                    text: t.galley.job.text.clone(),
                    rect: Rect::from_min_size(t.pos, t.galley.size()),
                    color,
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

fn pictures(out: &egui::FullOutput, tex_id: egui::TextureId) -> Vec<(Rect, Rounding)> {
    fn walk(
        shape: &egui::epaint::Shape,
        tex_id: egui::TextureId,
        out: &mut Vec<(Rect, Rounding)>,
    ) {
        match shape {
            egui::epaint::Shape::Rect(r) if r.fill_texture_id == tex_id => {
                out.push((r.rect, r.rounding));
            }
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, tex_id, out);
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, tex_id, &mut found);
    }
    found
}

fn poster_wanted(shelf: &ImageShelf) -> Vec<String> {
    shelf
        .wanted()
        .iter()
        .filter(|job| job.key.kind == ImageKind::Poster)
        .map(|job| job.key.id.clone())
        .collect()
}

fn click_at(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    pos: Pos2,
    button: egui::PointerButton,
) {
    let _ = frame(app, ctx, size, vec![egui::Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        let _ = frame(
            app,
            ctx,
            size,
            vec![egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }],
        );
    }
}

fn preload_poster(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    id: &str,
) -> egui::TextureId {
    let key = ImageKey::new(ImageKind::Poster, id);
    let tex = ctx.load_texture(
        key.texture_name(),
        ColorImage::new([300, 450], Color32::from_rgb(20, 70, 110)),
        TextureOptions::LINEAR,
    );
    let id_tex = tex.id();
    app.images.arrived(key, tex);
    id_tex
}

fn settle_frames(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    frames: usize,
) -> egui::FullOutput {
    let mut out = frame(app, ctx, size, vec![]);
    for _ in 1..frames.max(1) {
        out = frame(app, ctx, size, vec![]);
    }
    out
}

fn draw_row_frame(
    ctx: &egui::Context,
    size: Vec2,
    clip: Rect,
    events: Vec<egui::Event>,
    items: Option<&[CatalogItem]>,
    top10: bool,
    row_id: &str,
    shelf: &mut ImageShelf,
    offsets: &mut HashMap<String, f32>,
) -> (egui::FullOutput, Option<String>, f32) {
    let mut clicked = None;
    let mut height = 0.0;
    let out = run_frame(ctx, size, events, |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.set_clip_rect(clip);
                let start = ui.cursor().top();
                let mut open_catalog = false;
                clicked = draw_catalog_row(
                    ui,
                    row_id,
                    "Titolo",
                    items,
                    shelf,
                    &mut PosterLabels::new(),
                    offsets,
                    top10,
                    &mut open_catalog,
                );
                height = ui.cursor().top() - start;
            });
    });
    let _ = shelf.end_frame(false);
    (out, clicked, height)
}

fn draw_row_output(
    ctx: &egui::Context,
    size: Vec2,
    clip: Rect,
    items: Option<&[CatalogItem]>,
    top10: bool,
) -> egui::FullOutput {
    let mut shelf = ImageShelf::new();
    let mut offsets = HashMap::new();
    draw_row_frame(
        ctx,
        size,
        clip,
        vec![],
        items,
        top10,
        "row",
        &mut shelf,
        &mut offsets,
    )
    .0
}

fn surface_card_rects(out: &egui::FullOutput, size: Vec2) -> Vec<Rect> {
    let poster = theme::poster_size(size);
    let (rects, _) = collect_output(out);
    let mut found: Vec<Rect> = rects
        .iter()
        .filter(|r| {
            r.fill == theme::SURFACE
                && (r.rect.width() - poster.x).abs() < 0.5
                && (r.rect.height() - poster.y).abs() < 0.5
        })
        .map(|r| r.rect)
        .collect();
    found.sort_by(|a, b| a.left().partial_cmp(&b.left()).unwrap());
    found
}

// a. heights, placeholder card positions and saved scroll offset.
#[test]
fn test_row_heights_placeholders_and_saved_offset() {
    let ctx = home_ctx();
    for size in sizes() {
        let clip = Rect::from_min_size(Pos2::ZERO, size);
        let far_clip = Rect::from_min_max(
            Pos2::new(0.0, 20000.0),
            Pos2::new(size.x, 22000.0),
        );
        let items: Vec<CatalogItem> = (0..20)
            .map(|i| {
                let id = format!("row{i:02}");
                poster_test_item(&id, "movie", &format!("Card {i:02}"), &format!("/p/{id}.png"))
            })
            .collect();
        for top10 in [false, true] {
            for (label, items_opt, c) in [
                ("arrived", Some(items.as_slice()), clip),
                ("placeholder", None, clip),
                ("far arrived", Some(items.as_slice()), far_clip),
                ("far placeholder", None, far_clip),
            ] {
                let mut shelf = ImageShelf::new();
                let mut offsets = HashMap::new();
                let (_, _, height) = draw_row_frame(
                    &ctx,
                    size,
                    c,
                    vec![],
                    items_opt,
                    top10,
                    "row",
                    &mut shelf,
                    &mut offsets,
                );
                let row_h = catalog_row_h(size);
                assert!(
                    (height - row_h).abs() <= 0.5,
                    "{label} top10={top10} at {size:?}: height {height} != {row_h}"
                );
            }

            let arrived = surface_card_rects(
                &draw_row_output(&ctx, size, clip, Some(&items), top10),
                size,
            );
            let placeholder = surface_card_rects(
                &draw_row_output(&ctx, size, clip, None, top10),
                size,
            );
            assert!(!placeholder.is_empty(), "no placeholder cards at {size:?}");
            let arrived_x: Vec<f32> = arrived.iter().map(|r| r.left()).collect();
            let placeholder_x: Vec<f32> =
                placeholder.iter().map(|r| r.left()).collect();
            let arrived_y: Vec<f32> = arrived.iter().map(|r| r.top()).collect();
            let placeholder_y: Vec<f32> = placeholder.iter().map(|r| r.top()).collect();
            let common = placeholder_x.len().min(arrived_x.len());
            assert!(common > 0);
            for i in 0..common {
                assert!(
                    (placeholder_x[i] - arrived_x[i]).abs() <= 0.5,
                    "top10={top10} at {size:?}: card {i} x placeholder {} != arrived {}",
                    placeholder_x[i],
                    arrived_x[i]
                );
                assert!(
                    (placeholder_y[i] - arrived_y[i]).abs() <= 0.5,
                    "top10={top10} at {size:?}: card {i} y placeholder {} != arrived {}",
                    placeholder_y[i],
                    arrived_y[i]
                );
            }
        }

        // A saved scroll offset survives a placeholder row in between.
        let pad = theme::page_padding(size.x);
        let items: Vec<CatalogItem> = (0..12)
            .map(|i| {
                let id = format!("off{i:02}");
                poster_test_item(&id, "movie", &format!("Card {i:02}"), &format!("/p/{id}.png"))
            })
            .collect();
        let mut shelf = ImageShelf::new();
        let mut offsets: HashMap<String, f32> = HashMap::new();
        let _ = draw_row_frame(
            &ctx,
            size,
            clip,
            vec![],
            Some(&items),
            false,
            "scrollrow",
            &mut shelf,
            &mut offsets,
        );
        let arrow = Pos2::new(
            size.x - pad - theme::MIN_HIT * 0.5,
            theme::MIN_HIT * 0.5,
        );
        let _ = draw_row_frame(
            &ctx,
            size,
            clip,
            vec![egui::Event::PointerMoved(arrow)],
            Some(&items),
            false,
            "scrollrow",
            &mut shelf,
            &mut offsets,
        );
        for pressed in [true, false] {
            let _ = draw_row_frame(
                &ctx,
                size,
                clip,
                vec![egui::Event::PointerButton {
                    pos: arrow,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
                Some(&items),
                false,
                "scrollrow",
                &mut shelf,
                &mut offsets,
            );
        }
        for _ in 0..15 {
            let _ = draw_row_frame(
                &ctx,
                size,
                clip,
                vec![],
                Some(&items),
                false,
                "scrollrow",
                &mut shelf,
                &mut offsets,
            );
        }
        let saved = offsets.get("scrollrow").copied().unwrap_or(0.0);
        assert!(saved > 1.0, "arrow did not scroll the row at {size:?}: {saved}");
        for _ in 0..3 {
            let _ = draw_row_frame(
                &ctx,
                size,
                clip,
                vec![],
                None,
                false,
                "scrollrow",
                &mut shelf,
                &mut offsets,
            );
        }
        assert_eq!(
            offsets.get("scrollrow").copied().unwrap_or(0.0),
            saved,
            "placeholder row moved the saved scroll offset at {size:?}"
        );
        let (out, _, _) = draw_row_frame(
            &ctx,
            size,
            clip,
            vec![],
            Some(&items),
            false,
            "scrollrow",
            &mut shelf,
            &mut offsets,
        );
        assert!(
            (offsets.get("scrollrow").copied().unwrap_or(0.0) - saved).abs() <= 0.5,
            "saved scroll offset lost after placeholder at {size:?}"
        );
        let cards = surface_card_rects(&out, size);
        let gap = theme::POSTER_GAP_DESKTOP;
        let poster = theme::poster_size(size);
        let pitch = poster.x + gap;
        let expected_left = (0..items.len() as i32)
            .map(|i| pad + i as f32 * pitch - saved)
            .find(|left| *left + poster.x > 0.0 && *left < clip.right())
            .expect("a card is visible");
        assert!(
            cards
                .iter()
                .any(|r| (r.left() - expected_left).abs() <= 0.8),
            "cards not scrolled to the saved offset at {size:?}: {:?} vs {expected_left}",
            cards.iter().map(|r| r.left()).collect::<Vec<_>>()
        );
    }
}

fn expected_wanted_order(
    cards: &[(String, Rect)],
    clip: Rect,
    near: Rect,
) -> Vec<String> {
    let mut visible = Vec::new();
    let mut near_only = Vec::new();
    for (id, rect) in cards {
        if !rect.intersects(near) {
            continue;
        }
        if rect.intersects(clip) {
            visible.push(id.clone());
        } else {
            near_only.push(id.clone());
        }
    }
    visible.extend(near_only);
    visible
}

fn row_cards_for_wanted(
    count: usize,
    size: Vec2,
    offset: f32,
) -> Vec<(String, Rect)> {
    let pad = theme::page_padding(size.x);
    let top = theme::MIN_HIT + theme::ROW_TITLE_GAP;
    let poster = theme::poster_size(size);
    let pitch = poster.x + theme::POSTER_GAP_DESKTOP;
    (0..count)
        .map(|i| {
            (
                format!("r{i:02}"),
                Rect::from_min_size(
                    Pos2::new(pad + i as f32 * pitch - offset, top),
                    poster,
                ),
            )
        })
        .collect()
}

fn grid_cards_for_wanted(
    count: usize,
    size: Vec2,
    pad: f32,
    scroll: f32,
) -> Vec<(String, Rect)> {
    let gap = theme::POSTER_GAP_DESKTOP;
    let poster = theme::poster_size(size);
    let avail = (size.x - pad * 2.0).max(240.0);
    let cols = ((avail + gap) / (poster.x + gap))
        .floor()
        .max(2.0) as usize;
    let card_w = ((avail - gap * (cols.saturating_sub(1) as f32)) / cols as f32)
        .floor()
        .max(140.0);
    let poster_h = (card_w * poster.y / poster.x).round();
    (0..count)
        .map(|i| {
            let row = i / cols;
            let col = i % cols;
            (
                format!("g{i:02}"),
                Rect::from_min_size(
                    Pos2::new(
                        pad + col as f32 * (card_w + gap),
                        row as f32 * (poster_h + gap) - scroll,
                    ),
                    Vec2::new(card_w, poster_h),
                ),
            )
        })
        .collect()
}

fn draw_grid_frame(
    ctx: &egui::Context,
    size: Vec2,
    clip: Rect,
    pad: f32,
    scroll: Option<f32>,
    items: &[CatalogItem],
    shelf: &mut ImageShelf,
) -> (egui::FullOutput, f32) {
    let mut height = 0.0;
    let out = run_frame(ctx, size, vec![], |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                ui.set_clip_rect(clip);
                match scroll {
                    Some(y) => {
                        egui::ScrollArea::vertical()
                            .id_salt("grid_scroll_test")
                            .auto_shrink([false, false])
                            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                            .vertical_scroll_offset(y)
                            .show(ui, |ui| {
                                let start = ui.cursor().top();
                                let _ = draw_poster_grid(ui, items, shelf, &mut PosterLabels::new(), pad, false);
                                height = ui.min_rect().bottom() - start;
                            });
                    }
                    None => {
                        let start = ui.cursor().top();
                        let _ = draw_poster_grid(ui, items, shelf, &mut PosterLabels::new(), pad, false);
                        height = ui.min_rect().bottom() - start;
                    }
                }
            });
    });
    let _ = shelf.end_frame(false);
    (out, height)
}

// b. what a row and a grid ask, before and after scrolling, and ahead of an arrow click.
#[test]
fn test_page_poster_requests_match_near_rect_and_visible_first() {
    let ctx = home_ctx();
    for size in sizes() {
        let clip = Rect::from_min_size(Pos2::ZERO, size);
        let pad = theme::page_padding(size.x);
        let row_side = NEAR_CARDS_W.max(0.8 * size.x);
        let near_row = Rect::from_min_max(
            Pos2::new(clip.min.x - row_side, clip.min.y - clip.height() * 0.5),
            Pos2::new(clip.max.x + row_side, clip.max.y + clip.height() * 1.5),
        );

        let row_items: Vec<CatalogItem> = (0..30)
            .map(|i| {
                let id = format!("r{i:02}");
                poster_test_item(&id, "movie", &format!("Riga {i:02}"), &format!("/p/{id}.png"))
            })
            .collect();
        let row_cards = |offset: f32| row_cards_for_wanted(30, size, offset);
        for offset in [0.0_f32, 450.0_f32] {
            let mut shelf = ImageShelf::new();
            let mut offsets = HashMap::new();
            if offset != 0.0 {
                offsets.insert("wrow".to_string(), offset);
            }
            let (_, _, _) = draw_row_frame(
                &ctx,
                size,
                clip,
                vec![],
                Some(&row_items),
                false,
                "wrow",
                &mut shelf,
                &mut offsets,
            );
            let wanted = poster_wanted(&shelf);
            let expected =
                expected_wanted_order(&row_cards(offset), clip, near_row);
            assert_eq!(
                wanted, expected,
                "row at {size:?} offset {offset}: asked posters are not visible then near"
            );
            assert!(!wanted.is_empty());
        }

        // A far row asks nothing and still takes its room.
        let far_clip = Rect::from_min_max(
            Pos2::new(0.0, 20000.0),
            Pos2::new(size.x, 22000.0),
        );
        let mut shelf = ImageShelf::new();
        let mut offsets = HashMap::new();
        let (_, _, height) = draw_row_frame(
            &ctx,
            size,
            far_clip,
            vec![],
            Some(&row_items),
            false,
            "wfar",
            &mut shelf,
            &mut offsets,
        );
        assert!(
            poster_wanted(&shelf).is_empty(),
            "far row asked posters at {size:?}: {:?}",
            poster_wanted(&shelf)
        );
        assert!((height - catalog_row_h(size)).abs() <= 0.5);

        // After an arrow click, every card that comes into view was asked before the click.
        let mut shelf = ImageShelf::new();
        let mut offsets: HashMap<String, f32> = HashMap::new();
        let _ = draw_row_frame(
            &ctx,
            size,
            clip,
            vec![],
            Some(&row_items),
            false,
            "warrow",
            &mut shelf,
            &mut offsets,
        );
        let asked_before: HashSet<String> = poster_wanted(&shelf).into_iter().collect();
        let poster = theme::poster_size(size);
        let content_w = 2.0 * pad
            + 30.0 * poster.x
            + 29.0 * theme::POSTER_GAP_DESKTOP;
        let target = (0.8 * size.x).min((content_w - size.x).max(0.0));
        let arrow = Pos2::new(
            size.x - pad - theme::MIN_HIT * 0.5,
            theme::MIN_HIT * 0.5,
        );
        let _ = draw_row_frame(
            &ctx,
            size,
            clip,
            vec![egui::Event::PointerMoved(arrow)],
            Some(&row_items),
            false,
            "warrow",
            &mut shelf,
            &mut offsets,
        );
        for pressed in [true, false] {
            let _ = draw_row_frame(
                &ctx,
                size,
                clip,
                vec![egui::Event::PointerButton {
                    pos: arrow,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
                Some(&row_items),
                false,
                "warrow",
                &mut shelf,
                &mut offsets,
            );
        }
        for _ in 0..15 {
            let _ = draw_row_frame(
                &ctx,
                size,
                clip,
                vec![],
                Some(&row_items),
                false,
                "warrow",
                &mut shelf,
                &mut offsets,
            );
        }
        let moved = offsets.get("warrow").copied().unwrap_or(0.0);
        assert!(
            (moved - target).abs() <= 0.8,
            "arrow moved to {moved}, expected {target} at {size:?}"
        );
        let coming: Vec<String> = row_cards_for_wanted(30, size, target)
            .into_iter()
            .filter(|(_, rect)| rect.intersects(clip))
            .map(|(id, _)| id)
            .collect();
        assert!(!coming.is_empty());
        for id in &coming {
            assert!(
                asked_before.contains(id),
                "card {id} comes into view after the arrow click but was not asked before at {size:?}"
            );
        }

        // Grid: start and after scrolling.
        let grid_items: Vec<CatalogItem> = (0..60)
            .map(|i| {
                let id = format!("g{i:02}");
                poster_test_item(&id, "movie", &format!("Griglia {i:02}"), &format!("/p/{id}.png"))
            })
            .collect();
        let grid_pad = theme::page_padding(size.x);
        let near_grid = Rect::from_min_max(
            Pos2::new(clip.min.x - NEAR_CARDS_W, clip.min.y - clip.height() * 0.5),
            Pos2::new(clip.max.x + NEAR_CARDS_W, clip.max.y + clip.height() * 1.5),
        );
        for scroll in [0.0_f32, 600.0_f32] {
            let mut shelf = ImageShelf::new();
            let _ = draw_grid_frame(
                &ctx,
                size,
                clip,
                grid_pad,
                Some(scroll),
                &grid_items,
                &mut shelf,
            );
            let wanted = poster_wanted(&shelf);
            let expected = expected_wanted_order(
                &grid_cards_for_wanted(60, size, grid_pad, scroll),
                clip,
                near_grid,
            );
            assert_eq!(
                wanted, expected,
                "grid at {size:?} scroll {scroll}: asked posters are not visible then near"
            );
            assert!(!wanted.is_empty());
        }
    }
}

fn check_card_surface(
    label: &str,
    ctx: &egui::Context,
    app: &mut StreamFastApp,
    size: Vec2,
    tex_id: egui::TextureId,
    name: &str,
    scroll_to_picture: bool,
) {
    let _ = settle_frames(app, ctx, size, 4);
    if scroll_to_picture {
        let center = Pos2::new(size.x * 0.5, size.y * 0.5);
        let mut out = frame(app, ctx, size, vec![egui::Event::PointerMoved(center)]);
        for _ in 0..160 {
            if !pictures(&out, tex_id).is_empty() {
                break;
            }
            out = frame(
                app,
                ctx,
                size,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -40.0),
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        assert!(
            !pictures(&out, tex_id).is_empty(),
            "{label}: poster never came into view at {size:?}"
        );
        for _ in 0..8 {
            let _ = frame(app, ctx, size, vec![]);
        }
    }
    let _ = frame(
        app,
        ctx,
        size,
        vec![egui::Event::PointerMoved(Pos2::new(1.0, 1.0))],
    );
    let out = frame(app, ctx, size, vec![]);
    let pics = pictures(&out, tex_id);
    assert_eq!(pics.len(), 1, "{label}: card picture count at {size:?}: {pics:?}");
    let (pic_rect, rounding) = pics[0];
    assert_eq!(
        rounding,
        Rounding::same(8.0),
        "{label}: picture radius at {size:?}"
    );
    let aspect = pic_rect.width() / pic_rect.height();
    assert!(
        (aspect - 2.0 / 3.0).abs() < 0.02,
        "{label}: card ratio {aspect:.3} is not 2:3 at {size:?}"
    );
    let texts_rest = shape_texts(&out);
    assert!(
        !texts_rest.iter().any(|t| t.text == name),
        "{label}: name painted at rest at {size:?}"
    );
    let text_below = |texts: &[ShapeText]| {
        texts.iter().any(|t| {
            t.rect.max.x > pic_rect.min.x + 1.0
                && t.rect.min.x < pic_rect.max.x - 1.0
                && t.rect.min.y >= pic_rect.max.y - 0.5
                && t.rect.min.y < pic_rect.max.y + 30.0
        })
    };
    assert!(
        !text_below(&texts_rest),
        "{label}: text under the picture at rest at {size:?}"
    );
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let visible = pic_rect.intersect(screen);
    assert!(
        visible.width() > 2.0 && visible.height() > 2.0,
        "{label}: picture not visible at {size:?}: {pic_rect:?}"
    );
    let point = visible.center();
    let _ = frame(app, ctx, size, vec![egui::Event::PointerMoved(point)]);
    let out_hover = frame(app, ctx, size, vec![egui::Event::PointerMoved(point)]);
    let texts_hover = shape_texts(&out_hover);
    let hovered_name = texts_hover
        .iter()
        .find(|t| t.text == name)
        .unwrap_or_else(|| {
            panic!(
                "{label}: name not painted on hover at {size:?}; texts {:?}",
                texts_hover.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
            )
        });
    assert!(
        pic_rect.contains(hovered_name.rect.center()),
        "{label}: hovered name {:?} outside picture {:?} at {size:?}",
        hovered_name.rect,
        pic_rect
    );
    assert!(
        !text_below(&texts_hover),
        "{label}: text under the picture on hover at {size:?}"
    );
}

// c. the same poster card everywhere.
#[test]
fn test_same_poster_card_look_on_every_page() {
    let name = "Scheda Uguale";
    for size in sizes() {
        {
            let ctx = home_ctx();
            let mut app = make_home_app(vec![], vec![]);
            app.nav = NavFilter::Movies;
            app.page_titles.add(&[poster_test_item(
                "film0",
                "movie",
                name,
                "/p/film0.png",
            )]);
            let tex = preload_poster(&mut app, &ctx, "film0");
            check_card_surface("Film", &ctx, &mut app, size, tex, name, false);
        }
        {
            let ctx = home_ctx();
            let mut app = make_home_app(vec![], vec![]);
            app.nav = NavFilter::Series;
            app.page_titles.add(&[poster_test_item(
                "serie0",
                "series",
                name,
                "/p/serie0.png",
            )]);
            let tex = preload_poster(&mut app, &ctx, "serie0");
            check_card_surface("Serie", &ctx, &mut app, size, tex, name, false);
        }
        {
            let ctx = home_ctx();
            let mut app = make_home_app(vec![], vec![]);
            app.search_submitted = "x".into();
            app.search_results = vec![poster_test_item(
                "search0",
                "movie",
                name,
                "/p/search0.png",
            )];
            let tex = preload_poster(&mut app, &ctx, "search0");
            check_card_surface("Cerca", &ctx, &mut app, size, tex, name, false);
        }
        {
            let ctx = home_ctx();
            let mut app = make_home_app(vec![], vec![]);
            app.catalog_rows.insert(
                "catw".into(),
                vec![poster_test_item("cat0", "movie", name, "/p/cat0.png")],
            );
            app.catalog_modal = Some(("catw".into(), "Catalogo".into()));
            let tex = preload_poster(&mut app, &ctx, "cat0");
            check_card_surface("Catalogo", &ctx, &mut app, size, tex, name, false);
        }
        {
            let ctx = home_ctx();
            let mut app = make_home_app(vec![], vec![]);
            let mut current = poster_test_item("cur0", "movie", "Film Corrente", "");
            current.genres = vec!["Action".into()];
            let mut similar = poster_test_item("sim0", "movie", name, "/p/sim0.png");
            similar.genres = vec!["Action".into()];
            app.items_by_id.insert("cur0".into(), current);
            app.items_by_id.insert("sim0".into(), similar);
            app.selected_item_id = Some("cur0".into());
            app.show_detail_modal = true;
            let tex = preload_poster(&mut app, &ctx, "sim0");
            check_card_surface("Simili", &ctx, &mut app, size, tex, name, true);
        }
        {
            let ctx = home_ctx();
            let mut hero = poster_test_item("hero0", "movie", "Banner Grande", "");
            hero.poster = None;
            let target = poster_test_item("home0", "movie", name, "/p/home0.png");
            let mut app = make_home_app(
                vec![("hcat", "Catalogo")],
                vec![("hcat", vec![hero, target])],
            );
            let tex = preload_poster(&mut app, &ctx, "home0");
            check_card_surface("Home", &ctx, &mut app, size, tex, name, false);
        }
    }
}

fn film_app(item: CatalogItem) -> StreamFastApp {
    let mut app = make_home_app(vec![], vec![]);
    app.nav = NavFilter::Movies;
    app.page_titles.add(&[item.clone()]);
    app.items_by_id.insert(item.id.clone(), item);
    app
}

fn card_rect_in(out: &egui::FullOutput) -> Option<Rect> {
    let (rects, _) = collect_output(out);
    rects
        .iter()
        .filter(|r| {
            r.fill == theme::SURFACE
                && r.rect.height() >= 120.0
                && r.rect.width() >= 80.0
                && (r.rect.width() / r.rect.height() - 2.0 / 3.0).abs() < 0.05
        })
        .map(|r| r.rect)
        .next()
}

fn progress_bars(out: &egui::FullOutput, card: Rect) -> (Vec<Rect>, Vec<Rect>) {
    let clipped = collect_clipped_rects(out);
    let mut track = Vec::new();
    let mut fill = Vec::new();
    for (clip, shape) in clipped {
        if (clip.height() - theme::PROGRESS_HEIGHT).abs() > 0.01 {
            continue;
        }
        if !card.intersect(clip).is_positive() {
            continue;
        }
        if shape.fill == theme::BAR_TRACK {
            track.push(clip);
        } else if shape.fill == theme::ACCENT {
            fill.push(clip);
        }
    }
    (track, fill)
}

// d. poster card: name in the box, click, menu and no progress bar (also in the grid).
#[test]
fn test_missing_picture_card_click_menu_and_no_progress() {
    for size in sizes() {
        let id = "miss0";
        let name = "Titolo Manca";
        let mut base = poster_test_item(id, "movie", name, "/p/miss0.png");
        base.progress_percent = Some(40.0);

        // Missing picture: name in the box, click opens it.
        let ctx = home_ctx();
        let mut app = film_app(base.clone());
        let out = settle_frames(&mut app, &ctx, size, 2);
        let card = card_rect_in(&out).expect("missing card not painted");
        let texts = shape_texts(&out);
        let label = texts
            .iter()
            .find(|t| t.text == name)
            .expect("name not painted in the missing card");
        assert!(
            card.contains(label.rect.center()),
            "name is not inside the box: {:?} vs {:?}",
            label.rect,
            card
        );
        click_at(&mut app, &ctx, size, card.center(), egui::PointerButton::Primary);
        assert_eq!(
            app.selected_item_id.as_deref(),
            Some(id),
            "click on the missing picture card did not open it at {size:?}"
        );
        assert!(app.show_detail_modal);

        // Right click opens the item menu.
        let ctx = home_ctx();
        let mut app = film_app(base.clone());
        let _ = settle_frames(&mut app, &ctx, size, 2);
        click_at(&mut app, &ctx, size, card.center(), egui::PointerButton::Secondary);
        let mut menu_seen = false;
        for _ in 0..20 {
            let out = frame(&mut app, &ctx, size, vec![]);
            if shape_texts(&out)
                .iter()
                .any(|t| t.text == "Aggiungi ai preferiti")
            {
                menu_seen = true;
                break;
            }
        }
        assert!(menu_seen, "context menu did not open at {size:?}");

        // Poster cards paint no progress bar, without and with a picture.
        for with_picture in [false, true] {
            let ctx = home_ctx();
            let mut app = film_app(base.clone());
            let tex_id = if with_picture {
                Some(preload_poster(&mut app, &ctx, id))
            } else {
                None
            };
            let out = settle_frames(&mut app, &ctx, size, 2);
            let card = match tex_id {
                Some(tex_id) => pictures(&out, tex_id)
                    .first()
                    .map(|(rect, _)| *rect)
                    .unwrap_or_else(|| {
                        panic!("picture card not painted at {size:?}")
                    }),
                None => card_rect_in(&out)
                    .unwrap_or_else(|| panic!("missing card not painted at {size:?}")),
            };
            let (track, fill) = progress_bars(&out, card);
            assert!(
                track.is_empty(),
                "poster card painted a progress track (picture={with_picture}) at {size:?}: {track:?}"
            );
            assert!(
                fill.is_empty(),
                "poster card painted a progress fill (picture={with_picture}) at {size:?}: {fill:?}"
            );
        }

        // The poster grid paints no progress bar either, both on_window values.
        let pad = theme::page_padding(size.x);
        let gap = theme::POSTER_GAP_DESKTOP;
        let poster = theme::poster_size(size);
        let avail = (size.x - pad * 2.0).max(240.0);
        let cols = ((avail + gap) / (poster.x + gap)).floor().max(2.0) as usize;
        let card_w = ((avail - gap * (cols.saturating_sub(1) as f32)) / cols as f32)
            .floor()
            .max(140.0);
        let poster_h = (card_w * poster.y / poster.x).round();
        let grid_card = Rect::from_min_size(
            Pos2::new(pad, 0.0),
            Vec2::new(card_w, poster_h),
        );
        for on_window in [false, true] {
            for with_picture in [false, true] {
                let ctx = home_ctx();
                let mut shelf = ImageShelf::new();
                let tex_id = if with_picture {
                    let key = ImageKey::new(ImageKind::Poster, id);
                    let tex = ctx.load_texture(
                        key.texture_name(),
                        ColorImage::new([300, 450], Color32::from_rgb(20, 70, 110)),
                        TextureOptions::LINEAR,
                    );
                    let tex_id = tex.id();
                    shelf.arrived(key, tex);
                    Some(tex_id)
                } else {
                    None
                };
                let items = vec![base.clone()];
                let out = run_frame(&ctx, size, vec![], |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::none())
                        .show(ctx, |ui| {
                            ui.set_clip_rect(Rect::from_min_size(Pos2::ZERO, size));
                            let _ = draw_poster_grid(
                                ui,
                                &items,
                                &mut shelf,
                                &mut PosterLabels::new(),
                                pad,
                                on_window,
                            );
                        });
                });
                let _ = shelf.end_frame(false);
                match tex_id {
                    Some(tex_id) => {
                        let painted = pictures(&out, tex_id);
                        assert!(
                            painted.iter().any(|(r, _)| {
                                (r.min - grid_card.min).length() <= 0.5
                                    && (r.max - grid_card.max).length() <= 0.5
                            }),
                            "grid picture card not painted (on_window={on_window}) at {size:?}: {painted:?}"
                        );
                    }
                    None => {
                        let want = if on_window {
                            theme::CONTROL
                        } else {
                            theme::SURFACE
                        };
                        let (rects, _) = collect_output(&out);
                        assert!(
                            rects.iter().any(|r| {
                                r.fill == want
                                    && (r.rect.min - grid_card.min).length() <= 0.5
                                    && (r.rect.max - grid_card.max).length() <= 0.5
                            }),
                            "grid missing card not painted (on_window={on_window}) at {size:?}"
                        );
                    }
                }
                let (track, fill) = progress_bars(&out, grid_card);
                assert!(
                    track.is_empty() && fill.is_empty(),
                    "grid painted a progress bar (on_window={on_window}, picture={with_picture}) at {size:?}"
                );
            }
        }
    }
}

// e. Top 10: ranks 1..10 in RANK_COLOR, no TOP, click on a number, only ten cards.
#[test]
fn test_top10_numbers_click_and_only_ten_cards() {
    for size in sizes() {
        let ctx = home_ctx();
        let items: Vec<CatalogItem> = (0..15)
            .map(|i| {
                let id = format!("top{i}");
                poster_test_item(&id, "movie", &format!("Top {i}"), &format!("/p/{id}.png"))
            })
            .collect();
        let make_top_app = || {
            let mut app = make_home_app(
                vec![("c0", "Catalogo Dieci")],
                vec![("c0", items.clone())],
            );
            app.top10_mode = "manual".into();
            app.top10_catalog_ids = vec!["c0".into()];
            for it in &items {
                app.items_by_id.insert(it.id.clone(), it.clone());
            }
            app
        };
        let mut app = make_top_app();
        let pad = theme::page_padding(size.x);
        let poster = theme::poster_size(size);
        let ranks_w: f32 = (1..=10usize)
            .map(|rank| crate::widgets::rank_width(rank, poster.y))
            .sum();
        let content_w = 2.0 * pad
            + 10.0 * poster.x
            + 9.0 * theme::POSTER_GAP_DESKTOP
            + ranks_w;
        let max_offset = (content_w - size.x).max(0.0);

        let mut offsets_to_try = Vec::new();
        let mut offset = 0.0_f32;
        while offset < max_offset {
            offsets_to_try.push(offset);
            offset += 400.0;
        }
        offsets_to_try.push(max_offset);

        let mut seen_ranks: HashSet<usize> = HashSet::new();
        let mut wanted_union: HashSet<String> = HashSet::new();
        for off in offsets_to_try {
            app.row_scroll_offsets.insert("c0".into(), off);
            let out = frame(&mut app, &ctx, size, vec![]);
            let texts = shape_texts(&out);
            assert!(
                !texts.iter().any(|t| t.text == "TOP"),
                "old TOP badge still painted at {size:?}"
            );
            let mut frame_ranks = HashSet::new();
            for t in &texts {
                for i in 10..15 {
                    assert_ne!(t.text, format!("Top {i}"), "extra Top 10 card painted at {size:?}");
                }
                if t.color == theme::RANK_COLOR {
                    if let Ok(rank) = t.text.parse::<usize>() {
                        assert!(
                            (1..=10).contains(&rank),
                            "unexpected rank number {rank:?}"
                        );
                        assert!(
                            frame_ranks.insert(rank),
                            "rank {rank} painted twice in one frame at {size:?}"
                        );
                        seen_ranks.insert(rank);
                    }
                }
            }
            let wanted: Vec<String> = app
                .images
                .wanted()
                .iter()
                .filter(|job| job.key.kind == ImageKind::Poster)
                .map(|job| job.key.id.clone())
                .filter(|id| id.starts_with("top"))
                .collect();
            for id in &wanted {
                let idx: usize = id.trim_start_matches("top").parse().unwrap();
                assert!(idx < 10, "Top 10 asked item {idx} beyond ten at {size:?}");
                wanted_union.insert(id.clone());
            }
        }
        assert_eq!(
            seen_ranks,
            (1..=10).collect::<HashSet<_>>(),
            "ranks 1..10 not all painted at {size:?}"
        );
        for i in 0..10 {
            assert!(
                wanted_union.contains(&format!("top{i}")),
                "Top 10 never wanted item {i} at {size:?}"
            );
        }

        // Only ten cards in the row width: the scroll clamps at the ten-card content width.
        app.row_scroll_offsets.insert("c0".into(), 1_000_000.0);
        let _ = frame(&mut app, &ctx, size, vec![]);
        let got = app.row_scroll_offsets.get("c0").copied().unwrap_or(0.0);
        assert!(
            (got - max_offset).abs() <= 0.8,
            "row max offset {got} != ten-card max {max_offset} at {size:?}"
        );

        // Click on rank number 1 opens the first title.
        let mut app = make_top_app();
        let _ = settle_frames(&mut app, &ctx, size, 2);
        let pos = Pos2::new(size.x * 0.5, size.y * 0.5);
        let _ = frame(&mut app, &ctx, size, vec![egui::Event::PointerMoved(pos)]);
        let _ = frame(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -100000.0),
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let mut out = frame(&mut app, &ctx, size, vec![]);
        for _ in 0..20 {
            out = frame(&mut app, &ctx, size, vec![]);
        }
        let rank_one = shape_texts(&out)
            .into_iter()
            .find(|t| t.color == theme::RANK_COLOR && t.text == "1")
            .unwrap_or_else(|| panic!("rank 1 not painted at {size:?}"));
        click_at(
            &mut app,
            &ctx,
            size,
            rank_one.rect.center(),
            egui::PointerButton::Primary,
        );
        assert_eq!(
            app.selected_item_id.as_deref(),
            Some("top0"),
            "click on rank 1 did not open the first title at {size:?}"
        );
    }
}

// f. gaps and padding at both sizes.
#[test]
fn test_gaps_row_padding_row_error_and_film() {
    for size in sizes() {
        let pad = theme::page_padding(size.x);
        let ctx = home_ctx();
        let a = poster_test_item("a0", "movie", "Titolo A", "/p/a0.png");
        let b = poster_test_item("b0", "movie", "Titolo B", "/p/b0.png");
        let mut app = make_home_app(
            vec![("ca", "Prima"), ("cb", "Seconda")],
            vec![("ca", vec![a]), ("cb", vec![b])],
        );
        let _ = settle_frames(&mut app, &ctx, size, 2);
        // Scroll down so both row headers are visible at 900x560.
        let center = Pos2::new(size.x * 0.5, size.y * 0.5);
        let _ = frame(&mut app, &ctx, size, vec![egui::Event::PointerMoved(center)]);
        let _ = frame(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -300.0),
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let out = settle_frames(&mut app, &ctx, size, 20);
        let texts = shape_texts(&out);
        let h1 = texts
            .iter()
            .find(|t| t.text == "Prima")
            .unwrap_or_else(|| panic!("row 1 header not painted at {size:?}"));
        let h2 = texts
            .iter()
            .find(|t| t.text == "Seconda")
            .unwrap_or_else(|| panic!("row 2 header not painted at {size:?}"));
        let h1_top = h1.rect.center().y - theme::MIN_HIT * 0.5;
        let h2_top = h2.rect.center().y - theme::MIN_HIT * 0.5;
        let row_h = catalog_row_h(size);
        assert!(
            (h2_top - (h1_top + row_h + theme::SECTION_GAP)).abs() <= 0.8,
            "gap between rows at {size:?}: {} != SECTION_GAP ({} vs {})",
            h2_top - (h1_top + row_h),
            h1_top,
            h2_top
        );
        for h in [h1, h2] {
            assert!(
                (h.rect.left() - pad).abs() <= 0.5,
                "header left {} != padding {pad} at {size:?}",
                h.rect.left()
            );
        }
        let cards = surface_card_rects(&out, size);
        assert!(!cards.is_empty(), "no cards painted at {size:?}");
        let min_top = cards
            .iter()
            .map(|r| r.top())
            .fold(f32::INFINITY, f32::min);
        let first = cards
            .iter()
            .find(|r| (r.top() - min_top).abs() < 0.5)
            .unwrap();
        assert!(
            (first.left() - pad).abs() <= 0.5,
            "first card left {} != padding {pad} at {size:?}",
            first.left()
        );

        // Row error left edge matches the page padding.
        let ctx = home_ctx();
        let good = poster_test_item("good0", "movie", "Titolo Buono", "/p/good0.png");
        let mut app = make_home_app(
            vec![("rotto", "Rotto"), ("buono", "Buono")],
            vec![("buono", vec![good])],
        );
        app.catalog_errors.insert("rotto".into(), "Non risponde.".into());
        let out = settle_frames(&mut app, &ctx, size, 2);
        let err = shape_texts(&out)
            .into_iter()
            .find(|t| t.text.contains("Impossibile caricare il catalogo \"Rotto\""))
            .unwrap_or_else(|| panic!("row error not painted at {size:?}"));
        assert!(
            (err.rect.left() - pad).abs() <= 0.5,
            "row error left {} != padding {pad} at {size:?}",
            err.rect.left()
        );

        // Film page: title, error and first card all at the page padding.
        let ctx = home_ctx();
        let item = poster_test_item("film0", "movie", "Card Film", "/p/film0.png");
        let mut app = make_home_app(vec![("fm", "Film popolari")], vec![]);
        app.nav = NavFilter::Movies;
        app.page_titles.add(&[item]);
        app.catalog_errors.insert("fm".into(), "Non risponde.".into());
        let out = settle_frames(&mut app, &ctx, size, 2);
        let texts = shape_texts(&out);
        let title = texts
            .iter()
            .filter(|t| t.text == "Film" && t.rect.top() >= theme::TOP_BAR_HEIGHT)
            .max_by(|a, b| a.rect.top().partial_cmp(&b.rect.top()).unwrap())
            .unwrap_or_else(|| panic!("page title not painted at {size:?}"));
        assert!(
            (title.rect.left() - pad).abs() <= 0.5,
            "page title left {} != padding {pad} at {size:?}",
            title.rect.left()
        );
        let err = shape_texts(&out)
            .into_iter()
            .find(|t| t.text.contains("Impossibile caricare il catalogo \"Film popolari\""))
            .unwrap_or_else(|| panic!("film error not painted at {size:?}"));
        assert!(
            (err.rect.left() - pad).abs() <= 0.5,
            "film error left {} != padding {pad} at {size:?}",
            err.rect.left()
        );
        let card = card_rect_in(&out).expect("film card not painted");
        assert!(
            (card.left() - pad).abs() <= 0.5,
            "film first card left {} != padding {pad} at {size:?}",
            card.left()
        );
    }
}

// g. row title opens the catalog window; placeholder title does nothing.
#[test]
fn test_row_title_opens_catalog_placeholder_does_nothing() {
    for size in sizes() {
        let ctx = home_ctx();
        let item = poster_test_item("row0", "movie", "Film Uno", "/p/row0.png");
        let mut app = make_home_app(
            vec![("c0", "Catalogo S")],
            vec![("c0", vec![item])],
        );
        let out = settle_frames(&mut app, &ctx, size, 2);
        let title = shape_texts(&out)
            .into_iter()
            .find(|t| t.text == "Catalogo S")
            .expect("row title not painted");
        click_at(
            &mut app,
            &ctx,
            size,
            title.rect.center(),
            egui::PointerButton::Primary,
        );
        assert_eq!(
            app.catalog_modal,
            Some(("c0".to_string(), "Catalogo S".to_string())),
            "click on an arrived row title did not open the catalog at {size:?}"
        );

        // Placeholder title: not clickable.
        let ctx = home_ctx();
        let mut app = make_home_app(vec![("ph", "Segnaposto")], vec![]);
        let out = settle_frames(&mut app, &ctx, size, 2);
        let title = shape_texts(&out)
            .into_iter()
            .find(|t| t.text == "Segnaposto")
            .expect("placeholder title not painted");
        click_at(
            &mut app,
            &ctx,
            size,
            title.rect.center(),
            egui::PointerButton::Primary,
        );
        assert_eq!(
            app.catalog_modal, None,
            "click on a placeholder title opened the catalog at {size:?}"
        );
    }
}

fn draw_grid_frame_events(
    ctx: &egui::Context,
    size: Vec2,
    pad: f32,
    scroll: f32,
    events: Vec<egui::Event>,
    items: &[CatalogItem],
    shelf: &mut ImageShelf,
) -> egui::FullOutput {
    let out = run_frame(ctx, size, events, |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                ui.set_clip_rect(Rect::from_min_size(Pos2::ZERO, size));
                egui::ScrollArea::vertical()
                    .id_salt("grid_menu_test")
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                    .vertical_scroll_offset(scroll)
                    .show(ui, |ui| {
                        let _ = draw_poster_grid(ui, items, shelf, &mut PosterLabels::new(), pad, false);
                    });
            });
    });
    let _ = shelf.end_frame(false);
    out
}

// h. a 1000-title grid keeps formula positions and total height at top, middle and end.
#[test]
fn test_large_grid_card_rects_and_total_height_match_formula() {
    let ctx = home_ctx();
    let items: Vec<CatalogItem> = (0..1000)
        .map(|i| {
            poster_test_item(
                &format!("big{i:04}"),
                "movie",
                &format!("Titolo {i:04}"),
                &format!("/p/big{i:04}.png"),
            )
        })
        .collect();
    for size in sizes() {
        let clip = Rect::from_min_size(Pos2::ZERO, size);
        let pad = theme::page_padding(size.x);
        let gap = theme::POSTER_GAP_DESKTOP;
        let poster = theme::poster_size(size);
        let avail = (size.x - pad * 2.0).max(240.0);
        let cols = ((avail + gap) / (poster.x + gap))
            .floor()
            .max(2.0) as usize;
        let card_w = ((avail - gap * (cols.saturating_sub(1) as f32)) / cols as f32)
            .floor()
            .max(140.0);
        let poster_h = (card_w * poster.y / poster.x).round();
        let pitch = poster_h + gap;
        let lines = items.len().div_ceil(cols);
        let total_height = lines as f32 * pitch;
        let max_scroll = (total_height - size.y).max(0.0);
        let near = crate::ui::near_rect_for(clip, NEAR_CARDS_W, crate::ui::NEAR_AHEAD_VIEW);
        for (label, scroll) in [
            ("top", 0.0_f32),
            ("middle", max_scroll * 0.5),
            ("end", max_scroll),
        ] {
            let mut shelf = ImageShelf::new();
            let (out, height) =
                draw_grid_frame(&ctx, size, clip, pad, Some(scroll), &items, &mut shelf);
            assert!(
                (height - total_height).abs() <= 0.5,
                "{label} at {size:?}: height {height} != {total_height}"
            );
            let card_rect = |i: usize| {
                let row = i / cols;
                let col = i % cols;
                Rect::from_min_size(
                    Pos2::new(
                        pad + col as f32 * (card_w + gap),
                        row as f32 * pitch - scroll,
                    ),
                    Vec2::new(card_w, poster_h),
                )
            };
            let mut expected: Vec<Rect> = (0..items.len())
                .map(card_rect)
                .filter(|rect| rect.intersects(clip))
                .collect();
            let (rects, _) = collect_output(&out);
            let mut painted: Vec<Rect> = rects
                .iter()
                .filter(|r| {
                    r.fill == theme::SURFACE
                        && (r.rect.width() - card_w).abs() <= 0.01
                        && (r.rect.height() - poster_h).abs() <= 0.01
                })
                .map(|r| r.rect)
                .collect();
            let by_pos = |a: &Rect, b: &Rect| {
                a.top()
                    .partial_cmp(&b.top())
                    .unwrap()
                    .then(a.left().partial_cmp(&b.left()).unwrap())
            };
            expected.sort_by(by_pos);
            painted.sort_by(by_pos);
            assert_eq!(
                painted.len(),
                expected.len(),
                "{label} at {size:?}: painted {} cards, expected {}",
                painted.len(),
                expected.len()
            );
            for (got, want) in painted.iter().zip(expected.iter()) {
                assert!(
                    (got.min - want.min).length() <= 0.01
                        && (got.max - want.max).length() <= 0.01,
                    "{label} at {size:?}: card {got:?} != {want:?}"
                );
            }
            let expected_wanted = expected_wanted_order(
                &(0..items.len())
                    .map(|i| (format!("big{i:04}"), card_rect(i)))
                    .collect::<Vec<_>>(),
                clip,
                near,
            );
            assert_eq!(
                poster_wanted(&shelf),
                expected_wanted,
                "{label} at {size:?}: near cards differ"
            );
        }
    }
}

// i. a right-click menu stays open after a small scroll crosses a near boundary.
#[test]
fn test_right_click_menu_stays_open_after_small_scroll_across_near_boundary() {
    let ctx = home_ctx();
    let size = Vec2::new(1000.0, 700.0);
    let pad = theme::page_padding(size.x);
    let gap = theme::POSTER_GAP_DESKTOP;
    let poster = theme::poster_size(size);
    let avail = (size.x - pad * 2.0).max(240.0);
    let cols = ((avail + gap) / (poster.x + gap))
        .floor()
        .max(2.0) as usize;
    let card_w = ((avail - gap * (cols.saturating_sub(1) as f32)) / cols as f32)
        .floor()
        .max(140.0);
    let poster_h = (card_w * poster.y / poster.x).round();
    let pitch = poster_h + gap;
    let items: Vec<CatalogItem> = (0..100)
        .map(|i| {
            poster_test_item(
                &format!("menu{i:02}"),
                "movie",
                &format!("Menu {i:02}"),
                &format!("/p/menu{i:02}.png"),
            )
        })
        .collect();
    let scroll_before = 700.0_f32;
    let scroll_after = 600.0_f32;
    let mut shelf = ImageShelf::new();
    let card_row3 = Rect::from_min_size(
        Pos2::new(pad, 3.0 * pitch - scroll_before),
        Vec2::new(card_w, poster_h),
    );
    let click = card_row3.center();
    let _ = draw_grid_frame_events(
        &ctx,
        size,
        pad,
        scroll_before,
        vec![egui::Event::PointerMoved(click)],
        &items,
        &mut shelf,
    );
    assert!(
        !poster_wanted(&shelf).iter().any(|id| id == "menu00"),
        "row 0 already near at scroll {scroll_before}"
    );
    for pressed in [true, false] {
        let _ = draw_grid_frame_events(
            &ctx,
            size,
            pad,
            scroll_before,
            vec![egui::Event::PointerButton {
                pos: click,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }],
            &items,
            &mut shelf,
        );
    }
    let mut menu_open = false;
    for _ in 0..5 {
        let out = draw_grid_frame_events(
            &ctx,
            size,
            pad,
            scroll_before,
            vec![],
            &items,
            &mut shelf,
        );
        if shape_texts(&out)
            .iter()
            .any(|t| t.text == "Aggiungi ai preferiti")
        {
            menu_open = true;
            break;
        }
    }
    assert!(menu_open, "context menu did not open");
    let out_after = draw_grid_frame_events(
        &ctx,
        size,
        pad,
        scroll_after,
        vec![],
        &items,
        &mut shelf,
    );
    let wanted_after = poster_wanted(&shelf);
    assert!(
        wanted_after.iter().any(|id| id == "menu00"),
        "row 0 did not enter near at scroll {scroll_after}: {wanted_after:?}"
    );
    assert!(
        wanted_after.iter().any(|id| id == "menu15"),
        "right-clicked card row is not drawn: {wanted_after:?}"
    );
    assert!(
        shape_texts(&out_after)
            .iter()
            .any(|t| t.text == "Aggiungi ai preferiti"),
        "context menu closed after a small scroll"
    );
}

fn poster_card_rects(out: &egui::FullOutput) -> Vec<Rect> {
    let (rects, _) = collect_output(out);
    let mut found: Vec<Rect> = rects
        .iter()
        .filter(|r| {
            r.fill == theme::SURFACE
                && r.rect.width() >= 100.0
                && r.rect.height() >= 150.0
                && (r.rect.width() / r.rect.height() - 2.0 / 3.0).abs() < 0.02
        })
        .map(|r| r.rect)
        .collect();
    found.sort_by(|a, b| {
        a.top()
            .partial_cmp(&b.top())
            .unwrap()
            .then(a.left().partial_cmp(&b.left()).unwrap())
    });
    found
}

// j. posters are at least 212 wide and grow with the window on rows, placeholders and grids.
#[test]
fn test_poster_sizes_grow_with_window_on_rows_placeholders_and_grid() {
    let ctx = home_ctx();
    let items: Vec<CatalogItem> = (0..30)
        .map(|i| {
            poster_test_item(
                &format!("size{i:02}"),
                "movie",
                &format!("Card {i:02}"),
                &format!("/p/size{i:02}.png"),
            )
        })
        .collect();
    for size in [
        Vec2::new(900.0, 560.0),
        Vec2::new(1920.0, 1080.0),
        Vec2::new(2560.0, 1440.0),
    ] {
        let poster = theme::poster_size(size);
        assert!(
            poster.x >= theme::POSTER_W && poster.x >= 212.0,
            "poster base at {size:?}: {poster:?}"
        );
        let clip = Rect::from_min_size(Pos2::ZERO, size);
        for (label, items_opt) in [("row", Some(items.as_slice())), ("placeholder", None)] {
            let mut shelf = ImageShelf::new();
            let mut offsets = HashMap::new();
            let (out, _, height) = draw_row_frame(
                &ctx,
                size,
                clip,
                vec![],
                items_opt,
                false,
                "sizerow",
                &mut shelf,
                &mut offsets,
            );
            let want_h = catalog_row_h(size);
            assert!(
                (height - want_h).abs() <= 0.5,
                "{label} row height at {size:?}: {height} != {want_h}"
            );
            let cards = poster_card_rects(&out);
            assert!(!cards.is_empty(), "{label} row painted no cards at {size:?}");
            for card in &cards {
                assert!(
                    card.width() >= poster.x - 0.5 && card.width() >= 212.0,
                    "{label} card width {} < {} at {size:?}",
                    card.width(),
                    poster.x
                );
            }
        }
        let pad = theme::page_padding(size.x);
        let mut shelf = ImageShelf::new();
        let (out, _) = draw_grid_frame(&ctx, size, clip, pad, None, &items, &mut shelf);
        let cards = poster_card_rects(&out);
        assert!(!cards.is_empty(), "grid painted no cards at {size:?}");
        for card in &cards {
            assert!(
                card.width() >= poster.x - 0.5 && card.width() >= 212.0,
                "grid card width {} < {} at {size:?}",
                card.width(),
                poster.x
            );
        }
    }
}

// k. a row at 2560x1440 shows fewer whole cards than the old 188-wide pitch allowed.
#[test]
fn test_row_shows_fewer_whole_cards_at_large_window() {
    let ctx = home_ctx();
    let size = Vec2::new(2560.0, 1440.0);
    let clip = Rect::from_min_size(Pos2::ZERO, size);
    let items: Vec<CatalogItem> = (0..30)
        .map(|i| {
            poster_test_item(
                &format!("wide{i:02}"),
                "movie",
                &format!("Card {i:02}"),
                &format!("/p/wide{i:02}.png"),
            )
        })
        .collect();
    let mut shelf = ImageShelf::new();
    let mut offsets = HashMap::new();
    let (out, _, height) = draw_row_frame(
        &ctx,
        size,
        clip,
        vec![],
        Some(&items),
        false,
        "widerow",
        &mut shelf,
        &mut offsets,
    );
    assert!(
        (height - catalog_row_h(size)).abs() <= 0.5,
        "row height {height} != {}",
        catalog_row_h(size)
    );
    let cards = surface_card_rects(&out, size);
    let whole = cards
        .iter()
        .filter(|r| {
            r.left() >= -0.5
                && r.right() <= size.x + 0.5
                && r.top() >= -0.5
                && r.bottom() <= size.y + 0.5
        })
        .count();
    let old_limit = (2560.0 - 64.0 + 14.0) / (188.0 + 14.0);
    assert!(
        whole > 0 && (whole as f32) < old_limit,
        "whole cards at 2560x1440: {whole}, expected fewer than {old_limit}"
    );
}

// l. the open catalog window grows with a large window and its cards grow too.
#[test]
fn test_open_catalog_grows_with_large_window() {
    let ctx = home_ctx();
    let size = Vec2::new(2560.0, 1440.0);
    let items: Vec<CatalogItem> = (0..60)
        .map(|i| {
            poster_test_item(
                &format!("bigcat{i:02}"),
                "movie",
                &format!("Titolo {i:02}"),
                &format!("/p/bigcat{i:02}.png"),
            )
        })
        .collect();
    let mut app = make_home_app(vec![("cat", "Catalogo")], vec![("cat", items)]);
    app.catalog_modal = Some(("cat".into(), "Catalogo".into()));
    let mut out = run_frame(&ctx, size, vec![], |ctx| app.render_catalog_modal(ctx));
    for _ in 0..5 {
        out = run_frame(&ctx, size, vec![], |ctx| app.render_catalog_modal(ctx));
    }
    let (rects, _) = collect_output(&out);
    let panel = rects
        .iter()
        .filter(|r| {
            r.fill.a() == 255
                && r.rect.width() > 200.0
                && r.rect.height() > 150.0
                && !(r.rect.width() >= size.x - 0.5 && r.rect.height() >= size.y - 0.5)
        })
        .map(|r| r.rect)
        .max_by(|a, b| a.area().partial_cmp(&b.area()).unwrap())
        .expect("catalog panel not painted");
    assert!(
        (panel.width() - 2099.0).abs() <= 1.0,
        "catalog panel width {} != 2099 at {size:?}",
        panel.width()
    );
    assert!(
        (panel.height() - 1296.0).abs() <= 1.0,
        "catalog panel height {} != 1296 at {size:?}",
        panel.height()
    );
    let cards: Vec<Rect> = rects
        .iter()
        .filter(|r| {
            let w = r.rect.width();
            let h = r.rect.height();
            w >= 150.0
                && h >= 200.0
                && (w / h - 2.0 / 3.0).abs() < 0.03
                && r.rect.right() <= panel.right() + 0.5
                && r.rect.left() >= panel.left() - 0.5
                && r.rect.bottom() > panel.top()
                && r.rect.top() < panel.bottom()
        })
        .map(|r| r.rect)
        .collect();
    assert!(!cards.is_empty(), "open catalog painted no cards at {size:?}");
    for card in &cards {
        assert!(
            card.width() >= 320.0 - 0.5,
            "open catalog card width {} < 320 at {size:?}",
            card.width()
        );
    }
}
