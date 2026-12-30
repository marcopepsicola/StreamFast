//! Reusable custom-painted widgets built on egui primitives only (no icon font, no extra deps).

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Pos2, Rect, Response, Rounding, Sense, Stroke,
    Vec2,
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

/// Rounded vertical gradient built as a triangle fan so corners stay anti-aliased/rounded.
fn paint_rounded_vertical_gradient(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    top: Color32,
    bottom: Color32,
) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let r = radius
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5)
        .max(0.0);
    let color_at = |y: f32| {
        let t = (y - rect.top()) / rect.height();
        lerp_color(top, bottom, t)
    };

    let mut perimeter: Vec<Pos2> = Vec::new();
    let steps = 5;
    // Top edge
    perimeter.push(Pos2::new(rect.left() + r, rect.top()));
    perimeter.push(Pos2::new(rect.right() - r, rect.top()));
    // NE corner (-90 -> 0 deg)
    let ne = Pos2::new(rect.right() - r, rect.top() + r);
    for i in 1..=steps {
        let a = (-90.0 + 90.0 * i as f32 / steps as f32).to_radians();
        perimeter.push(Pos2::new(ne.x + r * a.cos(), ne.y + r * a.sin()));
    }
    // Right edge implicit via SE start
    let se = Pos2::new(rect.right() - r, rect.bottom() - r);
    for i in 0..=steps {
        let a = (90.0 * i as f32 / steps as f32).to_radians();
        perimeter.push(Pos2::new(se.x + r * a.cos(), se.y + r * a.sin()));
    }
    // Bottom edge
    perimeter.push(Pos2::new(rect.left() + r, rect.bottom()));
    // SW corner (90 -> 180 deg)
    let sw = Pos2::new(rect.left() + r, rect.bottom() - r);
    for i in 1..=steps {
        let a = (90.0 + 90.0 * i as f32 / steps as f32).to_radians();
        perimeter.push(Pos2::new(sw.x + r * a.cos(), sw.y + r * a.sin()));
    }
    // NW corner (180 -> 270 deg)
    let nw = Pos2::new(rect.left() + r, rect.top() + r);
    for i in 0..=steps {
        let a = (180.0 + 90.0 * i as f32 / steps as f32).to_radians();
        perimeter.push(Pos2::new(nw.x + r * a.cos(), nw.y + r * a.sin()));
    }

    let mut mesh = egui::Mesh::default();
    let white_uv = egui::epaint::WHITE_UV;
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.center(),
        uv: white_uv,
        color: color_at(rect.center().y),
    });
    for p in &perimeter {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: *p,
            uv: white_uv,
            color: color_at(p.y),
        });
    }
    let n = perimeter.len();
    for i in 0..n {
        let a = 1 + i;
        let b = 1 + (i + 1) % n;
        mesh.add_triangle(0, a as u32, b as u32);
    }
    painter.add(egui::Shape::mesh(mesh));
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
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hovered = response.hovered();
    let bg = if hovered {
        lerp_color(SURFACE, BORDER_SUBTLE, 0.6)
    } else {
        SURFACE
    };
    let border = if hovered { BORDER_HOVER } else { BORDER_SUBTLE };
    let fg = if hovered { TEXT_PRIMARY } else { TEXT_MUTED };

    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(rounding), bg);
    painter.rect_stroke(rect, Rounding::same(rounding), Stroke::new(1.0_f32, border));
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(size * 0.5));
    draw_icon(painter, icon_rect, icon, fg);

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
    let font = FontId::proportional(FONT_BUTTON);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), fg);
    let icon_size = 18.0;
    let icon_gap = 8.0;
    let icon_extra = if icon.is_some() { icon_size + icon_gap } else { 0.0 };
    let pad_x = 22.0;
    let height = 42.0;
    let width = (galley.size().x + icon_extra + pad_x * 2.0).max(84.0);

    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hovered = response.hovered();
    let fill = if hovered { bg_hover } else { bg };

    let painter = ui.painter();
    let rounding = Rounding::same(RADIUS_BTN);
    painter.rect_filled(rect, rounding, fill);
    if let Some(border_color) = border {
        let b = if hovered {
            BORDER_HOVER
        } else {
            border_color
        };
        painter.rect_stroke(rect, rounding, Stroke::new(1.0_f32, b));
    }

    let content_w = galley.size().x + icon_extra;
    let start_x = rect.center().x - content_w * 0.5;
    if let Some(ic) = icon {
        let icon_rect = Rect::from_center_size(
            Pos2::new(start_x + icon_size * 0.5, rect.center().y),
            Vec2::splat(icon_size),
        );
        draw_icon(painter, icon_rect, ic, fg);
    }
    let text_x = start_x + icon_extra;
    painter.text(
        Pos2::new(text_x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );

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

/// Section title using the section font size and strong weight.
pub fn section_header(ui: &mut egui::Ui, title: &str) {
    ui.label(
        egui::RichText::new(title)
            .size(FONT_SECTION)
            .strong()
            .color(TEXT_PRIMARY),
    );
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
    let painter = ui.painter().clone();

    painter.rect_filled(rect, Rounding::ZERO, BG);
    painter.line_segment(
        [rect.left_bottom(), rect.right_bottom()],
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

    let mut x = logo_rect.right() + logo_gap;
    if !compact {
        let word_font = FontId::proportional(FONT_SECTION);
        let word_galley = painter.layout_no_wrap("StreamFast".to_owned(), word_font.clone(), TEXT_PRIMARY);
        let word_w = word_galley.size().x;
        painter.text(
            Pos2::new(x, center_y),
            Align2::LEFT_CENTER,
            "StreamFast",
            word_font,
            TEXT_PRIMARY,
        );
        x += word_w + logo_gap;
    }

    // Right-side icon buttons measured to reserve space before nav layout.
    let btn_gap = if compact { 6.0 } else { 8.0 };
    let right_total = ICON_BTN_SIZE * 3.0 + btn_gap * 2.0;
    let right_rect = Rect::from_min_size(
        Pos2::new(rect.right() - pad - right_total, rect.top()),
        Vec2::new(right_total, rect.height()),
    );

    // Nav pills.
    let mut clicked_nav = None;
    let nav_font = FontId::proportional(FONT_BODY);
    let nav_pad = if compact { 10.0 } else { 14.0 };
    let nav_gap = if compact { 4.0 } else { 8.0 };
    let pill_h = 32.0;
    let limit_x = right_rect.left() - 8.0;
    for (idx, item) in nav_items.iter().enumerate() {
        let is_active = idx == active;
        let text_color = if is_active { ACCENT } else { TEXT_MUTED };
        let galley = painter.layout_no_wrap((*item).to_owned(), nav_font.clone(), text_color);
        let pill_w = galley.size().x + nav_pad * 2.0;
        if x + pill_w > limit_x {
            break;
        }
        let pill_rect = Rect::from_min_size(
            Pos2::new(x, center_y - pill_h * 0.5),
            Vec2::new(pill_w, pill_h),
        );
        let rounding = Rounding::same(pill_h * 0.5);
        if is_active {
            painter.rect_filled(pill_rect, rounding, NAV_ACTIVE_BG);
            painter.rect_stroke(
                pill_rect,
                rounding,
                Stroke::new(1.0_f32, NAV_ACTIVE_BORDER),
            );
        }
        painter.text(
            Pos2::new(pill_rect.center().x, center_y),
            Align2::CENTER_CENTER,
            *item,
            nav_font.clone(),
            text_color,
        );
        let response = ui.interact(
            pill_rect,
            ui.id().with(("top_bar_nav", idx)),
            Sense::click(),
        );
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            clicked_nav = Some(idx);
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

/// 2:3 poster card with rounded vertical gradient and hover affordance.
pub fn poster_card(
    ui: &mut egui::Ui,
    size: Vec2,
    top: Color32,
    bottom: Color32,
    _label: &str,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    let paint_rect = if hovered { rect.expand(1.5) } else { rect };
    let rounding = RADIUS_CARD;

    let painter = ui.painter();
    paint_rounded_vertical_gradient(painter, paint_rect, rounding, top, bottom);

    if hovered {
        // Dark bottom fade to signal clickability.
        paint_rounded_vertical_gradient(
            painter,
            paint_rect,
            rounding,
            Color32::TRANSPARENT,
            SCRIM_MID,
        );
        let border_rect = paint_rect.shrink(0.75);
        painter.rect_stroke(
            border_rect,
            Rounding::same(rounding),
            Stroke::new(1.5_f32, ACCENT),
        );
    }

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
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
    let img_h = width * 9.0 / 16.0;
    let title_font = FontId::proportional(FONT_CARD_TITLE);
    let sub_font = FontId::proportional(FONT_META);
    let pad = 0.0_f32;
    let title_galley =
        ui.painter()
            .layout_no_wrap(title.to_owned(), title_font.clone(), TEXT_PRIMARY);
    let sub_galley = ui
        .painter()
        .layout_no_wrap(subtitle.to_owned(), sub_font.clone(), TEXT_MUTED);
    let title_h = title_galley.size().y;
    let sub_h = sub_galley.size().y;
    let gap_after_img = 6.0;
    let gap_between = 2.0;
    let total_h = img_h + gap_after_img + title_h + gap_between + sub_h + 2.0;

    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, total_h), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();

    let img_rect = Rect::from_min_size(rect.min, Vec2::new(width, img_h));
    let rounding = RADIUS_CARD;
    paint_rounded_vertical_gradient(painter, img_rect, rounding, top, bottom);

    // Progress bar pinned to the bottom of the image.
    let p = progress.clamp(0.0, 1.0);
    let bar_h = PROGRESS_HEIGHT;
    let bar_rect = Rect::from_min_size(
        Pos2::new(img_rect.left(), img_rect.bottom() - bar_h),
        Vec2::new(img_rect.width(), bar_h),
    );
    let clipped = painter.with_clip_rect(img_rect);
    clipped.rect_filled(bar_rect, Rounding::ZERO, BAR_TRACK);
    if p > 0.0 {
        let fill_rect = Rect::from_min_size(
            bar_rect.min,
            Vec2::new(bar_rect.width() * p, bar_h),
        );
        clipped.rect_filled(fill_rect, Rounding::ZERO, ACCENT);
    }

    // Border over the image (slightly brighter on hover).
    let border_color = if hovered { BORDER_HOVER } else { BORDER_SUBTLE };
    painter.rect_stroke(
        img_rect.shrink(0.5),
        Rounding::same(rounding),
        Stroke::new(1.0_f32, border_color),
    );

    // Title + subtitle lines below the image, clipped to the card width.
    let text_clip = painter.with_clip_rect(Rect::from_min_max(
        Pos2::new(rect.left(), rect.top()),
        Pos2::new(rect.right(), rect.bottom()),
    ));
    let title_pos = Pos2::new(rect.left() + pad, img_rect.bottom() + gap_after_img);
    text_clip.text(
        title_pos,
        Align2::LEFT_TOP,
        title,
        title_font,
        TEXT_PRIMARY,
    );
    let sub_pos = Pos2::new(
        rect.left() + pad,
        title_pos.y + title_h + gap_between,
    );
    text_clip.text(sub_pos, Align2::LEFT_TOP, subtitle, sub_font, TEXT_MUTED);

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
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
    let img_h = width * 9.0 / 16.0;
    let title_font = FontId::proportional(FONT_CARD_TITLE);
    let sub_font = FontId::proportional(FONT_META);
    let title_galley = ui
        .painter()
        .layout_no_wrap(title.to_owned(), title_font.clone(), TEXT_PRIMARY);
    let sub_galley = ui
        .painter()
        .layout_no_wrap(subtitle.to_owned(), sub_font.clone(), TEXT_MUTED);
    let title_h = title_galley.size().y;
    let sub_h = sub_galley.size().y;
    let gap_after_img = 6.0;
    let gap_between = 2.0;
    let total_h = img_h + gap_after_img + title_h + gap_between + sub_h + 2.0;

    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(width, total_h), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();

    let img_rect = Rect::from_min_size(rect.min, Vec2::new(width, img_h));
    let rounding = RADIUS_CARD;
    paint_texture_cover(painter, img_rect, tex, rounding, align_y);

    // Progress bar pinned to the bottom of the image.
    let p = progress.clamp(0.0, 1.0);
    let bar_h = PROGRESS_HEIGHT;
    let bar_rect = Rect::from_min_size(
        Pos2::new(img_rect.left(), img_rect.bottom() - bar_h),
        Vec2::new(img_rect.width(), bar_h),
    );
    let clipped = painter.with_clip_rect(img_rect);
    clipped.rect_filled(bar_rect, Rounding::ZERO, BAR_TRACK);
    if p > 0.0 {
        let fill_rect = Rect::from_min_size(
            bar_rect.min,
            Vec2::new(bar_rect.width() * p, bar_h),
        );
        clipped.rect_filled(fill_rect, Rounding::ZERO, ACCENT);
    }

    // Border over the image (slightly brighter on hover).
    let border_color = if hovered { BORDER_HOVER } else { BORDER_SUBTLE };
    painter.rect_stroke(
        img_rect.shrink(0.5),
        Rounding::same(rounding),
        Stroke::new(1.0_f32, border_color),
    );

    // Title + subtitle lines below the image, clipped to the card width.
    let text_clip = painter.with_clip_rect(Rect::from_min_max(
        Pos2::new(rect.left(), rect.top()),
        Pos2::new(rect.right(), rect.bottom()),
    ));
    let title_pos = Pos2::new(rect.left(), img_rect.bottom() + gap_after_img);
    text_clip.text(
        title_pos,
        Align2::LEFT_TOP,
        title,
        title_font,
        TEXT_PRIMARY,
    );
    let sub_pos = Pos2::new(rect.left(), title_pos.y + title_h + gap_between);
    text_clip.text(sub_pos, Align2::LEFT_TOP, subtitle, sub_font, TEXT_MUTED);

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 2:3 poster card backed by a real texture: hover zoom, accent border and subtle bottom fade.
pub fn poster_card_texture(
    ui: &mut egui::Ui,
    size: Vec2,
    tex: &egui::TextureHandle,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = response.hovered();
    let rounding = RADIUS_CARD;

    let uv = cover_uv(tex.size_vec2(), rect.size(), 0.5);
    let uv = if hovered {
        // Zoom the image inside the card without deforming or overflowing its rounded bounds.
        let center = uv.center();
        let half = uv.size() * (0.5 / 1.035);
        Rect::from_min_max(center - half, center + half)
    } else {
        uv
    };

    let painter = ui.painter();
    painter.add(egui::epaint::RectShape {
        rect,
        rounding: Rounding::same(rounding),
        fill: Color32::WHITE,
        stroke: Stroke::NONE,
        blur_width: 0.0,
        fill_texture_id: tex.id(),
        uv,
    });
    paint_rounded_vertical_gradient(
        painter,
        rect,
        rounding,
        Color32::TRANSPARENT,
        SCRIM_MID,
    );
    if hovered {
        painter.rect_stroke(
            rect.shrink(0.75),
            Rounding::same(rounding),
            Stroke::new(1.5_f32, ACCENT),
        );
    } else {
        painter.rect_stroke(
            rect.shrink(0.5),
            Rounding::same(rounding),
            Stroke::new(1.0_f32, BORDER_SUBTLE),
        );
    }

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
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
        let meshes = shapes
            .iter()
            .filter(|s| matches!(s, egui::Shape::Mesh(_)))
            .count();
        assert!(meshes >= 1, "poster card should paint a gradient mesh");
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
        let meshes = shapes
            .iter()
            .filter(|s| matches!(s, egui::Shape::Mesh(_)))
            .count();
        assert!(meshes >= 1, "continue card image should be a gradient mesh");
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
}
