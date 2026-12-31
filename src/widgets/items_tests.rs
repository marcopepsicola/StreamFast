use std::cell::{Cell, RefCell};
use std::rc::Rc;

use eframe::egui::{self, Color32, CursorIcon, FontId, Pos2, Rect, Rounding, Sense, Vec2};

use crate::theme::*;

use super::items::*;
use super::secondary_button;
use super::test_kit::*;

const TOL: f32 = 0.05;

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() <= TOL
}

fn screen(w: f32, h: f32) -> Rect {
    Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h))
}

fn disabled<R>(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let mut out = None;
    ui.add_enabled_ui(false, |ui| {
        out = Some(f(ui));
    });
    out.expect("disabled contents ran")
}

fn solid(color: egui::epaint::ColorMode) -> Option<Color32> {
    match color {
        egui::epaint::ColorMode::Solid(c) => Some(c),
        _ => None,
    }
}

fn collect_colors(shape: &egui::Shape, out: &mut Vec<Color32>) {
    match shape {
        egui::Shape::Vec(v) => {
            for s in v {
                collect_colors(s, out);
            }
        }
        egui::Shape::Circle(c) => {
            out.push(c.fill);
            out.push(c.stroke.color);
        }
        egui::Shape::LineSegment { stroke, .. } => {
            if let Some(c) = solid(stroke.color.clone()) {
                out.push(c);
            }
        }
        egui::Shape::Path(p) => {
            out.push(p.fill);
            if let Some(c) = solid(p.stroke.color.clone()) {
                out.push(c);
            }
        }
        egui::Shape::Rect(r) => {
            out.push(r.fill);
            out.push(r.stroke.color);
        }
        egui::Shape::Text(t) => {
            for s in &t.galley.job.sections {
                out.push(s.format.color);
            }
            out.push(t.fallback_color);
            if let Some(c) = t.override_text_color {
                out.push(c);
            }
        }
        egui::Shape::Mesh(m) => {
            for v in &m.vertices {
                out.push(v.color);
            }
        }
        _ => {}
    }
}

fn assert_no_color(output: &egui::FullOutput, color: Color32) {
    let mut colors = Vec::new();
    for s in shapes_of(output) {
        collect_colors(&s, &mut colors);
    }
    assert!(
        colors.iter().all(|c| *c != color),
        "forbidden colour painted"
    );
}

fn has_rect(output: &egui::FullOutput, pred: impl Fn(&egui::epaint::RectShape) -> bool) -> bool {
    clipped_shapes_of(output)
        .into_iter()
        .any(|(_, s)| matches!(s, egui::Shape::Rect(r) if pred(&r)))
}

fn find_text<'a>(shapes: &'a [(Rect, egui::Shape)], text: &str) -> &'a egui::epaint::TextShape {
    shapes
        .iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Text(t) if t.galley.text() == text => Some(t),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing text {text:?}"))
}

fn font_of(t: &egui::epaint::TextShape) -> (f32, egui::FontFamily, Color32) {
    let f = &t.galley.job.sections[0].format;
    (f.font_id.size, f.font_id.family.clone(), f.color)
}

fn right_press(pos: Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Secondary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

// --------------------------------------------------------------- sidebar item

#[test]
fn sidebar_item_look_hover_active_and_ellipsis() {
    let ctx = egui::Context::default();
    let scr = screen(220.0, 80.0);
    let (r0, out0) = run_ui_at(&ctx, scr, vec![], |ui| sidebar_item(ui, "Home", false));
    assert!(approx(r0.rect.width(), 220.0), "w {:?}", r0.rect);
    assert!(approx(r0.rect.height(), SIDEBAR_ITEM_H), "h {:?}", r0.rect);
    let shapes = clipped_shapes_of(&out0);
    let t = find_text(&shapes, "Home");
    let (size, family, color) = font_of(t);
    assert!(approx(size, FONT_BODY));
    assert_eq!(family, egui::FontFamily::Proportional);
    assert_eq!(color, TEXT_MUTED);
    assert!(approx(t.pos.x, r0.rect.left() + ITEM_PAD));
    assert!(approx(t.pos.y + t.galley.size().y * 0.5, r0.rect.center().y));
    assert!(!has_rect(&out0, |r| r.fill == SURFACE_HOVER));
    assert!(!has_rect(&out0, |r| r.fill == SELECTION));
    assert!(!has_rect(&out0, |r| r.stroke.width > 0.0));
    assert_no_color(&out0, ACCENT);

    // Hover.
    let (_, out_h) = run_ui_at(
        &ctx,
        scr,
        vec![egui::Event::PointerMoved(r0.rect.center())],
        |ui| sidebar_item(ui, "Home", false),
    );
    assert!(has_rect(&out_h, |r| r.fill == SURFACE_HOVER
        && r.rounding == Rounding::same(RADIUS_BTN)
        && approx(r.rect.width(), 220.0)
        && approx(r.rect.height(), SIDEBAR_ITEM_H)));
    let shapes = clipped_shapes_of(&out_h);
    assert_eq!(font_of(find_text(&shapes, "Home")).2, TEXT_PRIMARY);
    assert_eq!(out_h.platform_output.cursor_icon, CursorIcon::PointingHand);
    assert_no_color(&out_h, ACCENT);

    // Active: SELECTION and the semi_bold family.
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    let _ = run_ui_at(&ctx, scr, vec![], |_| {});
    let (_, out_a) = run_ui_at(&ctx, scr, vec![], |ui| sidebar_item(ui, "Home", true));
    assert!(has_rect(&out_a, |r| r.fill == SELECTION
        && r.rounding == Rounding::same(RADIUS_BTN)
        && approx(r.rect.width(), 220.0)));
    let shapes = clipped_shapes_of(&out_a);
    let t = find_text(&shapes, "Home");
    let (size, family, color) = font_of(t);
    assert!(approx(size, FONT_BODY));
    assert_eq!(family, semi_family(&ctx));
    assert_eq!(family, egui::FontFamily::Name("inter_semi".into()));
    assert_eq!(color, TEXT_PRIMARY);
    assert_no_color(&out_a, ACCENT);

    // Long text is cut with an ellipsis.
    let ctx = egui::Context::default();
    let (_, out_e) = run_ui_at(&ctx, screen(110.0, 80.0), vec![], |ui| {
        sidebar_item(ui, "Un nome di sezione molto lungo", false)
    });
    assert!(
        clipped_shapes_of(&out_e).iter().any(|(_, s)| matches!(s,
            egui::Shape::Text(t) if t.galley.elided
        )),
        "sidebar text elided"
    );
    assert_no_color(&out_e, ACCENT);
}

#[test]
fn sidebar_item_click_keyboard_and_disabled() {
    let ctx = egui::Context::default();
    let mut render = |ui: &mut egui::Ui| sidebar_item(ui, "Home", false);
    let (r0, _) = run_ui(&ctx, vec![], &mut render);
    let clicked = click_at(&ctx, r0.rect.center(), &mut render);
    assert!(clicked.clicked(), "sidebar click");

    assert_focus_and_enter(|ui| sidebar_item(ui, "Home", false), "sidebar_item");
    let ctx_kb = egui::Context::default();
    let mut kb = |ui: &mut egui::Ui| sidebar_item(ui, "Home", false);
    let (r0, _) = run_ui(&ctx_kb, vec![], &mut kb);
    r0.request_focus();
    let (r1, _) = run_ui(&ctx_kb, vec![], &mut kb);
    assert!(r1.has_focus());
    let space = run_ui(&ctx_kb, vec![key_event(egui::Key::Space)], &mut kb).0;
    assert!(space.clicked(), "Space clicks sidebar item");

    // Disabled: only fades; no hover fill, hand cursor, ring or click.
    let ctx = egui::Context::default();
    let mut render = |ui: &mut egui::Ui| disabled(ui, |ui| sidebar_item(ui, "Home", false));
    let (r0, out0) = run_ui(&ctx, vec![], &mut render);
    assert!(!has_rect(&out0, |r| r.fill == SURFACE_HOVER || r.fill == SELECTION));
    assert_ne!(
        find_text(&clipped_shapes_of(&out0), "Home").fallback_color,
        TEXT_MUTED
    );
    let (r_h, out_h) = run_ui(
        &ctx,
        vec![egui::Event::PointerMoved(r0.rect.center())],
        &mut render,
    );
    assert!(!has_rect(&out_h, |r| r.fill == SURFACE_HOVER));
    assert!(!r_h.hovered(), "disabled sidebar no hover");
    assert_ne!(out_h.platform_output.cursor_icon, CursorIcon::PointingHand);
    let clicked = click_at(&ctx, r0.rect.center(), &mut render);
    assert!(!clicked.clicked(), "disabled sidebar click ignored");
    r0.request_focus();
    let (_, out_f) = run_ui(&ctx, vec![], &mut render);
    assert!(!has_focus_ring(&clipped_shapes_of(&out_f)));
    assert_no_color(&out_f, ACCENT);
}

// ------------------------------------------------------------------ list row

#[test]
fn list_row_size_padding_selection_hover_and_fill_under_contents() {
    let ctx = egui::Context::default();
    let scr = screen(300.0, 200.0);
    let (row, out) = run_ui_at(&ctx, scr, vec![], |ui| {
        list_row(ui, 40.0, false, |ui| ui.label("Titolo"))
    });
    assert!(approx(row.response.rect.width(), 300.0), "w {:?}", row.response.rect);
    assert!(approx(row.response.rect.height(), 40.0), "h {:?}", row.response.rect);
    let label_rect = row.inner.rect;
    assert!(approx(label_rect.left(), row.response.rect.left() + ITEM_PAD));
    assert!(approx(label_rect.center().y, row.response.rect.center().y));
    assert!(!has_rect(&out, |r| r.fill == SURFACE_HOVER || r.fill == SELECTION));
    assert_no_color(&out, ACCENT);

    // Right padding: a full-width child stays inside the padded rect.
    let ctx = egui::Context::default();
    let (row, _) = run_ui_at(&ctx, scr, vec![], |ui| {
        list_row(ui, 40.0, false, |ui| {
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 10.0), Sense::hover())
                .1
        })
    });
    let child = row.inner.rect;
    assert!(approx(child.left(), row.response.rect.left() + ITEM_PAD));
    assert!(approx(child.right(), row.response.rect.right() - ITEM_PAD));

    // Selected fill sits under the contents.
    let ctx = egui::Context::default();
    let (_, out_sel) = run_ui_at(&ctx, scr, vec![], |ui| {
        list_row(ui, 40.0, true, |ui| ui.label("Titolo"))
    });
    let shapes = clipped_shapes_of(&out_sel);
    let fill_idx = shapes
        .iter()
        .position(|(_, s)| {
            matches!(s, egui::Shape::Rect(r) if r.fill == SELECTION
                && r.rounding == Rounding::same(RADIUS_BTN)
                && approx(r.rect.width(), 300.0)
                && approx(r.rect.height(), 40.0))
        })
        .expect("selected fill");
    let text_idx = shapes
        .iter()
        .position(|(_, s)| matches!(s, egui::Shape::Text(t) if t.galley.text() == "Titolo"))
        .expect("row text");
    assert!(fill_idx < text_idx, "fill painted under contents");
    assert_no_color(&out_sel, ACCENT);

    // Hover fill.
    let ctx = egui::Context::default();
    let mut render = |ui: &mut egui::Ui| list_row(ui, 40.0, false, |ui| ui.label("Titolo"));
    let (r0, _) = run_ui_at(&ctx, scr, vec![], &mut render);
    let (_, out_h) = run_ui_at(
        &ctx,
        scr,
        vec![egui::Event::PointerMoved(r0.response.rect.center())],
        &mut render,
    );
    assert!(has_rect(&out_h, |r| r.fill == SURFACE_HOVER
        && r.rounding == Rounding::same(RADIUS_BTN)
        && approx(r.rect.width(), 300.0)));
    assert_eq!(out_h.platform_output.cursor_icon, CursorIcon::PointingHand);
    assert_no_color(&out_h, ACCENT);
}

#[test]
fn list_row_grows_with_tall_contents_and_centres_shorter() {
    let ctx = egui::Context::default();
    let scr = screen(300.0, 200.0);
    let (short, _) = run_ui_at(&ctx, scr, vec![], |ui| {
        list_row(ui, 40.0, false, |ui| {
            ui.allocate_exact_size(Vec2::new(20.0, 10.0), Sense::hover())
        })
    });
    assert!(approx(short.response.rect.height(), 40.0));
    assert!(approx(short.inner.1.rect.center().y, short.response.rect.center().y));

    let ctx = egui::Context::default();
    let (tall, out) = run_ui_at(&ctx, scr, vec![], |ui| {
        list_row(ui, 40.0, false, |ui| {
            ui.allocate_exact_size(Vec2::new(20.0, 90.0), Sense::hover())
        })
    });
    assert!(approx(tall.response.rect.height(), 90.0), "tall row {:?}", tall.response.rect);
    assert!(approx(tall.inner.1.rect.height(), 90.0));
    assert_no_color(&out, ACCENT);
}

#[test]
fn list_row_inner_button_clicks_alone_and_label_or_tag_clicks_row() {
    let ctx = egui::Context::default();
    let mut render = |ui: &mut egui::Ui| {
        list_row(ui, 48.0, false, |ui| {
            let btn = secondary_button(ui, "Vai", None);
            let lbl = ui.label("Etichetta");
            let tg = tag_strong(ui, "Tag");
            (btn, lbl, tg)
        })
    };
    let (first, out) = run_ui(&ctx, vec![], &mut render);
    assert_no_color(&out, ACCENT);
    let btn_rect = first.inner.0.rect;
    let lbl_rect = first.inner.1.rect;
    let tag_rect = first.inner.2.rect;

    // The inner button gets its own click, the row does not.
    let res = click_at(&ctx, btn_rect.center(), &mut render);
    assert!(res.inner.0.clicked(), "inner button clicked");
    assert!(!res.response.clicked(), "row not clicked on button");

    // A label click goes to the row.
    let res = click_at(&ctx, lbl_rect.center(), &mut render);
    assert!(res.response.clicked(), "row clicked on label");
    assert!(!res.inner.1.clicked());

    // A tag click goes to the row.
    let res = click_at(&ctx, tag_rect.center(), &mut render);
    assert!(res.response.clicked(), "row clicked on tag");
    assert!(!res.inner.2.clicked());

    // Hovering the button, label or tag keeps the row's hover fill.
    for pos in [btn_rect.center(), lbl_rect.center(), tag_rect.center()] {
        let (_, out) = run_ui(&ctx, vec![egui::Event::PointerMoved(pos)], &mut render);
        assert!(
            has_rect(&out, |r| r.fill == SURFACE_HOVER
                && r.rounding == Rounding::same(RADIUS_BTN)),
            "row hover fill at {pos:?}"
        );
        assert_no_color(&out, ACCENT);
    }
}

#[test]
fn list_row_keyboard_focus_and_enter() {
    assert_focus_and_enter(
        |ui| list_row(ui, 40.0, false, |ui| ui.label("Riga")).response,
        "list_row",
    );
    let ctx = egui::Context::default();
    let mut render = |ui: &mut egui::Ui| {
        list_row(ui, 40.0, false, |ui| ui.label("Riga")).response
    };
    let (r0, _) = run_ui(&ctx, vec![], &mut render);
    r0.request_focus();
    let (r1, _) = run_ui(&ctx, vec![], &mut render);
    assert!(r1.has_focus());
    let space = run_ui(&ctx, vec![key_event(egui::Key::Space)], &mut render).0;
    assert!(space.clicked(), "Space clicks list row");
}

#[test]
fn list_row_disabled() {
    let ctx = egui::Context::default();
    let mut render = |ui: &mut egui::Ui| {
        disabled(ui, |ui| list_row(ui, 40.0, false, |ui| ui.label("Riga")))
    };
    let (r0, out0) = run_ui(&ctx, vec![], &mut render);
    assert!(!has_rect(&out0, |r| r.fill == SURFACE_HOVER || r.fill == SELECTION));
    let (r_h, out_h) = run_ui(
        &ctx,
        vec![egui::Event::PointerMoved(r0.response.rect.center())],
        &mut render,
    );
    assert!(!has_rect(&out_h, |r| r.fill == SURFACE_HOVER));
    assert!(!r_h.response.hovered(), "disabled row no hover");
    assert_ne!(out_h.platform_output.cursor_icon, CursorIcon::PointingHand);
    let clicked = click_at(&ctx, r0.response.rect.center(), &mut render);
    assert!(!clicked.response.clicked(), "disabled row click ignored");
    r0.response.request_focus();
    let (_, out_f) = run_ui(&ctx, vec![], &mut render);
    assert!(!has_focus_ring(&clipped_shapes_of(&out_f)));

    // A disabled selected row only fades its fill.
    let ctx = egui::Context::default();
    let (_, out_sel) = run_ui(&ctx, vec![], |ui| {
        disabled(ui, |ui| list_row(ui, 40.0, true, |ui| ui.label("Riga")))
    });
    assert!(!has_rect(&out_sel, |r| r.fill == SELECTION));
    assert!(!has_rect(&out_sel, |r| r.fill == SURFACE_HOVER));
    assert_no_color(&out_sel, ACCENT);
}

// ------------------------------------------------------------------ menu item

#[test]
fn menu_item_look_width_hover_click_focus_and_disabled() {
    let ctx = egui::Context::default();
    let scr = screen(300.0, 120.0);
    let (r0, out0) = run_ui_at(&ctx, scr, vec![], |ui| menu_item(ui, "Voce"));
    assert!(approx(r0.rect.width(), 300.0), "fills available width {:?}", r0.rect);
    assert!(approx(r0.rect.height(), MIN_HIT));
    let shapes = clipped_shapes_of(&out0);
    let t = find_text(&shapes, "Voce");
    let (size, family, color) = font_of(t);
    assert!(approx(size, FONT_BODY));
    assert_eq!(family, egui::FontFamily::Proportional);
    assert_eq!(color, TEXT_PRIMARY);
    assert!(approx(t.pos.x, r0.rect.left() + ITEM_PAD));
    assert!(!has_rect(&out0, |r| r.fill == CONTROL_HOVER || r.fill == SELECTION));
    assert_no_color(&out0, ACCENT);

    // Hover fill.
    let mut render = |ui: &mut egui::Ui| menu_item(ui, "Voce");
    let (r, _) = run_ui_at(&ctx, scr, vec![], &mut render);
    let (_, out_h) = run_ui_at(
        &ctx,
        scr,
        vec![egui::Event::PointerMoved(r.rect.center())],
        &mut render,
    );
    assert!(has_rect(&out_h, |r| r.fill == CONTROL_HOVER
        && r.rounding == Rounding::same(RADIUS_CONTROL)
        && approx(r.rect.width(), 300.0)));
    assert_eq!(out_h.platform_output.cursor_icon, CursorIcon::PointingHand);
    assert_no_color(&out_h, ACCENT);

    // Wider than the available width: grows to its natural width.
    let ctx = egui::Context::default();
    let narrow = screen(40.0, 120.0);
    let (long, _) = run_ui_at(&ctx, narrow, vec![], |ui| menu_item(ui, "Voce molto lunga"));
    assert!(long.rect.width() > 40.0, "natural width {:?}", long.rect);
    let (short, _) = run_ui_at(&ctx, narrow, vec![], |ui| menu_item(ui, "Si"));
    assert!(approx(short.rect.width(), 40.0), "short fills available {:?}", short.rect);

    // Click.
    let ctx = egui::Context::default();
    let mut render = |ui: &mut egui::Ui| menu_item(ui, "Voce");
    let (r0, _) = run_ui(&ctx, vec![], &mut render);
    let res = click_at(&ctx, r0.rect.center(), &mut render);
    assert!(res.clicked(), "menu item click");

    // Keyboard.
    assert_focus_and_enter(|ui| menu_item(ui, "Voce"), "menu_item");
    let ctx_kb = egui::Context::default();
    let mut kb = |ui: &mut egui::Ui| menu_item(ui, "Voce");
    let (rk, _) = run_ui_at(&ctx_kb, scr, vec![], &mut kb);
    rk.request_focus();
    let _ = run_ui_at(&ctx_kb, scr, vec![], &mut kb);
    let space = run_ui_at(&ctx_kb, scr, vec![key_event(egui::Key::Space)], &mut kb).0;
    assert!(space.clicked(), "Space clicks menu item");

    // Disabled: only fades; no hover fill, cursor, ring or click.
    let ctx = egui::Context::default();
    let mut render = |ui: &mut egui::Ui| disabled(ui, |ui| menu_item(ui, "Voce"));
    let (r0, out0) = run_ui(&ctx, vec![], &mut render);
    assert!(!r0.enabled());
    assert_ne!(
        find_text(&clipped_shapes_of(&out0), "Voce").fallback_color,
        TEXT_PRIMARY
    );
    let (_, out_h) = run_ui(
        &ctx,
        vec![egui::Event::PointerMoved(r0.rect.center())],
        &mut render,
    );
    assert!(!has_rect(&out_h, |r| r.fill == CONTROL_HOVER));
    assert_ne!(out_h.platform_output.cursor_icon, CursorIcon::PointingHand);
    let res = click_at(&ctx, r0.rect.center(), &mut render);
    assert!(!res.clicked(), "disabled menu item click ignored");
    r0.request_focus();
    let (_, out_f) = run_ui(&ctx, vec![], &mut render);
    assert!(!has_focus_ring(&clipped_shapes_of(&out_f)));
    let _ = out0;
    assert_no_color(&out_f, ACCENT);
}

#[test]
fn context_menu_items_and_separator_layout_and_click() {
    let labels = ["Apri", "Esporta", "Rimuovi da continua a guardare"];
    let recorded: Rc<RefCell<Vec<(usize, Rect)>>> = Rc::new(RefCell::new(Vec::new()));
    let clicked = Rc::new(Cell::new(None::<usize>));
    let close_on_click = Rc::new(Cell::new(false));
    let ran = Rc::new(Cell::new(false));

    let mut render = {
        let recorded = Rc::clone(&recorded);
        let clicked = Rc::clone(&clicked);
        let close_on_click = Rc::clone(&close_on_click);
        let ran = Rc::clone(&ran);
        move |ui: &mut egui::Ui| {
            ran.set(false);
            let target = ui.allocate_rect(ui.available_rect_before_wrap(), Sense::click());
            target.context_menu(|ui| {
                ran.set(true);
                let mut items = Vec::new();
                let r0 = menu_item(ui, labels[0]);
                items.push((0, r0.rect));
                if r0.clicked() {
                    clicked.set(Some(0));
                    if close_on_click.get() {
                        ui.close_menu();
                    }
                }
                let r1 = menu_item(ui, labels[1]);
                items.push((1, r1.rect));
                if r1.clicked() {
                    clicked.set(Some(1));
                    if close_on_click.get() {
                        ui.close_menu();
                    }
                }
                menu_separator(ui);
                let r2 = menu_item(ui, labels[2]);
                items.push((2, r2.rect));
                if r2.clicked() {
                    clicked.set(Some(2));
                    if close_on_click.get() {
                        ui.close_menu();
                    }
                }
                *recorded.borrow_mut() = items;
            });
        }
    };

    let ctx = egui::Context::default();
    apply_theme(&ctx);
    let scr = screen(900.0, 560.0);
    let pos = Pos2::new(880.0, 540.0);
    let _ = run_ui_at(&ctx, scr, vec![], &mut render);
    let _ = run_ui_at(&ctx, scr, vec![egui::Event::PointerMoved(pos)], &mut render);
    let _ = run_ui_at(&ctx, scr, vec![right_press(pos, true)], &mut render);
    let _ = run_ui_at(&ctx, scr, vec![right_press(pos, false)], &mut render);
    // Move away and let the menu's fade-in finish before inspecting shapes.
    let _ = run_ui_at(&ctx, scr, vec![egui::Event::PointerMoved(Pos2::new(5.0, 5.0))], &mut render);
    for _ in 0..12 {
        let _ = run_ui_at(&ctx, scr, vec![], &mut render);
    }
    let (_, out) = run_ui_at(&ctx, scr, vec![], &mut render);
    assert!(ran.get(), "context menu opened");
    assert_no_color(&out, ACCENT);

    let items = recorded.borrow().clone();
    assert_eq!(items.len(), 3);
    let w0 = items[0].1.width();
    for (idx, rect) in &items {
        assert!(approx(rect.width(), w0), "item {idx} width {:?} vs {w0}", rect);
        assert!(
            rect.min.x >= -TOL && rect.max.x <= 900.0 + TOL,
            "item {idx} x inside window: {rect:?}"
        );
        assert!(
            rect.min.y >= -TOL && rect.max.y <= 560.0 + TOL,
            "item {idx} y inside window: {rect:?}"
        );
    }
    assert!(w0 > 100.0 && w0 < 400.0, "menu fits its longest entry: {w0}");
    let shapes = clipped_shapes_of(&out);
    for label in labels {
        find_text(&shapes, label);
    }
    // Separator: 1 px BORDER line across the menu width, spaced from entries.
    let line = shapes
        .iter()
        .find_map(|(_, s)| match s {
            egui::Shape::LineSegment { points, stroke }
                if stroke.width == 1.0 && solid(stroke.color.clone()) == Some(BORDER) =>
            {
                Some(*points)
            }
            _ => None,
        })
        .expect("separator line");
    let sep_y = line[0].y;
    assert!(approx(line[0].x, items[0].1.left()));
    assert!(approx(line[1].x, items[0].1.right()));
    assert!(approx(line[0].y, line[1].y));
    let above = items[1].1;
    let below = items[2].1;
    assert!(above.bottom() + MENU_SEPARATOR_GAP <= sep_y + TOL, "gap above line");
    assert!(sep_y + MENU_SEPARATOR_GAP <= below.top() + TOL, "gap below line");
    assert_shapes_inside(&out, scr, "context menu");

    // Clicking an item works; the item does not close the menu itself.
    let item1_center = items[1].1.center();
    let _ = run_ui_at(&ctx, scr, vec![egui::Event::PointerMoved(item1_center)], &mut render);
    let _ = run_ui_at(&ctx, scr, vec![press_event(item1_center, true)], &mut render);
    let (_, out_click) = run_ui_at(&ctx, scr, vec![press_event(item1_center, false)], &mut render);
    assert_eq!(clicked.get(), Some(1), "clicked second entry");
    assert_no_color(&out_click, ACCENT);
    let (_, out_still) = run_ui_at(&ctx, scr, vec![], &mut render);
    assert!(ran.get(), "menu_item does not close the menu");
    find_text(&clipped_shapes_of(&out_still), labels[1]);

    // Clicking the separator neither clicks an entry nor closes the menu.
    let sep_pos = Pos2::new((line[0].x + line[1].x) * 0.5, sep_y);
    let _ = run_ui_at(&ctx, scr, vec![egui::Event::PointerMoved(sep_pos)], &mut render);
    let _ = run_ui_at(&ctx, scr, vec![press_event(sep_pos, true)], &mut render);
    let _ = run_ui_at(&ctx, scr, vec![press_event(sep_pos, false)], &mut render);
    assert_eq!(clicked.get(), Some(1), "separator click does not click entries");
    let _ = run_ui_at(&ctx, scr, vec![], &mut render);
    assert!(ran.get(), "separator click keeps the menu open");

    // The caller can close it.
    close_on_click.set(true);
    let item0_center = items[0].1.center();
    let _ = run_ui_at(&ctx, scr, vec![egui::Event::PointerMoved(item0_center)], &mut render);
    let _ = run_ui_at(&ctx, scr, vec![press_event(item0_center, true)], &mut render);
    let _ = run_ui_at(&ctx, scr, vec![press_event(item0_center, false)], &mut render);
    assert_eq!(clicked.get(), Some(0), "clicked first entry");
    let (_, out_closed) = run_ui_at(&ctx, scr, vec![], &mut render);
    assert!(!ran.get(), "caller closed the menu");
    assert!(text_shapes(&shapes_of(&out_closed)).is_empty(), "menu gone");
}

#[test]
fn menu_separator_look_and_disabled() {
    let ctx = egui::Context::default();
    let scr = screen(120.0, 80.0);
    let (probe, out) = run_ui_at(&ctx, scr, vec![], |ui| {
        menu_separator(ui);
        ui.allocate_exact_size(Vec2::new(10.0, 1.0), Sense::hover()).1
    });
    let shapes = clipped_shapes_of(&out);
    let line = shapes
        .iter()
        .find_map(|(_, s)| match s {
            egui::Shape::LineSegment { points, stroke }
                if stroke.width == 1.0 && solid(stroke.color.clone()) == Some(BORDER) =>
            {
                Some(*points)
            }
            _ => None,
        })
        .expect("separator line");
    assert!(approx(line[0].x, 0.0));
    assert!(approx(line[1].x, 120.0));
    assert!(approx(line[0].y, line[1].y));
    assert!(approx(line[0].y, MENU_SEPARATOR_GAP + 0.5));
    let spacing_y = ctx.style().spacing.item_spacing.y;
    assert!(approx(probe.rect.top(), 2.0 * MENU_SEPARATOR_GAP + 1.0 + spacing_y));
    assert_no_color(&out, ACCENT);

    // Disabled: the line only fades; no hover look.
    let ctx = egui::Context::default();
    let (probe, out) = run_ui_at(&ctx, scr, vec![], |ui| {
        disabled(ui, |ui| menu_separator(ui));
        ui.allocate_exact_size(Vec2::new(10.0, 1.0), Sense::hover()).1
    });
    let _ = probe;
    let line = clipped_shapes_of(&out)
        .into_iter()
        .find_map(|(_, s)| match s {
            egui::Shape::LineSegment { points, stroke } if stroke.width == 1.0 => {
                Some((points, stroke))
            }
            _ => None,
        })
        .expect("faded separator line");
    assert_ne!(solid(line.1.color), Some(BORDER), "disabled separator fades");
    assert_no_color(&out, ACCENT);
}

// ----------------------------------------------------------------------- tag

fn natural_tag_width(ctx: &egui::Context, text: &str) -> f32 {
    let font = FontId::new(FONT_META, semi_family(ctx));
    let w = ctx.fonts(|f| {
        f.layout_no_wrap(text.to_owned(), font, BUTTON_LIGHT_TEXT)
            .size()
            .x
    });
    (w + 2.0 * TAG_PAD_X).ceil()
}

#[test]
fn tag_look_single_line_click_and_disabled() {
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    let scr = screen(300.0, 100.0);
    let _ = run_ui_at(&ctx, scr, vec![], |_| {});
    let (r, out) = run_ui_at(&ctx, scr, vec![], |ui| tag_strong(ui, "Etichetta"));
    let shapes = clipped_shapes_of(&out);
    let t = find_text(&shapes, "Etichetta");
    assert!(approx(r.rect.width(), (t.galley.size().x + 2.0 * TAG_PAD_X).ceil()));
    assert!(approx(r.rect.height(), BADGE_H));
    let (size, family, color) = font_of(t);
    assert!(approx(size, FONT_META));
    assert_eq!(family, semi_family(&ctx));
    assert_eq!(color, BUTTON_LIGHT_TEXT);
    assert!(approx(t.pos.x, r.rect.left() + TAG_PAD_X));
    assert!(approx(t.pos.y + t.galley.size().y * 0.5, r.rect.center().y));
    assert!(has_rect(&out, |r| r.fill == BUTTON_LIGHT
        && r.rounding == Rounding::same(RADIUS_CONTROL)
        && r.stroke.width == 0.0));
    assert_no_color(&out, ACCENT);

    // Hover only: clicking does not click it.
    let mut render = |ui: &mut egui::Ui| tag_strong(ui, "Etichetta");
    let (r0, _) = run_ui_at(&ctx, scr, vec![], &mut render);
    let (r_h, _) = run_ui_at(
        &ctx,
        scr,
        vec![egui::Event::PointerMoved(r0.rect.center())],
        &mut render,
    );
    assert!(r_h.hovered(), "tag hovers");
    let clicked = click_at(&ctx, r0.rect.center(), &mut render);
    assert!(!clicked.clicked(), "tag senses hover only");

    // Line breaks become spaces and stay one line.
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    let _ = run_ui_at(&ctx, scr, vec![], |_| {});
    let (r_nl, out_nl) = run_ui_at(&ctx, scr, vec![], |ui| tag_strong(ui, "Prima\nSeconda"));
    let shapes = clipped_shapes_of(&out_nl);
    let t = find_text(&shapes, "Prima Seconda");
    assert_eq!(t.galley.rows.len(), 1);
    assert!(!t.galley.elided);
    assert!(approx(r_nl.rect.height(), BADGE_H));
    assert_no_color(&out_nl, ACCENT);

    // Disabled: only fades.
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    let mut render = |ui: &mut egui::Ui| disabled(ui, |ui| tag_strong(ui, "Etichetta"));
    let _ = run_ui(&ctx, vec![], |_| {});
    let (r0, out0) = run_ui(&ctx, vec![], &mut render);
    assert!(!has_rect(&out0, |r| r.fill == BUTTON_LIGHT));
    let shapes = clipped_shapes_of(&out0);
    assert_ne!(find_text(&shapes, "Etichetta").fallback_color, BUTTON_LIGHT_TEXT);
    let (r_h, _) = run_ui(
        &ctx,
        vec![egui::Event::PointerMoved(r0.rect.center())],
        &mut render,
    );
    assert!(!r_h.hovered(), "disabled tag no hover");
    assert_no_color(&out0, ACCENT);
}

#[test]
fn tag_wraps_whole_and_cuts_only_when_wider_than_line() {
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    let _ = run_ui(&ctx, vec![], |_| {});
    let gap = 8.0;
    let wa = natural_tag_width(&ctx, "Primo");
    let wb = natural_tag_width(&ctx, "Secondo");
    let wc = natural_tag_width(&ctx, "Terzo");
    assert!(wc > 4.0);
    let container = wa + gap + wb + 4.0;
    let long = "Questo testo è decisamente troppo lungo per una sola riga";
    let (tags, out) = run_ui(&ctx, vec![], |ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(container, 200.0),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.horizontal_wrapped(|ui| {
                    let a = tag_strong(ui, "Primo");
                    let b = tag_strong(ui, "Secondo");
                    let c = tag_strong(ui, "Terzo");
                    let d = tag_strong(ui, long);
                    (a, b, c, d)
                })
                .inner
            },
        )
        .inner
    });
    let (a, b, c, d) = (tags.0.rect, tags.1.rect, tags.2.rect, tags.3.rect);
    let left = a.left();
    assert!(approx(a.width(), wa));
    assert!(approx(b.width(), wb));
    assert!(approx(a.top(), b.top()), "first two on one line");
    assert!(approx(b.left(), a.right() + gap));
    assert!(c.top() > a.bottom() - TOL, "third tag wraps to the next line");
    assert!(approx(c.left(), left));
    assert!(approx(c.width(), wc), "wrapped tag stays whole");
    assert!(d.top() > c.bottom() - TOL, "long tag on its own line");
    assert!(approx(d.left(), left));
    assert!(approx(d.width(), container), "long tag cut to the whole line");

    let shapes = clipped_shapes_of(&out);
    let terc = find_text(&shapes, "Terzo");
    assert!(!terc.galley.elided, "a fitting tag is not elided");
    let long_shape = shapes
        .iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Text(t) if t.galley.text() == long => Some(t),
            _ => None,
        })
        .expect("long tag text");
    assert!(long_shape.galley.elided, "tag wider than the whole line elided");
    for rect in [a, b, c, d] {
        assert!(rect.min.x >= left - TOL && rect.max.x <= left + container + TOL);
    }
    assert_no_color(&out, ACCENT);
}

// ---------------------------------------------------------------- loading line

fn spinner_paths(shapes: &[(Rect, egui::Shape)]) -> Vec<egui::epaint::PathShape> {
    shapes
        .iter()
        .filter_map(|(_, s)| match s {
            egui::Shape::Path(p) if p.stroke.width > 0.0 && p.fill.a() == 0 => Some(p.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn loading_line_look_wrap_hover_click_and_disabled() {
    let ctx = egui::Context::default();
    let scr = screen(300.0, 100.0);
    let (r, out) = run_ui_at(&ctx, scr, vec![], |ui| loading_line(ui, "Caricamento"));
    let shapes = clipped_shapes_of(&out);
    let t = find_text(&shapes, "Caricamento");
    let (size, family, color) = font_of(t);
    assert!(approx(size, FONT_BODY));
    assert_eq!(family, egui::FontFamily::Proportional);
    assert_eq!(color, TEXT_MUTED);
    assert!(approx(t.pos.x, r.rect.left() + SPINNER + SPINNER_GAP));
    assert!(approx(r.rect.width(), SPINNER + SPINNER_GAP + t.galley.size().x));
    assert!(approx(r.rect.height(), SPINNER.max(t.galley.size().y)));
    assert!(approx(t.pos.y + t.galley.size().y * 0.5, r.rect.center().y));
    let spinners = spinner_paths(&shapes);
    assert_eq!(spinners.len(), 1, "one spinner path");
    assert_eq!(solid(spinners[0].stroke.color.clone()), Some(TEXT_MUTED));
    assert!(approx(spinners[0].stroke.width, 3.0));
    let xs: Vec<f32> = spinners[0].points.iter().map(|p| p.x).collect();
    let ys: Vec<f32> = spinners[0].points.iter().map(|p| p.y).collect();
    let min_x = xs.iter().cloned().fold(f32::INFINITY, f32::min);
    let max_x = xs.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    let min_y = ys.iter().cloned().fold(f32::INFINITY, f32::min);
    let max_y = ys.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    assert!(min_x >= r.rect.left() - TOL && max_x <= r.rect.left() + SPINNER + TOL);
    assert!(min_y >= r.rect.top() - TOL && max_y <= r.rect.bottom() + TOL);
    let spinner_center = Pos2::new(r.rect.left() + SPINNER * 0.5, r.rect.center().y);
    for p in &spinners[0].points {
        let d = p.distance(spinner_center);
        assert!(approx(d, SPINNER * 0.5 - 2.0), "spinner radius {d} around {spinner_center:?}");
    }
    assert_no_color(&out, ACCENT);

    // Wrapping inside the available width.
    let ctx = egui::Context::default();
    let narrow = screen(170.0, 120.0);
    let (r_wrap, out_wrap) = run_ui_at(&ctx, narrow, vec![], |ui| {
        loading_line(ui, "Testo abbastanza lungo da andare a capo più volte")
    });
    let shapes = clipped_shapes_of(&out_wrap);
    let t = find_text(&shapes, "Testo abbastanza lungo da andare a capo più volte");
    assert!(t.galley.rows.len() > 1, "text wraps");
    assert!(approx(r_wrap.rect.height(), t.galley.size().y));
    assert!(approx(r_wrap.rect.height(), SPINNER.max(t.galley.size().y)));
    assert!(t.galley.size().x <= 170.0 - SPINNER - SPINNER_GAP + TOL);
    assert_shapes_inside(&out_wrap, narrow, "loading line");
    assert_no_color(&out_wrap, ACCENT);

    // Hover only: clicking does not click it.
    let ctx = egui::Context::default();
    let mut render = |ui: &mut egui::Ui| loading_line(ui, "Caricamento");
    let (r0, _) = run_ui_at(&ctx, scr, vec![], &mut render);
    let (r_h, _) = run_ui_at(
        &ctx,
        scr,
        vec![egui::Event::PointerMoved(r0.rect.center())],
        &mut render,
    );
    assert!(r_h.hovered(), "loading line hovers");
    let clicked = click_at(&ctx, r0.rect.center(), &mut render);
    assert!(!clicked.clicked(), "loading line senses hover only");

    // Disabled: only fades.
    let ctx = egui::Context::default();
    let mut render = |ui: &mut egui::Ui| disabled(ui, |ui| loading_line(ui, "Caricamento"));
    let (r0, out0) = run_ui(&ctx, vec![], &mut render);
    let shapes = clipped_shapes_of(&out0);
    assert_ne!(find_text(&shapes, "Caricamento").fallback_color, TEXT_MUTED);
    let spinners = spinner_paths(&shapes);
    assert_eq!(spinners.len(), 1);
    assert_ne!(solid(spinners[0].stroke.color.clone()), Some(TEXT_MUTED));
    let (r_h, _) = run_ui(
        &ctx,
        vec![egui::Event::PointerMoved(r0.rect.center())],
        &mut render,
    );
    assert!(!r_h.hovered(), "disabled loading line no hover");
    assert_no_color(&out0, ACCENT);
}


#[test]
fn tag_strong_look_ellipsis_and_borderless() {
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    let scr = screen(300.0, 80.0);
    let _ = run_ui_at(&ctx, scr, vec![], |_| {});
    let (r, out) = run_ui_at(&ctx, scr, vec![], |ui| tag_strong(ui, "Ultima versione"));
    let shapes = clipped_shapes_of(&out);
    let t = find_text(&shapes, "Ultima versione");
    let (size, family, color) = font_of(t);
    assert!(approx(size, FONT_META));
    assert_eq!(family, semi_family(&ctx));
    assert_eq!(color, BUTTON_LIGHT_TEXT);
    let rect_shape = shapes
        .iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Rect(r) if r.fill == BUTTON_LIGHT => Some(*r),
            _ => None,
        })
        .expect("tag_strong fill");
    let rect = rect_shape.rect;
    assert_eq!(rect_shape.rounding, Rounding::same(RADIUS_CONTROL));
    assert_eq!(rect_shape.stroke.width, 0.0);
    assert!(approx(rect.width(), (t.galley.size().x + 2.0 * TAG_PAD_X).ceil()));
    assert!(approx(rect.height(), BADGE_H));
    assert!(approx(rect.width(), r.rect.width()));
    assert!(approx(rect.height(), r.rect.height()));
    assert!(approx(t.pos.x, rect.left() + TAG_PAD_X));
    assert!(approx(t.pos.y + t.galley.size().y * 0.5, rect.center().y));
    assert_no_color(&out, ACCENT);

    let narrow = screen(120.0, 80.0);
    let long = "Ultima versione molto lunga da troncare con puntini";
    let (_, out_l) = run_ui_at(&ctx, narrow, vec![], |ui| tag_strong(ui, long));
    assert!(clipped_shapes_of(&out_l)
        .iter()
        .any(|(_, s)| matches!(s, egui::Shape::Text(t) if t.galley.elided)));
}

#[test]
fn profile_tile_look_initial_picture_hover_focus_click_and_ellipsis() {
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    let scr = screen(300.0, 260.0);
    let side = 120.0_f32;
    let (r, out) = run_ui_at(&ctx, scr, vec![], |ui| profile_tile(ui, "Alice", None, side));
    let name_font = FontId::proportional(FONT_BODY);
    let expected_h = side + PROFILE_NAME_GAP + ctx.fonts(|f| f.row_height(&name_font));
    assert!(approx(r.rect.width(), side));
    assert!(approx(r.rect.height(), expected_h));
    let pic = Rect::from_min_size(r.rect.min, Vec2::splat(side));
    let shapes = clipped_shapes_of(&out);
    let fill = shapes
        .iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Rect(rr) if rr.fill == SURFACE => Some(*rr),
            _ => None,
        })
        .expect("placeholder fill");
    assert!(approx(fill.rect.left(), pic.left()));
    assert!(approx(fill.rect.top(), pic.top()));
    assert!(approx(fill.rect.width(), side));
    assert!(approx(fill.rect.height(), side));
    assert_eq!(fill.rounding, Rounding::same(RADIUS_CARD));
    assert_eq!(fill.stroke.width, 0.0);

    let initial = find_text(&shapes, "A");
    let (size, family, color) = font_of(initial);
    assert!(approx(size, FONT_HERO_TITLE));
    assert_eq!(family, bold_family(&ctx));
    assert_eq!(color, TEXT_PRIMARY);

    let name = find_text(&shapes, "Alice");
    let (size, family, color) = font_of(name);
    assert!(approx(size, FONT_BODY));
    assert_eq!(family, egui::FontFamily::Proportional);
    assert_eq!(color, TEXT_MUTED);
    assert!(approx(name.pos.y, pic.bottom() + PROFILE_NAME_GAP));
    assert!(approx(name.pos.x + name.galley.size().x * 0.5, pic.center().x));
    assert_eq!(out.platform_output.cursor_icon, CursorIcon::Default);
    assert_no_color(&out, ACCENT);

    // Empty name shows 'U'.
    let (_, out_e) = run_ui_at(&ctx, scr, vec![], |ui| profile_tile(ui, "", None, side));
    assert!(text_shapes(&shapes_of(&out_e)).iter().any(|t| t == "U"));

    // Hover: SURFACE_HOVER fill, outside focus ring, TEXT_PRIMARY name, pointing hand.
    let mut render = |ui: &mut egui::Ui| profile_tile(ui, "Alice", None, side);
    let (r0, _) = run_ui_at(&ctx, scr, vec![], &mut render);
    let (_, out_h) = run_ui_at(
        &ctx,
        scr,
        vec![egui::Event::PointerMoved(r0.rect.center())],
        &mut render,
    );
    assert!(has_rect(&out_h, |rr| rr.fill == SURFACE_HOVER
        && rr.rounding == Rounding::same(RADIUS_CARD)));
    let sh = clipped_shapes_of(&out_h);
    let ring = sh
        .iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Rect(rr)
                if rr.stroke.width == FOCUS_WIDTH && rr.stroke.color == TEXT_PRIMARY =>
            {
                Some(rr.rect)
            }
            _ => None,
        })
        .expect("hover ring");
    assert!(approx(ring.left(), pic.left() - FOCUS_WIDTH * 0.5));
    assert!(approx(ring.right(), pic.right() + FOCUS_WIDTH * 0.5));
    assert!(approx(ring.top(), pic.top() - FOCUS_WIDTH * 0.5));
    assert!(approx(ring.bottom(), pic.bottom() + FOCUS_WIDTH * 0.5));
    assert_eq!(font_of(find_text(&sh, "Alice")).2, TEXT_PRIMARY);
    assert_eq!(out_h.platform_output.cursor_icon, CursorIcon::PointingHand);

    // Click.
    let ctx2 = egui::Context::default();
    let mut render2 = |ui: &mut egui::Ui| profile_tile(ui, "Alice", None, side);
    let (r_c, _) = run_ui_at(&ctx2, scr, vec![], &mut render2);
    assert!(click_at(&ctx2, r_c.rect.center(), &mut render2).clicked());

    // Keyboard focus and Enter, no ring at rest.
    let ctx3 = egui::Context::default();
    load_fonts(&ctx3);
    let mut render3 = |ui: &mut egui::Ui| profile_tile(ui, "Alice", None, side);
    let (rf, out_rest) = run_ui_at(&ctx3, scr, vec![], &mut render3);
    assert!(!clipped_shapes_of(&out_rest).iter().any(|(_, s)| matches!(
        s,
        egui::Shape::Rect(rr) if rr.stroke.width == FOCUS_WIDTH && rr.stroke.color == TEXT_PRIMARY
    )));
    rf.request_focus();
    let (rf2, out_f) = run_ui_at(&ctx3, scr, vec![], &mut render3);
    assert!(rf2.has_focus());
    let shf = clipped_shapes_of(&out_f);
    assert!(shf.iter().any(|(_, s)| matches!(
        s,
        egui::Shape::Rect(rr) if rr.stroke.width == FOCUS_WIDTH && rr.stroke.color == TEXT_PRIMARY
    )));
    assert_eq!(font_of(find_text(&shf, "Alice")).2, TEXT_PRIMARY);
    let (r_enter, _) = run_ui_at(&ctx3, scr, vec![key_event(egui::Key::Enter)], &mut render3);
    assert!(r_enter.clicked());

    // With picture: textured square with RADIUS_CARD and no placeholder fill.
    let tex = ctx.load_texture(
        "profile_tile_test",
        egui::ColorImage {
            size: [2, 2],
            pixels: vec![SURFACE; 4],
        },
        egui::TextureOptions::LINEAR,
    );
    let (_, out_p) = run_ui_at(&ctx, scr, vec![], |ui| {
        profile_tile(ui, "Alice", Some(&tex), side)
    });
    let shp = clipped_shapes_of(&out_p);
    assert!(shp.iter().any(|(_, s)| matches!(
        s,
        egui::Shape::Rect(rr)
            if rr.fill_texture_id == tex.id()
                && rr.rounding == Rounding::same(RADIUS_CARD)
                && approx(rr.rect.width(), side)
    )));
    assert!(!has_rect(&out_p, |rr| rr.fill == SURFACE));
    assert_no_color(&out_p, ACCENT);

    // Long name is elided within the tile width.
    let long = "Nome molto lungo che non entra nella tessera";
    let (_, out_l) = run_ui_at(&ctx, scr, vec![], |ui| profile_tile(ui, long, None, side));
    let shl = clipped_shapes_of(&out_l);
    let t = find_text(&shl, long);
    assert!(t.galley.elided, "long name not elided");
    assert!(t.galley.size().x <= side + 0.5);

    // Disabled: no hover fill or ring, no hand cursor, no click.
    let ctx_d = egui::Context::default();
    let mut render_d = |ui: &mut egui::Ui| disabled(ui, |ui| profile_tile(ui, "Alice", None, side));
    let (rd, _out_d) = run_ui_at(&ctx_d, scr, vec![], &mut render_d);
    let (_, out_dh) = run_ui_at(
        &ctx_d,
        scr,
        vec![egui::Event::PointerMoved(rd.rect.center())],
        &mut render_d,
    );
    assert!(!has_rect(&out_dh, |rr| rr.fill == SURFACE_HOVER));
    assert!(!clipped_shapes_of(&out_dh).iter().any(|(_, s)| matches!(
        s,
        egui::Shape::Rect(rr) if rr.stroke.width == FOCUS_WIDTH && rr.stroke.color == TEXT_PRIMARY
    )));
    assert_ne!(out_dh.platform_output.cursor_icon, CursorIcon::PointingHand);
    assert!(!click_at(&ctx_d, rd.rect.center(), &mut render_d).clicked());
}

#[test]
fn profile_menu_item_look_picture_selection_focus_and_click() {
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    let scr = screen(300.0, 120.0);
    let (r, out) = run_ui_at(&ctx, scr, vec![], |ui| profile_menu_item(ui, "Voce", None, false));
    assert!(approx(r.rect.width(), 300.0));
    assert!(approx(r.rect.height(), MIN_HIT));
    let shapes = clipped_shapes_of(&out);
    let t = find_text(&shapes, "Voce");
    let (size, family, color) = font_of(t);
    assert!(approx(size, FONT_BODY));
    assert_eq!(family, egui::FontFamily::Proportional);
    assert_eq!(color, TEXT_PRIMARY);
    let text_offset = PROFILE_MENU_PIC + PROFILE_MENU_PIC_GAP;
    assert!(approx(t.pos.x, r.rect.left() + ITEM_PAD + text_offset));
    let pic = shapes
        .iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Rect(rr) if rr.fill == CONTROL => Some(*rr),
            _ => None,
        })
        .expect("placeholder square");
    assert!(approx(pic.rect.width(), PROFILE_MENU_PIC));
    assert!(approx(pic.rect.height(), PROFILE_MENU_PIC));
    assert!(approx(pic.rect.left(), r.rect.left() + ITEM_PAD));
    assert!(approx(pic.rect.center().y, r.rect.center().y));
    assert_eq!(pic.rounding, Rounding::same(RADIUS_CONTROL));
    assert_eq!(pic.stroke.width, 0.0);
    let initial = find_text(&shapes, "V");
    let (size, family, color) = font_of(initial);
    assert!(approx(size, FONT_META));
    assert_eq!(family, semi_family(&ctx));
    assert_eq!(color, TEXT_PRIMARY);
    assert_no_color(&out, ACCENT);

    // Selected: SELECTION fill at row height with RADIUS_CONTROL, no stroke.
    let (_, out_s) = run_ui_at(&ctx, scr, vec![], |ui| profile_menu_item(ui, "Voce", None, true));
    let sel = clipped_shapes_of(&out_s)
        .into_iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Rect(rr) if rr.fill == SELECTION => Some(rr),
            _ => None,
        })
        .expect("selection fill");
    assert!(approx(sel.rect.width(), 300.0));
    assert!(approx(sel.rect.height(), MIN_HIT));
    assert_eq!(sel.rounding, Rounding::same(RADIUS_CONTROL));
    assert_eq!(sel.stroke.width, 0.0);

    // Hover fill, pointing hand, click.
    let mut render = |ui: &mut egui::Ui| profile_menu_item(ui, "Voce", None, false);
    let (r0, _) = run_ui_at(&ctx, scr, vec![], &mut render);
    let (_, out_h) = run_ui_at(
        &ctx,
        scr,
        vec![egui::Event::PointerMoved(r0.rect.center())],
        &mut render,
    );
    assert!(has_rect(&out_h, |rr| rr.fill == CONTROL_HOVER
        && rr.rounding == Rounding::same(RADIUS_CONTROL)));
    assert_eq!(out_h.platform_output.cursor_icon, CursorIcon::PointingHand);
    let ctx_c = egui::Context::default();
    let mut render_c = |ui: &mut egui::Ui| profile_menu_item(ui, "Voce", None, false);
    let (rc, _) = run_ui_at(&ctx_c, scr, vec![], &mut render_c);
    assert!(click_at(&ctx_c, rc.rect.center(), &mut render_c).clicked());

    // Keyboard focus: ring inside the row, Enter clicks, Space clicks.
    let ctx3 = egui::Context::default();
    let mut render3 = |ui: &mut egui::Ui| profile_menu_item(ui, "Voce", None, false);
    let (rf, _) = run_ui_at(&ctx3, scr, vec![], &mut render3);
    rf.request_focus();
    let (rf2, out_f) = run_ui_at(&ctx3, scr, vec![], &mut render3);
    assert!(rf2.has_focus());
    assert!(has_focus_ring(&clipped_shapes_of(&out_f)));
    let (r_enter, _) = run_ui_at(&ctx3, scr, vec![key_event(egui::Key::Enter)], &mut render3);
    assert!(r_enter.clicked());
    let (r_space, _) = run_ui_at(&ctx3, scr, vec![key_event(egui::Key::Space)], &mut render3);
    assert!(r_space.clicked());

    // Narrow available width: the row fills what it is given.
    let ctx_n = egui::Context::default();
    let narrow = screen(40.0, 120.0);
    let (long, _) = run_ui_at(&ctx_n, narrow, vec![], |ui| {
        profile_menu_item(ui, "Voce molto lunga", None, false)
    });
    assert!(approx(long.rect.width(), 40.0), "row fills narrow width {:?}", long.rect);
    let narrow_fit = screen(120.0, 120.0);
    let (short, _) = run_ui_at(&ctx_n, narrow_fit, vec![], |ui| {
        profile_menu_item(ui, "Si", None, false)
    });
    assert!(approx(short.rect.width(), 120.0));

    // Long name within available width is cut with an ellipsis.
    let long_name = "Voce molto lunga che deve essere troncata con i puntini";
    let (_, out_l) = run_ui_at(&ctx, scr, vec![], |ui| {
        profile_menu_item(ui, long_name, None, false)
    });
    let shl = clipped_shapes_of(&out_l);
    let tl = find_text(&shl, long_name);
    assert!(tl.galley.elided, "long menu item not elided");
    assert!(
        tl.galley.size().x <= 300.0 - 2.0 * ITEM_PAD - text_offset + 0.5,
        "long menu name escapes row: {}",
        tl.galley.size().x
    );

    // Empty name shows 'U'; with picture a textured square is painted.
    let (_, out_e) = run_ui_at(&ctx, scr, vec![], |ui| profile_menu_item(ui, "", None, false));
    let she = clipped_shapes_of(&out_e);
    assert!(text_shapes(&shapes_of(&out_e)).iter().any(|t| t == "U"));
    let pic_e = she
        .iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Rect(rr) if rr.fill == CONTROL => Some(rr.rect),
            _ => None,
        })
        .expect("empty placeholder");
    assert!(approx(pic_e.width(), PROFILE_MENU_PIC));
    let tex = ctx.load_texture(
        "profile_menu_test",
        egui::ColorImage {
            size: [2, 2],
            pixels: vec![SURFACE; 4],
        },
        egui::TextureOptions::LINEAR,
    );
    let (_, out_p) = run_ui_at(&ctx, scr, vec![], |ui| {
        profile_menu_item(ui, "Voce", Some(&tex), false)
    });
    let shp = clipped_shapes_of(&out_p);
    let textured = shp.iter().find_map(|(_, s)| match s {
        egui::Shape::Rect(rr)
            if rr.fill_texture_id == tex.id()
                && rr.rounding == Rounding::same(RADIUS_CONTROL) =>
        {
            Some(rr.rect)
        }
        _ => None,
    });
    let textured = textured.expect("menu picture not textured");
    assert!(approx(textured.width(), PROFILE_MENU_PIC));
    assert!(approx(textured.height(), PROFILE_MENU_PIC));
    assert!(approx(textured.left(), r.rect.left() + ITEM_PAD));
    assert_no_color(&out_p, ACCENT);

    // Disabled: faded text, no hover fill, cursor, ring or click.
    let ctx_d = egui::Context::default();
    let mut render_d = |ui: &mut egui::Ui| disabled(ui, |ui| profile_menu_item(ui, "Voce", None, false));
    let (rd, out_d) = run_ui_at(&ctx_d, scr, vec![], &mut render_d);
    assert_ne!(
        find_text(&clipped_shapes_of(&out_d), "Voce").fallback_color,
        TEXT_PRIMARY
    );
    let (_, out_dh) = run_ui_at(
        &ctx_d,
        scr,
        vec![egui::Event::PointerMoved(rd.rect.center())],
        &mut render_d,
    );
    assert!(!has_rect(&out_dh, |rr| rr.fill == CONTROL_HOVER));
    assert_ne!(out_dh.platform_output.cursor_icon, CursorIcon::PointingHand);
    assert!(!click_at(&ctx_d, rd.rect.center(), &mut render_d).clicked());
    assert!(!has_focus_ring(&clipped_shapes_of(&out_dh)));
}
