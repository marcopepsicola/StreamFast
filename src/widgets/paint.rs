use std::sync::Arc;

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Rounding, Stroke, Vec2};

use crate::theme::*;

/// Paints a vertical linear gradient over `rect` using a single egui mesh quad.
pub fn paint_vertical_gradient(
    painter: &egui::Painter,
    rect: Rect,
    top: Color32,
    bottom: Color32,
) {
    let mut mesh = egui::Mesh::default();
    let white_uv = egui::epaint::WHITE_UV;
    let corners = [
        (rect.left_top(), top),
        (rect.right_top(), top),
        (rect.right_bottom(), bottom),
        (rect.left_bottom(), bottom),
    ];
    for (pos, color) in corners {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: white_uv,
            color,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// UV rectangle used to cover-crop a texture into `rect_size`, preserving aspect ratio.
/// `align_y` moves the vertical crop window: `0.5` is centered, `0.22` keeps more of the top.
pub fn cover_uv(tex_size: Vec2, rect_size: Vec2, align_y: f32) -> Rect {
    if tex_size.x <= 0.0 || tex_size.y <= 0.0 || rect_size.x <= 0.0 || rect_size.y <= 0.0 {
        return Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    }
    let tex_aspect = tex_size.x / tex_size.y;
    let rect_aspect = rect_size.x / rect_size.y;
    if tex_aspect > rect_aspect {
        let frac = rect_aspect / tex_aspect;
        let pad = (1.0 - frac) * 0.5;
        Rect::from_min_max(Pos2::new(pad, 0.0), Pos2::new(1.0 - pad, 1.0))
    } else {
        let frac = tex_aspect / rect_aspect;
        let excess = 1.0 - frac;
        let top = excess * align_y.clamp(0.0, 1.0);
        Rect::from_min_max(Pos2::new(0.0, top), Pos2::new(1.0, top + frac))
    }
}

/// Paints a texture into `rect` with cover crop and rounded corners.
pub fn paint_texture_cover(
    painter: &egui::Painter,
    rect: Rect,
    tex: &egui::TextureHandle,
    rounding: f32,
    align_y: f32,
) {
    let uv = cover_uv(tex.size_vec2(), rect.size(), align_y);
    painter.add(egui::epaint::RectShape {
        rect,
        // style-ok: texture cover uses the caller's corner radius
        rounding: Rounding::same(rounding),
        fill: IMAGE_TINT,
        stroke: Stroke::NONE,
        blur_width: 0.0,
        fill_texture_id: tex.id(),
        uv,
    });
}

/// Texture id of the cached 1x256 transparent-to-white vertical ramp used by `paint_rounded_fade`.
pub(super) fn ramp_texture_id(ctx: &egui::Context) -> egui::TextureId {
    let key = egui::Id::new("widgets_rounded_fade_ramp");
    if let Some(handle) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return handle.id();
    }
    let pixels = ramp_pixels();
    let image = egui::ColorImage {
        size: [1, 256],
        pixels,
    };
    let handle = ctx.load_texture("widgets_rounded_fade_ramp", image, egui::TextureOptions::LINEAR);
    let texture_id = handle.id();
    ctx.data_mut(|d| d.insert_temp(key, handle));
    texture_id
}

/// Fades `rect` (with rounded corners) from transparent at the top to `bottom` at the bottom.
/// `radius` converts into the rect's [`Rounding`]. `start_frac` is the fraction of the rect's
/// height that stays clear above the fade (0 fades the whole rect; a negative value starts the
/// fade above the rect). One textured `RectShape`, so egui keeps the corners soft.
pub(super) fn paint_rounded_fade(
    painter: &egui::Painter,
    rect: Rect,
    radius: impl Into<Rounding>,
    bottom: Color32,
    start_frac: f32,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let texture_id = ramp_texture_id(painter.ctx());
    // The ramp texture clamps: the same linear uv map serves a clear start above the rect
    // (`start_frac > 0`) and a fade already under way at its top (`start_frac < 0`).
    let uv_min_y = if start_frac != 0.0 {
        1.0 - 1.0 / (1.0 - start_frac)
    } else {
        0.5 / 256.0
    };
    painter.add(egui::epaint::RectShape {
        rect,
        rounding: radius.into(),
        fill: bottom,
        stroke: Stroke::NONE,
        blur_width: 0.0,
        fill_texture_id: texture_id,
        uv: Rect::from_min_max(Pos2::new(0.0, uv_min_y), Pos2::new(1.0, 255.5 / 256.0)),
    });
}

/// Paints a single-line galley that is truncated with an ellipsis at `max_width`.
pub(super) fn one_line(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> Arc<egui::text::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_width.max(0.0));
    painter.layout_job(job)
}

/// Strokes `rect` just inside its edge so the stroke's outer bounds stay within `rect`.
pub(super) fn paint_inset_stroke(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    width: f32,
    color: Color32,
) {
    // style-ok: inset stroke shrinks the caller's corner radius
    painter.rect_stroke(
        rect.shrink(width * 0.5),
        // style-ok: inset stroke radius subtracts half the stroke width
        Rounding::same((radius - width * 0.5).max(0.0)),
        Stroke::new(width, color),
    );
}

/// Keyboard focus ring: `FOCUS_WIDTH` of TEXT_PRIMARY inside `rect`, then 1 px of BG inside it.
pub(super) fn paint_focus(painter: &egui::Painter, rect: Rect, radius: f32) {
    let outer_w = FOCUS_WIDTH;
    // style-ok: focus ring shrinks the caller's corner radius
    painter.rect_stroke(
        rect.shrink(outer_w * 0.5),
        // style-ok: focus ring radius subtracts half the focus width
        Rounding::same((radius - outer_w * 0.5).max(0.0)),
        Stroke::new(outer_w, TEXT_PRIMARY),
    );
    let inner_w = 1.0_f32;
    let inner_inset = outer_w + inner_w * 0.5;
    // style-ok: inner focus line shrinks the caller's corner radius
    painter.rect_stroke(
        rect.shrink(inner_inset),
        // style-ok: inner focus radius subtracts the inner inset
        Rounding::same((radius - inner_inset).max(0.0)),
        Stroke::new(inner_w, BG),
    );
}

/// Keyboard focus ring just outside `rect`: `FOCUS_WIDTH` of TEXT_PRIMARY hugging its edge.
pub(super) fn paint_focus_outside(painter: &egui::Painter, rect: Rect, radius: f32) {
    let half = FOCUS_WIDTH * 0.5;
    // style-ok: outer focus ring expands the caller's corner radius
    painter.rect_stroke(
        rect.expand(half),
        // style-ok: outer focus radius adds half the focus width
        Rounding::same(radius + half),
        Stroke::new(FOCUS_WIDTH, TEXT_PRIMARY),
    );
}

/// Side of a soft fade that is fully opaque; the opposite side is transparent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FadeSide {
    Left,
    Top,
    Bottom,
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Paints a soft fade over `rect` in one mesh of 24 strips: `color` on the opaque `side`,
/// fading smoothly (smoothstep) to exactly transparent on the opposite side.
#[cfg(test)]
pub(super) fn paint_soft_fade(
    painter: &egui::Painter,
    rect: Rect,
    side: FadeSide,
    color: Color32,
) {
    paint_soft_fade_extended(painter, rect, side, color, 0.0, 0.0);
}

/// Like `paint_soft_fade`, with `opaque_out` px of solid `color` added past `rect` on the
/// opaque side and `ends_out` px added past both ends of the fade. The colour at `rect`'s edge
/// stays the opaque `color`.
pub(super) fn paint_soft_fade_extended(
    painter: &egui::Painter,
    rect: Rect,
    side: FadeSide,
    color: Color32,
    opaque_out: f32,
    ends_out: f32,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    const STRIPS: usize = 24;
    let mut mesh = egui::Mesh::default();
    let white_uv = egui::epaint::WHITE_UV;
    let push_row = |mesh: &mut egui::Mesh, along: f32, c: Color32| {
        let (a, b) = match side {
            FadeSide::Left => (
                Pos2::new(along, rect.top() - ends_out),
                Pos2::new(along, rect.bottom() + ends_out),
            ),
            FadeSide::Top => (
                Pos2::new(rect.left() - ends_out, along),
                Pos2::new(rect.right() + ends_out, along),
            ),
            FadeSide::Bottom => (
                Pos2::new(rect.left() - ends_out, along),
                Pos2::new(rect.right() + ends_out, along),
            ),
        };
        mesh.vertices.push(egui::epaint::Vertex {
            pos: a,
            uv: white_uv,
            color: c,
        });
        mesh.vertices.push(egui::epaint::Vertex {
            pos: b,
            uv: white_uv,
            color: c,
        });
    };
    let mut rows = 0usize;
    if opaque_out > 0.0 {
        let out = match side {
            FadeSide::Left => rect.left() - opaque_out,
            FadeSide::Top => rect.top() - opaque_out,
            FadeSide::Bottom => rect.bottom() + opaque_out,
        };
        push_row(&mut mesh, out, color);
        rows += 1;
    }
    for i in 0..=STRIPS {
        let t = i as f32 / STRIPS as f32;
        let c = fade_colour(color, 1.0 - smoothstep(t));
        let along = match side {
            FadeSide::Left => rect.left() + rect.width() * t,
            FadeSide::Top => rect.top() + rect.height() * t,
            FadeSide::Bottom => rect.bottom() - rect.height() * t,
        };
        push_row(&mut mesh, along, c);
        rows += 1;
    }
    for i in 0..rows - 1 {
        let base = (i * 2) as u32;
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base + 1, base + 3, base + 2);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Progress bar inside the picture's rounded corners: the last PROGRESS_HEIGHT strip of `img_rect`.
pub(super) fn paint_progress(painter: &egui::Painter, img_rect: Rect, radius: f32, progress: f32) {
    let p = if progress.is_nan() {
        0.0
    } else {
        progress.clamp(0.0, 1.0)
    };
    let strip = Rect::from_min_max(
        Pos2::new(img_rect.left(), img_rect.bottom() - PROGRESS_HEIGHT),
        img_rect.right_bottom(),
    );
    // style-ok: progress corners follow the calling card's radius
    let rounding = Rounding::same(radius);
    painter
        .with_clip_rect(strip)
        // style-ok: progress track uses the calling card's radius
        .rect_filled(img_rect, rounding, BAR_TRACK);
    if p > 0.0 {
        let fill_w = (img_rect.width() * p)
            .max(radius + 2.0)
            .min(img_rect.width());
        let fill_strip = Rect::from_min_size(strip.min, Vec2::new(fill_w, strip.height()));
        painter
            .with_clip_rect(fill_strip)
            // style-ok: progress fill uses the calling card's radius
            .rect_filled(img_rect, rounding, ACCENT);
    }
}
