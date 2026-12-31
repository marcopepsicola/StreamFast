use eframe::egui::{self, Color32, Pos2, Rect, Vec2};

use crate::theme::*;
use crate::version_badges::{BadgeKind, VersionBadge};

use super::badges::version_badge;
use super::test_kit::*;

const TOL: f32 = 0.05;

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() <= TOL
}

fn screen(w: f32, h: f32) -> Rect {
    Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h))
}

fn badge(kind: BadgeKind, text: &str, inferred: bool) -> VersionBadge {
    VersionBadge {
        kind,
        text: text.to_string(),
        inferred,
    }
}

fn find_text<'a>(shapes: &'a [(Rect, egui::Shape)], text: &str) -> &'a egui::epaint::TextShape {
    shapes
        .iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Text(t) if t.galley.text() == text => Some(t),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing text {text:?}"))
}

fn text_format(t: &egui::epaint::TextShape) -> &egui::TextFormat {
    &t.galley.job.sections[0].format
}

fn solid(color: egui::epaint::ColorMode) -> Option<Color32> {
    match color {
        egui::epaint::ColorMode::Solid(c) => Some(c),
        _ => None,
    }
}

/// Every colour painted by the shapes: icon strokes, box fill and border, text.
fn ink_colors(shapes: &[(Rect, egui::Shape)]) -> Vec<Color32> {
    let mut out = Vec::new();
    for (_, s) in shapes {
        match s {
            egui::Shape::Path(p) => {
                if let Some(c) = solid(p.stroke.color.clone()) {
                    out.push(c);
                }
                if p.fill.a() > 0 {
                    out.push(p.fill);
                }
            }
            egui::Shape::LineSegment { stroke, .. } => {
                if let Some(c) = solid(stroke.color.clone()) {
                    out.push(c);
                }
            }
            egui::Shape::Rect(r) => {
                if r.fill.a() > 0 {
                    out.push(r.fill);
                }
                if r.stroke.width > 0.0 {
                    out.push(r.stroke.color);
                }
            }
            egui::Shape::Text(t) => {
                for section in &t.galley.job.sections {
                    out.push(section.format.color);
                }
            }
            _ => {}
        }
    }
    out
}

fn painted_badge(
    ctx: &egui::Context,
    badge: &VersionBadge,
) -> (egui::Response, Vec<(Rect, egui::Shape)>) {
    let (r, out) = run_ui_at(ctx, screen(400.0, 60.0), vec![], |ui| version_badge(ui, badge));
    (r, clipped_shapes_of(&out))
}

#[test]
fn language_subtitle_channel_colors_certain_and_inferred() {
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    let _ = run_ui(&ctx, vec![], |_| {});
    let bold = egui::FontFamily::Name("inter_bold".into());

    let cases = [
        (BadgeKind::Language, "IT", BADGE_AUDIO),
        (BadgeKind::Subtitle, "SUB IT", BADGE_GOLD),
        (BadgeKind::Channels, "5.1", BADGE_LIGHT),
    ];
    for (kind, text, certain) in cases {
        let (_, shapes) = painted_badge(&ctx, &badge(kind, text, false));
        let t = find_text(&shapes, text);
        assert_eq!(text_format(t).color, certain, "{text} certain colour");
        assert_eq!(text_format(t).font_id.family, bold);
        assert!(approx(text_format(t).font_id.size, FONT_META));
        let colors = ink_colors(&shapes);
        assert!(
            colors.contains(&certain) && colors.iter().all(|c| *c == certain),
            "{text} certain: every shape in its colour, got {colors:?}"
        );
        // An icon is painted beside the text.
        assert!(
            shapes
                .iter()
                .any(|(_, s)| matches!(s, egui::Shape::Path(_) | egui::Shape::LineSegment { .. })),
            "{text} has an icon"
        );

        // Inferred: the question mark and the whole badge, icon included.
        let inferred_text = format!("{text}?");
        let (_, shapes) = painted_badge(&ctx, &badge(kind, text, true));
        let t = find_text(&shapes, &inferred_text);
        assert_eq!(text_format(t).color, BADGE_INFERRED, "{inferred_text} colour");
        let colors = ink_colors(&shapes);
        assert!(
            colors.contains(&BADGE_INFERRED) && colors.iter().all(|c| *c == BADGE_INFERRED),
            "{inferred_text} inferred: icon and text in BADGE_INFERRED, got {colors:?}"
        );
        assert!(
            shapes
                .iter()
                .any(|(_, s)| matches!(s, egui::Shape::Path(_) | egui::Shape::LineSegment { .. })),
            "{inferred_text} keeps its icon"
        );
    }
}

fn samples() -> Vec<VersionBadge> {
    use BadgeKind::*;
    vec![
        badge(Language, "IT", false),
        badge(Language, "FR", true),
        badge(Subtitle, "SUB IT", false),
        badge(Subtitle, "SUB", true),
        badge(MoreSubtitles, "+3", false),
        badge(MoreSubtitles, "+3", true),
        badge(Uhd, "4K UHD", false),
        badge(Resolution, "1080p", false),
        badge(Remux, "REMUX", false),
        badge(BluRay, "BluRay", false),
        badge(WebDl, "WEB-DL", false),
        badge(WebRip, "WEBRip", false),
        badge(Hdtv, "HDTV", false),
        badge(Cam, "CAM", false),
        badge(Cam, "TS", false),
        badge(OtherSource, "HDRip", false),
        badge(Edition, "DIRECTOR'S CUT", false),
        badge(DolbyVision, "DOLBY VISION", false),
        badge(Hdr10Plus, "HDR10+", false),
        badge(Hdr10, "HDR10", false),
        badge(Hdr, "HDR", false),
        badge(Hlg, "HLG", false),
        badge(Imax, "IMAX", false),
        badge(ThreeD, "3D", false),
        badge(Atmos, "DOLBY ATMOS", false),
        badge(TrueHd, "TrueHD", false),
        badge(DtsX, "DTS:X", false),
        badge(DtsHdMa, "DTS-HD MA", false),
        badge(Dts, "DTS", false),
        badge(DolbyDigitalPlus, "DOLBY DIGITAL+", false),
        badge(DolbyDigital, "DD", false),
        badge(OtherAudio, "AAC", false),
        badge(Channels, "7.1", false),
        badge(Channels, "2.0", true),
        badge(Codec, "HEVC", false),
        badge(Size, "18.4 GB", false),
        badge(Service, "TorBox", false),
        badge(Cache, "Cache", false),
    ]
}

#[test]
fn every_badge_has_fixed_height_whole_width_and_stays_inside_its_rect() {
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    let _ = run_ui(&ctx, vec![], |_| {});
    for b in samples() {
        let (resp, out) = run_ui_at(&ctx, screen(400.0, 60.0), vec![], |ui| version_badge(ui, &b));
        let rect = resp.rect;
        let name = format!("{:?} {:?}", b.kind, b.label());
        assert!(approx(rect.height(), BADGE_H), "{name}: height {:?}", rect);
        assert!(
            approx(rect.width(), rect.width().round()),
            "{name}: width {} not whole",
            rect.width()
        );
        assert!(rect.width() > 0.0, "{name}: positive width");
        assert_shapes_inside(&out, rect, &name);
    }
}

#[test]
fn narrow_wrapped_row_moves_badges_whole_to_next_line() {
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    let _ = run_ui(&ctx, vec![], |_| {});
    let badges = [
        badge(BadgeKind::Language, "IT", false),
        badge(BadgeKind::Subtitle, "SUB IT", false),
        badge(BadgeKind::Atmos, "DOLBY ATMOS", false),
    ];
    let widths: Vec<f32> = badges
        .iter()
        .map(|b| {
            let (r, _) = run_ui_at(&ctx, screen(400.0, 60.0), vec![], |ui| version_badge(ui, b));
            r.rect.width()
        })
        .collect();
    let container = widths[0] + VERSION_BADGE_GAP + widths[1] + 1.0;
    assert!(
        widths[2] <= container,
        "third badge fits a whole line: {} <= {container}",
        widths[2]
    );
    assert!(
        container < widths[0] + VERSION_BADGE_GAP + widths[1] + VERSION_BADGE_GAP + widths[2],
        "third badge cannot stay on the first line"
    );
    let (rects, out) = run_ui_at(&ctx, screen(400.0, 200.0), vec![], |ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(container, 180.0),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(VERSION_BADGE_GAP, VERSION_BADGE_GAP);
                ui.horizontal_wrapped(|ui| {
                    badges.iter().map(|b| version_badge(ui, b)).collect::<Vec<_>>()
                })
                .inner
            },
        )
        .inner
    });
    let (a, b, c) = (rects[0].rect, rects[1].rect, rects[2].rect);
    assert!(approx(a.width(), widths[0]));
    assert!(approx(b.width(), widths[1]));
    assert!(approx(a.top(), b.top()), "first two on one line");
    assert!(approx(b.left(), a.right() + VERSION_BADGE_GAP));
    assert!(c.top() > a.bottom() - TOL, "third badge wraps to the next line");
    assert!(approx(c.left(), a.left()));
    assert!(approx(c.width(), widths[2]), "wrapped badge stays whole");

    let shapes = clipped_shapes_of(&out);
    let texts = text_shapes(&shapes_of(&out));
    assert_eq!(texts.len(), 3, "one text shape per badge: {texts:?}");
    for (_, s) in &shapes {
        if let egui::Shape::Text(t) = s {
            assert_eq!(t.galley.rows.len(), 1, "{:?} stays one row", t.galley.text());
            assert!(!t.galley.elided, "{:?} is not elided", t.galley.text());
        }
    }
}

#[test]
fn badge_wider_than_line_gets_line_width_and_ellipsis() {
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    let _ = run_ui(&ctx, vec![], |_| {});
    let cut = badge(BadgeKind::Edition, "DIRECTOR'S CUT", false);
    let (r, out) = run_ui_at(&ctx, screen(100.0, 60.0), vec![], |ui| version_badge(ui, &cut));
    assert!(approx(r.rect.width(), 100.0), "width {:?}", r.rect);
    assert!(approx(r.rect.height(), BADGE_H));
    let shapes = clipped_shapes_of(&out);
    let t = find_text(&shapes, "DIRECTOR'S CUT");
    assert!(t.galley.elided, "cut badge shows an ellipsis");
    assert_eq!(t.galley.rows.len(), 1);
    assert_eq!(text_format(t).color, BADGE_BOX_TEXT);
    assert_shapes_inside(&out, r.rect, "cut badge");
}
