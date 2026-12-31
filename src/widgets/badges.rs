//! Version badge widget: a single badge from a stream version's badge list.

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Response, Rounding, Sense, Stroke, Vec2};

use crate::theme::*;
use crate::version_badges::{BadgeKind, VersionBadge};

use super::paint::paint_inset_stroke;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BadgeIcon {
    Speaker,
    Captions,
}

/// What a badge looks like: optional line icon, colour, and optional box (fill, border).
struct Look {
    icon: Option<BadgeIcon>,
    color: Color32,
    boxed: Option<(Color32, Color32)>, // fill, border
}

fn look(badge: &VersionBadge) -> Look {
    let mut look = match badge.kind {
        BadgeKind::Language => Look {
            icon: Some(BadgeIcon::Speaker),
            color: BADGE_AUDIO,
            boxed: None,
        },
        BadgeKind::Subtitle => Look {
            icon: Some(BadgeIcon::Captions),
            color: BADGE_GOLD,
            boxed: None,
        },
        BadgeKind::MoreSubtitles => Look {
            icon: None,
            color: BADGE_GOLD,
            boxed: None,
        },
        BadgeKind::Channels => Look {
            icon: Some(BadgeIcon::Speaker),
            color: BADGE_LIGHT,
            boxed: None,
        },
        BadgeKind::Uhd
        | BadgeKind::Resolution
        | BadgeKind::Remux
        | BadgeKind::BluRay
        | BadgeKind::WebDl
        | BadgeKind::WebRip
        | BadgeKind::Hdtv
        | BadgeKind::Cam
        | BadgeKind::OtherSource
        | BadgeKind::Edition
        | BadgeKind::DolbyVision
        | BadgeKind::Hdr10Plus
        | BadgeKind::Hdr10
        | BadgeKind::Hdr
        | BadgeKind::Hlg
        | BadgeKind::Imax
        | BadgeKind::ThreeD
        | BadgeKind::Atmos
        | BadgeKind::TrueHd
        | BadgeKind::DtsX
        | BadgeKind::DtsHdMa
        | BadgeKind::Dts
        | BadgeKind::DolbyDigitalPlus
        | BadgeKind::DolbyDigital
        | BadgeKind::OtherAudio
        | BadgeKind::Codec
        | BadgeKind::Size
        | BadgeKind::Service
        | BadgeKind::Cache => Look {
            icon: None,
            color: BADGE_BOX_TEXT,
            boxed: Some((BADGE_BOX_FILL, BADGE_BOX_BORDER)),
        },
    };
    if badge.inferred {
        look.color = BADGE_INFERRED;
    }
    look
}

/// One text section in the badge colour, single line: natural width or truncated at `wrap`.
fn text_job(
    text: &str,
    font: FontId,
    color: Color32,
    wrap: egui::text::TextWrapping,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    job.wrap = wrap;
    job
}

/// Version badge: one `VersionBadge` drawn as an icon and its label, or as text in a plain
/// dark box. Height `BADGE_H`, width `ceil(pad + icon + gap + text + pad)` rounded up to whole
/// pixels. In a `horizontal_wrapped` a badge that does not fit goes whole to the next line;
/// only a badge wider than the whole line is cut with an ellipsis. Senses hover only.
pub fn version_badge(ui: &mut egui::Ui, badge: &VersionBadge) -> Response {
    let style = look(badge);
    let single = badge
        .label()
        .replace("\r\n", " ")
        .replace(['\r', '\n'], " ");
    let font = FontId::new(FONT_META, bold_family(ui.ctx()));
    let pad_x = if style.boxed.is_some() {
        BADGE_BOX_PAD_X
    } else {
        BADGE_PAD_X
    };
    let icon_w = if style.icon.is_some() {
        BADGE_ICON + BADGE_ICON_GAP
    } else {
        0.0
    };
    let natural = ui.fonts(|f| {
        f.layout_job(text_job(
            &single,
            font.clone(),
            style.color,
            egui::text::TextWrapping::no_max_width(),
        ))
    });
    let natural_w = (2.0 * pad_x + icon_w + natural.size().x).ceil();
    let line_w = ui.max_rect().width().max(0.0);
    let (width, galley) = if natural_w <= line_w {
        (natural_w, natural)
    } else {
        let text_w = (line_w - 2.0 * pad_x - icon_w).max(0.0);
        let galley = ui.fonts(|f| {
            f.layout_job(text_job(
                &single,
                font,
                style.color,
                egui::text::TextWrapping::truncate_at_width(text_w),
            ))
        });
        (line_w, galley)
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, BADGE_H), Sense::hover());
    let rect = ui.painter().round_rect_to_pixels(rect);
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if let Some((fill, border)) = style.boxed {
            painter.rect_filled(rect, Rounding::same(RADIUS_CONTROL), fill);
            paint_inset_stroke(painter, rect, RADIUS_CONTROL, 1.0, border);
        }
        let mut x = rect.left() + pad_x;
        if let Some(icon) = style.icon {
            let origin = painter.round_pos_to_pixels(Pos2::new(
                x,
                rect.center().y - BADGE_ICON * 0.5,
            ));
            paint_icon(painter, origin, icon, style.color);
            x += icon_w;
        }
        let pos = painter.round_pos_to_pixels(Pos2::new(
            x,
            rect.center().y - galley.size().y * 0.5,
        ));
        painter.galley(pos, galley, style.color);
    }
    response
}

/// Line icons on a 24x24 grid mapped onto the `BADGE_ICON` square, stroke `BADGE_ICON_STROKE`.
fn paint_icon(painter: &egui::Painter, origin: Pos2, icon: BadgeIcon, color: Color32) {
    let scale = BADGE_ICON / 24.0;
    let point = |x: f32, y: f32| Pos2::new(origin.x + x * scale, origin.y + y * scale);
    let stroke = Stroke::new(BADGE_ICON_STROKE, color);
    match icon {
        BadgeIcon::Speaker => {
            const BODY: [(f32, f32); 12] = [
                (11.0, 4.7),
                (9.8, 4.2),
                (6.4, 7.6),
                (5.4, 8.0),
                (3.0, 8.0),
                (2.0, 9.0),
                (2.0, 15.0),
                (3.0, 16.0),
                (5.4, 16.0),
                (6.4, 16.4),
                (9.8, 19.8),
                (11.0, 19.3),
            ];
            painter.add(egui::Shape::closed_line(
                BODY.iter().map(|&(x, y)| point(x, y)).collect(),
                stroke,
            ));
            for (cx, cy, r, from, to) in [
                (12.0_f32, 12.0_f32, 5.0_f32, -37.0_f32, 37.0_f32),
                (13.0_f32, 12.0_f32, 9.0_f32, -45.0_f32, 45.0_f32),
            ] {
                const STEPS: usize = 16;
                let mut points = Vec::with_capacity(STEPS + 1);
                for i in 0..=STEPS {
                    let angle = (from + (to - from) * i as f32 / STEPS as f32).to_radians();
                    points.push(point(cx + r * angle.cos(), cy + r * angle.sin()));
                }
                painter.add(egui::Shape::line(points, stroke));
            }
        }
        BadgeIcon::Captions => {
            let frame = Rect::from_min_max(point(3.0, 5.0), point(21.0, 19.0));
            // style-ok: icon corner radius is two grid units of the 24-unit icon grid
            painter.rect_stroke(frame, Rounding::same(2.0 * scale), stroke);
            for (x0, y0, x1, y1) in [
                (7.0, 15.0, 11.0, 15.0),
                (15.0, 15.0, 17.0, 15.0),
                (7.0, 11.0, 9.0, 11.0),
                (13.0, 11.0, 17.0, 11.0),
            ] {
                painter.line_segment([point(x0, y0), point(x1, y1)], stroke);
            }
        }
    }
}
