use std::sync::Arc;

use eframe::egui::{self, FontId, Pos2, Rect, Rounding, Stroke, Vec2};

use crate::theme::*;

use super::paint::{
    cover_uv, paint_rounded_fade, paint_soft_fade_extended, paint_texture_cover, FadeSide,
};

/// Picture drawn on the right of the hero banner.
#[derive(Clone, Copy)]
pub enum HeroPicture<'a> {
    None,
    /// Cover-cropped picture filling the right side under soft fades.
    Cover(&'a egui::TextureHandle),
    /// Whole picture fitted in the right-hand box, without fades.
    Poster(&'a egui::TextureHandle),
}

/// Home hero banner: background with an optional picture on the right (cover with soft fades,
/// or a whole poster), plus a text column on the left. `pad` is the text column's left padding.
/// The text closure lays its parts out bottom-up: its first added part sits at the bottom, its
/// last above it. When the rect is not visible the closure is not called.
pub fn hero(
    ui: &mut egui::Ui,
    height: f32,
    pad: f32,
    picture: HeroPicture<'_>,
    add_text: impl FnOnce(&mut egui::Ui),
) -> Rect {
    let width = ui.available_width().max(0.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return rect;
    }
    let painter = ui.painter().clone();
    painter.rect_filled(rect, Rounding::same(SQUARE), BG);

    let text_x = rect.left() + pad;
    let max_text_w = (rect.width() * 0.42).min(540.0).max(320.0);
    let text_w = max_text_w.min((rect.right() - text_x).max(0.0));
    let text_rect = Rect::from_min_max(
        Pos2::new(text_x, rect.top()),
        Pos2::new(text_x + text_w, (rect.bottom() - 16.0).max(rect.top())),
    );

    match picture {
        HeroPicture::None => {}
        HeroPicture::Cover(tex) => {
            let pic_left = (text_rect.right() - 110.0).round().max(rect.left());
            let pic_rect = Rect::from_min_max(
                Pos2::new(pic_left, rect.top()),
                rect.right_bottom(),
            );
            let pw = pic_rect.width();
            paint_texture_cover(&painter, pic_rect, tex, 0.0, 0.2);
            // The fades reach 1 px past the picture on their opaque side and both ends, clipped
            // to the hero expanded by 1 px, so the picture's soft edge shows no hairline.
            let clipped = painter.with_clip_rect(rect.expand(1.0));
            // Left fade: opaque BG at the picture's left edge, clear at 0.42 * pw.
            let left_fade = Rect::from_min_max(
                pic_rect.min,
                Pos2::new(pic_rect.left() + 0.42 * pw, pic_rect.bottom()),
            );
            paint_soft_fade_extended(&clipped, left_fade, FadeSide::Left, BG, 1.0, 1.0);
            // Bottom fade: clear at half the hero height, opaque BG at the bottom.
            let mid_y = pic_rect.top() + rect.height() * 0.5;
            let bottom_fade = Rect::from_min_max(
                Pos2::new(pic_rect.left(), mid_y),
                pic_rect.right_bottom(),
            );
            paint_soft_fade_extended(&clipped, bottom_fade, FadeSide::Bottom, BG, 1.0, 1.0);
            // Top fade: opaque BG at the top, clear 40 px below.
            let top_fade = Rect::from_min_max(
                pic_rect.min,
                Pos2::new(
                    pic_rect.right(),
                    pic_rect.top() + pic_rect.height().min(40.0),
                ),
            );
            paint_soft_fade_extended(&clipped, top_fade, FadeSide::Top, BG, 1.0, 1.0);
        }
        HeroPicture::Poster(tex) => {
            let box_rect = Rect::from_min_max(
                Pos2::new(text_rect.right() + 24.0, rect.top() + 16.0),
                Pos2::new(rect.right() - pad, rect.bottom() - 16.0),
            );
            let tex_size = tex.size_vec2();
            if tex_size.x > 0.0
                && tex_size.y > 0.0
                && box_rect.width() > 0.0
                && box_rect.height() > 0.0
            {
                let scale =
                    (box_rect.width() / tex_size.x).min(box_rect.height() / tex_size.y);
                let size = tex_size * scale;
                let fitted = Rect::from_min_size(
                    Pos2::new(
                        box_rect.right() - size.x,
                        box_rect.center().y - size.y * 0.5,
                    ),
                    size,
                );
                paint_texture_cover(&painter, fitted, tex, RADIUS_CARD, 0.5);
            }
        }
    }

    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("hero_text")
            .max_rect(text_rect)
            .layout(egui::Layout::bottom_up(egui::Align::LEFT)),
    );
    text_ui.spacing_mut().item_spacing = Vec2::ZERO;
    add_text(&mut text_ui);

    rect
}

/// Draws the title sheet's header picture: only the part of `full` below `view_top`, with
/// `RADIUS_WINDOW` top corners and square bottom corners, a `SURFACE_HOVER` fill, the
/// cover-cropped texture whose uv starts at the scrolled-off share (so the picture does not
/// slide) and a bottom fade to `SURFACE`. A square `SURFACE` strip covers the bottom edge so
/// no faint line shows against the sheet. Paints nothing when the visible part is shorter than
/// two corner radii.
pub fn sheet_picture(
    painter: &egui::Painter,
    full: Rect,
    view_top: f32,
    tex: Option<&egui::TextureHandle>,
) {
    let vis = Rect::from_min_max(
        Pos2::new(full.left(), full.top().max(view_top)),
        full.right_bottom(),
    );
    if vis.width() <= 0.0 || vis.height() < 2.0 * RADIUS_WINDOW {
        return;
    }
    // style-ok: header needs rounded top corners and square bottom corners
    let rounding = Rounding {
        nw: RADIUS_WINDOW,
        ne: RADIUS_WINDOW,
        sw: SQUARE,
        se: SQUARE,
    };
    // style-ok: rect_filled applies the per-corner header rounding computed above
    painter.rect_filled(vis, rounding, SURFACE_HOVER);
    if let Some(tex) = tex {
        let mut uv = cover_uv(tex.size_vec2(), full.size(), 0.20);
        let hidden = (vis.top() - full.top()).max(0.0);
        if full.height() > 0.0 {
            uv.min.y += (hidden / full.height()) * uv.height();
        }
        painter.add(egui::epaint::RectShape {
            rect: vis,
            rounding,
            fill: IMAGE_TINT,
            stroke: Stroke::NONE,
            blur_width: 0.0,
            fill_texture_id: tex.id(),
            uv,
        });
    }
    let start_frac = 1.0 - SHEET_HEADER_FADE / vis.height();
    paint_rounded_fade(painter, vis, rounding, SURFACE, start_frac);
    // Cover the anti-aliased bottom edge of the fade across the whole header width.
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(full.left(), full.bottom() - 1.5),
            Pos2::new(full.right(), full.bottom() + 1.5),
        ),
        Rounding::same(SQUARE),
        SURFACE,
    );
}

/// Hero title galley: bold, TEXT_PRIMARY, `FONT_HERO_TITLE` with -0.5 letter spacing when it
/// fits one row within `max_width`; otherwise `FONT_HERO_TITLE_LONG` wrapped to at most 2 rows.
pub fn hero_name(ui: &egui::Ui, name: &str, max_width: f32) -> Arc<egui::text::Galley> {
    let max_w = max_width.max(0.0);
    let bold = bold_family(ui.ctx());
    let single = hero_title_job(
        name,
        FontId::new(FONT_HERO_TITLE, bold.clone()),
        -0.5,
        f32::INFINITY,
        1,
    );
    let single = ui.fonts(|f| f.layout_job(single));
    if single.size().x <= max_w {
        return single;
    }
    let wrapped = hero_title_job(
        name,
        FontId::new(FONT_HERO_TITLE_LONG, bold),
        0.0,
        max_w,
        2,
    );
    ui.fonts(|f| f.layout_job(wrapped))
}

fn hero_title_job(
    name: &str,
    font: FontId,
    spacing: f32,
    max_width: f32,
    max_rows: usize,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        name,
        0.0,
        egui::text::TextFormat {
            font_id: font,
            extra_letter_spacing: spacing,
            color: TEXT_PRIMARY,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width,
        max_rows,
        ..Default::default()
    };
    job
}

/// One-line hero facts: joined with three spaces, `FONT_META` semi-bold TEXT_MUTED, elided at the
/// available width. An empty slice allocates nothing.
pub fn hero_facts(ui: &mut egui::Ui, facts: &[&str]) {
    if facts.is_empty() {
        return;
    }
    let text = facts.join("   ");
    let font = FontId::new(FONT_META, semi_family(ui.ctx()));
    let avail = ui.available_width().max(0.0);
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &text,
        0.0,
        egui::text::TextFormat {
            font_id: font,
            color: TEXT_MUTED,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(avail);
    let galley = ui.fonts(|f| f.layout_job(job));
    let (rect, _) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().galley(rect.min, galley, TEXT_MUTED);
    }
}

/// Hero overview paragraph: `FONT_BODY` TEXT_BODY, 22 px line height, wrapped at the available
/// width and elided after `max_rows` rows.
pub fn hero_overview(ui: &mut egui::Ui, text: &str, max_rows: usize) {
    if text.is_empty() || max_rows == 0 {
        return;
    }
    let avail = ui.available_width().max(0.0);
    let mut job = egui::text::LayoutJob::default();
    job.append(
        text,
        0.0,
        egui::text::TextFormat {
            font_id: FontId::proportional(FONT_BODY),
            line_height: Some(22.0),
            color: TEXT_BODY,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: avail,
        max_rows,
        ..Default::default()
    };
    let galley = ui.fonts(|f| f.layout_job(job));
    let (rect, _) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().galley(rect.min, galley, TEXT_BODY);
    }
}
