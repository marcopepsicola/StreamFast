use eframe::egui::{self, Color32, FontId, Margin, Pos2, Rect, Response, Rounding, Sense, Vec2};

use crate::theme::*;

use super::buttons::plain_icon_at;
use super::icons::{draw_icon, Icon};
use super::paint::{one_line, paint_inset_stroke};

/// Single-line search field: surface background, lens icon, hint, and a clear button when
/// `text` is not empty. Returns the inner `TextEdit`'s response.
pub fn search_field(
    ui: &mut egui::Ui,
    id_salt: &str,
    text: &mut String,
    hint: &str,
    width: f32,
) -> Response {
    search_field_with_fill(ui, id_salt, text, hint, width, SURFACE)
}

/// Single-line search field filled `CONTROL`, for fields standing on a window surface. Same
/// arguments and behaviour as [`search_field`].
pub fn search_field_on_window(
    ui: &mut egui::Ui,
    id_salt: &str,
    text: &mut String,
    hint: &str,
    width: f32,
) -> Response {
    search_field_with_fill(ui, id_salt, text, hint, width, CONTROL)
}

fn search_field_with_fill(
    ui: &mut egui::Ui,
    id_salt: &str,
    text: &mut String,
    hint: &str,
    width: f32,
    fill: Color32,
) -> Response {
    let field_w = width.min(ui.available_width()).max(0.0);
    let sense = Sense {
        click: true,
        drag: false,
        focusable: false,
    };
    let (rect, field_resp) = ui.allocate_exact_size(Vec2::new(field_w, FIELD_HEIGHT), sense);
    let field_resp = field_resp.on_hover_cursor(egui::CursorIcon::Text);

    let text_id = ui.id().with((id_salt, "text"));
    let clear_id = ui.id().with((id_salt, "clear"));
    let font = FontId::new(FONT_BODY, egui::FontFamily::Proportional);

    let text_left = rect.left() + FIELD_PAD + FIELD_ICON + FIELD_ICON_GAP;
    let text_right = (rect.right() - MIN_HIT).max(text_left);
    let inner = Rect::from_min_max(
        Pos2::new(text_left, rect.top()),
        Pos2::new(text_right, rect.bottom()),
    );

    if ui.is_rect_visible(rect) {
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, Rounding::same(RADIUS_BTN), fill);
        let lens_rect = Rect::from_center_size(
            Pos2::new(rect.left() + FIELD_PAD + FIELD_ICON * 0.5, rect.center().y),
            Vec2::splat(FIELD_ICON),
        );
        draw_icon(&painter, lens_rect, Icon::Search, TEXT_MUTED);
    }

    let mut text_resp = {
        let mut text_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt((id_salt, "text_ui"))
                .max_rect(inner)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        text_ui.shrink_clip_rect(inner);
        // style-ok: search field wraps egui TextEdit with its own look
        egui::TextEdit::singleline(text)
            .frame(false)
            .margin(Margin::ZERO)
            .id(text_id)
            .font(font.clone())
            .text_color(TEXT_PRIMARY)
            .desired_width(inner.width())
            .show(&mut text_ui)
            .response
    };

    if ui.is_rect_visible(rect) && text.is_empty() {
        let hint_painter = ui.painter().with_clip_rect(inner);
        let hint_galley = one_line(&hint_painter, hint, font.clone(), TEXT_MUTED, inner.width());
        let hint_pos = Pos2::new(
            inner.left(),
            inner.center().y - hint_galley.size().y * 0.5,
        );
        hint_painter.galley(hint_pos, hint_galley, TEXT_MUTED);
    }

    let mut clear_resp = None;
    if !text.is_empty() {
        let clear_rect = Rect::from_min_size(
            Pos2::new(rect.right() - MIN_HIT, rect.top()),
            Vec2::splat(MIN_HIT),
        );
        let resp = plain_icon_at(
            ui,
            clear_rect,
            clear_id,
            Icon::Close,
            ICON_SMALL,
            "Cancella testo",
        );
        if resp.clicked() {
            text.clear();
            ui.memory_mut(|m| m.request_focus(text_id));
            text_resp.mark_changed();
        }
        clear_resp = Some(resp);
    }

    if ui.is_enabled() && field_resp.clicked() {
        ui.memory_mut(|m| m.request_focus(text_id));
    }

    if ui.is_rect_visible(rect) {
        let focused = ui.is_enabled() && text_resp.has_focus();
        let hovered = ui.is_enabled()
            && (ui.rect_contains_pointer(rect)
                || field_resp.hovered()
                || text_resp.hovered()
                || clear_resp.map_or(false, |r| r.hovered()));
        let border = if focused {
            Some(TEXT_MUTED)
        } else if hovered {
            Some(BORDER_HOVER)
        } else {
            None
        };
        if let Some(color) = border {
            paint_inset_stroke(ui.painter(), rect, RADIUS_BTN, 1.0, color);
        }
    }

    text_resp
}
