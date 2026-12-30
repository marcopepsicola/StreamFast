use std::cell::Cell;

use eframe::egui::{self, Pos2, Rect, Vec2};

use crate::theme::*;

use super::paint::{paint_soft_fade, FadeSide};
use super::test_kit::*;
use super::*;

#[test]
fn test_hero_rect_text_stack_and_no_picture() {
    let ctx = egui::Context::default();
    let first = Cell::new(Rect::NOTHING);
    let second = Cell::new(Rect::NOTHING);
    let called = Cell::new(false);
    let height = 400.0;
    let (rect, out) = run_ui(&ctx, vec![], |ui| {
        hero(ui, height, 32.0, None, |ui| {
            called.set(true);
            let (r1, _) = ui.allocate_exact_size(Vec2::new(120.0, 20.0), egui::Sense::hover());
            first.set(r1);
            let (r2, _) = ui.allocate_exact_size(Vec2::new(120.0, 20.0), egui::Sense::hover());
            second.set(r2);
        })
    });
    assert!(called.get(), "visible hero must call the closure");
    assert!((rect.height() - height).abs() < 1e-3);
    assert!((rect.width() - 1280.0).abs() < 1e-3);
    let r1 = first.get();
    let r2 = second.get();
    assert!(
        r2.max.y <= r1.min.y + 0.01,
        "last-added {r2:?} must end above first {r1:?}"
    );
    assert!(
        (r1.max.y - (rect.bottom() - 16.0)).abs() < 0.01,
        "first part {} not at the bottom inset 16",
        r1.max.y
    );
    let shapes = shapes_of(&out);
    assert!(
        shapes
            .iter()
            .any(|s| matches!(s, egui::Shape::Rect(r) if r.fill == BG && r.rect == rect)),
        "hero background missing"
    );
    let meshes = shapes
        .iter()
        .filter(|s| matches!(s, egui::Shape::Mesh(_)))
        .count();
    assert_eq!(meshes, 0, "no picture must paint no mesh");
}

#[test]
fn test_hero_picture_rect_fades_and_out_of_view() {
    let ctx = egui::Context::default();
    let tex = ctx.load_texture(
        "hero_art",
        egui::ColorImage::new([4, 4], BG),
        egui::TextureOptions::LINEAR,
    );
    let height = 400.0;
    let (rect, out) = run_ui(&ctx, vec![], |ui| {
        hero(ui, height, 32.0, Some(&tex), |_ui| {})
    });
    let shapes = shapes_of(&out);
    let pic = shapes
        .iter()
        .find_map(|s| match s {
            egui::Shape::Rect(r) if r.fill_texture_id == tex.id() => Some(r.rect),
            _ => None,
        })
        .expect("picture rect");
    assert!(
        (pic.right() - rect.right()).abs() < 0.01,
        "picture right {} must end at hero right {}",
        pic.right(),
        rect.right()
    );
    assert!(pic.left() >= rect.left() - 0.01, "picture starts left of hero");
    let expected_w = (rect.width() * 0.66)
        .max(height * 16.0 / 9.0)
        .min(rect.width());
    assert!((pic.width() - expected_w).abs() < 0.01);
    assert!((pic.height() - height).abs() < 0.01);
    let meshes: Vec<Rect> = shapes
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Mesh(m) => Some(m.calc_bounds()),
            _ => None,
        })
        .collect();
    assert_eq!(meshes.len(), 3, "expected the three fades");
    for m in meshes {
        assert!(
            m.min.x >= pic.left() - 0.01
                && m.max.x <= pic.right() + 0.01
                && m.min.y >= pic.top() - 0.01
                && m.max.y <= pic.bottom() + 0.01,
            "fade {m:?} outside picture rect {pic:?}"
        );
    }

    let ctx2 = egui::Context::default();
    let called = Cell::new(false);
    let mut hero_rect = Rect::NOTHING;
    let (_, out_scroll) = run_ui(&ctx2, vec![], |ui| {
        egui::ScrollArea::vertical()
            .max_height(120.0)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.add_space(400.0);
                hero_rect = hero(ui, 300.0, 32.0, None, |_ui| {
                    called.set(true);
                });
            });
    });
    assert!(!called.get(), "out-of-view hero must not call the closure");
    assert!((hero_rect.height() - 300.0).abs() < 1e-3);
    assert!(hero_rect.top() > 120.0);
    for shape in shapes_of(&out_scroll) {
        let vb = shape.visual_bounding_rect();
        if vb.is_positive() {
            assert!(
                !vb.intersects(hero_rect),
                "out-of-view hero painted {shape:?} at {vb:?}"
            );
        }
    }
}

#[test]
fn test_paint_soft_fade_end_colours_for_each_side() {
    let rect = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(200.0, 100.0));
    for side in [FadeSide::Left, FadeSide::Top, FadeSide::Bottom] {
        let ctx = egui::Context::default();
        let (_, out) = run_ui(&ctx, vec![], |ui| {
            let painter = ui.painter().clone();
            paint_soft_fade(&painter, rect, side, BG);
        });
        let shapes = shapes_of(&out);
        let mesh = shapes
            .iter()
            .find_map(|s| match s {
                egui::Shape::Mesh(m) => Some(m),
                _ => None,
            })
            .expect("one fade mesh");
        assert_eq!(mesh.vertices.len(), 50, "24 strips = 25 edges x 2");
        assert_eq!(mesh.indices.len(), 144, "24 strips x 2 triangles x 3");
        for v in &mesh.vertices {
            let at_opaque = match side {
                FadeSide::Left => (v.pos.x - rect.left()).abs() < 0.001,
                FadeSide::Top => (v.pos.y - rect.top()).abs() < 0.001,
                FadeSide::Bottom => (v.pos.y - rect.bottom()).abs() < 0.001,
            };
            let at_clear = match side {
                FadeSide::Left => (v.pos.x - rect.right()).abs() < 0.001,
                FadeSide::Top => (v.pos.y - rect.bottom()).abs() < 0.001,
                FadeSide::Bottom => (v.pos.y - rect.top()).abs() < 0.001,
            };
            if at_opaque {
                assert_eq!(v.color, BG, "opaque end colour on {side:?}");
            }
            if at_clear {
                assert_eq!(v.color.a(), 0, "clear end must have alpha 0 on {side:?}");
            }
        }
    }
}

#[test]
fn test_hero_name_one_row_or_two_wrapped_rows() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let _ = run_ui(&ctx, vec![], |_ui| {});
    let (short, _) = run_ui(&ctx, vec![], |ui| hero_name(ui, "Film", 400.0));
    assert_eq!(short.rows.len(), 1);
    assert_eq!(short.job.sections[0].format.font_id.size, FONT_HERO_TITLE);
    assert!(
        (short.job.sections[0].format.extra_letter_spacing + 0.5).abs() < 1e-4,
        "short title needs -0.5 letter spacing"
    );
    assert!(short.size().x <= 400.0 + 1e-3);

    let ninety = "N".repeat(90);
    for max_w in [180.0_f32, 320.0, 400.0] {
        let (g, _) = run_ui(&ctx, vec![], |ui| hero_name(ui, &ninety, max_w));
        assert_eq!(g.rows.len(), 2, "90-letter name rows at max_w {max_w}");
        assert_eq!(
            g.job.sections[0].format.font_id.size,
            FONT_HERO_TITLE_LONG
        );
        assert!(g.elided, "long name must elide at max_w {max_w}");
        assert!(
            g.size().x <= max_w + 1e-3,
            "galley width {} exceeds max_w {max_w}",
            g.size().x
        );
    }

    let spaced = "Il titolo lunghissimo di un film davvero molto ma molto lungo";
    for max_w in [160.0_f32, 280.0, 520.0] {
        let (g, _) = run_ui(&ctx, vec![], |ui| hero_name(ui, spaced, max_w));
        assert!(g.rows.len() <= 2, "at most 2 rows at max_w {max_w}");
        assert!(
            g.size().x <= max_w + 1e-3,
            "galley width {} exceeds max_w {max_w}",
            g.size().x
        );
    }
}

#[test]
fn test_poster_name_hover_focus_rows_and_progress() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    ctx.style_mut(|s| s.interaction.tooltip_delay = 1000.0);
    let _ = run_ui(&ctx, vec![], |_ui| {});
    let size = Vec2::new(POSTER_W, POSTER_H);
    let title = "Film d'autore";
    let mut render = |ui: &mut egui::Ui| poster_card(ui, size, BG, SURFACE, title, None);
    let (r0, out0) = run_ui(&ctx, vec![], &mut render);
    assert!(
        text_shape(&clipped_shapes_of(&out0), title).is_none(),
        "name must not show at rest"
    );
    let (rh, out_h) = run_ui(
        &ctx,
        vec![egui::Event::PointerMoved(r0.rect.center())],
        &mut render,
    );
    assert!(rh.hovered());
    let shapes_h = clipped_shapes_of(&out_h);
    let t = text_shape(&shapes_h, title).expect("name on hover");
    assert_eq!(family_of(&shapes_h, title), crate::theme::semi_family(&ctx));
    assert!(
        (t.pos.x - (rh.rect.left() + CARD_NAME_PAD)).abs() < 0.01,
        "name left {} not at inset {}",
        t.pos.x,
        rh.rect.left() + CARD_NAME_PAD
    );
    let bottom = t.pos.y + t.galley.size().y;
    assert!(
        (bottom - (rh.rect.bottom() - CARD_NAME_PAD)).abs() < 0.01,
        "name bottom {bottom} not {} above picture bottom",
        CARD_NAME_PAD
    );
    assert_shapes_inside(&out_h, rh.rect, "poster hover name");

    rh.request_focus();
    let (rf, out_f) = run_ui(&ctx, vec![egui::Event::PointerGone], &mut render);
    assert!(rf.has_focus());
    assert!(
        text_shape(&clipped_shapes_of(&out_f), title).is_some(),
        "name must show on focus"
    );

    let long = "Nome lunghissimo ".repeat(20);
    let mut render_long = |ui: &mut egui::Ui| poster_card(ui, size, BG, SURFACE, &long, None);
    let (rl0, _) = run_ui(&ctx, vec![], &mut render_long);
    let (_, out_l) = run_ui(
        &ctx,
        vec![egui::Event::PointerMoved(rl0.rect.center())],
        &mut render_long,
    );
    let shapes_l = clipped_shapes_of(&out_l);
    let tl = text_shape(&shapes_l, &long).expect("long name on hover");
    assert!(
        tl.galley.rows.len() <= 3,
        "poster name used {} rows",
        tl.galley.rows.len()
    );
    assert!(tl.galley.elided, "long poster name must elide");
    assert_shapes_inside(&out_l, rl0.rect, "poster hover long name");

    let ctx_some = egui::Context::default();
    let (_, out_some) = run_ui(&ctx_some, vec![], |ui| {
        poster_card(ui, size, BG, SURFACE, "Film", Some(0.5));
    });
    let shapes_some = clipped_shapes_of(&out_some);
    assert!(
        shapes_some
            .iter()
            .any(|(_, s)| matches!(s, egui::Shape::Rect(r) if r.fill == BAR_TRACK)),
        "Some progress must paint the track"
    );
    assert!(
        shapes_some
            .iter()
            .any(|(_, s)| matches!(s, egui::Shape::Rect(r) if r.fill == ACCENT)),
        "Some progress must paint the fill"
    );
    let ctx_none = egui::Context::default();
    let (_, out_none) = run_ui(&ctx_none, vec![], |ui| {
        poster_card(ui, size, BG, SURFACE, "Film", None);
    });
    let shapes_none = clipped_shapes_of(&out_none);
    assert!(
        !shapes_none
            .iter()
            .any(|(_, s)| matches!(s, egui::Shape::Rect(r) if r.fill == BAR_TRACK)),
        "None progress must not paint the track"
    );
    assert!(
        !shapes_none
            .iter()
            .any(|(_, s)| matches!(s, egui::Shape::Rect(r) if r.fill == ACCENT)),
        "None progress must not paint the fill"
    );
}

#[test]
fn test_hero_height_at_viewport_heights() {
    assert_eq!(hero_height(560.0), 320.0);
    assert_eq!(hero_height(760.0), 403.0);
    assert_eq!(hero_height(1080.0), 572.0);
    assert_eq!(hero_height(2000.0), 580.0);
}
