use eframe::egui::{self, Color32, FontId, Pos2, Rect, Response, Rounding, Sense, Stroke, Vec2};

use crate::theme::*;

use super::paint::{
    cover_uv, one_line, paint_focus, paint_inset_stroke, paint_progress, paint_rounded_fade,
    paint_texture_cover,
};

pub(super) enum Art<'a> {
    Gradient(Color32, Color32),
    Texture(&'a egui::TextureHandle, f32),
}

pub(super) fn poster_card_impl(ui: &mut egui::Ui, size: Vec2, art: Art<'_>) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = ui.is_enabled() && response.hovered();
        let rounding = RADIUS_CARD;
        let painter = ui.painter();
        let mut is_texture = false;
        match art {
            Art::Gradient(top, bottom) => {
                // Opaque two-colour placeholder: top fill, then a transparent->bottom fade over it.
                painter.rect_filled(rect, Rounding::same(rounding), top);
                paint_rounded_fade(painter, rect, rounding, bottom);
                if hovered {
                    // Dark bottom fade to signal clickability.
                    paint_rounded_fade(painter, rect, rounding, SCRIM_MID);
                }
            }
            Art::Texture(tex, align_y) => {
                is_texture = true;
                let uv = cover_uv(tex.size_vec2(), rect.size(), align_y);
                let uv = if hovered {
                    // Zoom the image inside the card without deforming or overflowing its rounded bounds.
                    let center = uv.center();
                    let half = uv.size() * (0.5 / 1.035);
                    Rect::from_min_max(center - half, center + half)
                } else {
                    uv
                };
                painter.add(egui::epaint::RectShape {
                    rect,
                    rounding: Rounding::same(rounding),
                    fill: IMAGE_TINT,
                    stroke: Stroke::NONE,
                    blur_width: 0.0,
                    fill_texture_id: tex.id(),
                    uv,
                });
                paint_rounded_fade(painter, rect, rounding, SCRIM_MID);
            }
        }
        if hovered {
            paint_inset_stroke(painter, rect, rounding, 1.5, ACCENT);
        } else if is_texture {
            paint_inset_stroke(painter, rect, rounding, 1.0, BORDER_SUBTLE);
        }
        if ui.is_enabled() && response.has_focus() {
            paint_focus(painter, rect, rounding);
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn continue_card_impl(
    ui: &mut egui::Ui,
    width: f32,
    art: Art<'_>,
    title: &str,
    subtitle: &str,
    progress: f32,
) -> Response {
    let img_h = width * 9.0 / 16.0;
    let title_font = FontId::new(FONT_CARD_TITLE, semi_family(ui.ctx()));
    let sub_font = FontId::proportional(FONT_META);
    let (title_h, sub_h) = ui.fonts(|f| (f.row_height(&title_font), f.row_height(&sub_font)));
    let total_h = img_h + CARD_TEXT_GAP + title_h + CARD_LINE_GAP + sub_h;

    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, total_h), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = ui.is_enabled() && response.hovered();
        let img_rect = Rect::from_min_size(rect.min, Vec2::new(width, img_h));
        let rounding = RADIUS_CARD;
        let painter = ui.painter();
        match art {
            Art::Gradient(top, bottom) => {
                // Opaque two-colour placeholder: top fill, then a transparent->bottom fade over it.
                painter.rect_filled(img_rect, Rounding::same(rounding), top);
                paint_rounded_fade(painter, img_rect, rounding, bottom);
            }
            Art::Texture(tex, align_y) => {
                paint_texture_cover(painter, img_rect, tex, rounding, align_y);
            }
        }
        paint_progress(painter, img_rect, rounding, progress);
        // Border over the image (slightly brighter on hover).
        let border_color = if hovered { BORDER_HOVER } else { BORDER_SUBTLE };
        paint_inset_stroke(painter, img_rect, rounding, 1.0, border_color);
        // Title + subtitle lines below the image, elided to the card width.
        let title_galley = one_line(painter, title, title_font, TEXT_PRIMARY, width);
        let title_pos = Pos2::new(rect.left(), img_rect.bottom() + CARD_TEXT_GAP);
        painter.galley(title_pos, title_galley, TEXT_PRIMARY);
        let sub_galley = one_line(painter, subtitle, sub_font, TEXT_MUTED, width);
        let sub_pos = Pos2::new(rect.left(), title_pos.y + title_h + CARD_LINE_GAP);
        painter.galley(sub_pos, sub_galley, TEXT_MUTED);
        if ui.is_enabled() && response.has_focus() {
            paint_focus(painter, img_rect, rounding);
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 2:3 poster card with rounded vertical gradient and hover affordance.
pub fn poster_card(
    ui: &mut egui::Ui,
    size: Vec2,
    top: Color32,
    bottom: Color32,
    _label: &str,
) -> Response {
    poster_card_impl(ui, size, Art::Gradient(top, bottom))
}

/// 16:9 continue-watching card: gradient art, progress bar, title and subtitle.
pub fn continue_card(
    ui: &mut egui::Ui,
    width: f32,
    top: Color32,
    bottom: Color32,
    title: &str,
    subtitle: &str,
    progress: f32,
) -> Response {
    continue_card_impl(ui, width, Art::Gradient(top, bottom), title, subtitle, progress)
}

/// 16:9 continue-watching card backed by a real texture: cover art, progress bar, title and subtitle.
pub fn continue_card_texture(
    ui: &mut egui::Ui,
    width: f32,
    tex: &egui::TextureHandle,
    align_y: f32,
    title: &str,
    subtitle: &str,
    progress: f32,
) -> Response {
    continue_card_impl(
        ui,
        width,
        Art::Texture(tex, align_y),
        title,
        subtitle,
        progress,
    )
}

/// 2:3 poster card backed by a real texture: hover zoom, accent border and subtle bottom fade.
pub fn poster_card_texture(
    ui: &mut egui::Ui,
    size: Vec2,
    tex: &egui::TextureHandle,
) -> Response {
    poster_card_impl(ui, size, Art::Texture(tex, 0.5))
}
