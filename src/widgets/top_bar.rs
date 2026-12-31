use eframe::egui::{self, Align, Color32, FontId, Layout, Pos2, Rect, Response, Rounding, Sense, Vec2};

use crate::theme::*;

use super::buttons::plain_icon_at;
use super::field::search_field;
use super::icons::Icon;
use super::paint::{one_line, paint_focus, paint_inset_stroke, paint_texture_cover};

/// State of the update control on the right of the top bar.
pub enum TopBarUpdate<'a> {
    None,
    /// An update is ready; the version string, e.g. `"1.4.0"`.
    Ready(&'a str),
    Running,
}

/// Profile control on the right of the top bar.
pub enum TopBarProfile<'a> {
    None,
    Connect,
    Name(&'a str),
    Picture(&'a egui::TextureHandle, &'a str),
}

/// Inputs of the top bar for one frame.
pub struct TopBar<'a> {
    pub nav: &'a [&'a str],
    pub active: Option<usize>,
    pub search: Option<&'a mut String>,
    pub update: TopBarUpdate<'a>,
    pub settings: bool,
    pub profile: TopBarProfile<'a>,
    pub loading: bool,
}

/// What happened in the top bar this frame.
#[derive(Default)]
pub struct TopBarResponse {
    pub brand: bool,
    pub nav: Option<usize>,
    pub search: Option<Response>,
    pub update: bool,
    pub settings: bool,
    pub profile: Option<Response>,
}

fn profile_text_width(painter: &egui::Painter, label: &str, color: Color32) -> f32 {
    one_line(painter, label, FontId::proportional(FONT_BODY), color, 120.0)
        .size()
        .x
        + 16.0
}

fn text_button(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    label: &str,
    base_color: Color32,
    id_salt: &str,
) -> Response {
    let response = ui.interact(rect, ui.id().with(id_salt), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = ui.is_enabled() && response.hovered();
        let color = if hovered { TEXT_PRIMARY } else { base_color };
        let galley = one_line(
            painter,
            label,
            FontId::proportional(FONT_BODY),
            color,
            120.0,
        );
        let pos = Pos2::new(rect.left() + 8.0, rect.center().y - galley.size().y * 0.5);
        painter.galley(pos, galley, color);
        if ui.is_enabled() && response.has_focus() {
            paint_focus(painter, rect, RADIUS_ICON);
        }
    }
    response
}

/// Full top bar: wordmark, nav labels, search, update, settings, profile and loading spinner.
/// Side padding equals `page_padding(width)`, so the wordmark's left edge lines up with the page.
pub fn top_bar(ui: &mut egui::Ui, bar: TopBar<'_>) -> TopBarResponse {
    let width = ui.available_width().max(0.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, TOP_BAR_HEIGHT), Sense::hover());
    let mut out = TopBarResponse::default();
    if !ui.is_rect_visible(rect) {
        return out;
    }
    let TopBar {
        nav,
        active,
        search,
        update,
        settings,
        profile,
        loading,
    } = bar;
    let painter = ui.painter().clone();
    painter.rect_filled(rect, Rounding::same(SQUARE), BG);
    let pad = page_padding(width);
    let center_y = rect.center().y;
    let has_search = search.is_some();

    // Right-hand controls, measured first so the left side knows the room left for search.
    let profile_w = match &profile {
        TopBarProfile::None => 0.0,
        TopBarProfile::Connect => profile_text_width(&painter, "Connetti", TEXT_PRIMARY),
        TopBarProfile::Name(name) => profile_text_width(&painter, *name, TEXT_MUTED),
        TopBarProfile::Picture(_, _) => MIN_HIT,
    };
    let settings_w = if settings { MIN_HIT } else { 0.0 };
    let update_font = FontId::new(FONT_META, semi_family(ui.ctx()));
    let update_meta = FontId::proportional(FONT_META);
    let (update_w, update_label, update_ready) = match &update {
        TopBarUpdate::None => (0.0, String::new(), false),
        TopBarUpdate::Ready(version) => {
            let label = format!("Aggiorna v{version}");
            let w = painter
                .layout_no_wrap(label.clone(), update_font.clone(), TEXT_PRIMARY)
                .size()
                .x;
            (12.0 + 7.0 + 8.0 + w + 12.0, label, true)
        }
        TopBarUpdate::Running => {
            let label = "Aggiornamento...".to_owned();
            let w = painter
                .layout_no_wrap(label.clone(), update_meta.clone(), TEXT_MUTED)
                .size()
                .x;
            (16.0 + 8.0 + w, label, false)
        }
    };

    let mut cursor = rect.right() - pad;
    let mut place_right = |w: f32| -> Rect {
        let r = Rect::from_min_size(
            Pos2::new(cursor - w, center_y - MIN_HIT * 0.5),
            Vec2::new(w, MIN_HIT),
        );
        cursor = r.left() - 8.0;
        r
    };
    let profile_rect = if profile_w > 0.0 {
        Some(place_right(profile_w))
    } else {
        None
    };
    let settings_rect = if settings_w > 0.0 {
        Some(place_right(settings_w))
    } else {
        None
    };
    let update_rect = if update_w > 0.0 {
        Some(place_right(update_w))
    } else {
        None
    };
    let search_right_limit = cursor;

    // Left-hand content: wordmark, 28 px gap, then nav labels with fixed rooms.
    let brand_galley = painter.layout_no_wrap(
        "StreamFast".to_owned(),
        FontId::new(FONT_SECTION, bold_family(ui.ctx())),
        TEXT_PRIMARY,
    );
    let brand_x = rect.left() + pad;
    let brand_end = brand_x + brand_galley.size().x;
    let nav_regular = FontId::proportional(FONT_BODY);
    let nav_semi = FontId::new(FONT_BODY, semi_family(ui.ctx()));
    let nav_widths: Vec<f32> = nav
        .iter()
        .map(|item| {
            let wr = painter
                .layout_no_wrap(item.to_string(), nav_regular.clone(), TEXT_MUTED)
                .size()
                .x;
            let ws = painter
                .layout_no_wrap(item.to_string(), nav_semi.clone(), TEXT_PRIMARY)
                .size()
                .x;
            (wr.max(ws) + 2.0 * 12.0).max(MIN_HIT)
        })
        .collect();
    let nav_total: f32 = nav_widths.iter().sum();
    let nav_start_branded = brand_end + if nav.is_empty() { 0.0 } else { 28.0 };

    let mut show_brand = true;
    let mut nav_scale = 1.0_f32;
    let nav_start;
    let mut search_w = 0.0;
    if has_search {
        let room_branded = search_right_limit - (nav_start_branded + nav_total);
        if room_branded - 24.0 >= 140.0 {
            nav_start = nav_start_branded;
            search_w = (room_branded - 24.0).clamp(140.0, 260.0);
        } else {
            show_brand = false;
            nav_start = rect.left() + pad;
            let avail_for_nav = (search_right_limit - 24.0 - 140.0) - nav_start;
            if nav_total > 0.0 && nav_total > avail_for_nav {
                nav_scale = (avail_for_nav / nav_total).clamp(0.0, 1.0);
            }
            let nav_end = nav_start + nav_total * nav_scale;
            search_w = (search_right_limit - nav_end - 24.0).clamp(140.0, 260.0);
        }
    } else {
        // Spinner room stays reserved left of the right-hand chain.
        let nav_limit = search_right_limit - 24.0;
        nav_start = nav_start_branded;
        let avail_for_nav = nav_limit - nav_start;
        if nav_total > 0.0 && nav_total > avail_for_nav {
            nav_scale = (avail_for_nav / nav_total).clamp(0.0, 1.0);
        }
    }

    if show_brand {
        let brand_h = brand_galley.size().y.max(MIN_HIT);
        let brand_rect = Rect::from_min_size(
            Pos2::new(brand_x, center_y - brand_h * 0.5),
            Vec2::new(brand_galley.size().x, brand_h),
        );
        let resp = ui.interact(brand_rect, ui.id().with("top_bar_brand"), Sense::click());
        if ui.is_rect_visible(brand_rect) {
            painter.galley(
                Pos2::new(brand_rect.left(), center_y - brand_galley.size().y * 0.5),
                brand_galley,
                TEXT_PRIMARY,
            );
            if ui.is_enabled() && resp.has_focus() {
                paint_focus(&painter, brand_rect, RADIUS_ICON);
            }
        }
        if resp.clicked() {
            out.brand = true;
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }

    let mut x = nav_start;
    for (idx, item) in nav.iter().enumerate() {
        let room_w = nav_widths[idx] * nav_scale;
        let nav_rect = Rect::from_min_size(
            Pos2::new(x, center_y - MIN_HIT * 0.5),
            Vec2::new(room_w, MIN_HIT),
        );
        let interact_rect = Rect::from_center_size(
            nav_rect.center(),
            Vec2::new(room_w.max(MIN_HIT), MIN_HIT),
        );
        let resp = ui.interact(
            interact_rect,
            ui.id().with(("top_bar_nav", idx)),
            Sense::click(),
        );
        let is_active = active == Some(idx);
        let hovered = ui.is_enabled() && resp.hovered();
        let font = if is_active {
            nav_semi.clone()
        } else {
            nav_regular.clone()
        };
        let color = if is_active || hovered {
            TEXT_PRIMARY
        } else {
            TEXT_MUTED
        };
        let label_max = (room_w - 2.0 * 12.0 * nav_scale).max(0.0);
        let galley = one_line(&painter, item, font, color, label_max);
        if ui.is_rect_visible(nav_rect) {
            painter.galley(
                Pos2::new(
                    nav_rect.left() + 12.0 * nav_scale,
                    center_y - galley.size().y * 0.5,
                ),
                galley,
                color,
            );
            if hovered {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if ui.is_enabled() && resp.has_focus() {
                paint_focus(&painter, nav_rect, RADIUS_ICON);
            }
        }
        if resp.clicked() {
            out.nav = Some(idx);
        }
        x += room_w;
    }

    let spinner_slot_right = if has_search {
        search_right_limit - search_w
    } else {
        search_right_limit
    };
    if let Some(text) = search {
        let search_left = search_right_limit - search_w;
        let search_rect = Rect::from_min_size(
            Pos2::new(search_left, rect.top()),
            Vec2::new(search_w, rect.height()),
        );
        let mut search_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("top_bar_search")
                .max_rect(search_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        out.search = Some(search_field(
            &mut search_ui,
            "top_search",
            text,
            "Cerca film o serie...",
            search_w,
        ));
    }
    if loading {
        let spinner_rect = Rect::from_min_size(
            Pos2::new(spinner_slot_right - 24.0, center_y - SPINNER * 0.5),
            Vec2::splat(SPINNER),
        );
        // style-ok: top bar loading indicator restyles egui Spinner at SPINNER size
        egui::Spinner::new()
            .size(SPINNER)
            .color(TEXT_MUTED)
            .paint_at(ui, spinner_rect);
    }

    if let Some(update_rect) = update_rect {
        if update_ready {
            let resp = ui.interact(
                update_rect,
                ui.id().with("top_bar_update"),
                Sense::click(),
            );
            if ui.is_rect_visible(update_rect) {
                let hovered = ui.is_enabled() && resp.hovered();
                let fill = if hovered { SURFACE_HOVER } else { SURFACE };
                painter.rect_filled(update_rect, Rounding::same(RADIUS_BTN), fill);
                let dot_center =
                    Pos2::new(update_rect.left() + 12.0 + 3.5, update_rect.center().y);
                painter.circle_filled(dot_center, 3.5, ACCENT);
                let galley = one_line(
                    &painter,
                    &update_label,
                    update_font,
                    TEXT_PRIMARY,
                    f32::INFINITY,
                );
                painter.galley(
                    Pos2::new(
                        update_rect.left() + 12.0 + 7.0 + 8.0,
                        update_rect.center().y - galley.size().y * 0.5,
                    ),
                    galley,
                    TEXT_PRIMARY,
                );
                if ui.is_enabled() && resp.has_focus() {
                    paint_focus(&painter, update_rect, RADIUS_BTN);
                }
            }
            if resp.clicked() {
                out.update = true;
            }
            resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        } else if ui.is_rect_visible(update_rect) {
            let spinner_rect = Rect::from_min_size(
                Pos2::new(update_rect.left(), center_y - SPINNER * 0.5),
                Vec2::splat(SPINNER),
            );
            // style-ok: top bar update spinner restyles egui Spinner at SPINNER size
            egui::Spinner::new()
                .size(SPINNER)
                .color(TEXT_MUTED)
                .paint_at(ui, spinner_rect);
            let galley = one_line(
                &painter,
                &update_label,
                update_meta,
                TEXT_MUTED,
                f32::INFINITY,
            );
            painter.galley(
                Pos2::new(
                    update_rect.left() + 16.0 + 8.0,
                    center_y - galley.size().y * 0.5,
                ),
                galley,
                TEXT_MUTED,
            );
        }
    }

    if let Some(settings_rect) = settings_rect {
        let resp = plain_icon_at(
            ui,
            settings_rect,
            ui.id().with("top_bar_settings"),
            Icon::Settings,
            ICON_PLAIN,
            "Impostazioni",
        );
        if resp.clicked() {
            out.settings = true;
        }
    }

    if let Some(profile_rect) = profile_rect {
        let resp = match &profile {
            TopBarProfile::Picture(tex, name) => {
                let resp = ui.interact(
                    profile_rect,
                    ui.id().with("top_bar_profile"),
                    Sense::click(),
                );
                if ui.is_rect_visible(profile_rect) {
                    let hovered = ui.is_enabled() && resp.hovered();
                    let pic_rect = Rect::from_center_size(profile_rect.center(), Vec2::splat(32.0));
                    paint_texture_cover(&painter, pic_rect, *tex, RADIUS_ICON, 0.5);
                    if hovered {
                        paint_inset_stroke(&painter, pic_rect, RADIUS_ICON, 2.0, TEXT_PRIMARY);
                    }
                    if ui.is_enabled() && resp.has_focus() {
                        paint_focus(&painter, profile_rect, RADIUS_ICON);
                    }
                }
                resp.on_hover_text(*name)
            }
            TopBarProfile::Name(name) => {
                text_button(ui, &painter, profile_rect, *name, TEXT_MUTED, "top_bar_profile")
            }
            TopBarProfile::Connect => text_button(
                ui,
                &painter,
                profile_rect,
                "Connetti",
                TEXT_PRIMARY,
                "top_bar_profile",
            ),
            TopBarProfile::None => unreachable!(),
        };
        out.profile = Some(resp.on_hover_cursor(egui::CursorIcon::PointingHand));
    }

    out
}
