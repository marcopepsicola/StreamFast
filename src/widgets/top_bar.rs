use eframe::egui::{self, Align, FontId, Layout, Pos2, Rect, Rounding, Sense, Stroke, Vec2};

use crate::theme::*;

use super::buttons::icon_button;
use super::icons::{draw_icon, Icon};
use super::paint::{one_line, paint_focus, paint_inset_stroke};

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
