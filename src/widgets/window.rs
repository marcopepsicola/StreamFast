use eframe::egui::{self, FontId, Pos2, Rect, Rounding, Vec2};

use crate::theme::*;

use super::buttons::plain_icon_button;
use super::icons::Icon;
use super::paint::one_line;

/// Outcome of a window frame: the contents' value, the panel rectangle and whether close
/// was clicked.
#[derive(Clone, Debug)]
pub struct WindowFrame<R> {
    /// Value returned by the contents closure.
    pub inner: R,
    /// Rectangle occupied by the whole panel.
    pub rect: Rect,
    /// True when the close button was clicked this frame.
    pub closed: bool,
}

/// Shows a rounded surface panel with a title row and close button. The panel is exactly
/// `width.min(available)` wide regardless of the contents' own width; only the frame is
/// drawn (no dimming, Escape handling or scrolling).
pub fn window_frame<R>(
    ui: &mut egui::Ui,
    title: &str,
    width: f32,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> WindowFrame<R> {
    let panel_w = width.min(ui.available_width()).max(0.0);
    let content_w = (panel_w - 2.0 * WINDOW_PAD).max(0.0);
    let frame = egui::Frame::none()
        .fill(SURFACE)
        .rounding(Rounding::same(RADIUS_WINDOW))
        .inner_margin(egui::Margin::same(WINDOW_PAD));
    let mut prepared = frame.begin(ui);
    let origin = prepared.content_ui.min_rect().min;
    let title_rect = Rect::from_min_size(origin, Vec2::new(content_w, MIN_HIT));

    let close_spill = (MIN_HIT - ICON_PLAIN) * 0.5;
    let title_row_rect = Rect::from_min_size(
        origin,
        Vec2::new(content_w + close_spill, MIN_HIT),
    );
    let closed = {
        let mut title_ui = prepared.content_ui.new_child(
            egui::UiBuilder::new()
                .id_salt("window_title_row")
                .max_rect(title_row_rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        plain_icon_button(&mut title_ui, Icon::Close, ICON_PLAIN, "Chiudi").clicked()
    };

    let close_left = origin.x + content_w + close_spill - MIN_HIT;
    let max_title_w = (close_left - origin.x).max(0.0);
    if ui.is_rect_visible(title_rect) && max_title_w > 0.0 {
        let painter = ui.painter();
        let font = FontId::new(FONT_WINDOW_TITLE, semi_family(ui.ctx()));
        let galley = one_line(painter, title, font, TEXT_PRIMARY, max_title_w);
        let pos = Pos2::new(
            origin.x,
            title_rect.center().y - galley.size().y * 0.5,
        );
        painter.galley(pos, galley, TEXT_PRIMARY);
    }

    let contents_top = origin.y + MIN_HIT + WINDOW_TITLE_GAP;
    let content_bottom = prepared.content_ui.max_rect().bottom().max(origin.y);
    let clip = Rect::from_min_max(
        Pos2::new(origin.x, origin.y),
        Pos2::new(origin.x + content_w, content_bottom),
    );
    let contents_rect = Rect::from_min_max(
        Pos2::new(origin.x, contents_top),
        Pos2::new(origin.x + content_w, clip.bottom().max(contents_top)),
    );
    let mut contents_ui = prepared.content_ui.new_child(
        egui::UiBuilder::new()
            .id_salt("window_contents")
            .max_rect(contents_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    contents_ui.shrink_clip_rect(clip);
    let inner = add_contents(&mut contents_ui);
    let contents_h = (contents_ui.min_rect().max.y - contents_top).max(0.0);

    let content_rect = Rect::from_min_size(
        origin,
        Vec2::new(
            content_w,
            MIN_HIT + WINDOW_TITLE_GAP + contents_h,
        ),
    );
    prepared.content_ui.advance_cursor_after_rect(content_rect);
    let response = prepared.end(ui);
    WindowFrame {
        inner,
        rect: response.rect,
        closed,
    }
}
