use eframe::egui::{self, Color32, Pos2, RawInput, Rect, Response, Rounding, Vec2};

use crate::theme::*;

pub(super) fn run_frame<R>(f: impl FnOnce(&egui::Context) -> R) -> (R, egui::FullOutput) {
    let ctx = egui::Context::default();
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(1280.0, 720.0),
        )),
        ..Default::default()
    };
    let mut f = Some(f);
    let mut result = None;
    let output = ctx.run(input, |ctx| {
        if let Some(f) = f.take() {
            result = Some(f(ctx));
        }
    });
    (result.unwrap(), output)
}

pub(super) fn collect_shapes(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
    match shape {
        egui::Shape::Vec(v) => {
            for s in v {
                collect_shapes(s, out);
            }
        }
        other => out.push(other.clone()),
    }
}

pub(super) fn shapes_of(output: &egui::FullOutput) -> Vec<egui::Shape> {
    let mut out = Vec::new();
    for clipped in &output.shapes {
        collect_shapes(&clipped.shape, &mut out);
    }
    out
}

pub(super) fn text_shapes(shapes: &[egui::Shape]) -> Vec<String> {
    shapes
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

pub(super) fn default_screen() -> Rect {
    Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0))
}

/// Small colour texture for card tests, loaded once per context and kept alive in its data.
pub(super) fn test_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let key = egui::Id::new("widgets_test_texture");
    if let Some(handle) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return handle;
    }
    let handle = ctx.load_texture(
        "widgets_test_texture",
        egui::ColorImage::new([4, 4], Color32::from_rgb(10, 20, 30)),
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(key, handle.clone()));
    handle
}

pub(super) fn run_ui_at<R>(
    ctx: &egui::Context,
    screen: Rect,
    events: Vec<egui::Event>,
    mut f: impl FnMut(&mut egui::Ui) -> R,
) -> (R, egui::FullOutput) {
    let input = RawInput {
        screen_rect: Some(screen),
        events,
        ..Default::default()
    };
    let mut result = None;
    let output = ctx.run(input, |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                result = Some(f(ui));
            });
    });
    (result.unwrap(), output)
}

pub(super) fn run_ui<R>(
    ctx: &egui::Context,
    events: Vec<egui::Event>,
    f: impl FnMut(&mut egui::Ui) -> R,
) -> (R, egui::FullOutput) {
    run_ui_at(ctx, default_screen(), events, f)
}

pub(super) fn clipped_shapes_of(output: &egui::FullOutput) -> Vec<(Rect, egui::Shape)> {
    fn push(clip: Rect, shape: &egui::Shape, out: &mut Vec<(Rect, egui::Shape)>) {
        match shape {
            egui::Shape::Vec(v) => {
                for s in v {
                    push(clip, s, out);
                }
            }
            other => out.push((clip, other.clone())),
        }
    }
    let mut out = Vec::new();
    for clipped in &output.shapes {
        push(clipped.clip_rect, &clipped.shape, &mut out);
    }
    out
}

pub(super) fn press_event(pos: Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

pub(super) fn key_event(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

pub(super) fn click_at<R>(
    ctx: &egui::Context,
    pos: Pos2,
    mut f: impl FnMut(&mut egui::Ui) -> R,
) -> R {
    let _ = run_ui(ctx, vec![], &mut f);
    let _ = run_ui(ctx, vec![egui::Event::PointerMoved(pos)], &mut f);
    let _ = run_ui(ctx, vec![press_event(pos, true)], &mut f);
    let (result, _) = run_ui(ctx, vec![press_event(pos, false)], &mut f);
    result
}

pub(super) fn has_focus_ring(shapes: &[(Rect, egui::Shape)]) -> bool {
    let outer = shapes.iter().any(|(_, s)| {
        matches!(s, egui::Shape::Rect(r)
            if r.stroke.width == FOCUS_WIDTH && r.stroke.color == TEXT_PRIMARY)
    });
    let inner = shapes.iter().any(|(_, s)| {
        matches!(s, egui::Shape::Rect(r)
            if r.stroke.width == 1.0 && r.stroke.color == BG)
    });
    outer && inner
}

pub(super) fn text_shape<'a>(
    shapes: &'a [(Rect, egui::Shape)],
    text: &str,
) -> Option<&'a egui::epaint::TextShape> {
    shapes.iter().find_map(|(_, s)| match s {
        egui::Shape::Text(t) if t.galley.text() == text => Some(t),
        _ => None,
    })
}

pub(super) fn family_of(shapes: &[(Rect, egui::Shape)], text: &str) -> egui::FontFamily {
    let t = text_shape(shapes, text).unwrap_or_else(|| panic!("missing text {text:?}"));
    t.galley.job.sections[0].format.font_id.family.clone()
}

pub(super) fn assert_shapes_inside(output: &egui::FullOutput, rect: Rect, what: &str) {
    let allowed = rect.expand(0.01);
    for (clip, shape) in clipped_shapes_of(output) {
        let vb = shape.visual_bounding_rect();
        if !vb.is_positive() {
            continue;
        }
        let clipped = vb.intersect(clip);
        if !clipped.is_positive() {
            continue;
        }
        assert!(
            clipped.min.x >= allowed.min.x
                && clipped.max.x <= allowed.max.x
                && clipped.min.y >= allowed.min.y
                && clipped.max.y <= allowed.max.y,
            "{what}: shape {shape:?} bounds {clipped:?} escape {rect:?}"
        );
    }
}

pub(super) fn assert_focus_and_enter(
    mut render: impl FnMut(&mut egui::Ui) -> Response,
    name: &str,
) {
    let ctx = egui::Context::default();
    let (r0, out0) = run_ui(&ctx, vec![], &mut render);
    assert!(
        !has_focus_ring(&clipped_shapes_of(&out0)),
        "{name}: ring before focus"
    );
    r0.request_focus();
    let (r1, out1) = run_ui(&ctx, vec![], &mut render);
    assert!(r1.has_focus(), "{name}: no focus");
    assert!(
        has_focus_ring(&clipped_shapes_of(&out1)),
        "{name}: ring missing"
    );
    let (r2, _) = run_ui(&ctx, vec![key_event(egui::Key::Enter)], &mut render);
    assert!(r2.clicked(), "{name}: Enter should click");
}

pub(super) fn button_fill(output: &egui::FullOutput) -> Color32 {
    clipped_shapes_of(output)
        .into_iter()
        .find_map(|(_, shape)| match shape {
            egui::Shape::Rect(r)
                if r.rounding == Rounding::same(RADIUS_BTN)
                    && r.fill != Color32::TRANSPARENT
                    && r.stroke.width == 0.0 =>
            {
                Some(r.fill)
            }
            _ => None,
        })
        .expect("button background rect")
}
