use eframe::egui::{self, FontId, Pos2, Rect, Vec2};

use crate::theme::*;

use super::buttons::plain_icon_button;
use super::icons::{draw_icon, Icon};
use super::paint::{one_line, paint_focus};

/// Section title using the section font size and semi-bold weight.
pub fn section_header(ui: &mut egui::Ui, title: &str) {
    let font = FontId::new(FONT_SECTION, semi_family(ui.ctx()));
    ui.label(egui::RichText::new(title).font(font).color(TEXT_PRIMARY));
}

/// Which edges of a horizontal scrolled row are reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowEdges {
    /// True when the scroll offset is at the start.
    pub at_start: bool,
    /// True when the scroll offset is at the end.
    pub at_end: bool,
}

/// Returns which edges a row at `offset` has reached within its view.
pub fn row_edges(offset: f32, content_width: f32, view_width: f32) -> RowEdges {
    RowEdges {
        at_start: offset <= 0.5,
        at_end: offset >= content_width - view_width - 0.5,
    }
}

/// Direction of a row header arrow click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowStep {
    /// Step towards the start of the row.
    Back,
    /// Step towards the end of the row.
    Forward,
}

/// Result of a row header: its rect, whether the title was clicked and which arrow stepped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowHeader {
    /// Rectangle occupied by the row header.
    pub rect: Rect,
    /// True when the title (with its chevron area) was clicked this frame.
    pub title_clicked: bool,
    /// Arrow clicked this frame, if any.
    pub step: Option<RowStep>,
}

fn arrow_button(
    ui: &mut egui::Ui,
    rect: Rect,
    row_id: egui::Id,
    salt: &str,
    icon: Icon,
    tooltip: &str,
    disabled: bool,
) -> bool {
    let mut arrow_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt((row_id, salt))
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    if disabled {
        arrow_ui
            .add_enabled_ui(false, |ui| {
                plain_icon_button(ui, icon, ICON_PLAIN, tooltip)
            })
            .inner
            .clicked()
    } else {
        plain_icon_button(&mut arrow_ui, icon, ICON_PLAIN, tooltip).clicked()
    }
}

/// Row header with a left title (clickable when `opens`) and back/forward arrows at the right.
pub fn row_header(ui: &mut egui::Ui, title: &str, opens: bool, edges: RowEdges) -> RowHeader {
    let width = ui.available_width().max(0.0);
    let (rect, row_resp) =
        ui.allocate_exact_size(Vec2::new(width, MIN_HIT), egui::Sense::hover());
    let arrows_w = 2.0 * MIN_HIT + ROW_ARROW_GAP;
    let arrows_left = rect.right() - arrows_w;
    let chevron_room = if opens {
        ROW_CHEVRON_GAP + ROW_CHEVRON
    } else {
        0.0
    };
    let title_max_w = (arrows_left - rect.left() - chevron_room).max(0.0);
    let font = FontId::new(FONT_SECTION, semi_family(ui.ctx()));
    let painter = ui.painter().with_clip_rect(rect);
    let title_galley = one_line(&painter, title, font, TEXT_PRIMARY, title_max_w);
    let title_w = title_galley.size().x;

    let click_w = if opens {
        (title_w + ROW_CHEVRON_GAP + ROW_CHEVRON)
            .max(MIN_HIT)
            .min(rect.width())
    } else {
        0.0
    };
    let title_rect = Rect::from_min_size(rect.min, Vec2::new(click_w, rect.height()));

    let mut title_clicked = false;
    let mut title_hovered = false;
    let mut title_focused = false;
    if opens {
        let resp = ui
            .interact(title_rect, row_resp.id.with("title"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        title_clicked = resp.clicked();
        title_hovered = ui.is_enabled() && resp.hovered();
        title_focused = ui.is_enabled() && resp.has_focus();
    }

    if ui.is_rect_visible(rect) {
        let title_pos = Pos2::new(
            rect.left(),
            rect.center().y - title_galley.size().y * 0.5,
        );
        painter.galley(title_pos, title_galley, TEXT_PRIMARY);
        if opens && (title_hovered || title_focused) {
            let chevron_center = Pos2::new(
                rect.left() + title_w + ROW_CHEVRON_GAP + ROW_CHEVRON * 0.5,
                rect.center().y,
            );
            let chevron_rect =
                Rect::from_center_size(chevron_center, Vec2::splat(ROW_CHEVRON));
            draw_icon(&painter, chevron_rect, Icon::ChevronRight, TEXT_MUTED);
        }
        if title_focused {
            paint_focus(&painter, title_rect, RADIUS_ICON);
        }
    }

    let mut step = None;
    let both = edges.at_start && edges.at_end;
    if !both && rect.width() >= arrows_w {
        let back_rect = Rect::from_min_size(
            Pos2::new(
                rect.right() - 2.0 * MIN_HIT - ROW_ARROW_GAP,
                rect.top(),
            ),
            Vec2::splat(MIN_HIT),
        );
        let forward_rect = Rect::from_min_size(
            Pos2::new(rect.right() - MIN_HIT, rect.top()),
            Vec2::splat(MIN_HIT),
        );
        let back_clicked = arrow_button(
            ui,
            back_rect,
            row_resp.id,
            "back",
            Icon::ChevronLeft,
            "Indietro",
            edges.at_start,
        );
        let forward_clicked = arrow_button(
            ui,
            forward_rect,
            row_resp.id,
            "forward",
            Icon::ChevronRight,
            "Avanti",
            edges.at_end,
        );
        if back_clicked {
            step = Some(RowStep::Back);
        } else if forward_clicked {
            step = Some(RowStep::Forward);
        }
    }

    RowHeader {
        rect,
        title_clicked,
        step,
    }
}
