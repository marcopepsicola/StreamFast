//! Form controls wrapping egui widgets: the mechanics stay egui's, only the look is ours.

use std::ops::RangeInclusive;

use eframe::egui::{self, Color32, FontId, Margin, Pos2, Rect, Response, Rounding, Sense, Stroke, Vec2};

use crate::theme::*;

use super::paint::{one_line, paint_focus, paint_focus_outside, paint_inset_stroke};

fn font(size: f32) -> FontId {
    // style-ok: font helper receives the text size from its caller
    FontId::new(size, egui::FontFamily::Proportional)
}

/// One line of label text in `FONT_META` `TEXT_MUTED`, followed by `FIELD_LABEL_GAP` of space.
fn label_row(ui: &mut egui::Ui, text: &str) -> Rect {
    let galley = one_line(
        ui.painter(),
        text,
        font(FONT_META),
        TEXT_MUTED,
        ui.available_width().max(0.0),
    );
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().galley(rect.min, galley, TEXT_MUTED);
    }
    let extra = (FIELD_LABEL_GAP - ui.spacing().item_spacing.y).max(0.0);
    if extra > 0.0 {
        ui.add_space(extra);
    }
    rect
}

/// Single-line field label in `FONT_META` `TEXT_MUTED`; the gap under it is `FIELD_LABEL_GAP`.
pub fn field_label(ui: &mut egui::Ui, text: &str) {
    let _ = label_row(ui, text);
}

/// Check box row at least `MIN_HIT` high: `CHECK_BOX` square, `CHECK_GAP` gap, label `FONT_BODY`.
pub fn check_box(ui: &mut egui::Ui, checked: &mut bool, label: &str) -> Response {
    let enabled = ui.is_enabled();
    let base = if *checked { BUTTON_LIGHT } else { CONTROL };
    let hover = if *checked { BUTTON_LIGHT_HOVER } else { CONTROL_HOVER };
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().interact_size = Vec2::new(0.0, MIN_HIT);
            ui.spacing_mut().icon_width = CHECK_BOX;
            ui.spacing_mut().icon_spacing = CHECK_GAP;
            let rounding = Rounding::same(RADIUS_CONTROL);
            // The check mark uses `fg_stroke` in FOCUS_WIDTH (2 px); the label has its own colour.
            let mark = Stroke::new(FOCUS_WIDTH, BUTTON_LIGHT_TEXT);
            let visuals = ui.visuals_mut();
            for w in [
                &mut visuals.widgets.inactive,
                &mut visuals.widgets.hovered,
                &mut visuals.widgets.active,
            ] {
                w.weak_bg_fill = CONTROL;
                w.bg_stroke = Stroke::NONE;
                w.fg_stroke = mark;
                w.rounding = rounding;
                w.expansion = 0.0;
            }
            visuals.widgets.inactive.bg_fill = base;
            visuals.widgets.active.bg_fill = base;
            visuals.widgets.hovered.bg_fill = hover;
            visuals.widgets.open = visuals.widgets.inactive;
            visuals.widgets.noninteractive = visuals.widgets.inactive;
            if !enabled {
                ui.disable();
            }
            let text = egui::RichText::new(label)
                .font(font(FONT_BODY))
                .color(TEXT_PRIMARY);
            // style-ok: check_box wraps egui Checkbox with the restyled box
            ui.add(egui::Checkbox::new(checked, text))
        })
        .inner;
    if enabled && response.has_focus() && ui.is_rect_visible(response.rect) {
        let box_rect = Rect::from_center_size(
            Pos2::new(
                response.rect.left() + CHECK_BOX * 0.5,
                response.rect.center().y,
            ),
            Vec2::splat(CHECK_BOX),
        );
        paint_focus_outside(ui.painter(), box_rect, RADIUS_CONTROL);
    }
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

fn style_slider(ui: &mut egui::Ui) {
    ui.spacing_mut().interact_size.y = SLIDER_HEIGHT;
    ui.spacing_mut().slider_rail_height = SLIDER_RAIL;
    let v = ui.visuals_mut();
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Circle;
    v.selection.bg_fill = BUTTON_LIGHT;
    // style-ok: slider rail radius is half the rail height
    let rounding = Rounding::same(SLIDER_RAIL * 0.5);
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
    ] {
        w.rounding = rounding;
        w.bg_stroke = Stroke::NONE;
        w.fg_stroke = Stroke::NONE;
        w.expansion = 0.0;
        w.weak_bg_fill = CONTROL;
    }
    v.widgets.inactive.bg_fill = CONTROL;
    v.widgets.hovered.bg_fill = BUTTON_LIGHT_HOVER;
    v.widgets.active.bg_fill = BUTTON_LIGHT_HOVER;
    v.widgets.open = v.widgets.inactive;
    v.widgets.noninteractive = v.widgets.inactive;
}

fn style_drag(ui: &mut egui::Ui) {
    ui.style_mut()
        .text_styles
        // style-ok: drag value restyles the Button text style slot
        .insert(egui::TextStyle::Button, font(FONT_BODY));
    let rounding = Rounding::same(RADIUS_CONTROL);
    let v = ui.visuals_mut();
    v.extreme_bg_color = CONTROL;
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
    ] {
        w.weak_bg_fill = CONTROL;
        w.bg_fill = CONTROL;
        w.bg_stroke = Stroke::NONE;
        w.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
        w.rounding = rounding;
        w.expansion = 0.0;
    }
    v.widgets.open = v.widgets.inactive;
    v.widgets.noninteractive = v.widgets.inactive;
}

fn paint_slider<N: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    value: &mut N,
    range: RangeInclusive<N>,
    width: f32,
    start: f64,
    end: f64,
    enabled: bool,
) -> Response {
    ui.spacing_mut().slider_width = width;
    // style-ok: slider wraps egui Slider with our restyled rail
    let response = ui.add(egui::Slider::new(&mut *value, range).show_value(false));
    let v = value.to_f64();
    let t = if end == start {
        0.0
    } else {
        ((v - start) / (end - start)).clamp(0.0, 1.0) as f32
    };
    let handle_r = response.rect.height() / 2.5;
    let x0 = response.rect.left() + handle_r;
    let x1 = response.rect.right() - handle_r;
    let center_x = if x1 >= x0 {
        x0 + (x1 - x0) * t
    } else {
        response.rect.center().x
    };
    if ui.is_rect_visible(response.rect) {
        // egui paints the rail and trailing fill; the handle at rest would take the rail colour,
        // so paint it over with the theme colour.
        let hovered =
            enabled && (response.hovered() || response.dragged() || response.is_pointer_button_down_on());
        let fill = if hovered {
            BUTTON_LIGHT_HOVER
        } else {
            BUTTON_LIGHT
        };
        ui.painter().add(egui::epaint::CircleShape {
            center: Pos2::new(center_x, response.rect.center().y),
            radius: handle_r,
            fill,
            stroke: Stroke::NONE,
        });
        if enabled && response.has_focus() {
            paint_focus_outside(ui.painter(), response.rect, RADIUS_CONTROL);
        }
    }
    response
}

/// Slider wrapping `egui::Slider`: `SLIDER_RAIL` rail in CONTROL, fill and handle in BUTTON_LIGHT.
/// With `show_value`, the number is a `DragValue` on the right and `width` is the total.
pub fn slider<N: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    value: &mut N,
    range: RangeInclusive<N>,
    width: f32,
    show_value: bool,
) -> Response {
    let enabled = ui.is_enabled();
    let total = width.min(ui.available_width()).max(0.0);
    let start = range.start().to_f64();
    let end = range.end().to_f64();
    ui.scope(|ui| {
        let selection = ui.visuals().selection;
        style_slider(ui);
        if !enabled {
            ui.disable();
        }
        let row_rect = Rect::from_min_size(
            ui.available_rect_before_wrap().min,
            Vec2::new(total, SLIDER_HEIGHT),
        );
        let response = if show_value {
            let mut drag_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(row_rect)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            let drag_resp = drag_ui
                .scope(|ui| {
                    ui.visuals_mut().selection = selection;
                    style_drag(ui);
                    // style-ok: drag control wraps egui DragValue with our restyle
                    ui.add(egui::DragValue::new(&mut *value).range(range.clone()))
                })
                .inner;
            let gap = ui.spacing().item_spacing.x;
            let slider_w = (total - drag_resp.rect.width() - gap).max(0.0);
            let rect = Rect::from_min_size(row_rect.min, Vec2::new(slider_w, SLIDER_HEIGHT));
            let mut slider_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            let slider_resp =
                paint_slider(&mut slider_ui, value, range, slider_w, start, end, enabled);
            slider_resp.union(drag_resp)
        } else {
            let mut slider_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(row_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            paint_slider(&mut slider_ui, value, range, total, start, end, enabled)
        };
        ui.advance_cursor_after_rect(row_rect);
        response
    })
    .inner
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Options of a text field.
pub struct TextField<'a> {
    pub id_salt: &'a str,
    pub label: &'a str,
    pub hint: &'a str,
    pub password: bool,
    pub width: f32,
}

/// Text field with optional label and hint: `FIELD_HEIGHT` box, radius `RADIUS_BTN`, fill CONTROL,
/// 1 px inset BORDER_HOVER on hover and TEXT_MUTED with focus. Returns the `TextEdit` response.
pub fn text_field(ui: &mut egui::Ui, field: TextField, text: &mut String) -> Response {
    let enabled = ui.is_enabled();
    let text_id = ui.id().with((field.id_salt, "text"));
    let label_id = ui.id().with((field.id_salt, "label"));
    ui.scope(|ui| {
        let v = ui.visuals_mut();
        v.widgets.inactive.weak_bg_fill = CONTROL;
        v.widgets.noninteractive = v.widgets.inactive;
        if !enabled {
            ui.disable();
        }
        if !field.label.is_empty() {
            let label_rect = label_row(ui, field.label);
            let label_resp = ui.interact(
                label_rect,
                label_id,
                Sense {
                    click: true,
                    drag: false,
                    focusable: false,
                },
            );
            if enabled && label_resp.clicked() {
                ui.memory_mut(|m| m.request_focus(text_id));
            }
        }
        let field_w = field.width.min(ui.available_width()).max(0.0);
        let (rect, field_resp) = ui.allocate_exact_size(
            Vec2::new(field_w, FIELD_HEIGHT),
            Sense {
                click: true,
                drag: false,
                focusable: false,
            },
        );
        let field_resp = if enabled {
            field_resp.on_hover_cursor(egui::CursorIcon::Text)
        } else {
            field_resp
        };
        let edit_font = font(FONT_BODY);
        let left = rect.left() + FIELD_PAD;
        let right = (rect.right() - FIELD_PAD).max(left);
        let inner = Rect::from_min_max(Pos2::new(left, rect.top()), Pos2::new(right, rect.bottom()));
        if ui.is_rect_visible(rect) {
            ui.painter()
                .rect_filled(rect, Rounding::same(RADIUS_BTN), CONTROL);
        }
        let text_resp = {
            let mut text_ui = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt((field.id_salt, "text_ui"))
                    .max_rect(inner)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            text_ui.shrink_clip_rect(inner);
            // style-ok: text field wraps egui TextEdit with its own look
            let mut edit = egui::TextEdit::singleline(text)
                .frame(false)
                .margin(Margin::ZERO)
                .id(text_id)
                .font(edit_font.clone())
                .text_color(TEXT_PRIMARY)
                .desired_width(inner.width());
            if field.password {
                edit = edit.password(true);
            }
            edit.show(&mut text_ui).response
        };
        if ui.is_rect_visible(rect) && text.is_empty() && !field.hint.is_empty() {
            let hint_painter = ui.painter().with_clip_rect(inner);
            let hint_galley = one_line(
                &hint_painter,
                field.hint,
                edit_font,
                TEXT_MUTED,
                inner.width(),
            );
            let hint_pos = Pos2::new(inner.left(), inner.center().y - hint_galley.size().y * 0.5);
            hint_painter.galley(hint_pos, hint_galley, TEXT_MUTED);
        }
        if enabled && field_resp.clicked() {
            ui.memory_mut(|m| m.request_focus(text_id));
        }
        if ui.is_rect_visible(rect) {
            let focused = enabled && text_resp.has_focus();
            let hovered = enabled
                && (ui.rect_contains_pointer(rect)
                    || field_resp.hovered()
                    || text_resp.hovered());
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
    })
    .inner
}

/// Result of [`select`]: the control response and the option clicked this frame.
pub struct SelectResponse {
    pub response: Response,
    pub picked: Option<usize>,
}

/// Paints an option row on `rect`: `ITEM_PAD` text in `FONT_BODY` `TEXT_PRIMARY` cut with an
/// ellipsis, radius `RADIUS_CONTROL`, `CONTROL_HOVER` on hover and `SELECTION` when selected;
/// focus ring inside with keyboard focus, hand cursor while enabled. `text_offset` shifts the
/// text right of the left padding, leaving room for a leading picture.
pub(super) fn paint_option_row(
    ui: &egui::Ui,
    rect: Rect,
    response: Response,
    label: &str,
    selected: bool,
    text_offset: f32,
) -> Response {
    let enabled = ui.is_enabled();
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let fill = if enabled && response.hovered() {
            Some(CONTROL_HOVER)
        } else if selected {
            Some(SELECTION)
        } else {
            None
        };
        if let Some(fill) = fill {
            painter.rect_filled(rect, Rounding::same(RADIUS_CONTROL), fill);
        }
        let left = rect.left() + ITEM_PAD + text_offset;
        let right = (rect.right() - ITEM_PAD).max(left);
        let row_font = font(FONT_BODY);
        // Lay it out once at infinite width: subtracting the padding can lose a hair and elide
        // a label that fits.
        let natural = one_line(painter, label, row_font.clone(), TEXT_PRIMARY, f32::INFINITY);
        let galley = if natural.size().x <= right - left {
            natural
        } else {
            one_line(painter, label, row_font, TEXT_PRIMARY, right - left)
        };
        let pos = Pos2::new(left, rect.center().y - galley.size().y * 0.5);
        painter.galley(pos, galley, TEXT_PRIMARY);
        if enabled && response.has_focus() {
            paint_focus(painter, rect, RADIUS_CONTROL);
        }
    }
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// One row of an open select list: full width, `MIN_HIT` high, `ITEM_PAD` text padding,
/// radius `RADIUS_CONTROL`, `SELECTION` when selected and `CONTROL_HOVER` on hover.
pub(super) fn option_row(ui: &mut egui::Ui, label: &str, selected: bool) -> Response {
    let width = ui.available_width().max(0.0);
    option_row_width(ui, label, selected, width)
}

pub(super) fn option_row_width(
    ui: &mut egui::Ui,
    label: &str,
    selected: bool,
    width: f32,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, MIN_HIT), Sense::click());
    paint_option_row(ui, rect, response, label, selected, 0.0)
}

/// Look options of the shared select body.
pub(super) struct SelectOptions {
    pub(super) text_font: FontId,
    pub(super) fill: Color32,
    pub(super) fill_hover: Color32,
    pub(super) fill_open: Color32,
    /// Option row width inside the popup; `None` keeps the select's full available width.
    pub(super) list_width: Option<f32>,
}

/// Select wrapping `egui::ComboBox::from_id_salt`: closed control `FIELD_HEIGHT` high and
/// `width.min(available)` wide, popup list sized to the room on its side and scrollable.
pub fn select<S: AsRef<str>>(
    ui: &mut egui::Ui,
    id_salt: &str,
    current: &str,
    options: &[S],
    selected: Option<usize>,
    width: f32,
) -> SelectResponse {
    let total = width.min(ui.available_width().max(0.0)).max(0.0);
    select_body(
        ui,
        id_salt,
        current,
        options,
        selected,
        total,
        SelectOptions {
            text_font: font(FONT_BODY),
            fill: CONTROL,
            fill_hover: CONTROL_HOVER,
            fill_open: CONTROL,
            list_width: None,
        },
    )
}

/// Body shared by [`select`] and the player's overlay select. `total` is the closed width.
pub(super) fn select_body<S: AsRef<str>>(
    ui: &mut egui::Ui,
    id_salt: &str,
    current: &str,
    options: &[S],
    selected: Option<usize>,
    total: f32,
    opts: SelectOptions,
) -> SelectResponse {
    let enabled = ui.is_enabled();
    let row_rect = Rect::from_min_size(
        ui.available_rect_before_wrap().min,
        Vec2::new(total, FIELD_HEIGHT),
    );
    let screen = ui.ctx().screen_rect();
    let room_below = (screen.bottom() - (row_rect.top() + FIELD_HEIGHT) - POPUP_MARGIN).max(0.0);
    let room_above = (row_rect.top() - screen.top() - POPUP_MARGIN).max(0.0);
    let natural_inner = options.len() as f32 * MIN_HIT;
    let frame_v = 2.0 * POPUP_PAD;
    // egui's popup Area never grows past the first-frame `default_area_size.y`.
    let area_cap = ui.ctx().style().spacing.default_area_size.y;
    let mut outer_h = (natural_inner + frame_v)
        .min(room_below.max(room_above))
        .min(area_cap);
    // egui opens below iff `control_top + FIELD_HEIGHT + popup_height < screen_bottom`, so a
    // height in the margin band would be placed on a side it no longer fits on: shrink to it.
    if outer_h < room_below + POPUP_MARGIN && outer_h > room_below && room_below >= frame_v {
        outer_h = room_below;
    }
    let inner_h = (outer_h - frame_v).max(0.0);
    let text_font = opts.text_font;
    let content_h = ui
        .fonts(|f| f.row_height(&text_font))
        .max(ui.spacing().icon_width);
    let pad_y = ((FIELD_HEIGHT - content_h) * 0.5).max(0.0);
    let mut picked = None;
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding = Vec2::new(ITEM_PAD, pad_y);
            ui.spacing_mut().interact_size.y = FIELD_HEIGHT;
            ui.spacing_mut().menu_margin = Margin::same(POPUP_PAD);
            let v = ui.visuals_mut();
            v.menu_rounding = Rounding::same(RADIUS_BTN);
            v.window_fill = SURFACE_HOVER;
            v.window_stroke = Stroke::NONE;
            v.popup_shadow = egui::epaint::Shadow::NONE;
            let arrow = Stroke::new(1.0_f32, TEXT_MUTED);
            for w in [
                &mut v.widgets.inactive,
                &mut v.widgets.hovered,
                &mut v.widgets.active,
                &mut v.widgets.open,
            ] {
                w.bg_stroke = Stroke::NONE;
                w.fg_stroke = arrow;
                w.rounding = Rounding::same(RADIUS_BTN);
                w.expansion = 0.0;
            }
            v.widgets.inactive.bg_fill = opts.fill;
            v.widgets.inactive.weak_bg_fill = opts.fill;
            v.widgets.hovered.bg_fill = opts.fill_hover;
            v.widgets.hovered.weak_bg_fill = opts.fill_hover;
            v.widgets.active.bg_fill = opts.fill;
            v.widgets.active.weak_bg_fill = opts.fill;
            v.widgets.open.bg_fill = opts.fill_open;
            v.widgets.open.weak_bg_fill = opts.fill_open;
            v.widgets.noninteractive = v.widgets.inactive;
            if !enabled {
                ui.disable();
            }
            ui.allocate_ui_with_layout(
                Vec2::new(total, FIELD_HEIGHT),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    // style-ok: select wraps egui ComboBox with the shared body
                    egui::ComboBox::from_id_salt(id_salt)
                        .width(total)
                        .selected_text(
                            egui::RichText::new(current)
                                .font(text_font)
                                .color(TEXT_PRIMARY),
                        )
                        .truncate()
                        .height(inner_h)
                        .show_ui(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            if let Some(w) = opts.list_width {
                                ui.set_min_width(w);
                            }
                            for (i, option) in options.iter().enumerate() {
                                let row = match opts.list_width {
                                    Some(w) => option_row_width(
                                        ui,
                                        option.as_ref(),
                                        selected == Some(i),
                                        w,
                                    ),
                                    None => option_row(ui, option.as_ref(), selected == Some(i)),
                                };
                                if row.clicked() {
                                    picked = Some(i);
                                    ui.memory_mut(|m| m.close_popup());
                                }
                            }
                        })
                        .response
                },
            )
            .inner
        })
        .inner;
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    // style-ok: ComboBox open state drives the select focus ring
    let open = egui::ComboBox::is_open(ui.ctx(), response.id);
    if enabled && !open && response.has_focus() && ui.is_rect_visible(response.rect) {
        paint_focus(ui.painter(), response.rect, RADIUS_BTN);
    }
    SelectResponse { response, picked }
}
