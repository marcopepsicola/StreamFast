use eframe::egui::{self, Color32, CursorIcon, Pos2, Rect, Response, Rounding, Vec2};

use crate::theme::*;

use super::form::*;
use super::test_kit::*;

const TOL: f32 = 0.05;

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() <= TOL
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

fn ring_rects(shapes: &[(Rect, egui::Shape)]) -> Vec<Rect> {
    shapes
        .iter()
        .filter_map(|(_, s)| match s {
            egui::Shape::Rect(r)
                if r.stroke.width == FOCUS_WIDTH && r.stroke.color == TEXT_PRIMARY =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .collect()
}

fn has_rect(output: &egui::FullOutput, pred: impl Fn(&egui::epaint::RectShape) -> bool) -> bool {
    clipped_shapes_of(output)
        .into_iter()
        .any(|(_, s)| matches!(s, egui::Shape::Rect(r) if pred(&r)))
}

fn fill_rects(output: &egui::FullOutput, fill: Color32) -> Vec<Rect> {
    clipped_shapes_of(output)
        .into_iter()
        .filter_map(|(_, s)| match s {
            egui::Shape::Rect(r) if r.fill == fill && r.stroke.width == 0.0 => Some(r.rect),
            _ => None,
        })
        .collect()
}

fn text_info<'a>(
    shapes: &'a [(Rect, egui::Shape)],
    text: &str,
) -> Option<(&'a egui::epaint::TextShape, Rect)> {
    shapes.iter().find_map(|(clip, s)| match s {
        egui::Shape::Text(t) if t.galley.text() == text => {
            let visible = t.visual_bounding_rect().intersect(*clip);
            Some((t, visible))
        }
        _ => None,
    })
}


fn popup_rect(shapes: &[(Rect, egui::Shape)]) -> Rect {
    shapes
        .iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Rect(r)
                if r.fill == SURFACE_HOVER && r.rounding == Rounding::same(RADIUS_BTN) =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .unwrap_or_else(|| {
            let rects: Vec<String> = shapes
                .iter()
                .filter_map(|(_, s)| match s {
                    egui::Shape::Rect(r) => {
                        Some(format!("fill={:?} round={:?} {:?}", r.fill, r.rounding, r.rect))
                    }
                    _ => None,
                })
                .collect();
            panic!("popup frame missing; rects: {rects:?}")
        })
}

fn option_center(shapes: &[(Rect, egui::Shape)], popup: Rect, label: &str) -> Pos2 {
    for (_, s) in shapes {
        if let egui::Shape::Text(t) = s {
            if t.galley.text() == label {
                let c = Pos2::new(
                    t.pos.x + t.galley.size().x * 0.5,
                    t.pos.y + t.galley.size().y * 0.5,
                );
                if popup.contains(c) {
                    return c;
                }
            }
        }
    }
    panic!("missing option {label:?} in popup");
}

fn font_of(t: &egui::epaint::TextShape) -> (f32, egui::FontFamily, Color32) {
    let f = &t.galley.job.sections[0].format;
    (f.font_id.size, f.font_id.family.clone(), f.color)
}

fn click_at_screen<R>(
    ctx: &egui::Context,
    screen: Rect,
    pos: Pos2,
    mut f: impl FnMut(&mut egui::Ui) -> R,
) -> R {
    let _ = run_ui_at(ctx, screen, vec![], &mut f);
    let _ = run_ui_at(ctx, screen, vec![egui::Event::PointerMoved(pos)], &mut f);
    let _ = run_ui_at(ctx, screen, vec![press_event(pos, true)], &mut f);
    run_ui_at(ctx, screen, vec![press_event(pos, false)], &mut f).0
}

// ---------------------------------------------------------------- check box

#[test]
fn test_check_box_size_label_and_colours() {
    let ctx = egui::Context::default();
    let mut off = false;
    let (r_off, out_off) = run_ui(&ctx, vec![], |ui| check_box(ui, &mut off, "Ricorda"));
    assert!(approx(r_off.rect.height(), MIN_HIT), "row h {:?}", r_off.rect);
    let shapes = clipped_shapes_of(&out_off);
    let box_off = shapes
        .iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Rect(r)
                if r.fill == CONTROL
                    && r.rounding == Rounding::same(RADIUS_CONTROL)
                    && approx(r.rect.width(), CHECK_BOX)
                    && approx(r.rect.height(), CHECK_BOX) =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .expect("off box");
    assert!(approx(box_off.center().y, r_off.rect.center().y));
    let (label, _) = text_info(&shapes, "Ricorda").expect("label");
    let (size, family, color) = font_of(label);
    assert!(approx(size, FONT_BODY));
    assert_eq!(family, egui::FontFamily::Proportional);
    assert_eq!(color, TEXT_PRIMARY);
    assert!(approx(label.pos.x, r_off.rect.left() + CHECK_BOX + CHECK_GAP));
    assert_no_color(&out_off, ACCENT);

    let ctx = egui::Context::default();
    let mut on = true;
    let (r_on, out_on) = run_ui(&ctx, vec![], |ui| check_box(ui, &mut on, "Ricorda"));
    assert!(approx(r_on.rect.height(), MIN_HIT));
    let shapes = clipped_shapes_of(&out_on);
    assert!(
        shapes.iter().any(|(_, s)| matches!(s,
            egui::Shape::Rect(r)
                if r.fill == BUTTON_LIGHT
                    && approx(r.rect.width(), CHECK_BOX)
                    && approx(r.rect.height(), CHECK_BOX)
        )),
        "on box fill"
    );
    assert!(
        shapes.iter().any(|(_, s)| matches!(s,
            egui::Shape::Path(p)
                if solid(p.stroke.color.clone()) == Some(BUTTON_LIGHT_TEXT)
                    && (p.stroke.width - 2.0).abs() < 1e-4
                    && p.points.len() == 3
        )),
        "check mark"
    );
    assert_no_color(&out_on, ACCENT);
}

#[test]
fn test_check_box_click_hover_and_keyboard() {
    let ctx = egui::Context::default();
    let checked = std::cell::RefCell::new(false);
    let mut render = |ui: &mut egui::Ui| {
        let mut c = checked.borrow_mut();
        check_box(ui, &mut c, "Ricorda")
    };
    let (r0, _) = run_ui(&ctx, vec![], &mut render);
    let box_center = Pos2::new(
        r0.rect.left() + CHECK_BOX * 0.5,
        r0.rect.center().y,
    );
    let (_, out_hover) = run_ui(&ctx, vec![egui::Event::PointerMoved(box_center)], &mut render);
    assert!(
        !fill_rects(&out_hover, CONTROL_HOVER).is_empty(),
        "hover fill"
    );
    assert_eq!(out_hover.platform_output.cursor_icon, CursorIcon::PointingHand);
    let clicked = click_at(&ctx, box_center, &mut render);
    assert!(*checked.borrow(), "click toggles on");
    assert!(clicked.clicked());
    let _ = click_at(&ctx, box_center, &mut render);
    assert!(!*checked.borrow(), "click toggles off");

    // Checked box hover.
    let ctx = egui::Context::default();
    let on = std::cell::RefCell::new(true);
    let mut render_on = |ui: &mut egui::Ui| {
        let mut c = on.borrow_mut();
        check_box(ui, &mut c, "Ricorda")
    };
    let (r, _) = run_ui(&ctx, vec![], &mut render_on);
    let (_, out) = run_ui(
        &ctx,
        vec![egui::Event::PointerMoved(Pos2::new(r.rect.left() + 3.0, r.rect.center().y))],
        &mut render_on,
    );
    assert!(!fill_rects(&out, BUTTON_LIGHT_HOVER).is_empty(), "checked hover");

    // Keyboard: Tab focuses, Space toggles.
    let ctx = egui::Context::default();
    let kb = std::cell::RefCell::new(false);
    let mut render_kb = |ui: &mut egui::Ui| {
        let mut c = kb.borrow_mut();
        check_box(ui, &mut c, "Ricorda")
    };
    let (r0, out0) = run_ui(&ctx, vec![], &mut render_kb);
    assert!(ring_rects(&clipped_shapes_of(&out0)).is_empty());
    let (r1, out1) = run_ui(&ctx, vec![key_event(egui::Key::Tab)], &mut render_kb);
    assert!(r1.has_focus(), "Tab focuses check box");
    let ring = ring_rects(&clipped_shapes_of(&out1));
    assert_eq!(ring.len(), 1, "focus ring");
    assert!(approx(ring[0].width(), CHECK_BOX + FOCUS_WIDTH));
    assert!(approx(ring[0].height(), CHECK_BOX + FOCUS_WIDTH));
    assert!(approx(
        ring[0].center().x,
        r0.rect.left() + CHECK_BOX * 0.5
    ));
    let (_, _) = run_ui(&ctx, vec![key_event(egui::Key::Space)], &mut render_kb);
    assert!(*kb.borrow(), "Space toggles check box");
}

#[test]
fn test_check_box_disabled() {
    let ctx = egui::Context::default();
    let checked = std::cell::RefCell::new(false);
    let mut render = |ui: &mut egui::Ui| -> Response {
        let mut c = checked.borrow_mut();
        let mut resp = None;
        ui.add_enabled_ui(false, |ui| {
            resp = Some(check_box(ui, &mut c, "Ricorda"));
        });
        resp.unwrap()
    };
    let (r0, out_idle) = run_ui(&ctx, vec![], &mut render);
    let box_fill = |out: &egui::FullOutput| -> Vec<Color32> {
        clipped_shapes_of(out)
            .into_iter()
            .filter_map(|(_, s)| match s {
                egui::Shape::Rect(r)
                    if approx(r.rect.width(), CHECK_BOX)
                        && approx(r.rect.height(), CHECK_BOX) =>
                {
                    Some(r.fill)
                }
                _ => None,
            })
            .collect()
    };
    let idle = box_fill(&out_idle);
    assert_eq!(idle.len(), 1, "disabled box fill");
    assert_ne!(idle[0], CONTROL_HOVER);
    assert_ne!(idle[0], BUTTON_LIGHT);
    let center = Pos2::new(r0.rect.left() + CHECK_BOX * 0.5, r0.rect.center().y);
    let (r_hover, out_hover) =
        run_ui(&ctx, vec![egui::Event::PointerMoved(center)], &mut render);
    assert!(!r_hover.hovered(), "disabled no hover");
    assert_eq!(box_fill(&out_hover), idle, "no hover colour while disabled");
    assert!(ring_rects(&clipped_shapes_of(&out_hover)).is_empty());
    assert_ne!(out_hover.platform_output.cursor_icon, CursorIcon::PointingHand);
    let clicked = click_at(&ctx, center, &mut render);
    assert!(!*checked.borrow(), "disabled click ignored");
    assert!(!clicked.clicked());
    r0.request_focus();
    let (_, out_focus) = run_ui(&ctx, vec![], &mut render);
    assert!(ring_rects(&clipped_shapes_of(&out_focus)).is_empty());

    // Disabled checked box only fades.
    let ctx = egui::Context::default();
    let on = std::cell::RefCell::new(true);
    let (_, out) = run_ui(&ctx, vec![], |ui| {
        let mut c = on.borrow_mut();
        let mut resp = None;
        ui.add_enabled_ui(false, |ui| {
            resp = Some(check_box(ui, &mut c, "Ricorda"));
        });
        resp.unwrap()
    });
    assert!(fill_rects(&out, BUTTON_LIGHT).is_empty());
    assert!(fill_rects(&out, CONTROL_HOVER).is_empty());
}

// ------------------------------------------------------------------ slider

#[test]
fn test_slider_size_click_and_colours() {
    let ctx = egui::Context::default();
    let value = std::cell::Cell::new(20.0_f32);
    let mut render = |ui: &mut egui::Ui| {
        let mut v = value.get();
        let r = slider(ui, &mut v, 0.0..=100.0, 240.0, false);
        value.set(v);
        r
    };
    let (r, out) = run_ui(&ctx, vec![], &mut render);
    assert!(approx(r.rect.width(), 240.0), "slider w {:?}", r.rect);
    assert!(approx(r.rect.height(), SLIDER_HEIGHT), "slider h {:?}", r.rect);
    let rail = clipped_shapes_of(&out)
        .into_iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Rect(r)
                if r.fill == CONTROL && approx(r.rect.height(), SLIDER_RAIL) =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .expect("rail");
    assert!(approx(rail.width(), 240.0));
    assert!(!fill_rects(&out, BUTTON_LIGHT).is_empty(), "filled part/handle");
    let handle_r = SLIDER_HEIGHT / 2.5;
    let shapes = shapes_of(&out);
    let handle = shapes
        .iter()
        .find_map(|s| match s {
            egui::Shape::Circle(c)
                if approx(c.radius, handle_r) && c.fill == BUTTON_LIGHT && c.stroke.width == 0.0 =>
            {
                Some(c.center)
            }
            _ => None,
        })
        .expect("handle circle");
    assert!(handle.x > r.rect.left() && handle.x < r.rect.right());
    assert_no_color(&out, ACCENT);

    let pos = Pos2::new(r.rect.left() + 200.0, r.rect.center().y);
    let before = value.get();
    let _ = click_at(&ctx, pos, &mut render);
    assert!((value.get() - before).abs() > 1.0, "click changes value");
}

#[test]
fn test_slider_show_value_and_changed_both_parts() {
    let ctx = egui::Context::default();
    let value = std::cell::Cell::new(50.0_f32);
    let mut render = |ui: &mut egui::Ui| {
        let mut v = value.get();
        let r = slider(ui, &mut v, 0.0..=100.0, 240.0, true);
        value.set(v);
        r
    };
    let (r, out) = run_ui(&ctx, vec![], &mut render);
    assert!(approx(r.rect.width(), 240.0), "total width {:?}", r.rect);
    assert!(approx(r.rect.height(), SLIDER_HEIGHT));
    let shapes = clipped_shapes_of(&out);
    let (num, _) = text_info(&shapes, "50").expect("number text");
    let (size, family, _) = font_of(num);
    assert!(approx(size, FONT_BODY));
    assert_eq!(family, egui::FontFamily::Proportional);
    assert_eq!(num.fallback_color, TEXT_PRIMARY);
    assert!(num.pos.x > r.rect.center().x, "number on the right");
    let drag_bg = clipped_shapes_of(&out)
        .into_iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Rect(rect)
                if rect.fill == CONTROL
                    && approx(rect.rect.height(), SLIDER_HEIGHT)
                    && rect.stroke.width == 0.0 =>
            {
                Some(rect.rect)
            }
            _ => None,
        })
        .expect("drag background");
    assert!(drag_bg.right() <= r.rect.right() + TOL);

    // Tab focuses the DragValue first: ArrowUp changes the number and changed().
    let (_, _) = run_ui(&ctx, vec![key_event(egui::Key::Tab)], &mut render);
    let (_, _) = run_ui(&ctx, vec![key_event(egui::Key::ArrowUp)], &mut render);
    assert!(value.get() > 50.0, "DragValue keyboard changes value");
    let before = value.get();
    // Second Tab moves to the slider; ArrowRight changes it and changed().
    let (_, _) = run_ui(&ctx, vec![key_event(egui::Key::Tab)], &mut render);
    let (r2, _) = run_ui(&ctx, vec![key_event(egui::Key::ArrowRight)], &mut render);
    assert!(value.get() > before, "slider keyboard changes value");
    assert!(r2.changed(), "changed() reported for slider part");
}

#[test]
fn test_slider_disabled_and_keyboard() {
    let ctx = egui::Context::default();
    let value = std::cell::Cell::new(5_i32);
    let mut render = |ui: &mut egui::Ui| -> Response {
        let mut v = value.get();
        let mut resp = None;
        ui.add_enabled_ui(false, |ui| {
            resp = Some(slider(ui, &mut v, 0..=10, 200.0, false));
        });
        value.set(v);
        resp.unwrap()
    };
    let (r0, out_idle) = run_ui(&ctx, vec![], &mut render);
    let circles = |out: &egui::FullOutput| -> Vec<Color32> {
        shapes_of(out)
            .iter()
            .filter_map(|s| match s {
                egui::Shape::Circle(c) => Some(c.fill),
                _ => None,
            })
            .collect()
    };
    let idle = circles(&out_idle);
    assert!(!idle.is_empty());
    assert!(idle.iter().all(|c| *c != BUTTON_LIGHT && *c != BUTTON_LIGHT_HOVER));
    let center = r0.rect.center();
    let (r_hover, out_hover) = run_ui(&ctx, vec![egui::Event::PointerMoved(center)], &mut render);
    assert!(!r_hover.hovered());
    let mut hover = circles(&out_hover);
    let mut idle_sorted = idle.clone();
    hover.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
    idle_sorted.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
    assert_eq!(hover, idle_sorted, "no hover colour while disabled");
    assert_ne!(out_hover.platform_output.cursor_icon, CursorIcon::PointingHand);
    let pos = Pos2::new(r0.rect.left() + 160.0, center.y);
    let _ = click_at(&ctx, pos, &mut render);
    assert_eq!(value.get(), 5, "disabled slider ignores click");
    r0.request_focus();
    let (_, out_focus) = run_ui(&ctx, vec![], &mut render);
    assert!(ring_rects(&clipped_shapes_of(&out_focus)).is_empty());

    // Keyboard arrows.
    let ctx = egui::Context::default();
    let v = std::cell::Cell::new(5_i32);
    let mut render_kb = |ui: &mut egui::Ui| {
        let mut x = v.get();
        let r = slider(ui, &mut x, 0..=10, 200.0, false);
        v.set(x);
        r
    };
    let (r0, out0) = run_ui(&ctx, vec![], &mut render_kb);
    assert!(ring_rects(&clipped_shapes_of(&out0)).is_empty());
    let (r1, out1) = run_ui(&ctx, vec![key_event(egui::Key::Tab)], &mut render_kb);
    assert!(r1.has_focus());
    let ring = ring_rects(&clipped_shapes_of(&out1));
    assert_eq!(ring.len(), 1);
    assert!(approx(ring[0].width(), r0.rect.width() + FOCUS_WIDTH));
    let (r2, _) = run_ui(&ctx, vec![key_event(egui::Key::ArrowRight)], &mut render_kb);
    assert_eq!(v.get(), 6);
    assert!(r2.changed());
}

// -------------------------------------------------------------- text field

fn tf_box(output: &egui::FullOutput) -> Rect {
    clipped_shapes_of(output)
        .into_iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Rect(r) if r.fill == CONTROL && r.rounding == Rounding::same(RADIUS_BTN) => {
                Some(r.rect)
            }
            _ => None,
        })
        .expect("text field box")
}

fn field<'a>(label: &'a str, hint: &'a str, password: bool) -> TextField<'a> {
    TextField {
        id_salt: "tf",
        label,
        hint,
        password,
        width: 240.0,
    }
}

#[test]
fn test_text_field_size_label_hint_and_borders() {
    let ctx = egui::Context::default();
    let mut text = String::new();
    let (resp, out) = run_ui(&ctx, vec![], |ui| {
        text_field(ui, field("Nome", "Il tuo nome", false), &mut text)
    });
    let b = tf_box(&out);
    assert!(approx(b.width(), 240.0), "w {:?}", b);
    assert!(approx(b.height(), FIELD_HEIGHT), "h {:?}", b);
    assert!(resp.rect.width() <= b.width());

    let shapes = clipped_shapes_of(&out);
    let (label, _) = text_info(&shapes, "Nome").expect("label");
    let (size, family, color) = font_of(label);
    assert!(approx(size, FONT_META));
    assert_eq!(family, egui::FontFamily::Proportional);
    assert_eq!(color, TEXT_MUTED);
    let label_bottom = label.pos.y + label.galley.size().y;
    assert!(
        approx(b.top() - label_bottom, FIELD_LABEL_GAP),
        "gap {} != {FIELD_LABEL_GAP}",
        b.top() - label_bottom
    );
    let (hint, _) = text_info(&shapes, "Il tuo nome").expect("hint");
    let (hsize, _, hcolor) = font_of(hint);
    assert!(approx(hsize, FONT_BODY));
    assert_eq!(hcolor, TEXT_MUTED);
    assert!(approx(hint.pos.x, b.left() + FIELD_PAD));
    assert!(!has_rect(&out, |r| r.rect.width() > 100.0 && r.stroke.width > 0.0));

    // Label-less field sits at the top and starts right away.
    let ctx = egui::Context::default();
    let mut t2 = String::new();
    let (_, out2) = run_ui(&ctx, vec![], |ui| {
        text_field(ui, field("", "", false), &mut t2)
    });
    let b2 = tf_box(&out2);
    assert!(b2.top() < b.top(), "label pushes the field down");

    // Narrow window clamps the width.
    let ctx = egui::Context::default();
    let narrow = Rect::from_min_size(Pos2::ZERO, Vec2::new(120.0, 400.0));
    let mut t3 = String::new();
    let (_, out3) = run_ui_at(&ctx, narrow, vec![], |ui| {
        text_field(ui, field("", "", false), &mut t3)
    });
    assert!(approx(tf_box(&out3).width(), 120.0));

    // Hover and focus borders.
    let ctx = egui::Context::default();
    let mut t = String::new();
    let mut render = |ui: &mut egui::Ui| text_field(ui, field("Nome", "Hint", false), &mut t);
    let (_, _) = run_ui(&ctx, vec![], &mut render);
    let (_, out_hover) =
        run_ui(&ctx, vec![egui::Event::PointerMoved(Pos2::new(80.0, 30.0))], &mut render);
    assert!(
        has_rect(&out_hover, |r| r.stroke.width == 1.0
            && r.stroke.color == BORDER_HOVER
            && approx(r.rect.height(), FIELD_HEIGHT - 1.0)),
        "hover border"
    );
    let _ = run_ui(&ctx, vec![key_event(egui::Key::Tab)], &mut render);
    let (r_focus, out_focus) = run_ui(&ctx, vec![], &mut render);
    assert!(r_focus.has_focus());
    assert!(
        has_rect(&out_focus, |r| r.stroke.width == 1.0
            && r.stroke.color == TEXT_MUTED
            && approx(r.rect.height(), FIELD_HEIGHT - 1.0)),
        "focus border"
    );
}

#[test]
fn test_text_field_click_typing_enter_and_password() {
    let ctx = egui::Context::default();
    let text = std::cell::RefCell::new(String::new());
    let mut render = |ui: &mut egui::Ui| {
        let mut t = text.borrow_mut();
        text_field(ui, field("Nome", "Il tuo nome", false), &mut t)
    };
    let (_, out0) = run_ui(&ctx, vec![], &mut render);
    let b = tf_box(&out0);
    let _ = click_at(&ctx, Pos2::new(b.left() + 3.0, b.center().y), &mut render);
    let (resp, out1) = run_ui(&ctx, vec![egui::Event::Text("ciao".into())], &mut render);
    assert_eq!(*text.borrow(), "ciao");
    assert!(resp.changed(), "TextEdit changed()");
    let texts = text_shapes(&shapes_of(&out1));
    assert!(texts.iter().any(|t| t == "ciao"));
    assert!(!texts.iter().any(|t| t == "Il tuo nome"), "hint gone");
    let (resp_enter, _) = run_ui(&ctx, vec![key_event(egui::Key::Enter)], &mut render);
    assert!(resp_enter.lost_focus(), "Enter gives lost_focus");

    // Clicking the label focuses the text.
    let ctx = egui::Context::default();
    let t = std::cell::RefCell::new(String::new());
    let mut render2 = |ui: &mut egui::Ui| {
        let mut x = t.borrow_mut();
        text_field(ui, field("Nome", "", false), &mut x)
    };
    let (_, out) = run_ui(&ctx, vec![], &mut render2);
    let shapes = clipped_shapes_of(&out);
    let (label, _) = text_info(&shapes, "Nome").expect("label");
    let label_pos = Pos2::new(
        label.pos.x + label.galley.size().x * 0.5,
        label.pos.y + label.galley.size().y * 0.5,
    );
    let _ = click_at(&ctx, label_pos, &mut render2);
    let _ = run_ui(&ctx, vec![egui::Event::Text("x".into())], &mut render2);
    assert_eq!(*t.borrow(), "x", "label click focuses the text");

    // Password masks the painted text.
    let ctx = egui::Context::default();
    let secret = std::cell::RefCell::new(String::new());
    let mut render3 = |ui: &mut egui::Ui| {
        let mut s = secret.borrow_mut();
        text_field(ui, field("Password", "Password", true), &mut s)
    };
    let (_, out) = run_ui(&ctx, vec![], &mut render3);
    let b = tf_box(&out);
    let _ = click_at(&ctx, Pos2::new(b.left() + 4.0, b.center().y), &mut render3);
    let (_, out) = run_ui(&ctx, vec![egui::Event::Text("segreta".into())], &mut render3);
    assert_eq!(*secret.borrow(), "segreta");
    let texts = text_shapes(&shapes_of(&out));
    assert!(texts.iter().all(|t| !t.contains("segreta")), "secret painted");
    assert!(texts.iter().any(|t| t.chars().count() == 7));
}

#[test]
fn test_text_field_disabled() {
    let ctx = egui::Context::default();
    let text = std::cell::RefCell::new(String::new());
    let mut render = |ui: &mut egui::Ui| {
        let mut t = text.borrow_mut();
        let mut resp = None;
        ui.add_enabled_ui(false, |ui| {
            resp = Some(text_field(ui, field("Nome", "Hint", false), &mut t));
        });
        resp.unwrap()
    };
    let (_, out_idle) = run_ui(&ctx, vec![], &mut render);
    let box_rect = |out: &egui::FullOutput| -> Rect {
        clipped_shapes_of(out)
            .into_iter()
            .find_map(|(_, s)| match s {
                egui::Shape::Rect(r)
                    if r.rounding == Rounding::same(RADIUS_BTN)
                        && approx(r.rect.height(), FIELD_HEIGHT) =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("disabled box")
    };
    let b = box_rect(&out_idle);
    let (_, out_hover) =
        run_ui(&ctx, vec![egui::Event::PointerMoved(b.center())], &mut render);
    assert!(approx(box_rect(&out_hover).height(), FIELD_HEIGHT));
    assert!(!has_rect(&out_hover, |r| r.stroke.color == BORDER_HOVER));
    assert_ne!(out_hover.platform_output.cursor_icon, CursorIcon::Text);
    let _ = click_at(&ctx, Pos2::new(b.left() + 3.0, b.center().y), &mut render);
    let (resp, _) = run_ui(&ctx, vec![egui::Event::Text("no".into())], &mut render);
    assert_eq!(*text.borrow(), "");
    assert!(!resp.has_focus());
    let _ = resp;
    let _ = run_ui(&ctx, vec![key_event(egui::Key::Tab)], &mut render);
    let (_, out) = run_ui(&ctx, vec![], &mut render);
    assert!(!has_rect(&out, |r| r.stroke.color == TEXT_MUTED));
}

// ------------------------------------------------------------------ select

fn select_render<'a>(
    options: &'a [&'a str],
    current: &'a str,
    selected: Option<usize>,
) -> impl FnMut(&mut egui::Ui) -> SelectResponse + 'a {
    move |ui: &mut egui::Ui| select(ui, "sel", current, options, selected, 240.0)
}

#[test]
fn test_select_closed_look_hover_focus_and_ellipsis() {
    let ctx = egui::Context::default();
    let options = ["Uno", "Due", "Tre"];
    let mut render = select_render(&options, "Due", Some(1));
    let (sr, out) = run_ui(&ctx, vec![], &mut render);
    let c = sr.response.rect;
    assert!(approx(c.width(), 240.0), "w {:?}", c);
    assert!(approx(c.height(), FIELD_HEIGHT), "h {:?}", c);
    assert!(sr.picked.is_none());
    assert!(
        has_rect(&out, |r| r.fill == CONTROL
            && r.rounding == Rounding::same(RADIUS_BTN)
            && r.stroke.width == 0.0
            && approx(r.rect.width(), 240.0)),
        "control fill"
    );
    let shapes = clipped_shapes_of(&out);
    let (t, _) = text_info(&shapes, "Due").expect("current text");
    let (size, family, color) = font_of(t);
    assert!(approx(size, FONT_BODY));
    assert_eq!(family, egui::FontFamily::Proportional);
    assert_eq!(color, TEXT_PRIMARY);
    assert!(approx(t.pos.x, c.left() + ITEM_PAD));
    assert!(
        shapes.iter().any(|(_, s)| matches!(s, egui::Shape::Path(p)
            if p.fill == TEXT_MUTED && p.stroke.width == 0.0)),
        "arrow in TEXT_MUTED"
    );
    assert_no_color(&out, ACCENT);

    // Hover.
    let (_, out_hover) = run_ui(
        &ctx,
        vec![egui::Event::PointerMoved(c.center())],
        &mut render,
    );
    assert!(
        has_rect(&out_hover, |r| r.fill == CONTROL_HOVER
            && approx(r.rect.width(), 240.0)),
        "hover fill"
    );
    assert_eq!(out_hover.platform_output.cursor_icon, CursorIcon::PointingHand);

    // Focus ring inside the closed control.
    let ctx = egui::Context::default();
    let mut render = select_render(&options, "Due", Some(1));
    let (r0, out0) = run_ui(&ctx, vec![], &mut render);
    assert!(!has_focus_ring(&clipped_shapes_of(&out0)));
    let (r1, out1) = run_ui(&ctx, vec![key_event(egui::Key::Tab)], &mut render);
    assert!(r1.response.has_focus());
    assert!(has_focus_ring(&clipped_shapes_of(&out1)), "focus ring inside");
    let _ = r0;
    assert!(has_focus_ring(&clipped_shapes_of(&out1)));

    // Long text is cut with an ellipsis.
    let ctx = egui::Context::default();
    let long = "Un nome davvero molto lungo che non entra";
    let mut render = |ui: &mut egui::Ui| select(ui, "sel", long, &options, Some(0), 140.0);
    let (sr, out) = run_ui(&ctx, vec![], &mut render);
    assert!(approx(sr.response.rect.width(), 140.0));
    let shapes = clipped_shapes_of(&out);
    let elided = shapes.iter().any(|(_, s)| match s {
        egui::Shape::Text(t) => t.galley.elided,
        _ => false,
    });
    assert!(elided, "current text elided");
}

#[test]
fn test_select_click_pick_and_keyboard_path() {
    let ctx = egui::Context::default();
    let options = ["Uno", "Due", "Tre"];
    let mut render = select_render(&options, "Uno", Some(0));
    let (sr0, _) = run_ui(&ctx, vec![], &mut render);
    let control = sr0.response.rect;
    let _ = click_at(&ctx, control.center(), &mut render);
    for _ in 0..8 {
        let _ = run_ui(&ctx, vec![], &mut render);
    }
    let (_, out_open) = run_ui(&ctx, vec![], &mut render);
    let shapes = clipped_shapes_of(&out_open);
    for o in options {
        assert!(text_info(&shapes, o).is_some(), "option {o} visible");
    }
    let tre = option_center(&shapes, popup_rect(&shapes), "Tre");
    let picked = click_at(&ctx, tre, &mut render);
    assert_eq!(picked.picked, Some(2), "picked option");
    let (_, out_closed) = run_ui(&ctx, vec![], &mut render);
    assert!(
        !text_shapes(&shapes_of(&out_closed)).iter().any(|t| t == "Opzione"),
        "closed"
    );

    // Picking the already selected option still reports it.
    let ctx = egui::Context::default();
    let mut render = select_render(&options, "Uno", Some(0));
    let (sr0, _) = run_ui(&ctx, vec![], &mut render);
    let _ = click_at(&ctx, sr0.response.rect.center(), &mut render);
    for _ in 0..8 {
        let _ = run_ui(&ctx, vec![], &mut render);
    }
    let (_, out_open) = run_ui(&ctx, vec![], &mut render);
    let shapes_open = clipped_shapes_of(&out_open);
    let uno = option_center(&shapes_open, popup_rect(&shapes_open), "Uno");
    let picked = click_at(&ctx, uno, &mut render);
    assert_eq!(picked.picked, Some(0));

    // Keyboard: Tab, Enter opens, Tab to next option, Enter picks it.
    let ctx = egui::Context::default();
    let mut render = select_render(&options, "Uno", Some(0));
    let (_sr0, out0) = run_ui(&ctx, vec![], &mut render);
    assert!(!has_focus_ring(&clipped_shapes_of(&out0)));
    let (sr1, out1) = run_ui(&ctx, vec![key_event(egui::Key::Tab)], &mut render);
    assert!(sr1.response.has_focus());
    assert!(has_focus_ring(&clipped_shapes_of(&out1)));
    let (sr_enter, _) = run_ui(&ctx, vec![key_event(egui::Key::Enter)], &mut render);
    assert!(sr_enter.response.clicked(), "Enter opens");
    for _ in 0..8 {
        let _ = run_ui(&ctx, vec![], &mut render);
    }
    let (_, out_open) = run_ui(&ctx, vec![], &mut render);
    assert!(text_shapes(&shapes_of(&out_open)).iter().any(|t| t == "Due"));
    let mut ring_seen = false;
    for _ in 0..3 {
        let (_, out) = run_ui(&ctx, vec![key_event(egui::Key::Tab)], &mut render);
        if has_focus_ring(&clipped_shapes_of(&out)) {
            ring_seen = true;
            break;
        }
    }
    assert!(ring_seen, "Tab reaches an option row");
    let (picked, _) = run_ui(&ctx, vec![key_event(egui::Key::Enter)], &mut render);
    assert_eq!(picked.picked, Some(0), "Enter picks focused option");
    let (_, out_after) = run_ui(&ctx, vec![], &mut render);
    assert!(
        !clipped_shapes_of(&out_after)
            .iter()
            .any(|(_, s)| matches!(s, egui::Shape::Text(t) if t.galley.text() == "Tre")),
        "list closed after pick"
    );

    // Space also opens.
    let ctx = egui::Context::default();
    let mut render = select_render(&options, "Uno", Some(0));
    let _ = run_ui(&ctx, vec![], &mut render);
    let _ = run_ui(&ctx, vec![key_event(egui::Key::Tab)], &mut render);
    let (sr_space, _) = run_ui(&ctx, vec![key_event(egui::Key::Space)], &mut render);
    assert!(sr_space.response.clicked(), "Space opens");
    for _ in 0..8 {
        let _ = run_ui(&ctx, vec![], &mut render);
    }
    let (_, out_open) = run_ui(&ctx, vec![], &mut render);
    assert!(text_shapes(&shapes_of(&out_open)).iter().any(|t| t == "Tre"));
}

#[test]
fn test_select_disabled() {
    let ctx = egui::Context::default();
    let options = ["Uno", "Due", "Tre"];
    let mut render = |ui: &mut egui::Ui| -> SelectResponse {
        let mut sr = None;
        ui.add_enabled_ui(false, |ui| {
            sr = Some(select(ui, "sel", "Uno", &options, Some(0), 240.0));
        });
        sr.unwrap()
    };
    let (sr0, out_idle) = run_ui(&ctx, vec![], &mut render);
    let c = sr0.response.rect;
    assert!(
        has_rect(&out_idle, |r| approx(r.rect.width(), 240.0)
            && approx(r.rect.height(), FIELD_HEIGHT)
            && r.rounding == Rounding::same(RADIUS_BTN)),
        "disabled fill"
    );
    let center = c.center();
    let (r_hover, out_hover) =
        run_ui(&ctx, vec![egui::Event::PointerMoved(center)], &mut render);
    assert!(!r_hover.response.hovered());
    assert!(!has_rect(&out_hover, |r| r.fill == CONTROL_HOVER));
    assert_ne!(out_hover.platform_output.cursor_icon, CursorIcon::PointingHand);
    let clicked = click_at(&ctx, center, &mut render);
    assert_eq!(clicked.picked, None);
    let (_, out_after) = run_ui(&ctx, vec![], &mut render);
    assert!(
        !clipped_shapes_of(&out_after)
            .iter()
            .any(|(_, s)| matches!(s, egui::Shape::Text(t) if t.galley.text() == "Tre")),
        "disabled select never opens"
    );
    sr0.response.request_focus();
    let (_, out_focus) = run_ui(&ctx, vec![], &mut render);
    assert!(!has_focus_ring(&clipped_shapes_of(&out_focus)));
    assert!(ring_rects(&clipped_shapes_of(&out_focus)).is_empty());
}

#[derive(Clone, Copy)]
enum Place {
    Top,
    Middle,
    Bottom,
}

#[test]
fn test_select_popup_height_side_and_scroll() {
    let windows = [(900.0_f32, 560.0_f32), (1240.0, 760.0)];
    let counts = [3usize, 26];
    let places = [Place::Top, Place::Middle, Place::Bottom];
    for (w, h) in windows {
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h));
        for count in counts {
            let options: Vec<String> = (0..count).map(|i| format!("Opzione {}", i + 1)).collect();
            for place in places {
                let offset = match place {
                    Place::Top => 0.0,
                    Place::Middle => (h - FIELD_HEIGHT) * 0.5,
                    Place::Bottom => h - FIELD_HEIGHT,
                };
                let ctx = egui::Context::default();
                let mut render = |ui: &mut egui::Ui| {
                    ui.add_space(offset);
                    select(ui, "geom", "Opzione 1", &options, Some(0), 240.0)
                };
                let (sr0, _) = run_ui_at(&ctx, screen, vec![], &mut render);
                let control = sr0.response.rect;
                assert!(approx(control.height(), FIELD_HEIGHT), "{w}x{h}/{count}/{offset:?}");
                assert!(approx(control.width(), 240.0));
                click_at_screen(&ctx, screen, control.center(), &mut render);
                for _ in 0..5 {
                    let _ = run_ui_at(&ctx, screen, vec![], &mut render);
                }
                let (_, out) = run_ui_at(&ctx, screen, vec![], &mut render);
                let shapes = clipped_shapes_of(&out);
                let popup = shapes
                    .iter()
                    .find_map(|(_, s)| match s {
                        egui::Shape::Rect(r)
                            if r.fill == SURFACE_HOVER && r.rounding == Rounding::same(RADIUS_BTN) =>
                        {
                            Some(r.rect)
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("no popup {w}x{h}/{count}/{offset}"));
                assert!(approx(popup.width(), control.width()), "popup width {popup:?} vs {control:?}");
                assert!(
                    popup.min.x >= screen.min.x - TOL
                        && popup.max.x <= screen.max.x + TOL
                        && popup.min.y >= screen.min.y - TOL
                        && popup.max.y <= screen.max.y + TOL,
                    "popup escapes window {w}x{h}/{count}/{offset}: {popup:?}"
                );
                assert!(
                    popup.max.y <= control.top() + TOL || popup.min.y >= control.bottom() - TOL,
                    "popup covers control {w}x{h}/{count}/{offset}: {popup:?} vs {control:?}"
                );
                let natural = count as f32 * MIN_HIT + 2.0 * POPUP_PAD;
                let below_room = screen.bottom() - control.bottom() - POPUP_MARGIN;
                let above_room = control.top() - screen.top() - POPUP_MARGIN;
                let area_cap = ctx.style().spacing.default_area_size.y;
                let expected = natural.min(below_room.max(above_room)).min(area_cap);
                assert!(
                    approx(popup.height(), expected),
                    "popup height {} expected {expected} ({w}x{h}/{count}/{offset:?})",
                    popup.height()
                );
                if count == 3 {
                    for o in &options {
                        let hit = shapes.iter().find_map(|(clip, sh)| match sh {
                            egui::Shape::Text(t) if t.galley.text() == o => {
                                let vis = t.visual_bounding_rect().intersect(*clip);
                                let inside = vis.is_positive()
                                    && vis.min.y >= popup.min.y - TOL
                                    && vis.max.y <= popup.max.y + TOL;
                                if inside { Some(t) } else { None }
                            }
                            _ => None,
                        });
                        let t = hit.unwrap_or_else(|| panic!("missing {o} in popup {w}x{h}/{offset:?}"));
                        assert!(!t.galley.elided);
                    }
                } else {
                    assert!(
                        text_info(&shapes, "Opzione 26").is_none(),
                        "26th option should be scrolled out at open"
                    );
                    let center = popup.center();
                    let mut found = None;
                    let mut wheel_events = vec![egui::Event::PointerMoved(center)];
                    for _ in 0..40 {
                        wheel_events.push(egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: Vec2::new(0.0, -120.0),
                            modifiers: egui::Modifiers::NONE,
                        });
                    }
                    for _ in 0..40 {
                        let (_, out_w) = run_ui_at(&ctx, screen, wheel_events.clone(), &mut render);
                        for (clip, sh) in clipped_shapes_of(&out_w) {
                            if let egui::Shape::Text(t) = sh {
                                if t.galley.text() == "Opzione 26" {
                                    let text_rect = Rect::from_min_size(t.pos, t.galley.size());
                                    let visible = text_rect.intersect(clip);
                                    if visible.is_positive()
                                        && visible.height() >= text_rect.height() - 0.5
                                    {
                                        found = Some((text_rect.center(), visible));
                                        break;
                                    }
                                }
                            }
                        }
                        if found.is_some() {
                            break;
                        }
                    }
                    let (pos, visible) = found.unwrap_or_else(|| {
                        panic!("Opzione 26 never reached by scrolling {w}x{h}/{offset:?}")
                    });
                    assert!(visible.min.y >= screen.min.y && visible.max.y <= screen.max.y);
                    for _ in 0..20 {
                        let _ = run_ui_at(&ctx, screen, vec![], &mut render);
                    }
                    let picked = click_at_screen(&ctx, screen, pos, &mut render);
                    assert_eq!(picked.picked, Some(25), "last option picked {w}x{h}/{offset:?}");
                }
            }
        }
    }
}

#[test]
fn test_form_controls_have_no_accent() {
    for build in 0..4 {
        let ctx = egui::Context::default();
        let (_, out) = run_ui(&ctx, vec![], |ui| match build {
            0 => {
                let mut c = true;
                let _ = check_box(ui, &mut c, "Si");
            }
            1 => {
                let mut v: f32 = 3.0;
                let _ = slider(ui, &mut v, 0.0..=10.0, 160.0, true);
            }
            2 => {
                let mut t = String::from("ciao");
                let _ = text_field(ui, field("Nome", "Hint", false), &mut t);
            }
            _ => {
                let options = ["Uno", "Due"];
                let _ = select(ui, "acc", "Uno", &options, Some(0), 160.0);
            }
        });
        assert_no_color(&out, ACCENT);
    }
}
