use eframe::egui::{self, Color32, Pos2, Rect, Stroke};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play,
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
