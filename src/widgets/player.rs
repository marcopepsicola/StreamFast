//! Player overlay widgets: controls over the video, seek bar, steady time, message panel,
//! loading pill and the look of their buttons and selects.

use eframe::egui::scroll_area::ScrollBarVisibility;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    self, Color32, CursorIcon, FontId, Layout, Pos2, Rect, Response, Rounding, Sense, Vec2,
};

use crate::theme::*;

use super::form::{select_body, SelectOptions, SelectResponse};
use super::icons::{draw_icon, Icon};
use super::items::loading_line;
use super::paint::paint_focus;
use super::buttons::paint_button_styled;

/// Icon button over the video: `MIN_HIT` square hit area, `PLAYER_ICON` icon in `TEXT_PRIMARY`,
/// `BUTTON_SOFT` fill (`RADIUS_ICON`) on hover, focus ring inside with keyboard focus.
/// Pointing hand, no tooltip, never red.
pub fn overlay_icon_button(ui: &mut egui::Ui, icon: Icon) -> Response {
    let enabled = ui.is_enabled();
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(MIN_HIT), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = enabled && response.hovered();
        let painter = ui.painter();
        if hovered {
            painter.rect_filled(rect, Rounding::same(RADIUS_ICON), BUTTON_SOFT);
        }
        let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(PLAYER_ICON));
        draw_icon(painter, icon_rect, icon, TEXT_PRIMARY);
        if enabled && response.has_focus() {
            paint_focus(painter, rect, RADIUS_ICON);
        }
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Text button over the video: `MIN_HIT` high, `FONT_META` semi-bold `TEXT_PRIMARY`, radius
/// `RADIUS_BTN`. Unfilled: side padding `PLAYER_TEXT_PAD`, no fill at rest, `BUTTON_SOFT` on
/// hover. Filled: side padding `COMPACT_BUTTON_PAD_X`, `BUTTON_SOFT` at rest,
/// `BUTTON_SOFT_HOVER` on hover, `SELECTION` when active.
pub fn overlay_button(ui: &mut egui::Ui, label: &str, filled: bool, active: bool) -> Response {
    let font = FontId::new(FONT_META, semi_family(ui.ctx()));
    let (bg, bg_hover, pad_x) = if filled {
        if active {
            (SELECTION, SELECTION, COMPACT_BUTTON_PAD_X)
        } else {
            (BUTTON_SOFT, BUTTON_SOFT_HOVER, COMPACT_BUTTON_PAD_X)
        }
    } else {
        (SHADE_CLEAR, BUTTON_SOFT, PLAYER_TEXT_PAD)
    };
    paint_button_styled(
        ui,
        label,
        None,
        bg,
        bg_hover,
        TEXT_PRIMARY,
        font,
        pad_x,
        0.0,
        MIN_HIT,
    )
}

/// Select over the video: same control as [`super::form::select`] with `FONT_META` text,
/// `BUTTON_SOFT` fill (`BUTTON_SOFT_HOVER` on hover and while open). Closed width is what its
/// text and arrow need, at most `PLAYER_SELECT_MAX_W` (text cut with an ellipsis). The open list
/// is as wide as its longest option needs, at least the closed width and at most
/// `PLAYER_LIST_MAX_W`, and stays inside the window.
pub fn overlay_select<S: AsRef<str>>(
    ui: &mut egui::Ui,
    id_salt: &str,
    current: &str,
    options: &[S],
    selected: Option<usize>,
) -> SelectResponse {
    let text_font = FontId::new(FONT_META, semi_family(ui.ctx()));
    let text_w = ui.fonts(|f| {
        f.layout_no_wrap(current.to_string(), text_font.clone(), TEXT_PRIMARY)
            .size()
            .x
    });
    let arrow_w = ui.spacing().icon_width + ui.spacing().icon_spacing;
    let closed_w = (text_w + arrow_w + 2.0 * ITEM_PAD)
        .min(PLAYER_SELECT_MAX_W)
        .max(0.0);

    let row_font = FontId::new(FONT_BODY, egui::FontFamily::Proportional);
    let longest = options.iter().fold(0.0_f32, |acc, option| {
        let w = ui.fonts(|f| {
            f.layout_no_wrap(option.as_ref().to_string(), row_font.clone(), TEXT_PRIMARY)
                .size()
                .x
        });
        acc.max(w)
    });
    let screen = ui.ctx().screen_rect();
    let max_list_outer = PLAYER_LIST_MAX_W
        .min((screen.width() - 2.0 * POPUP_MARGIN).max(0.0));
    let list_outer = (longest + 2.0 * ITEM_PAD + 2.0 * POPUP_PAD)
        .max(closed_w)
        .min(max_list_outer);
    let list_inner = (list_outer - 2.0 * POPUP_PAD).max(0.0);

    select_body(
        ui,
        id_salt,
        current,
        options,
        selected,
        closed_w,
        SelectOptions {
            text_font,
            fill: BUTTON_SOFT,
            fill_hover: BUTTON_SOFT_HOVER,
            fill_open: BUTTON_SOFT_HOVER,
            list_width: Some(list_inner),
        },
    )
}

/// Seek bar: track and fill centred vertically in `bar`, `PROGRESS_HEIGHT` high (or
/// `PLAYER_BAR_ACTIVE_H` when active) with rounded ends; track `PLAYER_TRACK`, fill `ACCENT`
/// and a `PLAYER_KNOB_RADIUS` `ACCENT` knob at the end of the fill.
pub fn paint_seek_bar(painter: &egui::Painter, bar: Rect, progress: f32, active: bool) {
    let p = if progress.is_nan() {
        0.0
    } else {
        progress.clamp(0.0, 1.0)
    };
    let height = if active {
        PLAYER_BAR_ACTIVE_H
    } else {
        PROGRESS_HEIGHT
    };
    let track = Rect::from_min_max(
        Pos2::new(bar.left(), bar.center().y - height * 0.5),
        Pos2::new(bar.right(), bar.center().y + height * 0.5),
    );
    // style-ok: seek bar radius is half its own bar height
    let rounding = Rounding::same(height * 0.5);
    // style-ok: seek bar track uses the bar's rounded radius
    painter.rect_filled(track, rounding, PLAYER_TRACK);
    let filled_w = track.width() * p;
    if filled_w > 0.0 {
        let filled = Rect::from_min_max(
            track.min,
            Pos2::new(track.left() + filled_w, track.bottom()),
        );
        // style-ok: seek bar fill uses the bar's rounded radius
        painter.rect_filled(filled, rounding, ACCENT);
    }
    painter.circle_filled(
        Pos2::new(track.left() + filled_w, track.center().y),
        PLAYER_KNOB_RADIUS,
        ACCENT,
    );
}

/// Time text: `FONT_META` semi-bold, right-aligned at `right_center`. Every digit takes a cell
/// as wide as the widest digit 0-9 and is centred in it; other characters keep their own width.
/// Built as one `LayoutJob` (one section per character) so it paints as one galley with the whole
/// string, placed by the sum of its cells so nothing moves when a digit changes.
pub fn paint_steady_time(
    painter: &egui::Painter,
    right_center: Pos2,
    text: &str,
    color: Color32,
) {
    let font = FontId::new(FONT_META, semi_family(painter.ctx()));
    let measure = |c: char| {
        let galley = painter.layout_no_wrap(c.to_string(), font.clone(), color);
        galley
            .rows
            .first()
            .and_then(|row| row.glyphs.first())
            .map(|glyph| glyph.advance_width)
            .unwrap_or(0.0)
    };
    let cell_w = ('0'..='9').map(measure).fold(0.0_f32, f32::max);
    let chars: Vec<char> = text.chars().collect();
    let widths: Vec<f32> = chars.iter().map(|c| measure(*c)).collect();
    let format = TextFormat {
        font_id: font.clone(),
        color,
        ..Default::default()
    };
    let ppp = painter.ctx().pixels_per_point();
    let round_px = |x: f32| (x * ppp).round() / ppp;
    let mut job = LayoutJob::default();
    let mut ideal = 0.0_f32;
    let mut cursor = 0.0_f32;
    for (c, w) in chars.iter().zip(widths.iter()) {
        let digit = c.is_ascii_digit();
        let target = if digit {
            ideal + (cell_w - w) * 0.5
        } else {
            ideal
        };
        job.append(&c.to_string(), target - cursor, format.clone());
        // egui rounds the layout cursor to a pixel after each glyph.
        cursor = round_px(target + w);
        ideal += if digit { cell_w } else { *w };
    }
    let galley = painter.layout_job(job);
    let pos = Pos2::new(
        right_center.x - ideal,
        right_center.y - galley.size().y * 0.5,
    );
    painter.galley(pos, galley, color);
}

/// Error panel: `SURFACE` fill, radius `RADIUS_WINDOW`, no border, padding `WINDOW_PAD`.
/// Wrapped `FONT_BODY` `TEXT_PRIMARY` text preceded by `Icon::Alert` (`NOTICE_ICON`, `ERROR`)
/// aligned with its first line; optional actions row centred `PLAYER_MSG_ACTION_GAP` below.
/// Width is what the text needs, between `PLAYER_MESSAGE_MIN_W` and `PLAYER_MESSAGE_MAX_W`,
/// and always enough for the actions row. Height comes from the galley. Centred in `bounds`, or
/// with its top at `top`. When the text is too long for `bounds`, only the text scrolls.
pub fn player_message(
    ui: &mut egui::Ui,
    bounds: Rect,
    top: Option<f32>,
    text: &str,
    actions_h: f32,
    actions_w: f32,
    actions: impl FnOnce(&mut egui::Ui),
) {
    let painter = ui.painter().clone();
    let font = FontId::new(FONT_BODY, egui::FontFamily::Proportional);
    let natural = painter
        .layout_no_wrap(text.to_string(), font.clone(), TEXT_PRIMARY)
        .size()
        .x;
    let has_actions = actions_h > 0.0;
    let icon_extra = NOTICE_ICON + NOTICE_GAP;
    let desired_w = (natural + icon_extra + 2.0 * WINDOW_PAD)
        .max(if has_actions { actions_w + 2.0 * WINDOW_PAD } else { 0.0 });
    let panel_w = desired_w
        .clamp(PLAYER_MESSAGE_MIN_W, PLAYER_MESSAGE_MAX_W)
        .min(bounds.width().max(0.0))
        .max(0.0);
    let content_w = (panel_w - 2.0 * WINDOW_PAD).max(0.0);
    let text_w = (content_w - icon_extra).max(0.0);
    let job = LayoutJob::simple(text.to_owned(), font, TEXT_PRIMARY, text_w);
    let galley = painter.layout_job(job);
    let gap = if has_actions { PLAYER_MSG_ACTION_GAP } else { 0.0 };
    let desired_h = 2.0 * WINDOW_PAD + galley.size().y + gap + actions_h;
    let max_h = match top {
        Some(t) => (bounds.bottom() - t).max(0.0),
        None => bounds.height().max(0.0),
    };
    let scrolling = desired_h > max_h;
    let panel_h = if scrolling { max_h } else { desired_h };
    let panel_top = match top {
        Some(t) => t,
        None => bounds.center().y - panel_h * 0.5,
    };
    let panel_rect = Rect::from_min_size(
        Pos2::new(bounds.center().x - panel_w * 0.5, panel_top),
        Vec2::new(panel_w, panel_h),
    );
    let mut msg_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("player_message")
            .max_rect(panel_rect),
    );
    let msg_painter = msg_ui.painter().clone();
    msg_painter.rect_filled(
        panel_rect,
        Rounding::same(RADIUS_WINDOW),
        SURFACE,
    );
    let content_left = panel_rect.left() + WINDOW_PAD;
    let text_top = panel_rect.top() + WINDOW_PAD;
    let text_left = content_left + icon_extra;
    let text_h = if scrolling {
        (panel_rect.height() - 2.0 * WINDOW_PAD - gap - actions_h).max(0.0)
    } else {
        galley.size().y
    };
    let first_line_h = galley
        .rows
        .first()
        .map(|r| r.rect.height())
        .unwrap_or(galley.size().y);
    let icon_rect = Rect::from_min_size(
        Pos2::new(content_left, text_top + (first_line_h - NOTICE_ICON) * 0.5),
        Vec2::splat(NOTICE_ICON),
    );
    draw_icon(&msg_painter, icon_rect, Icon::Alert, ERROR);
    if scrolling {
        let scroll_rect = Rect::from_min_size(
            Pos2::new(text_left, text_top),
            Vec2::new(text_w, text_h),
        );
        let mut scroll_ui = msg_ui.new_child(
            egui::UiBuilder::new()
                .id_salt("player_message_scroll")
                .max_rect(scroll_rect)
                .layout(Layout::top_down(egui::Align::Min)),
        );
        egui::ScrollArea::vertical()
            .id_salt("player_message_scroll_area")
            .auto_shrink([false, false])
            .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
            .max_height(text_h)
            .show(&mut scroll_ui, |ui| {
                let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
                ui.painter().galley(rect.min, galley, TEXT_PRIMARY);
            });
    } else {
        msg_painter.galley(Pos2::new(text_left, text_top), galley, TEXT_PRIMARY);
    }
    if has_actions {
        let actions_top = text_top + text_h + gap;
        let actions_left = content_left + ((content_w - actions_w).max(0.0)) * 0.5;
        let actions_rect = Rect::from_min_size(
            Pos2::new(actions_left, actions_top),
            Vec2::new(actions_w.min(content_w), actions_h),
        );
        let mut action_ui = msg_ui.new_child(
            egui::UiBuilder::new()
                .id_salt("player_message_actions")
                .max_rect(actions_rect)
                .layout(Layout::left_to_right(egui::Align::Center)),
        );
        action_ui.spacing_mut().item_spacing = Vec2::new(PLAYER_MSG_BUTTON_GAP, 0.0);
        actions(&mut action_ui);
    }
}

/// Loading line centred on `center` over a `PLAY_DISC` fill with radius `RADIUS_BTN` and
/// `NOTICE_PAD` padding, so it reads over a bright picture too.
pub fn overlay_loading(ui: &mut egui::Ui, center: Pos2, text: &str) {
    let font = FontId::new(FONT_BODY, egui::FontFamily::Proportional);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, TEXT_MUTED);
    let content_w = SPINNER + SPINNER_GAP + galley.size().x;
    let content_h = SPINNER.max(galley.size().y);
    let pill = Rect::from_center_size(
        center,
        Vec2::new(content_w + 2.0 * NOTICE_PAD, content_h + 2.0 * NOTICE_PAD),
    );
    ui.painter()
        .rect_filled(pill, Rounding::same(RADIUS_BTN), PLAY_DISC);
    let content_rect = Rect::from_center_size(center, Vec2::new(content_w, content_h));
    let mut line_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("overlay_loading")
            .max_rect(content_rect)
            .layout(Layout::top_down(egui::Align::Center)),
    );
    loading_line(&mut line_ui, text);
}
