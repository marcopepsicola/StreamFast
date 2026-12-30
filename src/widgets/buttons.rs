use eframe::egui::{self, Color32, FontId, Pos2, Rect, Response, Rounding, Sense, Vec2};

use crate::theme::*;

use super::icons::{draw_icon, Icon};
use super::paint::{one_line, paint_focus, paint_inset_stroke};

/// Square icon-only button with surface background and subtle border.
pub fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    size: f32,
    rounding: f32,
    tooltip: &str,
) -> Response {
    let hit_size = size.max(MIN_HIT);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(hit_size), Sense::click());
    if ui.is_rect_visible(rect) {
        let box_rect = Rect::from_center_size(rect.center(), Vec2::splat(size));
        let hovered = ui.is_enabled() && response.hovered();
        let bg = if hovered {
            SURFACE_HOVER
        } else {
            SURFACE
        };
        let border = if hovered { BORDER_HOVER } else { BORDER_SUBTLE };
        let fg = if hovered { TEXT_PRIMARY } else { TEXT_MUTED };

        let painter = ui.painter();
        painter.rect_filled(box_rect, Rounding::same(rounding), bg);
        paint_inset_stroke(painter, box_rect, rounding, 1.0, border);
        let icon_rect = Rect::from_center_size(box_rect.center(), Vec2::splat(size * 0.5));
        draw_icon(painter, icon_rect, icon, fg);
        if ui.is_enabled() && response.has_focus() {
            paint_focus(painter, box_rect, rounding);
        }
    }

    response.on_hover_text(tooltip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Borderless icon button with a `MIN_HIT` square hit area; icon only, brighter on hover.
pub fn plain_icon_button(ui: &mut egui::Ui, icon: Icon, icon_size: f32, tooltip: &str) -> Response {
    let (id, rect) = ui.allocate_space(Vec2::splat(MIN_HIT));
    plain_icon_at(ui, rect, id, icon, icon_size, tooltip)
}

/// Paints and handles a borderless icon control on an existing `rect` (no box, focus ring only
/// with keyboard focus, no hover look or cursor while disabled).
pub(super) fn plain_icon_at(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    icon: Icon,
    icon_size: f32,
    tooltip: &str,
) -> Response {
    let response = ui.interact(rect, id, Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = ui.is_enabled() && response.hovered();
        let fg = if hovered { TEXT_PRIMARY } else { TEXT_MUTED };
        let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(icon_size));
        let painter = ui.painter();
        draw_icon(painter, icon_rect, icon, fg);
        if ui.is_enabled() && response.has_focus() {
            paint_focus(painter, rect, RADIUS_ICON);
        }
    }

    response
        .on_hover_text(tooltip)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn paint_button(
    ui: &mut egui::Ui,
    label: &str,
    icon: Option<Icon>,
    bg: Color32,
    bg_hover: Color32,
    border: Option<Color32>,
    fg: Color32,
) -> Response {
    let painter = ui.painter().clone();
    let font = FontId::new(FONT_BUTTON, semi_family(ui.ctx()));
    let natural = one_line(&painter, label, font.clone(), fg, f32::INFINITY);
    let icon_extra = if icon.is_some() {
        BUTTON_ICON + BUTTON_ICON_GAP
    } else {
        0.0
    };
    let row_h = ui.fonts(|f| f.row_height(&font));
    let height = BUTTON_HEIGHT.max(row_h + 2.0 * BUTTON_PAD_Y);
    let natural_w =
        (natural.size().x + icon_extra + BUTTON_PAD_X * 2.0).max(BUTTON_MIN_W);
    let available_w = ui.available_width().max(0.0);
    let width = natural_w.min(available_w);

    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = ui.is_enabled() && response.hovered();
        let fill = if hovered { bg_hover } else { bg };

        let rounding = Rounding::same(RADIUS_BTN);
        painter.rect_filled(rect, rounding, fill);
        if let Some(border_color) = border {
            let b = if hovered { BORDER_HOVER } else { border_color };
            paint_inset_stroke(&painter, rect, RADIUS_BTN, 1.0, b);
        }

        let label_max_w = (width - icon_extra - BUTTON_PAD_X * 2.0).max(0.0);
        let galley = if natural.size().x <= label_max_w {
            natural
        } else {
            one_line(&painter, label, font, fg, label_max_w)
        };
        let content_w = galley.size().x + icon_extra;
        let start_x = rect.center().x - content_w * 0.5;
        if let Some(ic) = icon {
            let icon_rect = Rect::from_center_size(
                Pos2::new(start_x + BUTTON_ICON * 0.5, rect.center().y),
                Vec2::splat(BUTTON_ICON),
            );
            draw_icon(&painter, icon_rect, ic, fg);
        }
        let text_x = start_x + icon_extra;
        painter.galley(
            Pos2::new(text_x, rect.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
        if ui.is_enabled() && response.has_focus() {
            paint_focus(&painter, rect, RADIUS_BTN);
        }
    }

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Filled accent button, 42px high, optional leading icon.
pub fn primary_button(ui: &mut egui::Ui, label: &str, icon: Option<Icon>) -> Response {
    paint_button(
        ui,
        label,
        icon,
        ACCENT,
        ACCENT_HOVER,
        None,
        ACCENT_TEXT,
    )
}

/// Surface button with visible border, 42px high, optional leading icon.
pub fn secondary_button(ui: &mut egui::Ui, label: &str, icon: Option<Icon>) -> Response {
    paint_button(
        ui,
        label,
        icon,
        SURFACE,
        BUTTON_HOVER,
        Some(BORDER_HOVER),
        TEXT_PRIMARY,
    )
}
