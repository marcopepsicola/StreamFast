use eframe::egui::{self, Color32, FontId, Pos2, Rect, Response, Rounding, Sense, Vec2};

use crate::theme::*;

use super::icons::{draw_icon, Icon};
use super::paint::{one_line, paint_focus, paint_focus_outside};

/// Borderless icon button with a `MIN_HIT` square hit area; icon only, brighter on hover.
pub fn plain_icon_button(ui: &mut egui::Ui, icon: Icon, icon_size: f32, tooltip: &str) -> Response {
    let (id, rect) = ui.allocate_space(Vec2::splat(MIN_HIT));
    plain_icon_at(ui, rect, id, icon, icon_size, tooltip)
}

/// Round show-more button centred in the column: `MIN_HIT` square hit area, disc of radius
/// `EPISODE_EXPAND_RADIUS` (`CONTROL`, `CONTROL_HOVER` on hover), chevron icon and a focus ring
/// outside the disc. Pointing hand, no tooltip.
pub fn expand_button(ui: &mut egui::Ui, expanded: bool) -> Response {
    let enabled = ui.is_enabled();
    let width = ui.available_width().max(0.0);
    let (row_rect, _) = ui.allocate_exact_size(Vec2::new(width, MIN_HIT), Sense::hover());
    let hit = Rect::from_center_size(row_rect.center(), Vec2::splat(MIN_HIT));
    let response = ui.interact(hit, ui.id().with("expand_button"), Sense::click());
    if ui.is_rect_visible(row_rect) {
        let hovered = enabled && response.hovered();
        let fill = if hovered { CONTROL_HOVER } else { CONTROL };
        let center = row_rect.center();
        let painter = ui.painter();
        painter.circle_filled(center, EPISODE_EXPAND_RADIUS, fill);
        let icon = if expanded {
            Icon::ChevronUp
        } else {
            Icon::ChevronDown
        };
        draw_icon(
            painter,
            Rect::from_center_size(center, Vec2::splat(EPISODE_EXPAND_ICON)),
            icon,
            TEXT_PRIMARY,
        );
        if enabled && response.has_focus() {
            paint_focus_outside(
                painter,
                Rect::from_center_size(center, Vec2::splat(2.0 * EPISODE_EXPAND_RADIUS)),
                EPISODE_EXPAND_RADIUS,
            );
        }
    }
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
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
    fg: Color32,
) -> Response {
    let font = FontId::new(FONT_BUTTON, semi_family(ui.ctx()));
    let row_h = ui.fonts(|f| f.row_height(&font));
    let height = BUTTON_HEIGHT.max(row_h + 2.0 * BUTTON_PAD_Y);
    paint_button_styled(
        ui, label, icon, bg, bg_hover, fg, font, BUTTON_PAD_X, BUTTON_MIN_W, height,
    )
}

pub(super) fn paint_button_styled(
    ui: &mut egui::Ui,
    label: &str,
    icon: Option<Icon>,
    bg: Color32,
    bg_hover: Color32,
    fg: Color32,
    font: FontId,
    pad_x: f32,
    min_w: f32,
    height: f32,
) -> Response {
    let painter = ui.painter().clone();
    let natural = one_line(&painter, label, font.clone(), fg, f32::INFINITY);
    let icon_extra = if icon.is_some() {
        BUTTON_ICON + BUTTON_ICON_GAP
    } else {
        0.0
    };
    let natural_w = (natural.size().x + icon_extra + pad_x * 2.0).max(min_w);
    let available_w = ui.available_width().max(0.0);
    let width = natural_w.min(available_w);

    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = ui.is_enabled() && response.hovered();
        let fill = if hovered { bg_hover } else { bg };

        let rounding = Rounding::same(RADIUS_BTN);
        painter.rect_filled(rect, rounding, fill);

        let label_max_w = (width - icon_extra - pad_x * 2.0).max(0.0);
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

/// Light filled button, 42px high, optional leading icon.
pub fn primary_button(ui: &mut egui::Ui, label: &str, icon: Option<Icon>) -> Response {
    paint_button(ui, label, icon, BUTTON_LIGHT, BUTTON_LIGHT_HOVER, BUTTON_LIGHT_TEXT)
}

/// Natural width of a [`primary_button`] or [`secondary_button`] without an icon.
pub fn button_width(ui: &egui::Ui, label: &str) -> f32 {
    let font = FontId::new(FONT_BUTTON, semi_family(ui.ctx()));
    let natural = one_line(ui.painter(), label, font, TEXT_PRIMARY, f32::INFINITY);
    (natural.size().x + 2.0 * BUTTON_PAD_X).max(BUTTON_MIN_W)
}

/// Soft filled button without border, 42px high, optional leading icon.
pub fn secondary_button(ui: &mut egui::Ui, label: &str, icon: Option<Icon>) -> Response {
    paint_button(ui, label, icon, BUTTON_SOFT, BUTTON_SOFT_HOVER, TEXT_PRIMARY)
}

/// Compact soft filled button without border: `MIN_HIT` high, `FONT_META` semi-bold label,
/// side padding `COMPACT_BUTTON_PAD_X`, no minimum width.
pub fn compact_button(ui: &mut egui::Ui, label: &str) -> Response {
    let font = FontId::new(FONT_META, semi_family(ui.ctx()));
    paint_button_styled(
        ui,
        label,
        None,
        BUTTON_SOFT,
        BUTTON_SOFT_HOVER,
        TEXT_PRIMARY,
        font,
        COMPACT_BUTTON_PAD_X,
        0.0,
        MIN_HIT,
    )
}
