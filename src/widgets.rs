//! Reusable custom-painted widgets built on egui primitives only (no icon font, no extra deps).
//! Disabled widgets follow egui's `add_enabled_ui` state: they fade with the ui and never show
//! a hover look, the hand cursor or a keyboard focus ring while `!ui.is_enabled()`.

use std::sync::Arc;

use eframe::egui::{
    self, Align, Color32, FontId, Layout, Pos2, Rect, Response, Rounding, Sense, Stroke, Vec2,
};

use crate::theme::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play,
    Close,
    ChevronLeft,
    ChevronRight,
    Info,
    Search,
    Settings,
    User,
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let a = a.to_array();
    let b = b.to_array();
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2]), mix(a[3], b[3]))
}

/// Paints a vertical linear gradient over `rect` using a single egui mesh quad.
pub fn paint_vertical_gradient(
    painter: &egui::Painter,
    rect: Rect,
    top: Color32,
    bottom: Color32,
) {
    let mut mesh = egui::Mesh::default();
    let white_uv = egui::epaint::WHITE_UV;
    let corners = [
        (rect.left_top(), top),
        (rect.right_top(), top),
        (rect.right_bottom(), bottom),
        (rect.left_bottom(), bottom),
    ];
    for (pos, color) in corners {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: white_uv,
            color,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// Paints a horizontal linear gradient over `rect` using a single egui mesh quad.
pub fn paint_horizontal_gradient(
    painter: &egui::Painter,
    rect: Rect,
    left: Color32,
    right: Color32,
) {
    let mut mesh = egui::Mesh::default();
    let white_uv = egui::epaint::WHITE_UV;
    let corners = [
        (rect.left_top(), left),
        (rect.right_top(), right),
        (rect.right_bottom(), right),
        (rect.left_bottom(), left),
    ];
    for (pos, color) in corners {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: white_uv,
            color,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// UV rectangle used to cover-crop a texture into `rect_size`, preserving aspect ratio.
/// `align_y` moves the vertical crop window: `0.5` is centered, `0.22` keeps more of the top.
pub fn cover_uv(tex_size: Vec2, rect_size: Vec2, align_y: f32) -> Rect {
    if tex_size.x <= 0.0 || tex_size.y <= 0.0 || rect_size.x <= 0.0 || rect_size.y <= 0.0 {
        return Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    }
    let tex_aspect = tex_size.x / tex_size.y;
    let rect_aspect = rect_size.x / rect_size.y;
    if tex_aspect > rect_aspect {
        let frac = rect_aspect / tex_aspect;
        let pad = (1.0 - frac) * 0.5;
        Rect::from_min_max(Pos2::new(pad, 0.0), Pos2::new(1.0 - pad, 1.0))
    } else {
        let frac = tex_aspect / rect_aspect;
        let excess = 1.0 - frac;
        let top = excess * align_y.clamp(0.0, 1.0);
        Rect::from_min_max(Pos2::new(0.0, top), Pos2::new(1.0, top + frac))
    }
}

/// Paints a texture into `rect` with cover crop and rounded corners.
pub fn paint_texture_cover(
    painter: &egui::Painter,
    rect: Rect,
    tex: &egui::TextureHandle,
    rounding: f32,
    align_y: f32,
) {
    let uv = cover_uv(tex.size_vec2(), rect.size(), align_y);
    painter.add(egui::epaint::RectShape {
        rect,
        rounding: Rounding::same(rounding),
        fill: Color32::WHITE,
        stroke: Stroke::NONE,
        blur_width: 0.0,
        fill_texture_id: tex.id(),
        uv,
    });
}

/// Texture id of the cached 1x256 transparent-to-white vertical ramp used by `paint_rounded_fade`.
fn ramp_texture_id(ctx: &egui::Context) -> egui::TextureId {
    let key = egui::Id::new("widgets_rounded_fade_ramp");
    if let Some(handle) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return handle.id();
    }
    let pixels = (0..=255u8)
        .map(|i| Color32::from_rgba_premultiplied(i, i, i, i))
        .collect();
    let image = egui::ColorImage {
        size: [1, 256],
        pixels,
    };
    let handle = ctx.load_texture("widgets_rounded_fade_ramp", image, egui::TextureOptions::LINEAR);
    let texture_id = handle.id();
    ctx.data_mut(|d| d.insert_temp(key, handle));
    texture_id
}

/// Fades `rect` (with rounded corners) from transparent at the top to `bottom` at the bottom.
/// One textured `RectShape`, so egui keeps the corners soft.
fn paint_rounded_fade(painter: &egui::Painter, rect: Rect, radius: f32, bottom: Color32) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let texture_id = ramp_texture_id(painter.ctx());
    painter.add(egui::epaint::RectShape {
        rect,
        rounding: Rounding::same(radius),
        fill: bottom,
        stroke: Stroke::NONE,
        blur_width: 0.0,
        fill_texture_id: texture_id,
        uv: Rect::from_min_max(Pos2::new(0.0, 0.5 / 256.0), Pos2::new(1.0, 255.5 / 256.0)),
    });
}

/// Paints a single-line galley that is truncated with an ellipsis at `max_width`.
fn one_line(
    painter: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> Arc<egui::text::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_width.max(0.0));
    painter.layout_job(job)
}

/// Strokes `rect` just inside its edge so the stroke's outer bounds stay within `rect`.
fn paint_inset_stroke(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    width: f32,
    color: Color32,
) {
    painter.rect_stroke(
        rect.shrink(width * 0.5),
        Rounding::same((radius - width * 0.5).max(0.0)),
        Stroke::new(width, color),
    );
}

/// Keyboard focus ring: `FOCUS_WIDTH` of TEXT_PRIMARY inside `rect`, then 1 px of BG inside it.
fn paint_focus(painter: &egui::Painter, rect: Rect, radius: f32) {
    let outer_w = FOCUS_WIDTH;
    painter.rect_stroke(
        rect.shrink(outer_w * 0.5),
        Rounding::same((radius - outer_w * 0.5).max(0.0)),
        Stroke::new(outer_w, TEXT_PRIMARY),
    );
    let inner_w = 1.0_f32;
    let inner_inset = outer_w + inner_w * 0.5;
    painter.rect_stroke(
        rect.shrink(inner_inset),
        Rounding::same((radius - inner_inset).max(0.0)),
        Stroke::new(inner_w, BG),
    );
}

/// Progress bar inside the picture's rounded corners: the last PROGRESS_HEIGHT strip of `img_rect`.
fn paint_progress(painter: &egui::Painter, img_rect: Rect, radius: f32, progress: f32) {
    let p = if progress.is_nan() {
        0.0
    } else {
        progress.clamp(0.0, 1.0)
    };
    let strip = Rect::from_min_max(
        Pos2::new(img_rect.left(), img_rect.bottom() - PROGRESS_HEIGHT),
        img_rect.right_bottom(),
    );
    let rounding = Rounding::same(radius);
    painter
        .with_clip_rect(strip)
        .rect_filled(img_rect, rounding, BAR_TRACK);
    if p > 0.0 {
        let fill_w = (img_rect.width() * p)
            .max(radius + 2.0)
            .min(img_rect.width());
        let fill_strip = Rect::from_min_size(strip.min, Vec2::new(fill_w, strip.height()));
        painter
            .with_clip_rect(fill_strip)
            .rect_filled(img_rect, rounding, ACCENT);
    }
}

/// Draws one of the geometric vector icons inside `rect`.
pub fn draw_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let p = |x: f32, y: f32| Pos2::new(rect.left() + rect.width() * x, rect.top() + rect.height() * y);
    let stroke_width = (rect.width() * 0.09).clamp(1.5, 2.5);
    let stroke = Stroke::new(stroke_width, color);

    match icon {
        Icon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![p(0.36, 0.22), p(0.36, 0.78), p(0.80, 0.50)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Close => {
            painter.line_segment([p(0.26, 0.26), p(0.74, 0.74)], stroke);
            painter.line_segment([p(0.74, 0.26), p(0.26, 0.74)], stroke);
        }
        Icon::ChevronLeft => {
            painter.add(egui::Shape::line(
                vec![p(0.62, 0.24), p(0.36, 0.50), p(0.62, 0.76)],
                stroke,
            ));
        }
        Icon::ChevronRight => {
            painter.add(egui::Shape::line(
                vec![p(0.38, 0.24), p(0.64, 0.50), p(0.38, 0.76)],
                stroke,
            ));
        }
        Icon::Info => {
            let radius = rect.width() * 0.38;
            painter.circle_stroke(rect.center(), radius, stroke);
            painter.circle_filled(p(0.50, 0.32), rect.width() * 0.055, color);
            painter.line_segment([p(0.50, 0.45), p(0.50, 0.70)], stroke);
        }
        Icon::Search => {
            let c = p(0.44, 0.44);
            let radius = rect.width() * 0.23;
            painter.circle_stroke(c, radius, stroke);
            painter.line_segment([p(0.60, 0.60), p(0.79, 0.79)], stroke);
        }
        Icon::Settings => {
            let knob = rect.width() * 0.085;
            painter.line_segment([p(0.20, 0.36), p(0.80, 0.36)], stroke);
            painter.circle_filled(p(0.36, 0.36), knob, color);
            painter.line_segment([p(0.20, 0.64), p(0.80, 0.64)], stroke);
            painter.circle_filled(p(0.64, 0.64), knob, color);
        }
        Icon::User => {
            painter.circle_stroke(p(0.50, 0.32), rect.width() * 0.15, stroke);
            painter.add(egui::Shape::line(
                vec![p(0.22, 0.78), p(0.34, 0.58), p(0.66, 0.58), p(0.78, 0.78)],
                stroke,
            ));
        }
    }
}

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
            lerp_color(SURFACE, BORDER_SUBTLE, 0.6)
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

fn paint_button(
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
        lerp_color(ACCENT, Color32::WHITE, 0.10),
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
        lerp_color(SURFACE, BORDER_HOVER, 0.35),
        Some(BORDER_HOVER),
        TEXT_PRIMARY,
    )
}

/// Section title using the section font size and semi-bold weight.
pub fn section_header(ui: &mut egui::Ui, title: &str) {
    let font = FontId::new(FONT_SECTION, semi_family(ui.ctx()));
    ui.label(egui::RichText::new(title).font(font).color(TEXT_PRIMARY));
}

/// Paints the app top bar and returns (clicked nav index, clicked action icon).
pub fn top_bar(
    ui: &mut egui::Ui,
    nav_items: &[&str],
    active: usize,
    compact: bool,
) -> (Option<usize>, Option<Icon>) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, TOP_BAR_HEIGHT), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return (None, None);
    }
    let painter = ui.painter().clone();

    painter.rect_filled(rect, Rounding::ZERO, BG);
    let divider_y = rect.bottom() - 0.5;
    painter.line_segment(
        [
            Pos2::new(rect.left() + 0.5, divider_y),
            Pos2::new(rect.right() - 0.5, divider_y),
        ],
        Stroke::new(1.0_f32, BORDER_SUBTLE),
    );

    let pad = if compact { 12.0 } else { 20.0 };
    let logo_size = 28.0;
    let logo_gap = if compact { 12.0 } else { 20.0 };
    let center_y = rect.center().y;

    // Logo: gold rounded square with dark Play triangle.
    let logo_rect = Rect::from_min_size(
        Pos2::new(rect.left() + pad, center_y - logo_size * 0.5),
        Vec2::splat(logo_size),
    );
    painter.rect_filled(logo_rect, Rounding::same(8.0), ACCENT);
    draw_icon(
        &painter,
        Rect::from_center_size(logo_rect.center(), Vec2::splat(16.0)),
        Icon::Play,
        ACCENT_TEXT,
    );

    // Right-side icon buttons measured to reserve space before nav layout.
    let btn_gap = if compact { 6.0 } else { 8.0 };
    let right_total = ICON_BTN_SIZE * 3.0 + btn_gap * 2.0;
    let right_rect = Rect::from_min_size(
        Pos2::new(rect.right() - pad - right_total, rect.top()),
        Vec2::new(right_total, rect.height()),
    );
    let limit_x = right_rect.left() - 8.0;

    let nav_font = FontId::proportional(FONT_BODY);
    let nav_pad = if compact { 10.0 } else { 14.0 };
    let nav_gap = if compact { 4.0 } else { 8.0 };
    let pill_h = 32.0;

    // Measure every natural pill width (independent of colour) before deciding on the wordmark.
    let natural_widths: Vec<f32> = nav_items
        .iter()
        .map(|item| {
            let galley = one_line(&painter, item, nav_font.clone(), TEXT_MUTED, f32::INFINITY);
            galley.size().x + nav_pad * 2.0
        })
        .collect();
    let gaps_total = if nav_items.is_empty() {
        0.0
    } else {
        nav_gap * (nav_items.len() - 1) as f32
    };
    let natural_total: f32 = natural_widths.iter().sum::<f32>() + gaps_total;

    let logo_end_x = logo_rect.right() + logo_gap;
    let word_font = FontId::new(FONT_SECTION, bold_family(ui.ctx()));
    let word_galley = if compact {
        None
    } else {
        Some(painter.layout_no_wrap("StreamFast".to_owned(), word_font, TEXT_PRIMARY))
    };

    let mut show_wordmark = false;
    let mut nav_start = logo_end_x;
    if let Some(galley) = &word_galley {
        let with_word_start = logo_end_x + galley.size().x + logo_gap;
        if with_word_start + natural_total <= limit_x {
            show_wordmark = true;
            nav_start = with_word_start;
        }
    }
    if show_wordmark {
        if let Some(galley) = word_galley {
            painter.galley(
                Pos2::new(logo_end_x, center_y - galley.size().y * 0.5),
                galley,
                TEXT_PRIMARY,
            );
        }
    }

    let available = (limit_x - nav_start).max(0.0);
    let sum_pills: f32 = natural_widths.iter().sum();
    let scale = if natural_total > available && sum_pills > 0.0 {
        ((available - gaps_total) / sum_pills).clamp(0.0, 1.0)
    } else {
        1.0
    };

    // Nav pills, scaled together if the natural widths do not fit before the right-hand icons.
    let mut clicked_nav = None;
    let mut x = nav_start;
    for (idx, item) in nav_items.iter().enumerate() {
        let pill_w = natural_widths[idx] * scale;
        let pill_rect = Rect::from_min_size(
            Pos2::new(x, center_y - pill_h * 0.5),
            Vec2::new(pill_w, pill_h),
        );
        let interact_rect = Rect::from_center_size(
            pill_rect.center(),
            Vec2::new(pill_w.max(MIN_HIT), pill_h.max(MIN_HIT)),
        );
        let response = ui.interact(
            interact_rect,
            ui.id().with(("top_bar_nav", idx)),
            Sense::click(),
        );
        let is_active = idx == active;
        let is_hovered = ui.is_enabled() && response.hovered();
        let text_color = if is_active {
            ACCENT
        } else if is_hovered {
            TEXT_PRIMARY
        } else {
            TEXT_MUTED
        };
        let radius = pill_h * 0.5;
        let rounding = Rounding::same(radius);
        if is_active {
            painter.rect_filled(pill_rect, rounding, NAV_ACTIVE_BG);
            paint_inset_stroke(&painter, pill_rect, radius, 1.0, NAV_ACTIVE_BORDER);
        }
        let label_max_w = (pill_w - nav_pad * 2.0).max(0.0);
        let galley = one_line(&painter, item, nav_font.clone(), text_color, label_max_w);
        painter.galley(
            Pos2::new(
                pill_rect.center().x - galley.size().x * 0.5,
                center_y - galley.size().y * 0.5,
            ),
            galley,
            text_color,
        );
        if is_hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            clicked_nav = Some(idx);
        }
        if ui.is_enabled() && response.has_focus() {
            paint_focus(&painter, pill_rect, radius);
        }
        x += pill_w + nav_gap;
    }

    // Right-side action buttons, laid out right-to-left so visual order is Search, Settings, User.
    let clicked_icon = ui
        .scope_builder(
            egui::UiBuilder::new()
                .max_rect(right_rect)
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = btn_gap;
                let mut clicked = None;
                for (icon, tooltip) in [
                    (Icon::User, "Profilo"),
                    (Icon::Settings, "Impostazioni"),
                    (Icon::Search, "Cerca"),
                ] {
                    let r = icon_button(ui, icon, ICON_BTN_SIZE, RADIUS_ICON, tooltip);
                    if r.clicked() {
                        clicked = Some(icon);
                    }
                }
                clicked
            },
        )
        .inner;

    (clicked_nav, clicked_icon)
}

enum Art<'a> {
    Gradient(Color32, Color32),
    Texture(&'a egui::TextureHandle, f32),
}

fn poster_card_impl(ui: &mut egui::Ui, size: Vec2, art: Art<'_>) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = ui.is_enabled() && response.hovered();
        let rounding = RADIUS_CARD;
        let painter = ui.painter();
        let mut is_texture = false;
        match art {
            Art::Gradient(top, bottom) => {
                // Opaque two-colour placeholder: top fill, then a transparent->bottom fade over it.
                painter.rect_filled(rect, Rounding::same(rounding), top);
                paint_rounded_fade(painter, rect, rounding, bottom);
                if hovered {
                    // Dark bottom fade to signal clickability.
                    paint_rounded_fade(painter, rect, rounding, SCRIM_MID);
                }
            }
            Art::Texture(tex, align_y) => {
                is_texture = true;
                let uv = cover_uv(tex.size_vec2(), rect.size(), align_y);
                let uv = if hovered {
                    // Zoom the image inside the card without deforming or overflowing its rounded bounds.
                    let center = uv.center();
                    let half = uv.size() * (0.5 / 1.035);
                    Rect::from_min_max(center - half, center + half)
                } else {
                    uv
                };
                painter.add(egui::epaint::RectShape {
                    rect,
                    rounding: Rounding::same(rounding),
                    fill: Color32::WHITE,
                    stroke: Stroke::NONE,
                    blur_width: 0.0,
                    fill_texture_id: tex.id(),
                    uv,
                });
                paint_rounded_fade(painter, rect, rounding, SCRIM_MID);
            }
        }
        if hovered {
            paint_inset_stroke(painter, rect, rounding, 1.5, ACCENT);
        } else if is_texture {
            paint_inset_stroke(painter, rect, rounding, 1.0, BORDER_SUBTLE);
        }
        if ui.is_enabled() && response.has_focus() {
            paint_focus(painter, rect, rounding);
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn continue_card_impl(
    ui: &mut egui::Ui,
    width: f32,
    art: Art<'_>,
    title: &str,
    subtitle: &str,
    progress: f32,
) -> Response {
    let img_h = width * 9.0 / 16.0;
    let title_font = FontId::new(FONT_CARD_TITLE, semi_family(ui.ctx()));
    let sub_font = FontId::proportional(FONT_META);
    let (title_h, sub_h) = ui.fonts(|f| (f.row_height(&title_font), f.row_height(&sub_font)));
    let total_h = img_h + CARD_TEXT_GAP + title_h + CARD_LINE_GAP + sub_h;

    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, total_h), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = ui.is_enabled() && response.hovered();
        let img_rect = Rect::from_min_size(rect.min, Vec2::new(width, img_h));
        let rounding = RADIUS_CARD;
        let painter = ui.painter();
        match art {
            Art::Gradient(top, bottom) => {
                // Opaque two-colour placeholder: top fill, then a transparent->bottom fade over it.
                painter.rect_filled(img_rect, Rounding::same(rounding), top);
                paint_rounded_fade(painter, img_rect, rounding, bottom);
            }
            Art::Texture(tex, align_y) => {
                paint_texture_cover(painter, img_rect, tex, rounding, align_y);
            }
        }
        paint_progress(painter, img_rect, rounding, progress);
        // Border over the image (slightly brighter on hover).
        let border_color = if hovered { BORDER_HOVER } else { BORDER_SUBTLE };
        paint_inset_stroke(painter, img_rect, rounding, 1.0, border_color);
        // Title + subtitle lines below the image, elided to the card width.
        let title_galley = one_line(painter, title, title_font, TEXT_PRIMARY, width);
        let title_pos = Pos2::new(rect.left(), img_rect.bottom() + CARD_TEXT_GAP);
        painter.galley(title_pos, title_galley, TEXT_PRIMARY);
        let sub_galley = one_line(painter, subtitle, sub_font, TEXT_MUTED, width);
        let sub_pos = Pos2::new(rect.left(), title_pos.y + title_h + CARD_LINE_GAP);
        painter.galley(sub_pos, sub_galley, TEXT_MUTED);
        if ui.is_enabled() && response.has_focus() {
            paint_focus(painter, img_rect, rounding);
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 2:3 poster card with rounded vertical gradient and hover affordance.
pub fn poster_card(
    ui: &mut egui::Ui,
    size: Vec2,
    top: Color32,
    bottom: Color32,
    _label: &str,
) -> Response {
    poster_card_impl(ui, size, Art::Gradient(top, bottom))
}

/// 16:9 continue-watching card: gradient art, progress bar, title and subtitle.
pub fn continue_card(
    ui: &mut egui::Ui,
    width: f32,
    top: Color32,
    bottom: Color32,
    title: &str,
    subtitle: &str,
    progress: f32,
) -> Response {
    continue_card_impl(ui, width, Art::Gradient(top, bottom), title, subtitle, progress)
}

/// 16:9 continue-watching card backed by a real texture: cover art, progress bar, title and subtitle.
pub fn continue_card_texture(
    ui: &mut egui::Ui,
    width: f32,
    tex: &egui::TextureHandle,
    align_y: f32,
    title: &str,
    subtitle: &str,
    progress: f32,
) -> Response {
    continue_card_impl(
        ui,
        width,
        Art::Texture(tex, align_y),
        title,
        subtitle,
        progress,
    )
}

/// 2:3 poster card backed by a real texture: hover zoom, accent border and subtle bottom fade.
pub fn poster_card_texture(
    ui: &mut egui::Ui,
    size: Vec2,
    tex: &egui::TextureHandle,
) -> Response {
    poster_card_impl(ui, size, Art::Texture(tex, 0.5))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Id, LayerId, Order, RawInput};

    fn run_frame<R>(f: impl FnOnce(&egui::Context) -> R) -> (R, egui::FullOutput) {
        let ctx = egui::Context::default();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(1280.0, 720.0),
            )),
            ..Default::default()
        };
        let mut f = Some(f);
        let mut result = None;
        let output = ctx.run(input, |ctx| {
            if let Some(f) = f.take() {
                result = Some(f(ctx));
            }
        });
        (result.unwrap(), output)
    }

    fn collect_shapes(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match shape {
            egui::Shape::Vec(v) => {
                for s in v {
                    collect_shapes(s, out);
                }
            }
            other => out.push(other.clone()),
        }
    }

    fn shapes_of(output: &egui::FullOutput) -> Vec<egui::Shape> {
        let mut out = Vec::new();
        for clipped in &output.shapes {
            collect_shapes(&clipped.shape, &mut out);
        }
        out
    }

    fn text_shapes(shapes: &[egui::Shape]) -> Vec<String> {
        shapes
            .iter()
            .filter_map(|s| match s {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    fn default_screen() -> Rect {
        Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0))
    }

    fn run_ui_at<R>(
        ctx: &egui::Context,
        screen: Rect,
        events: Vec<egui::Event>,
        mut f: impl FnMut(&mut egui::Ui) -> R,
    ) -> (R, egui::FullOutput) {
        let input = RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        let mut result = None;
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::none())
                .show(ctx, |ui| {
                    result = Some(f(ui));
                });
        });
        (result.unwrap(), output)
    }

    fn run_ui<R>(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        f: impl FnMut(&mut egui::Ui) -> R,
    ) -> (R, egui::FullOutput) {
        run_ui_at(ctx, default_screen(), events, f)
    }

    fn clipped_shapes_of(output: &egui::FullOutput) -> Vec<(Rect, egui::Shape)> {
        fn push(clip: Rect, shape: &egui::Shape, out: &mut Vec<(Rect, egui::Shape)>) {
            match shape {
                egui::Shape::Vec(v) => {
                    for s in v {
                        push(clip, s, out);
                    }
                }
                other => out.push((clip, other.clone())),
            }
        }
        let mut out = Vec::new();
        for clipped in &output.shapes {
            push(clipped.clip_rect, &clipped.shape, &mut out);
        }
        out
    }

    fn press_event(pos: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn key_event(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn click_at<R>(
        ctx: &egui::Context,
        pos: Pos2,
        mut f: impl FnMut(&mut egui::Ui) -> R,
    ) -> R {
        let _ = run_ui(ctx, vec![], &mut f);
        let _ = run_ui(ctx, vec![egui::Event::PointerMoved(pos)], &mut f);
        let _ = run_ui(ctx, vec![press_event(pos, true)], &mut f);
        let (result, _) = run_ui(ctx, vec![press_event(pos, false)], &mut f);
        result
    }

    fn has_focus_ring(shapes: &[(Rect, egui::Shape)]) -> bool {
        let outer = shapes.iter().any(|(_, s)| {
            matches!(s, egui::Shape::Rect(r)
                if r.stroke.width == FOCUS_WIDTH && r.stroke.color == TEXT_PRIMARY)
        });
        let inner = shapes.iter().any(|(_, s)| {
            matches!(s, egui::Shape::Rect(r)
                if r.stroke.width == 1.0 && r.stroke.color == BG)
        });
        outer && inner
    }

    fn text_shape<'a>(
        shapes: &'a [(Rect, egui::Shape)],
        text: &str,
    ) -> Option<&'a egui::epaint::TextShape> {
        shapes.iter().find_map(|(_, s)| match s {
            egui::Shape::Text(t) if t.galley.text() == text => Some(t),
            _ => None,
        })
    }

    fn family_of(shapes: &[(Rect, egui::Shape)], text: &str) -> egui::FontFamily {
        let t = text_shape(shapes, text).unwrap_or_else(|| panic!("missing text {text:?}"));
        t.galley.job.sections[0].format.font_id.family.clone()
    }

    #[test]
    fn all_icons_draw_shapes_without_panic() {
        let icons = [
            Icon::Play,
            Icon::Close,
            Icon::ChevronLeft,
            Icon::ChevronRight,
            Icon::Info,
            Icon::Search,
            Icon::Settings,
            Icon::User,
        ];
        for icon in icons {
            let (_, output) = run_frame(|ctx| {
                let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("icons")));
                draw_icon(
                    &painter,
                    Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::splat(32.0)),
                    icon,
                    TEXT_PRIMARY,
                );
            });
            let shapes = shapes_of(&output);
            assert!(
                !shapes.is_empty(),
                "expected painted shapes for {icon:?}"
            );
            let has_mesh_or_geometry = shapes.iter().any(|s| {
                matches!(
                    s,
                    egui::Shape::Circle(_)
                        | egui::Shape::LineSegment { .. }
                        | egui::Shape::Path(_)
                        | egui::Shape::Mesh(_)
                        | egui::Shape::Rect(_)
                )
            });
            assert!(has_mesh_or_geometry, "no geometry painted for {icon:?}");
        }
    }

    #[test]
    fn buttons_and_section_header_render() {
        let (_, output) = run_frame(|ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                section_header(ui, "Sezione");
                let r1 = primary_button(ui, "Riproduci", Some(Icon::Play));
                assert!(r1.rect.height() == 42.0);
                let r2 = secondary_button(ui, "Dettagli", Some(Icon::Info));
                assert!(r2.rect.height() == 42.0);
                let r3 = icon_button(ui, Icon::Search, 36.0, RADIUS_ICON, "Cerca");
                assert_eq!(r3.rect.size(), Vec2::splat(36.0));
            });
        });
        let shapes = shapes_of(&output);
        let texts = text_shapes(&shapes);
        assert!(texts.iter().any(|t| t == "Sezione"));
        assert!(texts.iter().any(|t| t == "Riproduci"));
        assert!(texts.iter().any(|t| t == "Dettagli"));
        let rects = shapes
            .iter()
            .filter(|s| matches!(s, egui::Shape::Rect(_)))
            .count();
        assert!(rects >= 3, "expected button backgrounds painted");
    }

    #[test]
    fn top_bar_renders_logo_nav_and_actions() {
        let ((nav, icon), output) = run_frame(|ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                top_bar(ui, &["Home", "Film", "Serie"], 1, false)
            })
            .inner
        });
        assert_eq!(nav, None);
        assert_eq!(icon, None);

        let shapes = shapes_of(&output);
        let texts = text_shapes(&shapes);
        assert!(texts.iter().any(|t| t == "StreamFast"), "logo text missing");
        assert!(texts.iter().any(|t| t == "Home"));
        assert!(texts.iter().any(|t| t == "Film"));
        assert!(texts.iter().any(|t| t == "Serie"));
        // Active pill + buttons/logo backgrounds.
        let rects = shapes
            .iter()
            .filter(|s| matches!(s, egui::Shape::Rect(_)))
            .count();
        assert!(rects >= 5);

        // compact mode hides the wordmark and still renders
        let (_, output_compact) = run_frame(|ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                top_bar(ui, &["Home", "Film"], 0, true)
            })
        });
        let compact_texts = text_shapes(&shapes_of(&output_compact));
        assert!(!compact_texts.iter().any(|t| t == "StreamFast"));
        assert!(compact_texts.iter().any(|t| t == "Home"));
    }

    #[test]
    fn poster_card_renders_gradient_mesh_without_text() {
        let (_, output) = run_frame(|ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let r = poster_card(
                    ui,
                    Vec2::new(160.0, 240.0),
                    Color32::from_rgb(40, 60, 120),
                    Color32::from_rgb(10, 10, 20),
                    "Film",
                );
                assert_eq!(r.rect.size(), Vec2::new(160.0, 240.0));
            });
        });
        let shapes = shapes_of(&output);
        let textured = shapes
            .iter()
            .filter(|s| {
                matches!(s, egui::Shape::Rect(r)
                    if r.fill_texture_id != egui::TextureId::default())
            })
            .count();
        assert!(textured >= 1, "poster card should paint a textured gradient rect");
        // No title/year under the poster card.
        assert!(!text_shapes(&shapes).iter().any(|t| t == "Film"));
    }

    #[test]
    fn continue_card_renders_progress_title_and_subtitle() {
        let (_, output) = run_frame(|ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let r = continue_card(
                    ui,
                    280.0,
                    Color32::from_rgb(90, 40, 110),
                    Color32::from_rgb(15, 15, 30),
                    "Episodio 1",
                    "S1 E1 · 42 min",
                    0.45,
                );
                let expected_img_h = 280.0 * 9.0 / 16.0;
                assert!(r.rect.height() > expected_img_h);
            });
        });
        let shapes = shapes_of(&output);
        let texts = text_shapes(&shapes);
        assert!(texts.iter().any(|t| t == "Episodio 1"));
        assert!(texts.iter().any(|t| t == "S1 E1 · 42 min"));
        let textured = shapes
            .iter()
            .filter(|s| {
                matches!(s, egui::Shape::Rect(r)
                    if r.fill_texture_id != egui::TextureId::default())
            })
            .count();
        assert!(textured >= 1, "continue card image should be a textured gradient rect");
        // BAR_TRACK + ACCENT fill.
        let bar_rects = shapes
            .iter()
            .filter(|s| match s {
                egui::Shape::Rect(r) => {
                    r.fill == BAR_TRACK || r.fill == ACCENT
                }
                _ => false,
            })
            .count();
        assert!(bar_rects >= 2, "expected progress track and fill");
    }

    #[test]
    fn gradient_helpers_paint_horizontal_and_vertical_meshes() {
        let (_, output) = run_frame(|ctx| {
            let painter = ctx.layer_painter(LayerId::new(Order::Background, Id::new("grad")));
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 50.0));
            paint_vertical_gradient(&painter, rect, ACCENT, BG);
            paint_horizontal_gradient(&painter, rect, SURFACE, BG);
        });
        let shapes = shapes_of(&output);
        let meshes = shapes
            .iter()
            .filter_map(|s| match s {
                egui::Shape::Mesh(m) => Some(m),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(meshes.len(), 2);
        assert_eq!(meshes[0].vertices.len(), 4);
        assert_eq!(meshes[0].indices.len(), 6);
        // Vertical: top row has top color, bottom row has bottom color.
        assert_eq!(meshes[0].vertices[0].pos.y, 0.0);
        assert_eq!(meshes[0].vertices[0].color, ACCENT);
        assert_eq!(meshes[0].vertices[3].color, BG);
        // Horizontal: left vertices get left color, right get right color.
        assert_eq!(meshes[1].vertices[0].color, SURFACE);
        assert_eq!(meshes[1].vertices[1].color, BG);
    }

    #[test]
    fn cover_uv_crops_wide_tall_and_zero_sizes() {
        let wide = cover_uv(Vec2::new(200.0, 100.0), Vec2::new(100.0, 100.0), 0.5);
        assert_eq!(
            wide,
            Rect::from_min_max(Pos2::new(0.25, 0.0), Pos2::new(0.75, 1.0))
        );

        let tall_mid = cover_uv(Vec2::new(100.0, 200.0), Vec2::new(100.0, 100.0), 0.5);
        assert_eq!(
            tall_mid,
            Rect::from_min_max(Pos2::new(0.0, 0.25), Pos2::new(1.0, 0.75))
        );

        let tall_top = cover_uv(Vec2::new(100.0, 200.0), Vec2::new(100.0, 100.0), 0.2);
        assert_eq!(
            tall_top,
            Rect::from_min_max(Pos2::new(0.0, 0.1), Pos2::new(1.0, 0.6))
        );

        let zero = cover_uv(Vec2::ZERO, Vec2::new(100.0, 100.0), 0.5);
        assert_eq!(zero, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)));
    }

    fn progress_entries(progress: f32) -> (Rect, Vec<(Rect, egui::Shape)>) {
        let ctx = egui::Context::default();
        let img_rect = Rect::from_min_size(Pos2::new(40.0, 60.0), Vec2::new(200.0, 112.5));
        let (_, out) = run_ui(&ctx, vec![], |ui| {
            let painter = ui.painter().clone();
            paint_progress(&painter, img_rect, RADIUS_CARD, progress);
        });
        (img_rect, clipped_shapes_of(&out))
    }

    fn bars(
        shapes: &[(Rect, egui::Shape)],
        color: Color32,
    ) -> Vec<(Rect, egui::epaint::RectShape)> {
        shapes
            .iter()
            .filter_map(|(clip, shape)| match shape {
                egui::Shape::Rect(r) if r.fill == color => Some((*clip, *r)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn test_progress_bar_inside_rounded_corner() {
        let (img_rect, shapes) = progress_entries(0.5);
        let track = bars(&shapes, BAR_TRACK);
        assert_eq!(track.len(), 1);
        let (tclip, tshape) = &track[0];
        assert_eq!(tshape.rect, img_rect);
        assert_eq!(tshape.rounding, Rounding::same(RADIUS_CARD));
        assert!((tclip.min.y - (img_rect.bottom() - PROGRESS_HEIGHT)).abs() < 1e-3);
        assert!((tclip.max.y - img_rect.bottom()).abs() < 1e-3);
        assert!((tclip.min.x - img_rect.left()).abs() < 1e-3);
        assert!((tclip.max.x - img_rect.right()).abs() < 1e-3);

        let fill = bars(&shapes, ACCENT);
        assert_eq!(fill.len(), 1);
        let (fclip, fshape) = &fill[0];
        assert_eq!(fshape.rect, img_rect);
        assert_eq!(fshape.rounding, Rounding::same(RADIUS_CARD));
        assert!((fclip.width() - img_rect.width() * 0.5).abs() < 1e-3);
        assert!((fclip.min.y - tclip.min.y).abs() < 1e-3);
        assert!((fclip.max.y - img_rect.bottom()).abs() < 1e-3);

        let (img_rect1, shapes1) = progress_entries(1.0);
        let fill1 = bars(&shapes1, ACCENT);
        assert_eq!(fill1.len(), 1);
        assert!((fill1[0].0.width() - img_rect1.width()).abs() < 1e-3);

        for p in [0.0_f32, f32::NAN] {
            let (_, shapes0) = progress_entries(p);
            assert!(bars(&shapes0, ACCENT).is_empty(), "no fill at progress {p}");
            assert_eq!(bars(&shapes0, BAR_TRACK).len(), 1);
        }

        let (_, shapes_tiny) = progress_entries(0.001);
        let fill_tiny = bars(&shapes_tiny, ACCENT);
        assert_eq!(fill_tiny.len(), 1);
        assert!(fill_tiny[0].0.width() >= RADIUS_CARD + 2.0 - 1e-3);
    }

    #[test]
    fn test_long_text_elides_with_ellipsis_in_cards_and_buttons() {
        let long_title = "Episodio con un titolo davvero lunghissimo che non entra";
        let long_sub = "Stagione 1 Episodio 2 · 42 minuti rimanenti da vedere";
        let ctx = egui::Context::default();
        let (card_rect, out) = run_ui(&ctx, vec![], |ui| {
            continue_card(
                ui,
                180.0,
                Color32::from_rgb(90, 40, 110),
                Color32::from_rgb(15, 15, 30),
                long_title,
                long_sub,
                0.45,
            )
            .rect
        });
        let shapes = clipped_shapes_of(&out);
        for text in [long_title, long_sub] {
            let t = text_shape(&shapes, text).unwrap_or_else(|| panic!("missing {text:?}"));
            assert!(t.galley.elided, "{text:?} should be elided");
            assert!(t.pos.x + t.galley.size().x <= card_rect.right() + 1e-3);
            assert!(t.visual_bounding_rect().right() <= card_rect.right() + 1e-3);
        }

        let ctx_short = egui::Context::default();
        let (_, out_short) = run_ui(&ctx_short, vec![], |ui| {
            continue_card(
                ui,
                180.0,
                Color32::from_rgb(90, 40, 110),
                Color32::from_rgb(15, 15, 30),
                "Ep",
                "S1",
                0.45,
            );
        });
        let short_shapes = clipped_shapes_of(&out_short);
        assert!(!text_shape(&short_shapes, "Ep").unwrap().galley.elided);

        let label = "Riproduci questo lunghissimo titolo";
        let ctx_btn = egui::Context::default();
        let (button_rect, out_btn) = run_ui(&ctx_btn, vec![], |ui| {
            ui.allocate_ui(Vec2::new(120.0, 100.0), |ui| {
                primary_button(ui, label, None).rect
            })
            .inner
        });
        assert!(button_rect.width() <= 120.0 + 1e-3);
        let btn_shapes = clipped_shapes_of(&out_btn);
        let bt =
            text_shape(&btn_shapes, label).unwrap_or_else(|| panic!("missing button label"));
        assert!(bt.galley.elided);
        assert!(bt.pos.x + bt.galley.size().x <= button_rect.right() + 1e-3);
        assert!(bt.visual_bounding_rect().right() <= button_rect.right() + 1e-3);
    }

    fn assert_shapes_inside(output: &egui::FullOutput, rect: Rect, what: &str) {
        let allowed = rect.expand(0.01);
        for (clip, shape) in clipped_shapes_of(output) {
            let vb = shape.visual_bounding_rect();
            if !vb.is_positive() {
                continue;
            }
            let clipped = vb.intersect(clip);
            if !clipped.is_positive() {
                continue;
            }
            assert!(
                clipped.min.x >= allowed.min.x
                    && clipped.max.x <= allowed.max.x
                    && clipped.min.y >= allowed.min.y
                    && clipped.max.y <= allowed.max.y,
                "{what}: shape {shape:?} bounds {clipped:?} escape {rect:?}"
            );
        }
    }

    #[derive(Clone, Copy, Debug)]
    enum CheckedComponent {
        PrimaryButton,
        SecondaryButton,
        IconButton,
        PosterGradient,
        PosterTexture,
        ContinueGradient,
        ContinueTexture,
    }

    #[test]
    fn test_components_paint_inside_their_rect_when_hovered_and_focused() {
        let kinds = [
            CheckedComponent::PrimaryButton,
            CheckedComponent::SecondaryButton,
            CheckedComponent::IconButton,
            CheckedComponent::PosterGradient,
            CheckedComponent::PosterTexture,
            CheckedComponent::ContinueGradient,
            CheckedComponent::ContinueTexture,
        ];
        for kind in kinds {
            let ctx = egui::Context::default();
            ctx.style_mut(|s| s.interaction.tooltip_delay = 1000.0);
            let tex = ctx.load_texture(
                "test_art",
                egui::ColorImage::new([4, 4], Color32::from_rgb(10, 20, 30)),
                egui::TextureOptions::LINEAR,
            );
            let mut render = |ui: &mut egui::Ui| -> Response {
                match kind {
                    CheckedComponent::PrimaryButton => {
                        primary_button(ui, "Riproduci", Some(Icon::Play))
                    }
                    CheckedComponent::SecondaryButton => {
                        secondary_button(ui, "Dettagli", Some(Icon::Info))
                    }
                    CheckedComponent::IconButton => {
                        icon_button(ui, Icon::Search, 36.0, RADIUS_ICON, "Cerca")
                    }
                    CheckedComponent::PosterGradient => poster_card(
                        ui,
                        Vec2::new(160.0, 240.0),
                        Color32::from_rgb(40, 60, 120),
                        Color32::from_rgb(10, 10, 20),
                        "Film",
                    ),
                    CheckedComponent::PosterTexture => {
                        poster_card_texture(ui, Vec2::new(160.0, 240.0), &tex)
                    }
                    CheckedComponent::ContinueGradient => continue_card(
                        ui,
                        240.0,
                        Color32::from_rgb(90, 40, 110),
                        Color32::from_rgb(15, 15, 30),
                        "Episodio",
                        "S1 E1",
                        0.45,
                    ),
                    CheckedComponent::ContinueTexture => continue_card_texture(
                        ui,
                        240.0,
                        &tex,
                        0.5,
                        "Episodio",
                        "S1 E1",
                        0.45,
                    ),
                }
            };
            let (r0, _) = run_ui(&ctx, vec![], &mut render);
            let center = r0.rect.center();
            let (r_hover, out_hover) =
                run_ui(&ctx, vec![egui::Event::PointerMoved(center)], &mut render);
            assert!(r_hover.hovered(), "{kind:?} not hovered");
            assert_shapes_inside(&out_hover, r_hover.rect, &format!("{kind:?} hover"));

            r_hover.request_focus();
            let (r_focus, out_focus) = run_ui(&ctx, vec![egui::Event::PointerGone], &mut render);
            assert!(r_focus.has_focus(), "{kind:?} not focused");
            assert!(
                has_focus_ring(&clipped_shapes_of(&out_focus)),
                "{kind:?} no focus ring"
            );
            assert_shapes_inside(&out_focus, r_focus.rect, &format!("{kind:?} focus"));
        }
    }

    fn assert_focus_and_enter(
        mut render: impl FnMut(&mut egui::Ui) -> Response,
        name: &str,
    ) {
        let ctx = egui::Context::default();
        let (r0, out0) = run_ui(&ctx, vec![], &mut render);
        assert!(
            !has_focus_ring(&clipped_shapes_of(&out0)),
            "{name}: ring before focus"
        );
        r0.request_focus();
        let (r1, out1) = run_ui(&ctx, vec![], &mut render);
        assert!(r1.has_focus(), "{name}: no focus");
        assert!(
            has_focus_ring(&clipped_shapes_of(&out1)),
            "{name}: ring missing"
        );
        let (r2, _) = run_ui(&ctx, vec![key_event(egui::Key::Enter)], &mut render);
        assert!(r2.clicked(), "{name}: Enter should click");
    }

    #[test]
    fn test_focus_ring_and_enter_click() {
        assert_focus_and_enter(|ui| primary_button(ui, "Play", None), "primary");
        assert_focus_and_enter(|ui| secondary_button(ui, "Info", None), "secondary");
        assert_focus_and_enter(
            |ui| icon_button(ui, Icon::Search, 36.0, RADIUS_ICON, "Cerca"),
            "icon",
        );
        assert_focus_and_enter(
            |ui| {
                poster_card(
                    ui,
                    Vec2::new(160.0, 240.0),
                    Color32::from_rgb(40, 60, 120),
                    Color32::from_rgb(10, 10, 20),
                    "Film",
                )
            },
            "poster",
        );
        assert_focus_and_enter(
            |ui| {
                continue_card(
                    ui,
                    240.0,
                    Color32::from_rgb(90, 40, 110),
                    Color32::from_rgb(15, 15, 30),
                    "Episodio",
                    "S1 E1",
                    0.45,
                )
            },
            "continue",
        );

        // A nav item reached with Tab.
        let ctx = egui::Context::default();
        let names = ["Home", "Film", "Serie"];
        let mut nav_ids = Vec::new();
        let (_, out0) = run_ui(&ctx, vec![], |ui| {
            let base = ui.id();
            nav_ids = (0..names.len())
                .map(|i| base.with(("top_bar_nav", i)))
                .collect();
            top_bar(ui, &names, 0, false)
        });
        assert!(!has_focus_ring(&clipped_shapes_of(&out0)));
        let (_, out_tab) = run_ui(&ctx, vec![key_event(egui::Key::Tab)], |ui| {
            top_bar(ui, &names, 0, false)
        });
        let focused_nav = nav_ids
            .iter()
            .position(|id| ctx.memory(|m| m.has_focus(*id)))
            .expect("Tab should focus a nav item");
        assert!(has_focus_ring(&clipped_shapes_of(&out_tab)));
        let (clicked, _) = run_ui(&ctx, vec![key_event(egui::Key::Enter)], |ui| {
            top_bar(ui, &names, 0, false)
        });
        assert_eq!(clicked.0, Some(focused_nav));
    }

    fn button_fill(output: &egui::FullOutput) -> Color32 {
        clipped_shapes_of(output)
            .into_iter()
            .find_map(|(_, shape)| match shape {
                egui::Shape::Rect(r)
                    if r.rounding == Rounding::same(RADIUS_BTN)
                        && r.fill != Color32::TRANSPARENT
                        && r.stroke.width == 0.0 =>
                {
                    Some(r.fill)
                }
                _ => None,
            })
            .expect("button background rect")
    }

    #[test]
    fn test_disabled_ignores_clicks_and_hover() {
        let ctx_dis = egui::Context::default();
        let mut render_disabled = |ui: &mut egui::Ui| -> Response {
            let mut resp = None;
            ui.add_enabled_ui(false, |ui| {
                resp = Some(primary_button(ui, "Riproduci", Some(Icon::Play)));
            });
            resp.unwrap()
        };
        let (d0, out_d_idle) = run_ui(&ctx_dis, vec![], &mut render_disabled);
        let disabled_idle_fill = button_fill(&out_d_idle);
        let center = d0.rect.center();
        let (d_hover, out_d_hover) =
            run_ui(&ctx_dis, vec![egui::Event::PointerMoved(center)], &mut render_disabled);
        assert!(!d_hover.hovered(), "disabled button must not hover");
        let disabled_hover_fill = button_fill(&out_d_hover);
        assert_eq!(disabled_hover_fill, disabled_idle_fill);
        assert_ne!(
            out_d_hover.platform_output.cursor_icon,
            egui::CursorIcon::PointingHand
        );
        let _ = run_ui(&ctx_dis, vec![press_event(center, true)], &mut render_disabled);
        let (d_release, _) =
            run_ui(&ctx_dis, vec![press_event(center, false)], &mut render_disabled);
        assert!(!d_release.clicked(), "disabled button must not click");

        let ctx_en = egui::Context::default();
        let mut render_enabled =
            |ui: &mut egui::Ui| -> Response { primary_button(ui, "Riproduci", Some(Icon::Play)) };
        let (e0, _) = run_ui(&ctx_en, vec![], &mut render_enabled);
        let center_en = e0.rect.center();
        let (e_hover, out_e_hover) =
            run_ui(&ctx_en, vec![egui::Event::PointerMoved(center_en)], &mut render_enabled);
        assert!(e_hover.hovered());
        let enabled_hover_fill = button_fill(&out_e_hover);
        assert_eq!(enabled_hover_fill, lerp_color(ACCENT, Color32::WHITE, 0.10));
        assert_ne!(disabled_hover_fill, enabled_hover_fill);
    }

    #[test]
    fn test_min_hit_areas() {
        for size in [20.0_f32, 34.0] {
            let ctx = egui::Context::default();
            let mut render =
                |ui: &mut egui::Ui| -> Response { icon_button(ui, Icon::Search, size, RADIUS_ICON, "Cerca") };
            let (r, _) = run_ui(&ctx, vec![], &mut render);
            assert!(
                r.rect.width() >= MIN_HIT - 1e-3 && r.rect.height() >= MIN_HIT - 1e-3,
                "icon_button size {size}: rect {:?}",
                r.rect
            );
            let click_pos = r.rect.center() + Vec2::new(17.0, 0.0);
            let clicked = click_at(&ctx, click_pos, |ui| {
                icon_button(ui, Icon::Search, size, RADIUS_ICON, "Cerca").clicked()
            });
            assert!(clicked, "icon_button size {size}: click 17 px from centre missed");
        }

        let ctx = egui::Context::default();
        let names = ["Home", "Film", "Serie"];
        let mut nav_id = egui::Id::NULL;
        let (_, _) = run_ui(&ctx, vec![], |ui| {
            nav_id = ui.id().with(("top_bar_nav", 1));
            top_bar(ui, &names, 0, false)
        });
        let nav_rect = ctx.read_response(nav_id).expect("nav response").rect;
        assert!(nav_rect.width() >= MIN_HIT - 1e-3 && nav_rect.height() >= MIN_HIT - 1e-3);
        let click_pos = nav_rect.center() + Vec2::new(0.0, -17.0);
        let (clicked_nav, _) = click_at(&ctx, click_pos, |ui| top_bar(ui, &names, 0, false));
        assert_eq!(clicked_nav, Some(1));
    }

    #[test]
    fn test_top_bar_keeps_every_item_and_stays_before_icons() {
        let names = [
            "Continua a guardare",
            "Novità della settimana",
            "Film in evidenza",
            "Serie TV consigliate",
            "Classici del cinema",
            "Documentari scelti",
        ];
        for width in [1240.0_f32, 900.0, 420.0] {
            let ctx = egui::Context::default();
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 720.0));
            let compact = width <= BREAKPOINT_COMPACT;
            let (_, out) = run_ui_at(&ctx, screen, vec![], |ui| {
                top_bar(ui, &names, 1, compact)
            });
            let shapes = clipped_shapes_of(&out);
            for name in names {
                assert!(
                    text_shape(&shapes, name).is_some(),
                    "width {width}: nav item {name:?} not painted"
                );
            }
            let icons_left = shapes
                .iter()
                .filter_map(|(_, s)| match s {
                    egui::Shape::Rect(r)
                        if r.rect.width() >= ICON_BTN_SIZE - 0.01
                            && r.rect.height() >= ICON_BTN_SIZE - 0.01
                            && r.rect.min.x > width * 0.5 =>
                    {
                        Some(r.rect.left())
                    }
                    _ => None,
                })
                .fold(f32::INFINITY, f32::min);
            assert!(
                icons_left.is_finite(),
                "width {width}: right-hand icons missing"
            );
            for (_, shape) in &shapes {
                let vb = shape.visual_bounding_rect();
                if !vb.is_positive() {
                    continue;
                }
                if vb.width() >= width - 0.01 && vb.left() <= 0.01 {
                    continue;
                }
                if vb.left() >= icons_left - 0.01 {
                    continue;
                }
                assert!(
                    vb.right() <= icons_left + 0.01,
                    "width {width}: shape {shape:?} crosses first right icon at {icons_left}"
                );
            }
        }
    }

    #[test]
    fn test_card_out_of_view_paints_nothing_and_reserves_height() {
        let ctx = egui::Context::default();
        let mut card_rect = Rect::NOTHING;
        let mut poster_rect = Rect::NOTHING;
        let (_, out) = run_ui(&ctx, vec![], |ui| {
            egui::ScrollArea::vertical()
                .max_height(120.0)
                .show(ui, |ui| {
                    ui.add_space(400.0);
                    let r = continue_card(
                        ui,
                        220.0,
                        Color32::from_rgb(90, 40, 110),
                        Color32::from_rgb(15, 15, 30),
                        "Hidden title",
                        "Hidden subtitle",
                        0.5,
                    );
                    card_rect = r.rect;
                    let p = poster_card(
                        ui,
                        Vec2::new(120.0, 180.0),
                        Color32::from_rgb(40, 60, 120),
                        Color32::from_rgb(10, 10, 20),
                        "Hidden poster",
                    );
                    poster_rect = p.rect;
                });
        });
        assert!(card_rect.top() > 120.0, "card should be below the visible part");
        let title_font = FontId::new(FONT_CARD_TITLE, egui::FontFamily::Proportional);
        let sub_font = FontId::proportional(FONT_META);
        let (title_h, sub_h) = ctx.fonts(|f| (f.row_height(&title_font), f.row_height(&sub_font)));
        let expected_h = 220.0 * 9.0 / 16.0 + CARD_TEXT_GAP + title_h + CARD_LINE_GAP + sub_h;
        assert!((card_rect.height() - expected_h).abs() < 1e-3);
        assert_eq!(poster_rect.height(), 180.0);
        let shapes = clipped_shapes_of(&out);
        assert!(text_shape(&shapes, "Hidden title").is_none());
        assert!(text_shape(&shapes, "Hidden subtitle").is_none());
        for (_, shape) in &shapes {
            let vb = shape.visual_bounding_rect();
            if !vb.is_positive() {
                continue;
            }
            assert!(
                !vb.intersects(card_rect) && !vb.intersects(poster_rect),
                "off-screen card painted shape {shape:?} at {vb:?}"
            );
        }
    }

    fn ramp_sets(output: &egui::FullOutput) -> Vec<egui::TextureId> {
        output
            .textures_delta
            .set
            .iter()
            .filter_map(|(id, delta)| match &delta.image {
                egui::ImageData::Color(img) if img.size == [1, 256] => Some(*id),
                _ => None,
            })
            .collect()
    }

    fn textured_rect_ids(output: &egui::FullOutput) -> Vec<egui::TextureId> {
        clipped_shapes_of(output)
            .into_iter()
            .filter_map(|(_, s)| match s {
                egui::Shape::Rect(r) if r.fill_texture_id != egui::TextureId::default() => {
                    Some(r.fill_texture_id)
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn test_ramp_texture_created_once_per_context() {
        let ctx = egui::Context::default();
        let (_, out1) = run_ui(&ctx, vec![], |ui| {
            poster_card(ui, Vec2::new(80.0, 120.0), ACCENT, BG, "A");
            poster_card(ui, Vec2::new(80.0, 120.0), SURFACE, BG, "B");
        });
        let created1 = ramp_sets(&out1);
        assert_eq!(created1.len(), 1, "one ramp texture on first frame");
        let ids1 = textured_rect_ids(&out1);
        assert!(!ids1.is_empty());
        assert!(ids1.iter().all(|id| *id == created1[0]));

        let (_, out2) = run_ui(&ctx, vec![], |ui| {
            continue_card(ui, 160.0, ACCENT, BG, "T", "S", 0.3);
            continue_card(ui, 160.0, SURFACE, BG, "T2", "S2", 0.6);
        });
        assert!(ramp_sets(&out2).is_empty(), "second frame must not recreate ramp");
        let ids2 = textured_rect_ids(&out2);
        assert!(!ids2.is_empty());
        assert!(ids2.iter().all(|id| *id == created1[0]));
    }

    #[test]
    fn test_font_weights_after_load_fonts() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let _ = run_ui(&ctx, vec![], |_ui| {});
        let (_, out) = run_ui(&ctx, vec![], |ui| {
            section_header(ui, "Sezione");
            let _ = primary_button(ui, "Play", None);
            let _ = continue_card(
                ui,
                240.0,
                Color32::from_rgb(90, 40, 110),
                Color32::from_rgb(15, 15, 30),
                "Titolo",
                "Sottotitolo",
                0.5,
            );
            let _ = top_bar(ui, &["Home"], 0, false);
        });
        let shapes = clipped_shapes_of(&out);
        let semi = egui::FontFamily::Name("inter_semi".into());
        let bold = egui::FontFamily::Name("inter_bold".into());
        assert_eq!(family_of(&shapes, "Sezione"), semi);
        assert_eq!(family_of(&shapes, "Play"), semi);
        assert_eq!(family_of(&shapes, "Titolo"), semi);
        assert_eq!(family_of(&shapes, "StreamFast"), bold);
        assert_eq!(
            family_of(&shapes, "Sottotitolo"),
            egui::FontFamily::Proportional
        );
        assert_eq!(family_of(&shapes, "Home"), egui::FontFamily::Proportional);
    }
}
