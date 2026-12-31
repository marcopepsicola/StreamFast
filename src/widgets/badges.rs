//! Version badge widget: a single badge from a stream version's badge list.

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Response, Rounding, Sense, Stroke, Vec2};

use crate::theme::*;
use crate::version_badges::{BadgeKind, VersionBadge};

use super::paint::paint_inset_stroke;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BadgeIcon {
    Speaker,
    Captions,
    Disc,
    Globe,
    Chip,
}

/// What a badge looks like: optional line icon, colour, optional box (fill, border),
/// optional coloured tail, italics and underline bar.
struct Look {
    icon: Option<BadgeIcon>,
    color: Color32,
    boxed: Option<(Color32, Color32)>, // fill, border
    tail: Option<(&'static str, Color32)>,
    italics: bool,
    bar: Option<Color32>,
}

impl Look {
    fn plain(color: Color32) -> Look {
        Look {
            icon: None,
            color,
            boxed: None,
            tail: None,
            italics: false,
            bar: None,
        }
    }
}

fn look(badge: &VersionBadge) -> Look {
    let mut look = match badge.kind {
        BadgeKind::Language => Look {
            icon: Some(BadgeIcon::Speaker),
            ..Look::plain(BADGE_AUDIO)
        },
        BadgeKind::Subtitle => Look {
            icon: Some(BadgeIcon::Captions),
            ..Look::plain(BADGE_GOLD)
        },
        BadgeKind::MoreSubtitles => Look::plain(BADGE_GOLD),
        BadgeKind::Channels => Look {
            icon: Some(BadgeIcon::Speaker),
            ..Look::plain(BADGE_LIGHT)
        },
        BadgeKind::Uhd => Look {
            tail: Some((" UHD", BADGE_GOLD)),
            bar: Some(BADGE_GOLD),
            ..Look::plain(BADGE_LIGHT)
        },
        BadgeKind::Remux => Look {
            icon: Some(BadgeIcon::Disc),
            ..Look::plain(BADGE_GOLD)
        },
        BadgeKind::BluRay => Look {
            icon: Some(BadgeIcon::Disc),
            ..Look::plain(BADGE_BLUE)
        },
        BadgeKind::WebDl => Look {
            icon: Some(BadgeIcon::Globe),
            ..Look::plain(BADGE_GREEN)
        },
        BadgeKind::WebRip => Look {
            icon: Some(BadgeIcon::Globe),
            ..Look::plain(BADGE_GREEN_LIGHT)
        },
        BadgeKind::Cam => Look {
            boxed: Some((BADGE_CAM_FILL, BADGE_CAM_BORDER)),
            ..Look::plain(BADGE_LIGHT)
        },
        BadgeKind::DolbyVision => Look {
            tail: Some((" VISION", BADGE_GOLD)),
            ..Look::plain(BADGE_LIGHT)
        },
        BadgeKind::Atmos => Look {
            tail: Some((" ATMOS", BADGE_GOLD)),
            ..Look::plain(BADGE_LIGHT)
        },
        BadgeKind::TrueHd => Look {
            tail: Some(("HD", BADGE_GOLD)),
            ..Look::plain(BADGE_LIGHT)
        },
        BadgeKind::DolbyDigitalPlus => Look {
            tail: Some((" DIGITAL+", BADGE_GREY)),
            ..Look::plain(BADGE_LIGHT)
        },
        BadgeKind::DtsHdMa => Look {
            tail: Some((" MA", BADGE_GREY)),
            ..Look::plain(BADGE_LIGHT)
        },
        BadgeKind::DtsX => Look {
            tail: Some((":X", BADGE_GOLD)),
            italics: true,
            ..Look::plain(BADGE_LIGHT)
        },
        BadgeKind::Hdr10Plus => Look {
            tail: Some(("+", BADGE_GOLD)),
            ..Look::plain(BADGE_LIGHT)
        },
        BadgeKind::Hdr10 | BadgeKind::Hlg => Look::plain(BADGE_LIGHT),
        BadgeKind::Hdr => Look::plain(BADGE_GOLD),
        BadgeKind::Imax => Look::plain(BADGE_BLUE),
        BadgeKind::Codec => Look {
            icon: Some(BadgeIcon::Chip),
            ..Look::plain(BADGE_LIGHT)
        },
        BadgeKind::Resolution
        | BadgeKind::Hdtv
        | BadgeKind::OtherSource
        | BadgeKind::Edition
        | BadgeKind::ThreeD
        | BadgeKind::Dts
        | BadgeKind::DolbyDigital
        | BadgeKind::OtherAudio
        | BadgeKind::Size
        | BadgeKind::Service
        | BadgeKind::Cache => Look {
            boxed: Some((BADGE_BOX_FILL, BADGE_BOX_BORDER)),
            ..Look::plain(BADGE_BOX_TEXT)
        },
    };
    if badge.inferred {
        look.color = BADGE_INFERRED;
        look.tail = None;
    }
    look
}

/// Text in the badge colour, single line: the tail suffix in its own section when the text
/// ends with it, natural width or truncated at `wrap`.
fn text_job(
    text: &str,
    font: FontId,
    color: Color32,
    tail: Option<(&'static str, Color32)>,
    italics: bool,
    wrap: egui::text::TextWrapping,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let format = |color| egui::TextFormat {
        font_id: font.clone(),
        color,
        italics,
        ..Default::default()
    };
    match tail {
        Some((suffix, tail_color)) if text.len() > suffix.len() && text.ends_with(suffix) => {
            let split = text.len() - suffix.len();
            job.append(&text[..split], 0.0, format(color));
            job.append(&text[split..], 0.0, format(tail_color));
        }
        _ => job.append(text, 0.0, format(color)),
    }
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
            style.tail,
            style.italics,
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
                style.tail,
                style.italics,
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
        if let Some(bar) = style.bar {
            let bottom = rect.bottom() - BADGE_BAR_BOTTOM;
            let bar_rect = Rect::from_min_max(
                Pos2::new(pos.x, bottom - BADGE_BAR_H),
                Pos2::new(pos.x + galley.size().x, bottom),
            );
            let bar_rect = painter.round_rect_to_pixels(bar_rect);
            painter.rect_filled(bar_rect, Rounding::same(SQUARE), bar);
        }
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
        BadgeIcon::Disc => {
            painter.add(egui::Shape::closed_line(
                ellipse(&point, 12.0, 12.0, 10.0, 10.0),
                stroke,
            ));
            painter.add(egui::Shape::closed_line(
                ellipse(&point, 12.0, 12.0, 2.5, 2.5),
                stroke,
            ));
        }
        BadgeIcon::Globe => {
            painter.add(egui::Shape::closed_line(
                ellipse(&point, 12.0, 12.0, 10.0, 10.0),
                stroke,
            ));
            painter.add(egui::Shape::closed_line(
                ellipse(&point, 12.0, 12.0, 4.0, 10.0),
                stroke,
            ));
            painter.line_segment([point(2.0, 12.0), point(22.0, 12.0)], stroke);
        }
        BadgeIcon::Chip => {
            let body = Rect::from_min_max(point(5.0, 5.0), point(19.0, 19.0));
            // style-ok: icon corner radius is two grid units of the 24-unit icon grid
            painter.rect_stroke(body, Rounding::same(2.0 * scale), stroke);
            let core = Rect::from_min_max(point(9.0, 9.0), point(15.0, 15.0));
            // style-ok: icon corner radius is one grid unit of the 24-unit icon grid
            painter.rect_stroke(core, Rounding::same(scale), stroke);
            for (x0, y0, x1, y1) in [
                (9.0, 2.0, 9.0, 5.0),
                (15.0, 2.0, 15.0, 5.0),
                (9.0, 19.0, 9.0, 22.0),
                (15.0, 19.0, 15.0, 22.0),
                (2.0, 9.0, 5.0, 9.0),
                (2.0, 15.0, 5.0, 15.0),
                (19.0, 9.0, 22.0, 9.0),
                (19.0, 15.0, 22.0, 15.0),
            ] {
                painter.line_segment([point(x0, y0), point(x1, y1)], stroke);
            }
        }
    }
}

/// Closed ellipse on the 24x24 grid sampled into 24 points.
fn ellipse(point: &impl Fn(f32, f32) -> Pos2, cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<Pos2> {
    const POINTS: usize = 24;
    (0..POINTS)
        .map(|i| {
            let angle = std::f32::consts::TAU * i as f32 / POINTS as f32;
            point(cx + rx * angle.cos(), cy + ry * angle.sin())
        })
        .collect()
}
