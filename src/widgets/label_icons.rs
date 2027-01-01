use eframe::egui::{self, Color32, Pos2, Rect, Rounding, Stroke};

use crate::theme::{
    BADGE_AUDIO, BADGE_BLUE, BADGE_GOLD, BADGE_GREEN, BADGE_GREY, BADGE_LIGHT,
    LABEL_ICON_DARK, LABEL_ORANGE, LABEL_PINK, LABEL_PURPLE, LABEL_YELLOW, SQUARE,
};

/// Grid the label icons are drawn on: coordinates and lengths are in 16 x 16 units.
const GRID: f32 = 16.0;
const RADIUS_LABEL_BODY: f32 = 1.6;
const RADIUS_LABEL_SMALL: f32 = 0.8;
const RADIUS_LABEL_BASE: f32 = 0.6;
const RADIUS_LABEL_CLAPPER: f32 = 1.2;
const RADIUS_LABEL_FILM: f32 = 1.0;

/// The drawn icon of a poster label, one per label rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelIcon {
    Sparkle,
    Calendar,
    Screen,
    Trophy,
    Medal,
    Flame,
    Clapper,
    Person,
    FilmStrip,
}

impl LabelIcon {
    pub const ALL: [LabelIcon; 9] = [
        LabelIcon::Sparkle,
        LabelIcon::Calendar,
        LabelIcon::Screen,
        LabelIcon::Trophy,
        LabelIcon::Medal,
        LabelIcon::Flame,
        LabelIcon::Clapper,
        LabelIcon::Person,
        LabelIcon::FilmStrip,
    ];
}

/// Draws one label icon inside `rect`; the shapes are laid out on a 16 x 16 grid.
pub(super) fn draw_label_icon(painter: &egui::Painter, rect: Rect, icon: LabelIcon) {
    let s = rect.width() / GRID;
    let p = |x: f32, y: f32| Pos2::new(rect.min.x + x * s, rect.min.y + y * s);
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(p(x0, y0), p(x1, y1));
    let fill_poly = |points: &[(f32, f32)], color: Color32| {
        let points = points.iter().map(|&(x, y)| p(x, y)).collect();
        painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
    };

    match icon {
        LabelIcon::Sparkle => {
            // Big four-point star centred on (6.8, 8.8).
            fill_poly(
                &[(6.8, 1.8), (8.9, 8.8), (6.8, 15.8), (4.7, 8.8)],
                BADGE_GREEN,
            );
            fill_poly(
                &[(0.0, 8.8), (6.8, 6.7), (13.6, 8.8), (6.8, 10.9)],
                BADGE_GREEN,
            );
            // Small star centred on (13, 3.2).
            fill_poly(
                &[(13.0, 0.2), (13.9, 3.2), (13.0, 6.2), (12.1, 3.2)],
                BADGE_GREEN,
            );
            fill_poly(
                &[(10.0, 3.2), (13.0, 2.3), (16.0, 3.2), (13.0, 4.1)],
                BADGE_GREEN,
            );
        }
        LabelIcon::Calendar => {
            painter.rect_filled(
                r(1.5, 2.8, 14.5, 14.8),
                Rounding::same(RADIUS_LABEL_BODY * s),
                BADGE_LIGHT,
            );
            // style-ok: calendar header rounds only its top corners
            let header_rounding = Rounding {
                nw: RADIUS_LABEL_BODY * s,
                ne: RADIUS_LABEL_BODY * s,
                sw: SQUARE,
                se: SQUARE,
            };
            // style-ok: calendar header uses the top-only rounding computed above
            painter.rect_filled(r(1.5, 2.8, 14.5, 6.6), header_rounding, BADGE_BLUE);
            painter.rect_filled(
                r(4.2, 1.0, 5.8, 4.6),
                Rounding::same(RADIUS_LABEL_SMALL * s),
                BADGE_LIGHT,
            );
            painter.rect_filled(
                r(10.2, 1.0, 11.8, 4.6),
                Rounding::same(RADIUS_LABEL_SMALL * s),
                BADGE_LIGHT,
            );
            painter.rect_filled(r(7.1, 8.0, 8.9, 13.4), Rounding::same(SQUARE), BADGE_BLUE);
            painter.rect_filled(r(5.3, 9.8, 10.7, 11.6), Rounding::same(SQUARE), BADGE_BLUE);
        }
        LabelIcon::Screen => {
            painter.rect_filled(
                r(1.0, 2.4, 15.0, 11.6),
                Rounding::same(RADIUS_LABEL_BODY * s),
                LABEL_PURPLE,
            );
            fill_poly(
                &[(6.2, 4.3), (6.2, 9.7), (11.0, 7.0)],
                LABEL_ICON_DARK,
            );
            painter.rect_filled(
                r(4.8, 12.8, 11.2, 14.4),
                Rounding::same(RADIUS_LABEL_SMALL * s),
                LABEL_PURPLE,
            );
        }
        LabelIcon::Trophy => {
            let stroke = Stroke::new(1.3 * s, BADGE_GOLD);
            painter.circle_stroke(p(3.9, 4.8), 2.3 * s, stroke);
            painter.circle_stroke(p(12.1, 4.8), 2.3 * s, stroke);
            fill_poly(
                &[
                    (3.8, 1.6),
                    (12.2, 1.6),
                    (11.7, 6.2),
                    (9.7, 9.0),
                    (6.3, 9.0),
                    (4.3, 6.2),
                ],
                BADGE_GOLD,
            );
            painter.rect_filled(r(7.1, 8.6, 8.9, 12.0), Rounding::same(SQUARE), BADGE_GOLD);
            painter.rect_filled(
                r(4.6, 11.8, 11.4, 14.4),
                Rounding::same(RADIUS_LABEL_BASE * s),
                BADGE_GOLD,
            );
        }
        LabelIcon::Medal => {
            fill_poly(
                &[(3.0, 1.0), (6.2, 1.0), (9.0, 7.0), (6.2, 7.6)],
                BADGE_BLUE,
            );
            fill_poly(
                &[(13.0, 1.0), (9.8, 1.0), (7.0, 7.0), (9.8, 7.6)],
                BADGE_BLUE,
            );
            painter.circle_filled(p(8.0, 10.4), 4.6 * s, BADGE_LIGHT);
            painter.circle_filled(p(8.0, 10.4), 2.5 * s, BADGE_GREY);
        }
        LabelIcon::Flame => {
            teardrop(painter, p(5.0, 10.0), 2.6 * s, p(3.4, 4.2), LABEL_ORANGE);
            teardrop(painter, p(8.4, 10.0), 4.9 * s, p(9.2, 0.6), LABEL_ORANGE);
            teardrop(painter, p(8.4, 11.8), 2.6 * s, p(8.8, 6.2), LABEL_YELLOW);
        }
        LabelIcon::Clapper => {
            painter.rect_filled(
                r(1.6, 7.0, 14.4, 14.8),
                Rounding::same(RADIUS_LABEL_CLAPPER * s),
                BADGE_AUDIO,
            );
            let a = (1.2_f32, 3.9_f32);
            let b = (13.6_f32, 1.1_f32);
            let c = (14.3_f32, 3.8_f32);
            let d = (1.9_f32, 6.6_f32);
            fill_poly(&[a, b, c, d], BADGE_LIGHT);
            for t in [0.28_f32, 0.64_f32] {
                let along = |from: (f32, f32), to: (f32, f32), u: f32| {
                    (from.0 + (to.0 - from.0) * u, from.1 + (to.1 - from.1) * u)
                };
                fill_poly(
                    &[
                        along(a, b, t),
                        along(a, b, t + 0.17),
                        along(d, c, t + 0.05),
                        along(d, c, t - 0.12),
                    ],
                    LABEL_ICON_DARK,
                );
            }
        }
        LabelIcon::Person => {
            painter.circle_filled(p(8.0, 4.9), 3.5 * s, BADGE_LIGHT);
            const STEPS: usize = 32;
            let mut shoulders = Vec::with_capacity(STEPS + 1);
            for i in 0..=STEPS {
                let angle = std::f32::consts::PI * i as f32 / STEPS as f32;
                shoulders.push(p(
                    8.0 - 6.4 * angle.cos(),
                    15.0 - 5.6 * angle.sin(),
                ));
            }
            painter.add(egui::Shape::convex_polygon(
                shoulders,
                BADGE_BLUE,
                Stroke::NONE,
            ));
        }
        LabelIcon::FilmStrip => {
            painter.rect_filled(
                r(3.0, 1.0, 13.0, 15.0),
                Rounding::same(RADIUS_LABEL_FILM * s),
                LABEL_PINK,
            );
            for top in [2.2, 5.5, 8.9, 12.2] {
                painter.rect_filled(
                    r(4.0, top, 5.5, top + 1.6),
                    Rounding::same(SQUARE),
                    LABEL_ICON_DARK,
                );
                painter.rect_filled(
                    r(10.5, top, 12.0, top + 1.6),
                    Rounding::same(SQUARE),
                    LABEL_ICON_DARK,
                );
            }
            painter.rect_filled(r(6.4, 2.6, 9.6, 7.3), Rounding::same(SQUARE), LABEL_ICON_DARK);
            painter.rect_filled(
                r(6.4, 8.7, 9.6, 13.4),
                Rounding::same(SQUARE),
                LABEL_ICON_DARK,
            );
        }
    }
}

/// A teardrop: a filled circle plus the convex triangle from its tip to the two tangent points.
fn teardrop(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    tip: Pos2,
    color: Color32,
) {
    painter.circle_filled(center, radius, color);
    let dx = tip.x - center.x;
    let dy = tip.y - center.y;
    let distance = (dx * dx + dy * dy).sqrt();
    if distance <= radius {
        return;
    }
    let along = radius * radius / distance;
    let half = radius * (distance * distance - radius * radius).sqrt() / distance;
    let ux = dx / distance;
    let uy = dy / distance;
    let base = Pos2::new(center.x + ux * along, center.y + uy * along);
    let t1 = Pos2::new(base.x - uy * half, base.y + ux * half);
    let t2 = Pos2::new(base.x + uy * half, base.y - ux * half);
    painter.add(egui::Shape::convex_polygon(
        vec![tip, t1, t2],
        color,
        Stroke::NONE,
    ));
}
