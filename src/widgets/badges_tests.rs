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

#[test]
fn tail_kinds_split_into_two_coloured_sections() {
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    let _ = run_ui(&ctx, vec![], |_| {});
    let cases = [
        (BadgeKind::Uhd, "4K UHD", "4K", " UHD", BADGE_LIGHT, BADGE_GOLD),
        (BadgeKind::DolbyVision, "DOLBY VISION", "DOLBY", " VISION", BADGE_LIGHT, BADGE_GOLD),
        (BadgeKind::Atmos, "DOLBY ATMOS", "DOLBY", " ATMOS", BADGE_LIGHT, BADGE_GOLD),
        (BadgeKind::TrueHd, "TrueHD", "True", "HD", BADGE_LIGHT, BADGE_GOLD),
        (
            BadgeKind::DolbyDigitalPlus,
            "DOLBY DIGITAL+",
            "DOLBY",
            " DIGITAL+",
            BADGE_LIGHT,
            BADGE_GREY,
        ),
        (BadgeKind::DtsHdMa, "DTS-HD MA", "DTS-HD", " MA", BADGE_LIGHT, BADGE_GREY),
        (BadgeKind::DtsX, "DTS:X", "DTS", ":X", BADGE_LIGHT, BADGE_GOLD),
        (BadgeKind::Hdr10Plus, "HDR10+", "HDR10", "+", BADGE_LIGHT, BADGE_GOLD),
    ];
    for (kind, label, first, second, first_color, second_color) in cases {
        let (_, shapes) = painted_badge(&ctx, &badge(kind, label, false));
        let t = find_text(&shapes, label);
        let job = &t.galley.job;
        assert_eq!(job.sections.len(), 2, "{label}: two sections");
        let texts: Vec<&str> = job
            .sections
            .iter()
            .map(|s| &job.text[s.byte_range.clone()])
            .collect();
        assert_eq!(texts, vec![first, second], "{label}: section texts");
        assert_eq!(format!("{first}{second}"), label, "{label}: whole label");
        assert_eq!(job.sections[0].format.color, first_color, "{label}: first colour");
        assert_eq!(job.sections[1].format.color, second_color, "{label}: second colour");
        assert_eq!(
            job.sections[0].format.font_id, job.sections[1].format.font_id,
            "{label}: same font in both sections"
        );
        let italic = matches!(kind, BadgeKind::DtsX);
        assert_eq!(job.sections[0].format.italics, italic, "{label}: italics");
        assert_eq!(job.sections[1].format.italics, italic, "{label}: italics");

        // Inferred badges drop the tail colour and keep one section.
        let inferred_label = format!("{label}?");
        let (_, shapes) = painted_badge(&ctx, &badge(kind, label, true));
        let t = find_text(&shapes, &inferred_label);
        let job = &t.galley.job;
        assert_eq!(job.sections.len(), 1, "{inferred_label}: one section");
        assert_eq!(job.sections[0].format.color, BADGE_INFERRED, "{inferred_label}: colour");
    }

    // DTS:X is italic; every other badge stays upright.
    for b in samples() {
        let (_, shapes) = painted_badge(&ctx, &b);
        let t = find_text(&shapes, &b.label());
        let italic = b.kind == BadgeKind::DtsX;
        for section in &t.galley.job.sections {
            assert_eq!(section.format.italics, italic, "{:?}: italics", b.label());
        }
    }
}

#[test]
fn uhd_has_gold_bar_under_text_inside_badge() {
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    let _ = run_ui(&ctx, vec![], |_| {});
    let (resp, shapes) = painted_badge(&ctx, &badge(BadgeKind::Uhd, "4K UHD", false));
    let rect = resp.rect;
    let t = find_text(&shapes, "4K UHD");
    let bar = shapes
        .iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Rect(r) if r.fill == BADGE_GOLD => Some(r.rect),
            _ => None,
        })
        .expect("4K gold bar");
    assert!(approx(bar.height(), BADGE_BAR_H), "bar height {:?}", bar);
    assert!(
        approx(bar.bottom(), rect.bottom() - BADGE_BAR_BOTTOM),
        "bar bottom {:?} vs badge bottom {:?}",
        bar,
        rect
    );
    assert!(
        bar.min.x >= rect.min.x - TOL
            && bar.max.x <= rect.max.x + TOL
            && bar.min.y >= rect.min.y - TOL
            && bar.max.y <= rect.max.y + TOL,
        "bar {bar:?} inside badge {rect:?}"
    );
    let baseline = t.pos.y + t.galley.rows[0].glyphs[0].pos.y;
    assert!(
        bar.top() > baseline,
        "bar top {} is below the text baseline {}",
        bar.top(),
        baseline
    );
    let text_right = t.pos.x + t.galley.size().x;
    assert!(
        (bar.left() - t.pos.x).abs() <= 1.0,
        "bar left {} vs text left {}",
        bar.left(),
        t.pos.x
    );
    assert!(
        (bar.right() - text_right).abs() <= 1.0,
        "bar right {} vs text right {}",
        bar.right(),
        text_right
    );
    for v in [bar.min.x, bar.max.x, bar.min.y, bar.max.y] {
        assert!(approx(v, v.round()), "bar coordinate {v} on whole pixels");
    }
}

#[test]
fn cam_is_red_with_box() {
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    let _ = run_ui(&ctx, vec![], |_| {});
    let (_, shapes) = painted_badge(&ctx, &badge(BadgeKind::Cam, "CAM", false));
    let t = find_text(&shapes, "CAM");
    assert_eq!(text_format(t).color, BADGE_LIGHT);
    assert!(
        shapes
            .iter()
            .any(|(_, s)| matches!(s, egui::Shape::Rect(r) if r.fill == BADGE_CAM_FILL)),
        "CAM box fill"
    );
    assert!(
        shapes.iter().any(|(_, s)| matches!(
            s,
            egui::Shape::Rect(r) if r.stroke.width > 0.0 && r.stroke.color == BADGE_CAM_BORDER
        )),
        "CAM box border"
    );
}

#[test]
fn source_and_codec_icons_match_text_colour() {
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    let _ = run_ui(&ctx, vec![], |_| {});
    for (kind, text, color) in [
        (BadgeKind::Remux, "REMUX", BADGE_GOLD),
        (BadgeKind::BluRay, "BluRay", BADGE_BLUE),
        (BadgeKind::WebDl, "WEB-DL", BADGE_GREEN),
        (BadgeKind::WebRip, "WEBRip", BADGE_GREEN_LIGHT),
        (BadgeKind::Codec, "HEVC", BADGE_LIGHT),
    ] {
        let (_, shapes) = painted_badge(&ctx, &badge(kind, text, false));
        let t = find_text(&shapes, text);
        assert_eq!(text_format(t).color, color, "{text}: text colour");
        assert_eq!(t.galley.job.sections.len(), 1, "{text}: one section");
        assert!(
            shapes
                .iter()
                .any(|(_, s)| !matches!(s, egui::Shape::Text(_))),
            "{text}: has an icon"
        );
        let colors = ink_colors(&shapes);
        assert!(!colors.is_empty(), "{text}: painted ink");
        assert!(
            colors.iter().all(|c| *c == color),
            "{text}: icon and text in {color:?}, got {colors:?}"
        );
    }
}

#[test]
fn cut_dolby_digital_plus_keeps_line_width_ellipsis_and_sections() {
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    let _ = run_ui(&ctx, vec![], |_| {});
    let b = badge(BadgeKind::DolbyDigitalPlus, "DOLBY DIGITAL+", false);
    let (r, out) = run_ui_at(&ctx, screen(80.0, 60.0), vec![], |ui| version_badge(ui, &b));
    assert!(approx(r.rect.width(), 80.0), "width {:?}", r.rect);
    assert!(approx(r.rect.height(), BADGE_H));
    let shapes = clipped_shapes_of(&out);
    let t = find_text(&shapes, "DOLBY DIGITAL+");
    assert!(t.galley.elided, "cut badge shows an ellipsis");
    assert_eq!(t.galley.rows.len(), 1);
    let job = &t.galley.job;
    assert_eq!(job.sections.len(), 2, "cut badge keeps both sections");
    assert_eq!(&job.text[job.sections[0].byte_range.clone()], "DOLBY");
    assert_eq!(&job.text[job.sections[1].byte_range.clone()], " DIGITAL+");
    assert_eq!(job.sections[0].format.color, BADGE_LIGHT);
    assert_eq!(job.sections[1].format.color, BADGE_GREY);
    assert_shapes_inside(&out, r.rect, "cut DOLBY DIGITAL+");
}
