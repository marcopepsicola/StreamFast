use eframe::egui::{self, Color32, FontId, Pos2, Rect, Response, Rounding, Sense, Vec2};

use crate::theme::*;

use super::icons::{draw_icon, Icon};
use super::label_icons::{draw_label_icon, LabelIcon};
use super::paint::{
    one_line, paint_focus, paint_inset_stroke, paint_progress, paint_rounded_fade,
    paint_texture_cover,
};

pub(super) enum Art<'a> {
    Texture(&'a egui::TextureHandle, f32),
    Missing,
}

pub(super) fn poster_card_impl(
    ui: &mut egui::Ui,
    size: Vec2,
    art: Art<'_>,
    name: &str,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = ui.is_enabled() && (response.hovered() || response.context_menu_opened());
        let focused = ui.is_enabled() && response.has_focus();
        let painter = ui.painter();
        match art {
            Art::Texture(tex, align_y) => {
                paint_texture_cover(painter, rect, tex, RADIUS_CARD, align_y);
            }
            Art::Missing => {}
        }
        if hovered || focused {
            // Name scrim: covers only the lower 55% of the picture, clear above.
            paint_rounded_fade(painter, rect, RADIUS_CARD, SCRIM_NAME, 1.0 - 0.55);
            if !name.is_empty() {
                let font = FontId::new(FONT_CARD_TITLE, semi_family(ui.ctx()));
                let max_w = (size.x - 2.0 * CARD_NAME_PAD).max(0.0);
                let mut job = egui::text::LayoutJob::default();
                job.wrap = egui::text::TextWrapping {
                    max_width: max_w,
                    max_rows: 3,
                    ..Default::default()
                };
                job.append(
                    name,
                    0.0,
                    egui::text::TextFormat {
                        font_id: font,
                        color: TEXT_PRIMARY,
                        ..Default::default()
                    },
                );
                let galley = ui.fonts(|f| f.layout_job(job));
                let pos = Pos2::new(
                    rect.left() + CARD_NAME_PAD,
                    rect.bottom() - CARD_NAME_PAD - galley.size().y,
                );
                painter.galley(pos, galley, TEXT_PRIMARY);
            }
        }
        if hovered {
            paint_inset_stroke(painter, rect, RADIUS_CARD, 2.0, TEXT_PRIMARY);
        }
        if focused {
            paint_focus(painter, rect, RADIUS_CARD);
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Height of a continue card of `width`: picture plus title and subtitle lines.
pub fn continue_card_height(ui: &egui::Ui, width: f32) -> f32 {
    let img_h = width * 9.0 / 16.0;
    let title_font = FontId::new(FONT_CARD_TITLE, semi_family(ui.ctx()));
    let sub_font = FontId::proportional(FONT_META);
    let (title_h, sub_h) = ui.fonts(|f| (f.row_height(&title_font), f.row_height(&sub_font)));
    img_h + CARD_TEXT_GAP + title_h + CARD_LINE_GAP + sub_h
}

pub(super) fn continue_card_impl(
    ui: &mut egui::Ui,
    width: f32,
    art: Art<'_>,
    title: &str,
    subtitle: &str,
    progress: Option<f32>,
) -> Response {
    let img_h = width * 9.0 / 16.0;
    let title_font = FontId::new(FONT_CARD_TITLE, semi_family(ui.ctx()));
    let sub_font = FontId::proportional(FONT_META);
    let title_h = ui.fonts(|f| f.row_height(&title_font));
    let total_h = continue_card_height(ui, width);

    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, total_h), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = ui.is_enabled() && (response.hovered() || response.context_menu_opened());
        let focused = ui.is_enabled() && response.has_focus();
        let img_rect = Rect::from_min_size(rect.min, Vec2::new(width, img_h));
        let painter = ui.painter();
        match art {
            Art::Texture(tex, align_y) => {
                paint_texture_cover(painter, img_rect, tex, RADIUS_CARD, align_y);
            }
            Art::Missing => {
                let bg = if hovered { SURFACE_HOVER } else { SURFACE };
                painter.rect_filled(img_rect, Rounding::same(RADIUS_CARD), bg);
            }
        }
        if let Some(p) = progress {
            paint_progress(painter, img_rect, RADIUS_CARD, p);
        }
        if hovered || focused {
            let center = img_rect.center();
            painter.circle_filled(center, 24.0, PLAY_DISC);
            draw_icon(
                painter,
                Rect::from_center_size(center, Vec2::splat(24.0)),
                Icon::Play,
                TEXT_PRIMARY,
            );
        }
        if hovered {
            paint_inset_stroke(painter, img_rect, RADIUS_CARD, 2.0, TEXT_PRIMARY);
        }
        // Title + subtitle lines below the image, elided to the card width.
        let title_galley = one_line(painter, title, title_font, TEXT_PRIMARY, width);
        let title_pos = Pos2::new(rect.left(), img_rect.bottom() + CARD_TEXT_GAP);
        painter.galley(title_pos, title_galley, TEXT_PRIMARY);
        let sub_galley = one_line(painter, subtitle, sub_font, TEXT_MUTED, width);
        let sub_pos = Pos2::new(rect.left(), title_pos.y + title_h + CARD_LINE_GAP);
        painter.galley(sub_pos, sub_galley, TEXT_MUTED);
        if focused {
            paint_focus(painter, img_rect, RADIUS_CARD);
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 16:9 continue-watching card with a flat surface placeholder picture.
pub fn continue_card_missing(
    ui: &mut egui::Ui,
    width: f32,
    title: &str,
    subtitle: &str,
    progress: Option<f32>,
) -> Response {
    continue_card_impl(ui, width, Art::Missing, title, subtitle, progress)
}

/// 16:9 continue-watching card backed by a real texture: cover art, progress bar, title and subtitle.
pub fn continue_card_texture(
    ui: &mut egui::Ui,
    width: f32,
    tex: &egui::TextureHandle,
    align_y: f32,
    title: &str,
    subtitle: &str,
    progress: Option<f32>,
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

/// 2:3 poster card backed by a real texture; the name shows on hover or focus.
pub fn poster_card_texture(
    ui: &mut egui::Ui,
    size: Vec2,
    tex: &egui::TextureHandle,
    name: &str,
) -> Response {
    poster_card_impl(ui, size, Art::Texture(tex, 0.5), name)
}

/// Paints a poster label over `card`: the drawn `icon` and `FONT_META` `TEXT_PRIMARY` text in
/// the semi-bold family on a `POSTER_LABEL_FILL` box at the inset, one line elided at the card
/// width. Paints only.
pub fn poster_label(ui: &egui::Ui, card: Rect, icon: LabelIcon, text: &str) {
    let single = text.replace("\r\n", " ").replace(['\r', '\n'], " ");
    if single.trim().is_empty() || !ui.is_rect_visible(card) {
        return;
    }
    let font = FontId::new(FONT_META, semi_family(ui.ctx()));
    let inner_w = (card.width() - 2.0 * POSTER_LABEL_INSET).max(0.0);
    let max_w = (inner_w - 2.0 * TAG_PAD_X - LABEL_ICON - LABEL_ICON_GAP).max(0.0);
    let painter = ui.painter();
    let galley = (max_w > 0.0).then(|| one_line(painter, &single, font, TEXT_PRIMARY, max_w));
    let pad_x = if galley.is_some() {
        TAG_PAD_X
    } else {
        TAG_PAD_X.min((inner_w - LABEL_ICON).max(0.0) * 0.5)
    };
    let content_w = match &galley {
        Some(galley) => LABEL_ICON + LABEL_ICON_GAP + galley.size().x,
        None => LABEL_ICON,
    };
    let size = Vec2::new((content_w + 2.0 * pad_x).ceil(), BADGE_H);
    let box_rect = Rect::from_min_size(card.min + Vec2::splat(POSTER_LABEL_INSET), size);
    let rect = painter.round_rect_to_pixels(box_rect);
    painter.rect_filled(rect, Rounding::same(RADIUS_CONTROL), POSTER_LABEL_FILL);
    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + pad_x, rect.center().y - LABEL_ICON * 0.5),
        Vec2::splat(LABEL_ICON),
    );
    let icon_rect = painter.round_rect_to_pixels(icon_rect);
    draw_label_icon(painter, icon_rect, icon);
    if let Some(galley) = galley {
        let pos = Pos2::new(
            rect.left() + pad_x + LABEL_ICON + LABEL_ICON_GAP,
            rect.center().y - galley.size().y * 0.5,
        );
        painter.galley(pos, galley, TEXT_PRIMARY);
    }
}

/// Static placeholder card shown while an image loads; never clickable or focusable.
pub fn loading_card(ui: &mut egui::Ui, size: Vec2) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter()
            .rect_filled(rect, Rounding::same(RADIUS_CARD), SURFACE);
    }
    response
}

fn missing_image_impl(
    ui: &mut egui::Ui,
    size: Vec2,
    name: &str,
    bg: Color32,
    bg_hover: Color32,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = ui.is_enabled() && (response.hovered() || response.context_menu_opened());
        let bg = if hovered { bg_hover } else { bg };
        let fg = if hovered { TEXT_PRIMARY } else { TEXT_MUTED };
        let painter = ui.painter();
        painter.rect_filled(rect, Rounding::same(RADIUS_CARD), bg);
        if hovered {
            paint_inset_stroke(painter, rect, RADIUS_CARD, 2.0, TEXT_PRIMARY);
        }
        if !name.is_empty() {
            let font = FontId::new(FONT_CARD_TITLE, semi_family(ui.ctx()));
            let row_h = ui.fonts(|f| f.row_height(&font));
            let inner_w = (size.x - 2.0 * CARD_NAME_PAD).max(0.0);
            let inner_h = (size.y - 2.0 * CARD_NAME_PAD).max(0.0);
            let rows_fit = if row_h > 0.0 {
                (inner_h / row_h).floor().max(0.0) as usize
            } else {
                0
            };
            let max_rows = CARD_NAME_LINES.min(rows_fit);
            if max_rows > 0 {
                let mut job = egui::text::LayoutJob::default();
                job.halign = egui::Align::Center;
                job.wrap = egui::text::TextWrapping {
                    max_width: inner_w,
                    max_rows,
                    ..Default::default()
                };
                job.append(
                    name,
                    0.0,
                    egui::text::TextFormat {
                        font_id: font,
                        color: fg,
                        ..Default::default()
                    },
                );
                let galley = ui.fonts(|f| f.layout_job(job));
                let pos = Pos2::new(
                    rect.center().x,
                    rect.center().y - galley.size().y * 0.5,
                );
                painter.galley(pos, galley, fg);
            }
        }
        if ui.is_enabled() && response.has_focus() {
            paint_focus(painter, rect, RADIUS_CARD);
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Clickable card standing in for a missing image, showing its name centred in muted text.
pub fn missing_image_card(
    ui: &mut egui::Ui,
    size: Vec2,
    name: &str,
) -> Response {
    missing_image_impl(ui, size, name, SURFACE, SURFACE_HOVER)
}

/// Clickable card standing in for a missing image on a `SURFACE` window: same as
/// [`missing_image_card`] with `CONTROL` fill and `CONTROL_HOVER` on hover.
pub fn missing_image_card_on_window(
    ui: &mut egui::Ui,
    size: Vec2,
    name: &str,
) -> Response {
    missing_image_impl(ui, size, name, CONTROL, CONTROL_HOVER)
}

/// Width of a rank number: narrow for one digit, wide for two or more, scaled to the poster
/// height `height` from the height the rank sizes were drawn for.
pub fn rank_width(rank: usize, height: f32) -> f32 {
    let scale = height / RANK_POSTER_H;
    if rank < 10 {
        RANK_WIDTH * scale
    } else {
        RANK_WIDTH_WIDE * scale
    }
}

/// Large Top 10 rank number filling the bottom of its rect, right-aligned 10 px at the base
/// poster height (scaled with the poster height) from the rect's right edge; clickable but
/// not focusable.
pub fn rank_number(ui: &mut egui::Ui, rank: usize, height: f32) -> Response {
    let sense = Sense {
        click: true,
        drag: false,
        focusable: false,
    };
    let poster_scale = height / RANK_POSTER_H;
    let right_gap = 10.0 * poster_scale;
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(rank_width(rank, height), height), sense);
    if ui.is_rect_visible(rect) {
        let text = rank.to_string();
        let base_spacing = if text.len() > 1 {
            RANK_LETTER_SPACING * poster_scale
        } else {
            0.0
        };
        let layout = |font_size: f32, spacing: f32| {
            let mut job = egui::text::LayoutJob::default();
            job.append(
                &text,
                0.0,
                egui::text::TextFormat {
                    // style-ok: rank number font shrinks to fit the card bounds
                    font_id: FontId::new(font_size, bold_family(ui.ctx())),
                    extra_letter_spacing: spacing,
                    color: RANK_COLOR,
                    ..Default::default()
                },
            );
            ui.fonts(|f| f.layout_job(job))
        };
        let mut galley = layout(RANK_FONT * poster_scale, base_spacing);
        let bounds = galley.mesh_bounds;
        let limit_w = rect.width() - right_gap;
        if bounds.width() > limit_w || bounds.height() > rect.height() {
            let sx = if bounds.width() > 0.0 {
                limit_w / bounds.width()
            } else {
                1.0
            };
            let sy = if bounds.height() > 0.0 {
                rect.height() / bounds.height()
            } else {
                1.0
            };
            let scale = sx.min(sy).min(1.0);
            galley = layout(RANK_FONT * poster_scale * scale, base_spacing * scale);
        }
        let mb = galley.mesh_bounds;
        let pos = Pos2::new(
            rect.right() - right_gap - mb.max.x,
            rect.bottom() - mb.max.y,
        );
        ui.painter().galley(pos, galley, RANK_COLOR);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
