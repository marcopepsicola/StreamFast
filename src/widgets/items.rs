//! Hand-painted list components: sidebar entries, clickable list rows, right-click menu
//! entries and separators, tags and loading lines.

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Response, Rounding, Sense, Vec2};

use crate::theme::*;

use super::form::paint_option_row;
use super::paint::{one_line, paint_focus, paint_focus_outside, paint_texture_cover};

fn body_font() -> FontId {
    FontId::new(FONT_BODY, egui::FontFamily::Proportional)
}

fn meta_font() -> FontId {
    FontId::new(FONT_META, egui::FontFamily::Proportional)
}

/// Sidebar entry: `SIDEBAR_ITEM_H` high, full available width, `ITEM_PAD` padding, radius
/// `RADIUS_BTN`, `FONT_BODY`. Rest: no fill, `TEXT_MUTED`. Hover: fill `SURFACE_HOVER`,
/// `TEXT_PRIMARY`. Active: fill `SELECTION`, `TEXT_PRIMARY` in `semi_family`. No border.
pub fn sidebar_item(ui: &mut egui::Ui, label: &str, active: bool) -> Response {
    let enabled = ui.is_enabled();
    let width = ui.available_width().max(0.0);
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, SIDEBAR_ITEM_H), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = enabled && response.hovered();
        let fill = if active {
            Some(SELECTION)
        } else if hovered {
            Some(SURFACE_HOVER)
        } else {
            None
        };
        let (color, family) = if active {
            (TEXT_PRIMARY, semi_family(ui.ctx()))
        } else if hovered {
            (TEXT_PRIMARY, egui::FontFamily::Proportional)
        } else {
            (TEXT_MUTED, egui::FontFamily::Proportional)
        };
        let painter = ui.painter();
        if let Some(fill) = fill {
            painter.rect_filled(rect, Rounding::same(RADIUS_BTN), fill);
        }
        let font = FontId::new(FONT_BODY, family);
        let left = rect.left() + ITEM_PAD;
        let right = (rect.right() - ITEM_PAD).max(left);
        let galley = one_line(painter, label, font, color, right - left);
        let pos = Pos2::new(left, rect.center().y - galley.size().y * 0.5);
        painter.galley(pos, galley, color);
        if enabled && response.has_focus() {
            paint_focus(painter, rect, RADIUS_BTN);
        }
    }
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Result of [`list_row`]: the contents' value and the row's own response.
pub struct ListRow<R> {
    pub inner: R,
    pub response: Response,
}

/// Clickable row of full available width holding any contents, padded `ITEM_PAD` left and
/// right, at least `min_height` high and growing with the contents, contents vertically
/// centred when shorter, radius `RADIUS_BTN`. Rest: no fill; hover `SURFACE_HOVER`; selected
/// `SELECTION`. The fill is painted under the contents.
pub fn list_row<R>(
    ui: &mut egui::Ui,
    min_height: f32,
    selected: bool,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> ListRow<R> {
    let enabled = ui.is_enabled();
    let avail = ui.available_rect_before_wrap();
    let width = avail.width().max(0.0);
    let row_max_rect = Rect::from_min_size(avail.min, Vec2::new(width, min_height));
    let inner_left = avail.min.x + ITEM_PAD;
    let inner_right = (avail.max.x - ITEM_PAD).max(inner_left);
    let inner_rect = Rect::from_min_max(
        Pos2::new(inner_left, avail.min.y),
        Pos2::new(inner_right, avail.min.y + min_height),
    );
    let scoped = ui.scope_builder(
        egui::UiBuilder::new()
            .sense(Sense::click())
            .max_rect(row_max_rect),
        |row_ui| {
            row_ui.style_mut().interaction.selectable_labels = false;
            let fill_slot = row_ui.painter().add(egui::Shape::Noop);
            let content = row_ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(inner_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                add_contents,
            );
            let content_h = content.response.rect.height().max(min_height);
            let row_rect = Rect::from_min_size(avail.min, Vec2::new(width, content_h));
            row_ui.expand_to_include_rect(row_rect);
            let hovered = enabled && row_ui.rect_contains_pointer(row_rect);
            let fill = if selected {
                Some(SELECTION)
            } else if hovered {
                Some(SURFACE_HOVER)
            } else {
                None
            };
            if let Some(fill) = fill {
                row_ui.painter().set(
                    fill_slot,
                    egui::Shape::rect_filled(row_rect, Rounding::same(RADIUS_BTN), fill),
                );
            }
            content.inner
        },
    );
    let response = if enabled {
        scoped
            .response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        scoped.response
    };
    if enabled && response.has_focus() && ui.is_rect_visible(response.rect) {
        paint_focus(ui.painter(), response.rect, RADIUS_BTN);
    }
    ListRow {
        inner: scoped.inner,
        response,
    }
}

/// Entry of a right-click menu: like an unselected `option_row`, but as wide as the larger of
/// its natural width and the available width, so a menu fits its longest entry. Does not close
/// the menu: the caller does.
pub fn menu_item(ui: &mut egui::Ui, label: &str) -> Response {
    let natural_w = one_line(ui.painter(), label, body_font(), TEXT_PRIMARY, f32::INFINITY)
        .size()
        .x
        + 2.0 * ITEM_PAD;
    // A menu is measured in an invisible sizing pass whose available width is just the default
    // menu width; asking for it would pin every menu to that width instead of its longest entry.
    let available_w = if ui.is_sizing_pass() {
        0.0
    } else {
        ui.available_width().max(0.0)
    };
    let width = natural_w.max(available_w);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, MIN_HIT), Sense::click());
    paint_option_row(ui, rect, response, label, false, 0.0)
}

/// Menu separator: 1 px line in `BORDER`, full width, `MENU_SEPARATOR_GAP` above and below. It
/// never makes the menu wider.
pub fn menu_separator(ui: &mut egui::Ui) {
    let width = if ui.is_sizing_pass() {
        0.0
    } else {
        ui.available_width().max(0.0)
    };
    let height = 2.0 * MENU_SEPARATOR_GAP + 1.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let y = painter.round_to_pixel_center(rect.center().y);
        painter.hline(rect.left()..=rect.right(), y, egui::Stroke::new(1.0_f32, BORDER));
    }
}

/// Tag label: `FONT_META` `TEXT_PRIMARY` on a `fill` background, radius `RADIUS_CONTROL`, no
/// border, padding `TAG_PAD_X` and `TAG_PAD_Y`, sizes rounded up to whole pixels. Always a
/// single line (line breaks become spaces). In a `horizontal_wrapped` a tag that does not fit
/// goes whole to the next line; only a tag wider than the whole line is cut with an ellipsis.
/// Senses hover only.
pub fn tag(ui: &mut egui::Ui, text: &str, fill: Color32) -> Response {
    tag_styled(ui, text, fill, TEXT_PRIMARY, meta_font())
}

/// Strong tag label: like [`tag`] with a `BUTTON_LIGHT` fill and `BUTTON_LIGHT_TEXT` text in
/// the semi-bold family.
pub fn tag_strong(ui: &mut egui::Ui, text: &str) -> Response {
    let font = FontId::new(FONT_META, semi_family(ui.ctx()));
    tag_styled(ui, text, BUTTON_LIGHT, BUTTON_LIGHT_TEXT, font)
}

fn tag_styled(
    ui: &mut egui::Ui,
    text: &str,
    fill: Color32,
    color: Color32,
    font: FontId,
) -> Response {
    let single = text.replace("\r\n", " ").replace(['\r', '\n'], " ");
    let natural = ui.fonts(|f| f.layout_no_wrap(single.clone(), font.clone(), color));
    let natural_w = (natural.size().x + 2.0 * TAG_PAD_X).ceil();
    let height = (natural.size().y + 2.0 * TAG_PAD_Y).ceil();
    let line_w = ui.max_rect().width().max(0.0);
    let (width, galley) = if natural_w <= line_w {
        (natural_w, natural)
    } else {
        let text_w = (line_w - 2.0 * TAG_PAD_X).max(0.0);
        (line_w, one_line(ui.painter(), &single, font, color, text_w))
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, Rounding::same(RADIUS_CONTROL), fill);
        let pos = Pos2::new(
            rect.left() + TAG_PAD_X,
            rect.center().y - galley.size().y * 0.5,
        );
        painter.galley(pos, galley, color);
    }
    response
}

/// Loading line: `egui::Spinner` of size `SPINNER` in `TEXT_MUTED`, `SPINNER_GAP`, then the text
/// `FONT_BODY` `TEXT_MUTED`, vertically centred and wrapping inside the available width. Senses
/// hover only.
pub fn loading_line(ui: &mut egui::Ui, text: &str) -> Response {
    let width = ui.available_width().max(0.0);
    let text_w = (width - SPINNER - SPINNER_GAP).max(0.0);
    let galley = ui.fonts(|f| {
        f.layout_job(egui::text::LayoutJob::simple(
            text.to_owned(),
            body_font(),
            TEXT_MUTED,
            text_w,
        ))
    });
    // Only as wide as spinner and text, so a page can centre the line.
    let line_w = (SPINNER + SPINNER_GAP + galley.size().x).min(width);
    let height = SPINNER.max(galley.size().y);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(line_w, height), Sense::hover());
    if ui.is_rect_visible(rect) {
        let spinner_rect = Rect::from_min_size(
            Pos2::new(rect.left(), rect.center().y - SPINNER * 0.5),
            Vec2::splat(SPINNER),
        );
        // style-ok: loading line uses the restyled egui Spinner at SPINNER size
        egui::Spinner::new()
            .size(SPINNER)
            .color(TEXT_MUTED)
            .paint_at(ui, spinner_rect);
        let text_pos = Pos2::new(
            rect.left() + SPINNER + SPINNER_GAP,
            rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(text_pos, galley, TEXT_MUTED);
    }
    response
}

/// Profile tile of the profile page: a `side` square picture above the centred name, the whole
/// `side` wide and `side + PROFILE_NAME_GAP + one row of FONT_BODY` tall. Picture: cover-cropped
/// with radius `RADIUS_CARD`, never dimmed; without picture a `SURFACE` square (`SURFACE_HOVER`
/// on hover) with the first letter of the name (`'U'` if empty) in `FONT_HERO_TITLE` bold
/// `TEXT_PRIMARY`. No border at rest; on hover or keyboard focus a focus ring just outside the
/// picture. Name: `FONT_BODY`, one line cut with an ellipsis at `side`, `TEXT_MUTED` at rest and
/// `TEXT_PRIMARY` on hover or focus. Pointing hand.
pub fn profile_tile(
    ui: &mut egui::Ui,
    name: &str,
    picture: Option<&egui::TextureHandle>,
    side: f32,
) -> Response {
    let enabled = ui.is_enabled();
    let name_font = body_font();
    let name_row_h = ui.fonts(|f| f.row_height(&name_font));
    let height = side + PROFILE_NAME_GAP + name_row_h;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(side, height), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = enabled && response.hovered();
        let focused = enabled && response.has_focus();
        let pic_rect = Rect::from_min_size(rect.min, Vec2::splat(side));
        let painter = ui.painter();
        if let Some(tex) = picture {
            paint_texture_cover(painter, pic_rect, tex, RADIUS_CARD, 0.5);
        } else {
            painter.rect_filled(
                pic_rect,
                Rounding::same(RADIUS_CARD),
                if hovered { SURFACE_HOVER } else { SURFACE },
            );
            let initial = name.chars().next().unwrap_or('U').to_string();
            painter.text(
                pic_rect.center(),
                egui::Align2::CENTER_CENTER,
                initial,
                FontId::new(FONT_HERO_TITLE, bold_family(ui.ctx())),
                TEXT_PRIMARY,
            );
        }
        if hovered || focused {
            paint_focus_outside(painter, pic_rect, RADIUS_CARD);
        }
        let color = if hovered || focused {
            TEXT_PRIMARY
        } else {
            TEXT_MUTED
        };
        let galley = one_line(painter, name, name_font, color, side);
        let pos = Pos2::new(
            pic_rect.center().x - galley.size().x * 0.5,
            pic_rect.bottom() + PROFILE_NAME_GAP,
        );
        painter.galley(pos, galley, color);
    }
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Entry of the profile drop-down: like `menu_item` (same height, width, fills, radius, text and
/// focus) with a square picture of side `PROFILE_MENU_PIC` at `ITEM_PAD`, radius
/// `RADIUS_CONTROL`, vertically centred, and the name `PROFILE_MENU_PIC_GAP` after it. Without
/// picture a `CONTROL` square with the first letter (`'U'` when the name is empty) in
/// `FONT_META` semi-family. `selected` fills `SELECTION`. Long names are cut with an ellipsis.
pub fn profile_menu_item(
    ui: &mut egui::Ui,
    name: &str,
    picture: Option<&egui::TextureHandle>,
    selected: bool,
) -> Response {
    let text_offset = PROFILE_MENU_PIC + PROFILE_MENU_PIC_GAP;
    let available_w = ui.available_width().max(0.0);
    let width = if available_w > 0.0 {
        available_w
    } else {
        one_line(ui.painter(), name, body_font(), TEXT_PRIMARY, f32::INFINITY)
            .size()
            .x
            + 2.0 * ITEM_PAD
            + text_offset
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, MIN_HIT), Sense::click());
    let response = paint_option_row(ui, rect, response, name, selected, text_offset);
    if ui.is_rect_visible(rect) {
        let pic_rect = Rect::from_min_size(
            Pos2::new(
                rect.left() + ITEM_PAD,
                rect.center().y - PROFILE_MENU_PIC * 0.5,
            ),
            Vec2::splat(PROFILE_MENU_PIC),
        );
        let painter = ui.painter();
        if let Some(tex) = picture {
            paint_texture_cover(painter, pic_rect, tex, RADIUS_CONTROL, 0.5);
        } else {
            painter.rect_filled(pic_rect, Rounding::same(RADIUS_CONTROL), CONTROL);
            let initial = name.chars().next().unwrap_or('U').to_string();
            painter.text(
                pic_rect.center(),
                egui::Align2::CENTER_CENTER,
                initial,
                FontId::new(FONT_META, semi_family(ui.ctx())),
                TEXT_PRIMARY,
            );
        }
    }
    response
}
