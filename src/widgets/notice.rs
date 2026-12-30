use eframe::egui::{self, FontId, Pos2, Rect, Rounding, Vec2};

use crate::theme::*;

use super::buttons::plain_icon_at;
use super::icons::{draw_icon, Icon};
use super::paint::paint_inset_stroke;

/// Kind of a notice: neutral information or an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    /// Neutral information, muted icon, no border.
    Info,
    /// Error: alert icon, error-coloured border.
    Error,
}

/// Result of showing a notice: its rectangle and whether the close button was clicked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoticeResponse {
    /// Rectangle occupied by the notice.
    pub rect: Rect,
    /// True when the close button was clicked this frame.
    pub closed: bool,
}

/// Shows a one-row notice with icon, wrapped text and a close button, sized to its text
/// within `max_width` and the available width.
pub fn notice(
    ui: &mut egui::Ui,
    kind: NoticeKind,
    text: &str,
    max_width: f32,
) -> NoticeResponse {
    let font = FontId::new(FONT_BODY, egui::FontFamily::Proportional);
    let rest_w = NOTICE_PAD + NOTICE_ICON + NOTICE_GAP + NOTICE_GAP + MIN_HIT;
    let available = ui.available_width().max(0.0);
    let natural = ui.fonts(|f| {
        f.layout_job(egui::text::LayoutJob::simple(
            text.to_owned(),
            font.clone(),
            TEXT_PRIMARY,
            f32::INFINITY,
        ))
    });
    let natural_w = natural.size().x + rest_w;
    let width = natural_w
        .max(NOTICE_MIN_W)
        .min(max_width)
        .min(available)
        .max(0.0);
    let text_w = (width - rest_w).max(0.0);
    let galley = if natural_w <= width {
        natural
    } else {
        ui.fonts(|f| {
            f.layout_job(egui::text::LayoutJob::simple(
                text.to_owned(),
                font.clone(),
                TEXT_PRIMARY,
                text_w,
            ))
        })
    };
    let text_h = galley.size().y;
    let height = (text_h + 2.0 * NOTICE_PAD).max(MIN_HIT);
    let (rect, bg_resp) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());

    let text_x = rect.left() + NOTICE_PAD + NOTICE_ICON + NOTICE_GAP;
    let text_y = rect.top() + (height - text_h) * 0.5;
    let first_line_center = match galley.rows.first() {
        Some(row) => text_y + row.rect.center().y,
        None => text_y + ui.fonts(|f| f.row_height(&font)) * 0.5,
    };
    let one_line = galley.rows.len() <= 1;

    if ui.is_rect_visible(rect) {
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, Rounding::same(RADIUS_CARD), SURFACE_HOVER);
        if kind == NoticeKind::Error {
            paint_inset_stroke(&painter, rect, RADIUS_CARD, 1.0, ERROR);
        }
        let (icon, icon_color) = match kind {
            NoticeKind::Info => (Icon::Info, TEXT_MUTED),
            NoticeKind::Error => (Icon::Alert, ERROR),
        };
        let icon_rect = Rect::from_center_size(
            Pos2::new(
                rect.left() + NOTICE_PAD + NOTICE_ICON * 0.5,
                first_line_center,
            ),
            Vec2::splat(NOTICE_ICON),
        );
        draw_icon(&painter, icon_rect, icon, icon_color);
        painter.galley(Pos2::new(text_x, text_y), galley, TEXT_PRIMARY);
    }

    let close_rect = if one_line {
        Rect::from_min_size(
            Pos2::new(
                rect.right() - MIN_HIT,
                first_line_center - MIN_HIT * 0.5,
            ),
            Vec2::splat(MIN_HIT),
        )
    } else {
        Rect::from_min_size(
            Pos2::new(rect.right() - MIN_HIT, rect.top()),
            Vec2::splat(MIN_HIT),
        )
    };
    let close_id = bg_resp.id.with("close");
    let close_resp = plain_icon_at(ui, close_rect, close_id, Icon::Close, ICON_SMALL, "Chiudi");

    NoticeResponse {
        rect,
        closed: close_resp.clicked(),
    }
}
