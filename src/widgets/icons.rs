use eframe::egui::{self, Color32, Pos2, Rect, Stroke};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Volume,
    VolumeMuted,
    Fullscreen,
    Back,
    Close,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    Info,
    /// Circle with an exclamation mark, the sign of [`Icon::Info`] upside down.
    Alert,
    Search,
    Settings,
    User,
}

/// Draws one of the geometric vector icons inside `rect`.
pub fn draw_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let p = |x: f32, y: f32| Pos2::new(rect.left() + rect.width() * x, rect.top() + rect.height() * y);
    let stroke_width = (rect.width() * 0.07).clamp(1.4, 2.2);
    let stroke = Stroke::new(stroke_width, color);

    match icon {
        Icon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![p(0.36, 0.22), p(0.36, 0.78), p(0.80, 0.50)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            let rounding = egui::Rounding::ZERO;
            painter.rect_filled(
                Rect::from_min_max(p(0.25, 0.17), p(0.42, 0.83)),
                rounding,
                color,
            );
            painter.rect_filled(
                Rect::from_min_max(p(0.58, 0.17), p(0.75, 0.83)),
                rounding,
                color,
            );
        }
        Icon::Volume | Icon::VolumeMuted => {
            let rounding = egui::Rounding::ZERO;
            painter.rect_filled(
                Rect::from_min_max(p(0.21, 0.37), p(0.38, 0.63)),
                rounding,
                color,
            );
            painter.add(egui::Shape::convex_polygon(
                vec![p(0.38, 0.37), p(0.58, 0.21), p(0.58, 0.79), p(0.38, 0.63)],
                color,
                Stroke::NONE,
            ));
            if icon == Icon::VolumeMuted {
                painter.line_segment([p(0.67, 0.33), p(0.88, 0.67)], stroke);
                painter.line_segment([p(0.88, 0.33), p(0.67, 0.67)], stroke);
            } else {
                painter.line_segment([p(0.71, 0.37), p(0.75, 0.50)], stroke);
                painter.line_segment([p(0.75, 0.50), p(0.71, 0.63)], stroke);
                painter.line_segment([p(0.83, 0.29), p(0.90, 0.50)], stroke);
                painter.line_segment([p(0.90, 0.50), p(0.83, 0.71)], stroke);
            }
        }
        Icon::Fullscreen => {
            for (x0, y0, x1, y1) in [
                (0.21, 0.21, 0.38, 0.21),
                (0.21, 0.21, 0.21, 0.38),
                (0.79, 0.21, 0.62, 0.21),
                (0.79, 0.21, 0.79, 0.38),
                (0.21, 0.79, 0.38, 0.79),
                (0.21, 0.79, 0.21, 0.62),
                (0.79, 0.79, 0.62, 0.79),
                (0.79, 0.79, 0.79, 0.62),
            ] {
                painter.line_segment([p(x0, y0), p(x1, y1)], stroke);
            }
        }
        Icon::Back => {
            painter.line_segment([p(0.17, 0.50), p(0.83, 0.50)], stroke);
            painter.line_segment([p(0.17, 0.50), p(0.42, 0.25)], stroke);
            painter.line_segment([p(0.17, 0.50), p(0.42, 0.75)], stroke);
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
        Icon::ChevronDown => {
            painter.add(egui::Shape::line(
                vec![p(0.24, 0.38), p(0.50, 0.64), p(0.76, 0.38)],
                stroke,
            ));
        }
        Icon::ChevronUp => {
            painter.add(egui::Shape::line(
                vec![p(0.24, 0.62), p(0.50, 0.36), p(0.76, 0.62)],
                stroke,
            ));
        }
        Icon::Info => {
            let radius = rect.width() * 0.38;
            painter.circle_stroke(rect.center(), radius, stroke);
            painter.circle_filled(p(0.50, 0.32), rect.width() * 0.055, color);
            painter.line_segment([p(0.50, 0.45), p(0.50, 0.70)], stroke);
        }
        Icon::Alert => {
            let radius = rect.width() * 0.38;
            painter.circle_stroke(rect.center(), radius, stroke);
            painter.line_segment([p(0.50, 0.30), p(0.50, 0.55)], stroke);
            painter.circle_filled(p(0.50, 0.68), rect.width() * 0.055, color);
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
