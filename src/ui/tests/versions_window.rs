use eframe::egui::{self, Pos2, Rect, Vec2};

use crate::theme;
use crate::types::{AudioCodec, DynamicRange, VideoCodec};
use crate::version_badges::{BadgePrefs, LanguageList};

use super::*;

const SIZES: [Vec2; 3] = [
    Vec2::new(1240.0, 760.0),
    Vec2::new(900.0, 560.0),
    Vec2::new(360.0, 640.0),
];

fn versions_app_with(streams: Vec<StreamVersion>) -> (StreamFastApp, MockLog) {
    let log = MockLog::default();
    let status = Arc::new(Mutex::new(PlayerStatus::default()));
    let nf = Arc::new(Mutex::new(None));
    let mut app = make_test_app(Box::new(MockPlayer::new(log.clone(), status, nf)));
    app.active_profile_id = Some("p1".into());
    app.versions_item_id = Some("m1".into());
    app.versions_modal_title = "Film".into();
    app.versions_modal_year = "2024".into();
    app.streams = streams;
    app.show_versions_modal = true;
    (app, log)
}

fn versions_app(count: usize) -> (StreamFastApp, MockLog) {
    versions_app_with(make_versions(count))
}

fn versions_frame(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    run_frame(ctx, size, events, |ctx| app.render_versions_modal(ctx))
}

fn versions_settled(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
) -> egui::FullOutput {
    run_settled_frame(ctx, size, |ctx| app.render_versions_modal(ctx))
}

fn click_versions(app: &mut StreamFastApp, ctx: &egui::Context, size: Vec2, pos: Pos2) {
    let _ = versions_frame(app, ctx, size, vec![egui::Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        let _ = versions_frame(
            app,
            ctx,
            size,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }],
        );
    }
}

#[derive(Clone)]
struct Leaf {
    shape: egui::epaint::Shape,
    clip: Rect,
}

fn leaves(output: &egui::FullOutput) -> Vec<Leaf> {
    fn walk(shape: &egui::epaint::Shape, clip: Rect, out: &mut Vec<Leaf>) {
        match shape {
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, clip, out);
                }
            }
            other => out.push(Leaf {
                shape: other.clone(),
                clip,
            }),
        }
    }
    let mut out = Vec::new();
    for cs in &output.shapes {
        walk(&cs.shape, cs.clip_rect, &mut out);
    }
    out
}

fn text_shape_rect(t: &egui::epaint::TextShape) -> Rect {
    Rect::from_min_size(t.pos, t.galley.size())
}

fn text_rect(output: &egui::FullOutput, wanted: &str) -> Rect {
    let (_, texts) = collect_output(output);
    texts
        .iter()
        .find(|t| t.text == wanted)
        .unwrap_or_else(|| panic!("text {wanted:?} not painted"))
        .rect
}

fn count_text(output: &egui::FullOutput, wanted: &str) -> usize {
    let (_, texts) = collect_output(output);
    texts.iter().filter(|t| t.text == wanted).count()
}

fn panel_rect(output: &egui::FullOutput) -> Rect {
    let (rects, _) = collect_output(output);
    rects
        .iter()
        .filter(|r| {
            r.fill == theme::SURFACE && r.rect.width() > 200.0 && r.rect.height() > 150.0
        })
        .map(|r| r.rect)
        .max_by(|a, b| a.area().partial_cmp(&b.area()).unwrap())
        .expect("versions panel")
}

fn list_area(output: &egui::FullOutput) -> Rect {
    let panel = panel_rect(output);
    let (_, texts) = collect_output(output);
    let caption = texts
        .iter()
        .find(|t| t.text.ends_with(" versioni"))
        .expect("versions caption")
        .rect;
    Rect::from_min_max(
        Pos2::new(
            panel.left() + theme::WINDOW_PAD,
            caption.max.y + theme::VERSION_LIST_GAP,
        ),
        Pos2::new(
            panel.right() - theme::WINDOW_PAD,
            panel.bottom() - theme::WINDOW_PAD,
        ),
    )
}

fn soft_button_rects(output: &egui::FullOutput) -> Vec<Rect> {
    let (rects, _) = collect_output(output);
    rects
        .iter()
        .filter(|r| {
            (r.fill == theme::BUTTON_SOFT || r.fill == theme::BUTTON_SOFT_HOVER)
                && (r.rect.height() - theme::MIN_HIT).abs() < 0.5
        })
        .map(|r| r.rect)
        .collect()
}

fn button_rect_containing(output: &egui::FullOutput, text: &str) -> Option<Rect> {
    let (_, texts) = collect_output(output);
    let t = texts.iter().find(|t| t.text == text)?;
    soft_button_rects(output)
        .into_iter()
        .find(|r| r.contains(t.rect.center()))
}

fn play_icon_paths(output: &egui::FullOutput) -> Vec<(Color32, Rect)> {
    let mut out = Vec::new();
    for leaf in leaves(output) {
        if let egui::epaint::Shape::Path(p) = &leaf.shape {
            let color = p.fill;
            if color == theme::TEXT_MUTED
                || color == theme::TEXT_PRIMARY
                || color == theme::BUTTON_LIGHT_TEXT
            {
                out.push((color, leaf.shape.visual_bounding_rect()));
            }
        }
    }
    out
}

fn solid(color: egui::epaint::ColorMode) -> Option<Color32> {
    match color {
        egui::epaint::ColorMode::Solid(c) => Some(c),
        _ => None,
    }
}

fn collect_shape_colors(shape: &egui::epaint::Shape, out: &mut Vec<Color32>) {
    match shape {
        egui::epaint::Shape::Vec(v) => {
            for s in v {
                collect_shape_colors(s, out);
            }
        }
        egui::epaint::Shape::Circle(c) => {
            out.push(c.fill);
            out.push(c.stroke.color);
        }
        egui::epaint::Shape::LineSegment { stroke, .. } => {
            if let Some(c) = solid(stroke.color.clone()) {
                out.push(c);
            }
        }
        egui::epaint::Shape::Path(p) => {
            out.push(p.fill);
            if let Some(c) = solid(p.stroke.color.clone()) {
                out.push(c);
            }
        }
        egui::epaint::Shape::Rect(r) => {
            out.push(r.fill);
            out.push(r.stroke.color);
        }
        egui::epaint::Shape::Text(t) => {
            for s in &t.galley.job.sections {
                out.push(s.format.color);
            }
            out.push(t.fallback_color);
            if let Some(c) = t.override_text_color {
                out.push(c);
            }
        }
        egui::epaint::Shape::Mesh(m) => {
            for v in &m.vertices {
                out.push(v.color);
            }
        }
        _ => {}
    }
}

fn make_click_streams() -> Vec<StreamVersion> {
    let mut streams = make_versions(4);
    streams[1].resolution = Some("2160p".into());
    streams
}

fn long_versions(count: usize) -> Vec<StreamVersion> {
    (1..=count)
        .map(|i| {
            let title = format!(
                "Versione {i} Film Lungo 4K REMUX HDR10+ Atmos Multi Audio\nseconda riga descrittiva lunga per il test"
            );
            let mut s = sample_stream("AIO", &title);
            s.version_id = Some(format!("v{i}"));
            s.release = Some(format!("r{i}"));
            s.title = title;
            s.has_probed_media_streams = true;
            s.probed_audio_langs = vec!["IT".into(), "EN".into()];
            s.resolution = Some("2160p".into());
            s.audio_codec = Some(AudioCodec::TrueHd);
            s.video_codec = Some(VideoCodec::Hevc);
            s.dynamic_range = DynamicRange::Hdr10Plus;
            s.dolby_atmos = true;
            s.is_cached = true;
            s
        })
        .collect()
}

fn inside(a: Rect, b: Rect, tol: f32) -> bool {
    a.min.x >= b.min.x - tol
        && a.min.y >= b.min.y - tol
        && a.max.x <= b.max.x + tol
        && a.max.y <= b.max.y + tol
}

// ------------------------------------------------------------------- A

#[test]
fn versions_window_copy_button_wins_over_row_click() {
    for &size in &SIZES {
        let points = |out: &egui::FullOutput| {
            let btn = button_rect_containing(out, "Copia").expect("Copia button");
            [
                btn.center(),
                Pos2::new(btn.left() + 1.0, btn.center().y),
                Pos2::new(btn.right() - 1.0, btn.center().y),
                Pos2::new(btn.center().x, btn.top() + 1.0),
                Pos2::new(btn.center().x, btn.bottom() - 1.0),
            ]
        };
        let probe_ctx = egui::Context::default();
        let (mut probe, _) = versions_app_with(make_click_streams());
        let probe_out = versions_settled(&mut probe, &probe_ctx, size);
        let expected_points = points(&probe_out);
        for (i, point) in expected_points.into_iter().enumerate() {
            let ctx = egui::Context::default();
            let (mut app, log) = versions_app_with(make_click_streams());
            let out = versions_settled(&mut app, &ctx, size);
            let btn = button_rect_containing(&out, "Copia").expect("Copia button");
            let p = match i {
                0 => btn.center(),
                1 => Pos2::new(btn.left() + 1.0, btn.center().y),
                2 => Pos2::new(btn.right() - 1.0, btn.center().y),
                3 => Pos2::new(btn.center().x, btn.top() + 1.0),
                _ => Pos2::new(btn.center().x, btn.bottom() - 1.0),
            };
            click_versions(&mut app, &ctx, size, p);
            assert_eq!(
                app.status_text, "Link copiato",
                "Copia point {i} at {size:?}: {point:?}"
            );
            assert_ne!(app.view, View::Player, "Copia played at {size:?}");
            assert!(
                log.call_order.lock().unwrap().is_empty(),
                "Copia reached the player at {size:?}"
            );
        }

        // Headline.
        {
            let ctx = egui::Context::default();
            let (mut app, log) = versions_app_with(make_click_streams());
            let out = versions_settled(&mut app, &ctx, size);
            let pos = text_rect(&out, "Versione 1").center();
            click_versions(&mut app, &ctx, size, pos);
            assert_eq!(app.active_stream_idx, Some(0), "headline click at {size:?}");
            assert_eq!(app.view, View::Player, "headline must play at {size:?}");
            assert!(log.call_order.lock().unwrap().iter().any(|c| *c == "play"));
        }
        // Badge.
        {
            let ctx = egui::Context::default();
            let (mut app, log) = versions_app_with(make_click_streams());
            let out = versions_settled(&mut app, &ctx, size);
            let pos = text_rect(&out, "4K UHD").center();
            click_versions(&mut app, &ctx, size, pos);
            assert_eq!(app.active_stream_idx, Some(1), "badge click at {size:?}");
            assert_eq!(app.view, View::Player, "badge must play at {size:?}");
            assert!(log.call_order.lock().unwrap().iter().any(|c| *c == "play"));
        }
        // Play sign.
        {
            let ctx = egui::Context::default();
            let (mut app, log) = versions_app_with(make_click_streams());
            let out = versions_settled(&mut app, &ctx, size);
            let head = text_rect(&out, "Versione 3");
            let pos = Pos2::new(
                head.left() - (theme::VERSION_PLAY_W + theme::VERSION_GAP)
                    + theme::ITEM_PAD
                    + theme::VERSION_PLAY_W * 0.5,
                head.top() - theme::VERSION_ROW_PAD_Y + theme::VERSION_ROW_MIN_H * 0.5,
            );
            click_versions(&mut app, &ctx, size, pos);
            assert_eq!(app.active_stream_idx, Some(2), "play sign click at {size:?}");
            assert_eq!(app.view, View::Player, "play sign must play at {size:?}");
            assert!(log.call_order.lock().unwrap().iter().any(|c| *c == "play"));
        }
        // Empty part of the row.
        {
            let ctx = egui::Context::default();
            let (mut app, log) = versions_app_with(make_click_streams());
            let out = versions_settled(&mut app, &ctx, size);
            let head = text_rect(&out, "Versione 4");
            let pos = Pos2::new(head.left() + 20.0, head.top() + 38.0);
            click_versions(&mut app, &ctx, size, pos);
            assert_eq!(
                app.active_stream_idx,
                Some(3),
                "empty row click at {size:?}"
            );
            assert_eq!(app.view, View::Player, "empty row must play at {size:?}");
            assert!(log.call_order.lock().unwrap().iter().any(|c| *c == "play"));
        }
    }
}

// ------------------------------------------------------------------- B

#[test]
fn versions_window_has_no_borders_and_no_accent_at_rest() {
    for &size in &SIZES {
        let ctx = egui::Context::default();
        let (mut app, _) = versions_app_with(make_click_streams());
        let out = versions_settled(&mut app, &ctx, size);
        for leaf in leaves(&out) {
            if let egui::epaint::Shape::Rect(r) = &leaf.shape {
                assert!(
                    r.stroke.width <= 0.0 || r.stroke.color.a() == 0,
                    "rect has a visible stroke at {size:?}: {:?}",
                    r.rect
                );
            }
        }
        let mut colors = Vec::new();
        for leaf in leaves(&out) {
            collect_shape_colors(&leaf.shape, &mut colors);
        }
        assert!(
            !colors.contains(&theme::ACCENT),
            "accent colour painted at rest at {size:?}"
        );
    }
}

// ------------------------------------------------------------------- C

#[test]
fn versions_window_marks_remembered_and_active_rows() {
    for &size in &SIZES {
        let ctx = egui::Context::default();
        let (mut app, _) = versions_app(3);
        app.last_versions.entry("p1".into()).or_default().insert(
            "m1".into(),
            LastVersion {
                version_id: Some("v2".into()),
                release: Some("r2".into()),
            },
        );
        app.view = View::Player;
        app.active_stream_idx = Some(0);
        let out = versions_settled(&mut app, &ctx, size);
        let h1 = text_rect(&out, "Versione 1");
        let h2 = text_rect(&out, "Versione 2");
        let h3 = text_rect(&out, "Versione 3");
        let (rects, _) = collect_output(&out);
        let selection: Vec<Rect> = rects
            .iter()
            .filter(|r| r.fill == theme::SELECTION)
            .map(|r| r.rect)
            .collect();
        assert_eq!(selection.len(), 2, "two selected rows at {size:?}");
        let active_sel = *selection
            .iter()
            .find(|r| r.contains(h1.center()))
            .expect("active row selected");
        let remembered_sel = *selection
            .iter()
            .find(|r| r.contains(h2.center()))
            .expect("remembered row selected");
        assert!(!selection.iter().any(|r| r.contains(h3.center())));

        let mut tag_rect = None;
        let mut discs = Vec::new();
        let mut light_rects = Vec::new();
        for leaf in leaves(&out) {
            match &leaf.shape {
                egui::epaint::Shape::Rect(r) if r.fill == theme::BUTTON_LIGHT => {
                    tag_rect = Some(r.rect);
                    light_rects.push(r.rect);
                }
                egui::epaint::Shape::Circle(c) if c.fill == theme::BUTTON_LIGHT => {
                    discs.push((c.center, c.radius));
                }
                _ => {}
            }
        }
        assert_eq!(light_rects.len(), 1, "only the Ultima versione tag is BUTTON_LIGHT at {size:?}");
        let tag = tag_rect.expect("BUTTON_LIGHT Ultima versione tag");
        let tag_text = text_rect(&out, "Ultima versione");
        assert!(tag.contains(tag_text.center()));
        assert!(remembered_sel.contains(tag.center()), "tag on remembered row");
        assert!(!active_sel.contains(tag.center()));
        assert_eq!(discs.len(), 1, "one active disc at {size:?}");
        let (center, radius) = discs[0];
        assert!((radius - theme::VERSION_PLAY_DISC_RADIUS).abs() < 0.5);
        assert!(active_sel.contains(center), "disc on active row");
        assert!((center.y - active_sel.center().y).abs() < 1.0);
        assert!(!remembered_sel.contains(center));
        let paths = play_icon_paths(&out);
        assert!(
            paths.iter().any(|(c, r)| *c == theme::BUTTON_LIGHT_TEXT
                && (r.center().y - center.y).abs() < 2.0
                && (r.center().x - center.x).abs() < 3.0),
            "active play icon in BUTTON_LIGHT_TEXT"
        );
        // The other row has neither selection nor a tag or disc.
        let row3 = Rect::from_min_size(
            Pos2::new(h3.left() - 62.0, h3.top() - theme::VERSION_ROW_PAD_Y),
            Vec2::new(200.0, theme::VERSION_ROW_MIN_H),
        );
        assert!(!tag.intersects(row3));
        assert!(!Rect::from_center_size(center, Vec2::splat(2.0 * radius)).intersects(row3));
        assert!(!selection.iter().any(|r| r.intersects(row3)));
    }
}

// ------------------------------------------------------------------- D

#[test]
fn versions_window_row_hover_and_copia_keeps_play_sign_muted() {
    for &size in &SIZES {
        let ctx = egui::Context::default();
        let (mut app, _) = versions_app(3);
        let base = versions_settled(&mut app, &ctx, size);
        let h2 = text_rect(&base, "Versione 2");
        for (color, _) in play_icon_paths(&base) {
            assert_eq!(color, theme::TEXT_MUTED, "at rest play sign muted at {size:?}");
        }

        let out = versions_frame(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(h2.center())],
        );
        let (rects, _) = collect_output(&out);
        let hovers: Vec<Rect> = rects
            .iter()
            .filter(|r| r.fill == theme::SURFACE_HOVER && r.rect.height() >= 50.0)
            .map(|r| r.rect)
            .collect();
        assert_eq!(hovers.len(), 1, "one hovered row at {size:?}");
        let row2 = hovers[0];
        assert!(row2.contains(h2.center()), "hovered row is row 2 at {size:?}");
        let paths = play_icon_paths(&out);
        assert!(
            paths
                .iter()
                .any(|(c, r)| row2.contains(r.center()) && *c == theme::TEXT_PRIMARY),
            "hovered row play sign lit at {size:?}"
        );
        assert!(
            paths
                .iter()
                .filter(|(_, r)| !row2.contains(r.center()))
                .all(|(c, _)| *c == theme::TEXT_MUTED),
            "other play signs stay muted at {size:?}"
        );

        let copia = soft_button_rects(&base)
            .into_iter()
            .find(|r| row2.contains(r.center()))
            .expect("Copia button in row 2");
        let out = versions_frame(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(copia.center())],
        );
        let (rects, _) = collect_output(&out);
        let hover: Vec<Rect> = rects
            .iter()
            .filter(|r| r.fill == theme::SURFACE_HOVER && r.rect.height() >= 50.0)
            .map(|r| r.rect)
            .collect();
        assert_eq!(hover.len(), 1, "row 2 keeps hover fill at {size:?}");
        assert!(hover[0].contains(copia.center()));
        let paths = play_icon_paths(&out);
        assert!(
            paths
                .iter()
                .filter(|(_, r)| row2.contains(r.center()))
                .all(|(c, _)| *c == theme::TEXT_MUTED),
            "play sign stays muted over Copia at {size:?}"
        );
    }
}

// ------------------------------------------------------------------- E

#[test]
fn versions_window_scroll_stays_clipped_inside_list_and_rows_do_not_overlap() {
    for &size in &SIZES {
        let ctx = egui::Context::default();
        let streams = long_versions(30);
        let badge_labels: Vec<String> =
            crate::version_badges::version_badges(&streams[0], "IT")
                .iter()
                .map(|b| b.label())
                .collect();
        let (mut app, _) = versions_app_with(streams);
        app.badge_prefs = BadgePrefs::all();
        let out = versions_settled(&mut app, &ctx, size);
        let area = list_area(&out);
        assert!(
            area.width() > 100.0 && area.height() > 100.0,
            "list area at {size:?}: {area:?}"
        );

        let mut saw_top = false;
        let mut saw_bottom = false;

        let check_clip = |out: &egui::FullOutput,
                          saw_top: &mut bool,
                          saw_bottom: &mut bool| {
            for leaf in leaves(out) {
                if let egui::epaint::Shape::Rect(r) = &leaf.shape {
                    if r.fill == theme::SURFACE || r.fill == theme::SCRIM {
                        continue;
                    }
                }
                let vb = leaf.shape.visual_bounding_rect();
                let drawn = vb.intersect(leaf.clip);
                if drawn.is_positive() && drawn.intersects(area) {
                    assert!(
                        inside(drawn, area, 0.5),
                        "list painted outside list area at {size:?}: drawn {drawn:?} area {area:?}"
                    );
                    if vb.min.y < area.min.y - 0.5 && vb.max.y > area.min.y + 0.5 {
                        *saw_top = true;
                    }
                    if vb.min.y < area.max.y - 0.5 && vb.max.y > area.max.y + 0.5 {
                        *saw_bottom = true;
                    }
                }
            }
        };

        let mut saw_centred = false;
        let mut check_layout = |out: &egui::FullOutput| {
            let mut items: Vec<Rect> = Vec::new();
            let mut texts: Vec<(String, Rect)> = Vec::new();
            let mut badges: Vec<Rect> = Vec::new();
            let mut headlines: Vec<Rect> = Vec::new();
            let mut cached: Vec<Rect> = Vec::new();
            let mut copies: Vec<Rect> = Vec::new();
            for leaf in leaves(out) {
                let in_clip = leaf.clip.min.x >= area.min.x - 0.5
                    && leaf.clip.max.x <= area.max.x + 0.5
                    && leaf.clip.min.y >= area.min.y - 0.5
                    && leaf.clip.max.y <= area.max.y + 0.5;
                if !in_clip {
                    continue;
                }
                match &leaf.shape {
                    egui::epaint::Shape::Text(t) => {
                        let text = t.galley.text().to_owned();
                        let rect = text_shape_rect(t);
                        if text == "Copia" {
                            copies.push(rect);
                        } else {
                            if text.starts_with("Versione ") {
                                headlines.push(rect);
                            }
                            if badge_labels.iter().any(|label| *label == text) {
                                let badge_rect = Rect::from_center_size(
                                    rect.center(),
                                    Vec2::new(rect.width(), theme::BADGE_H),
                                );
                                if text == "Cache" {
                                    cached.push(badge_rect);
                                }
                                badges.push(rect);
                                // The badge widget is `BADGE_H` tall and centres its text;
                                // include that full height in the row extent as before.
                                items.push(badge_rect);
                            }
                            texts.push((text, rect));
                            items.push(rect);
                        }
                    }
                    _ => {}
                }
            }
            if items.is_empty() || copies.is_empty() {
                return;
            }
            let copy_left = copies
                .iter()
                .map(|c| c.left() - theme::COMPACT_BUTTON_PAD_X)
                .fold(f32::INFINITY, f32::min);
            for (text, rect) in &texts {
                assert!(
                    rect.right() <= copy_left - 0.5,
                    "text {text:?} reaches under Copia: {rect:?} copy_left {copy_left} at {size:?}"
                );
            }
            for rect in &badges {
                assert!(
                    rect.right() <= copy_left - 0.5,
                    "badge reaches under Copia: {rect:?} copy_left {copy_left} at {size:?}"
                );
            }
            let mut all_texts: Vec<Rect> = texts.iter().map(|(_, r)| *r).collect();
            all_texts.extend(copies.iter().copied());
            for i in 0..all_texts.len() {
                for j in (i + 1)..all_texts.len() {
                    let overlap = all_texts[i].intersect(all_texts[j]);
                    assert!(
                        !(overlap.width() > 0.5 && overlap.height() > 0.5),
                        "texts overlap at {size:?}: {:?} vs {:?}",
                        all_texts[i],
                        all_texts[j]
                    );
                }
            }
            for i in 0..badges.len() {
                for j in (i + 1)..badges.len() {
                    let overlap = badges[i].intersect(badges[j]);
                    assert!(
                        !(overlap.width() > 0.5 && overlap.height() > 0.5),
                        "badges overlap at {size:?}: {:?} vs {:?}",
                        badges[i],
                        badges[j]
                    );
                }
            }
            items.sort_by(|a, b| a.top().partial_cmp(&b.top()).unwrap());
            let mut rows: Vec<(f32, f32)> = Vec::new();
            for rect in &items {
                if let Some(last) = rows.last_mut() {
                    if rect.top() - last.1 <= 15.0 {
                        last.0 = last.0.min(rect.top());
                        last.1 = last.1.max(rect.bottom());
                        continue;
                    }
                }
                rows.push((rect.top(), rect.bottom()));
            }
            assert!(!rows.is_empty(), "expected rows at {size:?}");
            let complete: Vec<(f32, f32)> = rows
                .iter()
                .copied()
                .filter(|&(top, bottom)| {
                    top >= area.top()
                        && bottom <= area.bottom()
                        && headlines.iter().any(|h| (h.top() - top).abs() < 0.5)
                        && cached.iter().any(|c| (c.bottom() - bottom).abs() < 0.5)
                })
                .collect();
            for &(top, bottom) in &complete {
                let center = (top + bottom) * 0.5;
                assert!(
                    copies.iter().any(|c| (c.center().y - center).abs() <= 1.0),
                    "Copia not centred on row at {size:?}: row_center {center} row ({top}, {bottom}) complete {complete:?} copies {:?}",
                    copies
                );
                saw_centred = true;
            }
            for pair in complete.windows(2) {
                assert!(
                    pair[1].0 - pair[0].1 >= 20.0,
                    "row texts overlap next row at {size:?}: {:?} then {:?}",
                    pair[0],
                    pair[1]
                );
            }
        };

        check_clip(&out, &mut saw_top, &mut saw_bottom);
        check_layout(&out);
        let _ = versions_frame(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(area.center())],
        );
        let mut last_positions: Option<Vec<(i32, i32, String)>> = None;
        let mut still_steps = 0;
        let mut reached_end = false;
        for _step in 0..600 {
            let out = versions_frame(
                &mut app,
                &ctx,
                size,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -40.0),
                    modifiers: egui::Modifiers::NONE,
                }],
            );
            check_clip(&out, &mut saw_top, &mut saw_bottom);
            let mut last_out = out;
            for _ in 0..8 {
                last_out = versions_frame(&mut app, &ctx, size, vec![]);
                check_clip(&last_out, &mut saw_top, &mut saw_bottom);
            }
            check_layout(&last_out);
            let positions: Vec<(i32, i32, String)> = leaves(&last_out)
                .into_iter()
                .filter_map(|leaf| match &leaf.shape {
                    egui::epaint::Shape::Text(t) if leaf.clip.min.y >= area.top() - 0.5 => {
                        let r = text_shape_rect(t);
                        Some((
                            (r.min.x * 10.0) as i32,
                            (r.min.y * 10.0) as i32,
                            t.galley.text().to_owned(),
                        ))
                    }
                    _ => None,
                })
                .collect();
            if let Some(prev) = &last_positions {
                if *prev == positions {
                    still_steps += 1;
                    if still_steps >= 2 {
                        reached_end = true;
                        break;
                    }
                } else {
                    still_steps = 0;
                }
            }
            last_positions = Some(positions);
        }
        assert!(reached_end, "scroll never reached the end at {size:?}");
        assert!(saw_top, "nothing crossed the list top at {size:?}");
        assert!(saw_bottom, "nothing crossed the list bottom at {size:?}");
        assert!(saw_centred, "no complete row checked at {size:?}");
    }
}


// ------------------------------------------------------------------- F

fn expected_panel_size(size: Vec2) -> Vec2 {
    let w = (size.x - theme::VERSION_MARGIN_X)
        .clamp(theme::VERSION_MIN_W, theme::VERSION_MAX_W)
        .min((size.x - theme::VERSION_SCREEN_MARGIN).max(theme::VERSION_SCREEN_MIN));
    let h = (size.y - theme::VERSION_MARGIN_Y)
        .clamp(theme::VERSION_MIN_H, theme::VERSION_MAX_H)
        .min((size.y - theme::VERSION_SCREEN_MARGIN).max(theme::VERSION_SCREEN_MIN));
    Vec2::new(w, h)
}

#[test]
fn versions_window_panel_stays_inside_screen_and_constant_across_states() {
    for &size in &SIZES {
        let ctx = egui::Context::default();
        let (mut app, _) = versions_app_with(vec![]);
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        let mut rects = Vec::new();
        app.streams_loading = true;
        app.streams_error = None;
        rects.push(panel_rect(&versions_settled(&mut app, &ctx, size)));
        app.streams_loading = false;
        app.streams_error = Some("Il server non risponde.".into());
        rects.push(panel_rect(&versions_settled(&mut app, &ctx, size)));
        app.streams_error = None;
        rects.push(panel_rect(&versions_settled(&mut app, &ctx, size)));
        app.streams = make_versions(3);
        rects.push(panel_rect(&versions_settled(&mut app, &ctx, size)));
        for r in &rects {
            assert!(
                inside(*r, screen, 0.5),
                "panel outside the screen at {size:?}: {r:?}"
            );
            assert!(
                (r.min.x - rects[0].min.x).abs() < 0.5
                    && (r.min.y - rects[0].min.y).abs() < 0.5
                    && (r.max.x - rects[0].max.x).abs() < 0.5
                    && (r.max.y - rects[0].max.y).abs() < 0.5,
                "panel rect changed at {size:?}: {:?} vs {:?}",
                rects[0],
                r
            );
        }
        let expected = expected_panel_size(size);
        assert!(
            (rects[0].width() - expected.x).abs() < 0.5
                && (rects[0].height() - expected.y).abs() < 0.5,
            "panel size {:?} expected {expected:?} at {size:?}",
            rects[0].size()
        );
    }
}

#[test]
fn versions_window_panel_grows_with_the_app_window() {
    let small = Vec2::new(900.0, 560.0);
    let large = Vec2::new(1240.0, 760.0);
    let ctx = egui::Context::default();
    let (mut app, _) = versions_app(3);
    let _ = versions_settled(&mut app, &ctx, small);
    let grown = panel_rect(&versions_settled(&mut app, &ctx, large));

    let direct_ctx = egui::Context::default();
    let (mut direct_app, _) = versions_app(3);
    let direct = panel_rect(&versions_settled(&mut direct_app, &direct_ctx, large));
    assert!(
        (grown.min.x - direct.min.x).abs() < 1.0
            && (grown.min.y - direct.min.y).abs() < 1.0
            && (grown.max.x - direct.max.x).abs() < 1.0
            && (grown.max.y - direct.max.y).abs() < 1.0,
        "grown panel {grown:?} differs from direct {direct:?}"
    );
    assert!((grown.width() - expected_panel_size(large).x).abs() < 0.5);
}

// ------------------------------------------------------------------- G

#[test]
fn versions_window_error_wraps_and_filter_clear_restores_all_rows() {
    let long = "Errore molto lungo durante il caricamento delle versioni dal server: riprova tra qualche istante oppure controlla la connessione e l'indirizzo dell'istanza configurata.";
    for &size in &SIZES {
        let ctx = egui::Context::default();
        let (mut app, _) = versions_app_with(vec![]);
        app.streams_error = Some(long.to_string());
        let out = versions_settled(&mut app, &ctx, size);
        let panel = panel_rect(&out);
        let mut found = None;
        for leaf in leaves(&out) {
            if let egui::epaint::Shape::Text(t) = &leaf.shape {
                if t.galley.text() == long {
                    found = Some((t.galley.rows.len(), text_shape_rect(t)));
                }
            }
        }
        let (rows, rect) = found.expect("long error text painted");
        assert!(rows > 1, "error must wrap at {size:?}: {rows} rows");
        assert!(
            rect.min.x >= panel.left() && rect.max.x <= panel.right() + 0.5,
            "error escapes the panel horizontally at {size:?}: {rect:?} panel {panel:?}"
        );
        assert!(
            rect.min.y >= panel.top() && rect.max.y <= panel.bottom() + 0.5,
            "error escapes the panel vertically at {size:?}: {rect:?} panel {panel:?}"
        );
        assert!(
            rect.width() <= panel.width() - 2.0 * theme::WINDOW_PAD + 0.5,
            "error wider than the panel content at {size:?}: {rect:?}"
        );
    }

    for &size in &SIZES {
        let ctx = egui::Context::default();
        let (mut app, _) = versions_app_with(make_versions(4));
        app.versions_filter = "Versione 2".into();
        let out = versions_settled(&mut app, &ctx, size);
        assert_eq!(count_text(&out, "Copia"), 1, "filter keeps one row at {size:?}");
        let (rects, _) = collect_output(&out);
        let field = rects
            .iter()
            .filter(|r| {
                r.fill == theme::CONTROL
                    && (r.rect.height() - theme::FIELD_HEIGHT).abs() < 0.5
                    && r.rect.width() > 100.0
            })
            .map(|r| r.rect)
            .max_by(|a, b| a.width().partial_cmp(&b.width()).unwrap())
            .expect("filter field");
        let clear_pos = Pos2::new(
            field.right() - theme::MIN_HIT * 0.5,
            field.center().y,
        );
        click_versions(&mut app, &ctx, size, clear_pos);
        assert!(
            app.versions_filter.is_empty(),
            "clear button emptied the filter at {size:?}: {:?}",
            app.versions_filter
        );
        let out = versions_settled(&mut app, &ctx, size);
        assert_eq!(count_text(&out, "Copia"), 4, "all rows back at {size:?}");
        for i in 1..=4 {
            let wanted = format!("Versione {i}");
            assert!(
                count_text(&out, &wanted) == 1,
                "{wanted} missing after clear at {size:?}"
            );
        }
    }
}

// ------------------------------------------------------------------- H

#[test]
fn versions_window_filter_matches_service_badge() {
    for &size in &SIZES {
        let ctx = egui::Context::default();
        let mut streams = make_versions(2);
        streams[0].service = Some("torbox".into());
        streams[1].service = Some("realdebrid".into());
        let (mut app, _) = versions_app_with(streams);
        app.versions_filter = "TorBox".into();
        let out = versions_settled(&mut app, &ctx, size);
        assert_eq!(count_text(&out, "Copia"), 1, "filter keeps one row at {size:?}");
        assert_eq!(
            count_text(&out, "Versione 1"),
            1,
            "TorBox service row remains at {size:?}"
        );
        assert_eq!(
            count_text(&out, "Versione 2"),
            0,
            "other service row filtered at {size:?}"
        );
    }
}

#[test]
fn versions_window_default_prefs_hide_service_badge_but_filter_finds_it() {
    for &size in &SIZES {
        let ctx = egui::Context::default();
        let mut streams = make_versions(2);
        streams[0].service = Some("torbox".into());
        streams[1].service = Some("realdebrid".into());
        let (mut app, _) = versions_app_with(streams);
        let out = versions_settled(&mut app, &ctx, size);
        assert_eq!(
            count_text(&out, "TorBox"),
            0,
            "service badge hidden by default at {size:?}"
        );
        app.versions_filter = "torbox".into();
        let out = versions_settled(&mut app, &ctx, size);
        assert_eq!(count_text(&out, "Copia"), 1, "filter keeps one row at {size:?}");
        assert_eq!(
            count_text(&out, "Versione 1"),
            1,
            "TorBox service row remains at {size:?}"
        );
        assert_eq!(
            count_text(&out, "Versione 2"),
            0,
            "other service row filtered at {size:?}"
        );
        assert_eq!(
            count_text(&out, "TorBox"),
            0,
            "hidden service badge stays unpainted while filtering at {size:?}"
        );
    }
}

#[test]
fn versions_window_badge_prefs_change_painted_badges_same_list() {
    let size = SIZES[0];
    let ctx = egui::Context::default();
    let mut s = sample_stream("AIO", "Versione 1");
    s.from_aiostreams = true;
    s.media_info_quality = Some("probe".into());
    s.probed_audio_langs = vec!["IT".into()];
    s.probed_sub_langs = vec!["FR".into()];
    s.resolution = Some("2160p".into());
    s.dynamic_range = DynamicRange::Hdr10Plus;
    s.audio_codec = Some(AudioCodec::TrueHd);
    s.probed_audio_channels = Some(6);
    s.service = Some("torbox".into());
    let (mut app, _) = versions_app_with(vec![s]);
    let out = versions_settled(&mut app, &ctx, size);
    for shown in ["4K UHD", "IT", "SUB FR", "HDR10+"] {
        assert_eq!(count_text(&out, shown), 1, "default shows {shown}");
    }
    for hidden in ["TrueHD", "5.1", "TorBox"] {
        assert_eq!(count_text(&out, hidden), 0, "default hides {hidden}");
    }

    app.badge_prefs.audio = true;
    app.badge_prefs.channels = true;
    app.badge_prefs.service = true;
    let out = versions_settled(&mut app, &ctx, size);
    assert_eq!(app.streams.len(), 1, "same list after turning groups on");
    for shown in ["TrueHD", "5.1", "TorBox"] {
        assert_eq!(count_text(&out, shown), 1, "turned on {shown}");
    }
    assert_eq!(count_text(&out, "4K UHD"), 1, "kept resolution badge");

    app.badge_prefs.languages = false;
    app.badge_prefs.resolution = false;
    app.badge_prefs.service = false;
    let out = versions_settled(&mut app, &ctx, size);
    assert_eq!(app.streams.len(), 1, "same list after turning groups off");
    for gone in ["IT", "4K UHD", "TorBox"] {
        assert_eq!(count_text(&out, gone), 0, "turned off {gone}");
    }
    for kept in ["SUB FR", "HDR10+", "TrueHD", "5.1"] {
        assert_eq!(count_text(&out, kept), 1, "kept {kept}");
    }
}

#[test]
fn versions_window_hidden_subtitle_language_not_painted_but_filter_finds_it() {
    for &size in &SIZES {
        let ctx = egui::Context::default();
        let mut s = sample_stream("AIO", "Versione 1");
        s.from_aiostreams = true;
        s.media_info_quality = Some("probe".into());
        s.probed_audio_langs = vec!["IT".into()];
        s.probed_sub_langs = vec!["FR".into()];
        let (mut app, _) = versions_app_with(vec![s]);
        app.badge_languages
            .hidden_mut(LanguageList::Subtitles)
            .insert("FR".into());
        let out = versions_settled(&mut app, &ctx, size);
        assert_eq!(
            count_text(&out, "SUB FR"),
            0,
            "hidden subtitle badge painted at {size:?}"
        );
        assert_eq!(count_text(&out, "IT"), 1, "audio badge kept at {size:?}");
        app.versions_filter = "sub fr".into();
        let out = versions_settled(&mut app, &ctx, size);
        assert_eq!(
            count_text(&out, "Copia"),
            1,
            "filter keeps one row at {size:?}"
        );
        assert_eq!(
            count_text(&out, "Versione 1"),
            1,
            "row with hidden subtitle language remains at {size:?}"
        );
        assert_eq!(
            count_text(&out, "SUB FR"),
            0,
            "hidden subtitle badge stays unpainted while filtering at {size:?}"
        );
    }
}

#[test]
fn versions_window_badge_languages_change_painted_badges_same_list() {
    let size = SIZES[0];
    let ctx = egui::Context::default();
    let mut s = sample_stream("AIO", "Versione 1");
    s.from_aiostreams = true;
    s.media_info_quality = Some("probe".into());
    s.probed_audio_langs = vec!["IT".into(), "EN".into()];
    s.probed_sub_langs = vec!["FR".into(), "DE".into()];
    let (mut app, _) = versions_app_with(vec![s]);
    let out = versions_settled(&mut app, &ctx, size);
    for shown in ["IT", "EN", "SUB FR", "SUB DE"] {
        assert_eq!(count_text(&out, shown), 1, "default shows {shown}");
    }

    app.badge_languages
        .hidden_mut(LanguageList::Audio)
        .insert("EN".into());
    app.badge_languages
        .hidden_mut(LanguageList::Subtitles)
        .insert("DE".into());
    let out = versions_settled(&mut app, &ctx, size);
    assert_eq!(app.streams.len(), 1, "same list after hiding languages");
    for gone in ["EN", "SUB DE"] {
        assert_eq!(count_text(&out, gone), 0, "hidden {gone}");
    }
    for kept in ["IT", "SUB FR"] {
        assert_eq!(count_text(&out, kept), 1, "kept {kept}");
    }
}

#[test]
fn versions_window_all_groups_off_leaves_no_badge_gap() {
    let size = SIZES[0];
    let ctx = egui::Context::default();
    let mut s = sample_stream("Jellyfin", "Versione 1\nSeconda riga");
    s.has_probed_media_streams = true;
    s.probed_audio_langs = vec!["IT".into()];
    s.probed_sub_langs = vec!["FR".into()];
    s.resolution = Some("2160p".into());
    s.size_label = Some("61.2 GB".into());
    let (mut app, _) = versions_app_with(vec![s]);

    let hovered_row = |app: &mut StreamFastApp, ctx: &egui::Context, point: Pos2| -> Rect {
        let out = versions_frame(app, ctx, size, vec![egui::Event::PointerMoved(point)]);
        let (rects, _) = collect_output(&out);
        rects
            .iter()
            .filter(|r| r.fill == theme::SURFACE_HOVER && r.rect.height() >= 50.0)
            .map(|r| r.rect)
            .find(|r| r.contains(point))
            .expect("hovered row")
    };

    let with_badges = versions_settled(&mut app, &ctx, size);
    for shown in ["4K UHD", "IT", "SUB FR", "61.2 GB"] {
        assert_eq!(count_text(&with_badges, shown), 1, "badge {shown} drawn");
    }
    let badge_row = hovered_row(&mut app, &ctx, text_rect(&with_badges, "Versione 1").center());

    let mut none = BadgePrefs::all();
    for group in crate::version_badges::BadgeGroup::ALL {
        *none.group_mut(group) = false;
    }
    app.badge_prefs = none;
    let without = versions_settled(&mut app, &ctx, size);
    for hidden in ["4K UHD", "IT", "SUB FR", "61.2 GB"] {
        assert_eq!(count_text(&without, hidden), 0, "all groups off hides {hidden}");
    }
    let head = text_rect(&without, "Versione 1");
    let meta = text_rect(&without, "Seconda riga");
    let text_h = meta.bottom() - head.top();
    let expected = (text_h + 2.0 * theme::VERSION_ROW_PAD_Y).max(theme::VERSION_ROW_MIN_H);
    let plain_row = hovered_row(&mut app, &ctx, head.center());
    assert!(
        plain_row.height() < badge_row.height() - 0.5,
        "badge-less row must be shorter: plain {:?} vs badge {:?}",
        plain_row,
        badge_row
    );
    assert!(
        (plain_row.height() - expected).abs() <= 0.5,
        "badge-less row height {} must equal {expected} (text {text_h})",
        plain_row.height()
    );
}

fn painted_texts(output: &egui::FullOutput) -> Vec<(String, Color32)> {
    let mut out = Vec::new();
    for leaf in leaves(output) {
        if let egui::epaint::Shape::Text(t) = &leaf.shape {
            let color = t
                .galley
                .job
                .sections
                .first()
                .map(|s| s.format.color)
                .unwrap_or(t.fallback_color);
            out.push((t.galley.text().to_owned(), color));
        }
    }
    out
}

#[test]
fn versions_window_badges_certain_and_deduced() {
    for &size in &SIZES {
        let ctx = egui::Context::default();
        let mut deduced = sample_stream("AIO", "Versione 1");
        deduced.from_aiostreams = true;
        deduced.media_info_quality = Some("indexer".into());
        deduced.probed_audio_langs = vec!["IT".into()];
        deduced.probed_sub_langs = vec!["FR".into()];
        deduced.probed_audio_channels = Some(6);
        let mut probed = sample_stream("AIO", "Versione 2");
        probed.from_aiostreams = true;
        probed.media_info_quality = Some("probe".into());
        probed.probed_audio_langs = vec!["EN".into()];
        probed.probed_sub_langs = vec!["DE".into()];
        probed.probed_audio_channels = Some(8);
        let (mut app, _) = versions_app_with(vec![deduced, probed]);
        app.badge_prefs = BadgePrefs::all();
        let out = versions_settled(&mut app, &ctx, size);
        let texts = painted_texts(&out);
        let colors_of = |text: &str| -> Vec<Color32> {
            texts
                .iter()
                .filter(|(t, _)| t == text)
                .map(|(_, c)| *c)
                .collect()
        };
        for wanted in ["IT?", "SUB FR?", "5.1?"] {
            let colors = colors_of(wanted);
            assert!(
                !colors.is_empty(),
                "deduced badge {wanted:?} not painted at {size:?}: {texts:?}"
            );
            assert!(
                colors.iter().all(|c| *c == theme::BADGE_INFERRED),
                "deduced badge {wanted:?} colours {colors:?} at {size:?}"
            );
        }
        for plain in ["IT", "SUB FR", "5.1"] {
            assert!(
                colors_of(plain).is_empty(),
                "deduced version painted {plain:?} without ? at {size:?}"
            );
        }
        for wanted in ["EN", "SUB DE", "7.1"] {
            let colors = colors_of(wanted);
            assert!(
                !colors.is_empty(),
                "certain badge {wanted:?} not painted at {size:?}: {texts:?}"
            );
            assert!(
                colors.iter().all(|c| *c != theme::BADGE_INFERRED),
                "certain badge {wanted:?} colours {colors:?} at {size:?}"
            );
        }
        for suffixed in ["EN?", "SUB DE?", "7.1?"] {
            assert!(
                colors_of(suffixed).is_empty(),
                "probed version painted {suffixed:?} with ? at {size:?}"
            );
        }
    }
}

#[test]
fn versions_window_remembered_row_tag_and_first_badge_share_vertical_centre() {
    let size = Vec2::new(1240.0, 760.0);
    let ctx = egui::Context::default();
    theme::load_fonts(&ctx);
    let streams = long_versions(3);
    let first_label = crate::version_badges::version_badges(&streams[1], "IT")
        .first()
        .map(|b| b.label())
        .expect("remembered version has badges");
    let (mut app, _) = versions_app_with(streams);
    app.last_versions.entry("p1".into()).or_default().insert(
        "m1".into(),
        LastVersion {
            version_id: Some("v2".into()),
            release: Some("r2".into()),
        },
    );
    let _ = run_frame(&ctx, size, vec![], |_| {});
    let out = versions_settled(&mut app, &ctx, size);
    let tag_rect = text_rect(&out, "Ultima versione");
    let (_, texts) = collect_output(&out);
    let badge_rect = texts
        .iter()
        .filter(|t| t.text == first_label)
        .min_by(|a, b| {
            let da = (a.rect.center().y - tag_rect.center().y).abs();
            let db = (b.rect.center().y - tag_rect.center().y).abs();
            da.partial_cmp(&db).unwrap()
        })
        .expect("first badge painted")
        .rect;
    assert!(
        (tag_rect.center().y - badge_rect.center().y).abs() <= 0.5,
        "tag and first badge centres differ: tag {tag_rect:?} badge {badge_rect:?}"
    );
}

#[test]
fn versions_window_shows_no_count_while_searching() {
    const LOADING: &str = "Ricerca stream su AIOStreams...";
    let counts = |output: &egui::FullOutput| -> Vec<String> {
        let (_, texts) = collect_output(output);
        texts
            .into_iter()
            .filter(|t| t.text.contains("versioni") && !t.text.starts_with("Filtra versioni"))
            .map(|t| t.text)
            .collect()
    };
    for &size in &SIZES {
        let ctx = egui::Context::default();
        let (mut app, _) = versions_app_with(vec![]);
        app.streams_loading = true;
        let out = versions_settled(&mut app, &ctx, size);
        let stray = counts(&out);
        assert!(
            stray.is_empty(),
            "version count painted while searching at {size:?}: {stray:?}"
        );
        assert!(
            count_text(&out, "2024") >= 1,
            "\"2024\" not painted alone while searching at {size:?}"
        );
        let loading_with_year = text_rect(&out, LOADING);

        let no_year_ctx = egui::Context::default();
        let (mut no_year_app, _) = versions_app_with(vec![]);
        no_year_app.versions_modal_year.clear();
        no_year_app.streams_loading = true;
        let out_no_year = versions_settled(&mut no_year_app, &no_year_ctx, size);
        let stray = counts(&out_no_year);
        assert!(
            stray.is_empty(),
            "version count painted while searching without year at {size:?}: {stray:?}"
        );
        assert_eq!(
            count_text(&out_no_year, "2024"),
            0,
            "\"2024\" painted while searching without year at {size:?}"
        );
        let loading_without_year = text_rect(&out_no_year, LOADING);
        assert!(
            (loading_with_year.center().y - loading_without_year.center().y).abs() <= 0.5,
            "loading list moved without year at {size:?}: {loading_with_year:?} vs {loading_without_year:?}"
        );

        app.streams_loading = false;
        app.streams = make_versions(3);
        let out = versions_settled(&mut app, &ctx, size);
        assert!(
            count_text(&out, "2024  ·  3 versioni") >= 1,
            "\"2024  ·  3 versioni\" not painted after search at {size:?}"
        );

        app.streams = Vec::new();
        let out = versions_settled(&mut app, &ctx, size);
        assert!(
            count_text(&out, "2024  ·  0 versioni") >= 1,
            "\"2024  ·  0 versioni\" not painted after empty search at {size:?}"
        );
    }
}

#[test]
fn versions_window_rows_update_badges_and_filter() {
    let size = SIZES[0];
    let ctx = egui::Context::default();
    let mut s0 = sample_stream("Jellyfin", "Versione 1");
    s0.has_probed_media_streams = true;
    s0.probed_audio_langs = vec!["FR".into()];
    let mut s1 = sample_stream("Jellyfin", "Versione 2");
    s1.has_probed_media_streams = true;
    s1.probed_audio_langs = vec!["DE".into()];
    let (mut app, _) = versions_app_with(vec![s0, s1]);

    let out = versions_settled(&mut app, &ctx, size);
    assert_eq!(count_text(&out, "FR"), 1, "first badge before edit");
    assert_eq!(count_text(&out, "DE"), 1, "second badge before edit");

    // Changing a title in place must refresh its headline and meta line.
    app.streams[0].title = "Titolo Nuovo\nSeconda Riga".into();
    let out = versions_settled(&mut app, &ctx, size);
    assert_eq!(count_text(&out, "Titolo Nuovo"), 1, "edited title headline");
    assert_eq!(count_text(&out, "Seconda Riga"), 1, "edited title meta line");
    assert_eq!(count_text(&out, "Versione 1"), 0, "old title headline gone");

    app.streams[0].title = "Titolo Finale\nMeta Finale".into();
    let out = versions_settled(&mut app, &ctx, size);
    assert_eq!(count_text(&out, "Titolo Finale"), 1, "second edited headline");
    assert_eq!(count_text(&out, "Meta Finale"), 1, "second edited meta line");
    assert_eq!(count_text(&out, "Titolo Nuovo"), 0, "previous headline gone");
    assert_eq!(count_text(&out, "Seconda Riga"), 0, "previous meta line gone");
    app.streams[0].title = "Versione 1".into();

    // A version with an empty title shows its stream name.
    app.streams[1].title = String::new();
    let out = versions_settled(&mut app, &ctx, size);
    assert_eq!(count_text(&out, "Jellyfin"), 1, "empty title falls back to name");
    app.streams[1].title = "Versione 2".into();

    // Changing one language in place must refresh its badge.
    app.streams[0].probed_audio_langs = vec!["ES".into()];
    let out = versions_settled(&mut app, &ctx, size);
    assert_eq!(count_text(&out, "ES"), 1, "edited language badge");
    assert_eq!(count_text(&out, "FR"), 0, "old language badge gone");
    assert_eq!(count_text(&out, "DE"), 1, "other row badge kept");

    // Replacing the list with a same-length list shows the new badges.
    let mut n0 = sample_stream("Jellyfin", "Versione 1");
    n0.has_probed_media_streams = true;
    n0.probed_audio_langs = vec!["PT".into()];
    let mut n1 = sample_stream("Jellyfin", "Versione 2");
    n1.has_probed_media_streams = true;
    n1.probed_audio_langs = vec!["RU".into()];
    n1.probed_sub_langs = vec![
        "FR".into(),
        "DE".into(),
        "ES".into(),
        "PL".into(),
        "NL".into(),
        "RU".into(),
    ];
    app.streams = vec![n0, n1];
    let out = versions_settled(&mut app, &ctx, size);
    assert_eq!(count_text(&out, "PT"), 1, "new first row badge");
    assert_eq!(count_text(&out, "RU"), 1, "new second row badge");
    assert_eq!(count_text(&out, "ES"), 0, "old in-place badge gone");
    assert_eq!(count_text(&out, "FR"), 0, "old list badge gone");
    assert_eq!(count_text(&out, "DE"), 0, "old list badge gone");

    // Changing default_sub_lang changes which subtitle comes first.
    let comes_before = |out: &egui::FullOutput, a: &str, b: &str| -> bool {
        let ra = text_rect(out, a);
        let rb = text_rect(out, b);
        if (ra.top() - rb.top()).abs() > 0.5 {
            ra.top() < rb.top()
        } else {
            ra.left() < rb.left()
        }
    };
    for wanted in ["SUB FR", "SUB DE", "SUB ES", "SUB PL", "+2"] {
        assert_eq!(count_text(&out, wanted), 1, "subtitle badge {wanted:?} with IT");
    }
    assert!(
        comes_before(&out, "SUB FR", "SUB DE"),
        "FR must come before DE with default_sub_lang IT"
    );
    app.default_sub_lang = "DE".into();
    let out = versions_settled(&mut app, &ctx, size);
    assert!(
        comes_before(&out, "SUB DE", "SUB FR"),
        "DE must come before FR with default_sub_lang DE"
    );
    for wanted in ["SUB ES", "SUB PL", "+2"] {
        assert_eq!(count_text(&out, wanted), 1, "subtitle badge {wanted:?} with DE");
    }

    // Typing, changing and clearing a filter shows the right rows.
    app.versions_filter = "Versione 2".into();
    let out = versions_settled(&mut app, &ctx, size);
    assert_eq!(count_text(&out, "Copia"), 1, "filter keeps one row");
    assert_eq!(count_text(&out, "Versione 1"), 0, "non-matching row hidden");

    app.versions_filter = "Versione 1".into();
    let out = versions_settled(&mut app, &ctx, size);
    assert_eq!(count_text(&out, "Copia"), 1, "changed filter keeps one row");
    assert_eq!(count_text(&out, "Versione 2"), 0, "other non-matching row hidden");

    app.versions_filter.clear();
    let out = versions_settled(&mut app, &ctx, size);
    assert_eq!(count_text(&out, "Copia"), 2, "cleared filter shows both rows");
    assert_eq!(count_text(&out, "Versione 1"), 1, "first row back");
    assert_eq!(count_text(&out, "Versione 2"), 1, "second row back");

    // A filter kept while the list changes applies to the new list.
    app.versions_filter = "Versione 2".into();
    let out = versions_settled(&mut app, &ctx, size);
    assert_eq!(count_text(&out, "Copia"), 1, "filter matches old second row");
    let mut m0 = sample_stream("Jellyfin", "Versione 2 Nuova");
    m0.has_probed_media_streams = true;
    m0.probed_audio_langs = vec!["PT".into()];
    let mut m1 = sample_stream("Jellyfin", "Versione 3");
    m1.has_probed_media_streams = true;
    m1.probed_audio_langs = vec!["RU".into()];
    app.streams = vec![m0, m1];
    let out = versions_settled(&mut app, &ctx, size);
    assert_eq!(count_text(&out, "Copia"), 1, "kept filter keeps one new row");
    assert_eq!(
        count_text(&out, "Versione 2 Nuova"),
        1,
        "kept filter shows matching new row"
    );
    assert_eq!(
        count_text(&out, "Versione 3"),
        0,
        "kept filter hides non-matching new row"
    );
}
