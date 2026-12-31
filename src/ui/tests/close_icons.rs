use eframe::egui::{self, Color32, Pos2, Rect, Vec2};

use crate::theme;
use crate::types::CatalogItem;

use super::*;

fn sizes() -> [Vec2; 2] {
    [Vec2::new(1240.0, 760.0), Vec2::new(900.0, 560.0)]
}

fn home_ctx() -> egui::Context {
    let ctx = egui::Context::default();
    theme::load_fonts(&ctx);
    ctx
}

fn click_at(
    ctx: &egui::Context,
    size: Vec2,
    pos: Pos2,
    mut render: impl FnMut(&egui::Context),
) {
    let _ = run_frame(ctx, size, vec![egui::Event::PointerMoved(pos)], &mut render);
    for pressed in [true, false] {
        let _ = run_frame(
            ctx,
            size,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut render,
        );
    }
}

fn esc_frame(
    ctx: &egui::Context,
    size: Vec2,
    mut render: impl FnMut(&egui::Context),
) {
    let _ = run_frame(ctx, size, vec![key_event(egui::Key::Escape)], &mut render);
}

const ICON_LITERALS: [&str; 13] = [
    "<", ">", "X", "x", "×", "✕", "✖", "‹", "›", "«", "»", "←", "→",
];

fn is_icon_literal(value: &str) -> bool {
    ICON_LITERALS.contains(&value.trim())
}

/// Every string literal in `src` that is exactly one of the forbidden icon characters, with
/// its 1-based line number. Comments and char literals are skipped, escapes decoded.
fn scan_icon_literals(src: &str) -> Vec<(usize, String)> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut line = 1usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            let mut depth = 1usize;
            while i < chars.len() && depth > 0 {
                if chars[i] == '\n' {
                    line += 1;
                }
                if chars[i] == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == '/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        // Raw string literal: r"...", r#"..."# (also after a b/c prefix, which we skipped).
        if c == 'r' && i + 1 < chars.len() && (chars[i + 1] == '"' || chars[i + 1] == '#') {
            let mut j = i + 1;
            let mut hashes = 0usize;
            while j < chars.len() && chars[j] == '#' {
                hashes += 1;
                j += 1;
            }
            if j < chars.len() && chars[j] == '"' {
                let start_line = line;
                j += 1;
                let mut value = String::new();
                while j < chars.len() {
                    if chars[j] == '"' {
                        let mut k = j + 1;
                        let mut closing = 0usize;
                        while closing < hashes && k < chars.len() && chars[k] == '#' {
                            closing += 1;
                            k += 1;
                        }
                        if closing == hashes {
                            j = k;
                            break;
                        }
                    }
                    if chars[j] == '\n' {
                        line += 1;
                    }
                    value.push(chars[j]);
                    j += 1;
                }
                if is_icon_literal(&value) {
                    out.push((start_line, value));
                }
                i = j;
                continue;
            }
        }
        if c == '"' {
            let start_line = line;
            i += 1;
            let mut value = String::new();
            while i < chars.len() {
                let ch = chars[i];
                if ch == '\\' {
                    i += 1;
                    if i >= chars.len() {
                        break;
                    }
                    match chars[i] {
                        'n' => {
                            value.push('\n');
                            i += 1;
                        }
                        'r' => {
                            value.push('\r');
                            i += 1;
                        }
                        't' => {
                            value.push('\t');
                            i += 1;
                        }
                        '0' => {
                            value.push('\0');
                            i += 1;
                        }
                        '\\' => {
                            value.push('\\');
                            i += 1;
                        }
                        '"' => {
                            value.push('"');
                            i += 1;
                        }
                        '\'' => {
                            value.push('\'');
                            i += 1;
                        }
                        '\n' => {
                            line += 1;
                            i += 1;
                        }
                        'u' => {
                            let mut j = i + 1;
                            if j < chars.len() && chars[j] == '{' {
                                j += 1;
                                let mut hex = String::new();
                                while j < chars.len() && chars[j] != '}' {
                                    hex.push(chars[j]);
                                    j += 1;
                                }
                                if j < chars.len() {
                                    j += 1;
                                }
                                if let Ok(cp) = u32::from_str_radix(&hex, 16) {
                                    if let Some(decoded) = char::from_u32(cp) {
                                        value.push(decoded);
                                    }
                                }
                                i = j;
                            } else {
                                i += 1;
                            }
                        }
                        other => {
                            value.push(other);
                            i += 1;
                        }
                    }
                } else if ch == '"' {
                    i += 1;
                    break;
                } else {
                    if ch == '\n' {
                        line += 1;
                    }
                    value.push(ch);
                    i += 1;
                }
            }
            if is_icon_literal(&value) {
                out.push((start_line, value));
            }
            continue;
        }
        // Char literal, so a quote inside it is not taken for a string start.
        if c == '\'' {
            let j = i + 1;
            if j < chars.len() && chars[j] == '\\' {
                let mut k = j + 1;
                while k < chars.len() && k <= j + 12 && chars[k] != '\'' && chars[k] != '\n' {
                    k += 1;
                }
                if k < chars.len() && chars[k] == '\'' {
                    i = k + 1;
                    continue;
                }
            } else if j + 1 < chars.len()
                && chars[j + 1] == '\''
                && chars[j] != '\n'
                && chars[j] != '\''
            {
                i = j + 2;
                continue;
            }
            i += 1;
            continue;
        }
        i += 1;
    }
    out
}

#[test]
fn test_scanner_finds_icon_literals() {
    let sample = concat!(
        "let a = \">\";\n",
        "let b = \" X \";\n",
        "let c = \"X265\";\n",
        "// \"x\" in a line comment\n",
        "/* \"<\" in a block comment */\n",
        "let d = \"a\\\"X\\\"\";\n",
        "let e = '\\'';\n",
    );
    let hits = scan_icon_literals(sample);
    assert_eq!(
        hits,
        vec![(1, ">".to_string()), (2, " X ".to_string())],
        "scanner must find only the icon literals, got {hits:?}"
    );
}

#[test]
fn test_no_character_used_as_icon_anywhere_in_src() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    super::style_check::collect_rs_files(&root.join("src"), &mut files);
    let test_mods = super::style_check::widget_test_mods(root);
    let mut scanned: Vec<String> = Vec::new();
    let mut report: Vec<String> = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(root)
            .expect("source file under the project root")
            .to_string_lossy()
            .replace('\\', "/");
        if super::style_check::is_skipped(&rel, &test_mods) {
            continue;
        }
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        let tokens = super::style_check::tokenize(&source);
        let cfg_test_ranges = super::style_check::cfg_test_line_ranges(&tokens);
        let hits: Vec<(usize, String)> = scan_icon_literals(&source)
            .into_iter()
            .filter(|(line, _)| {
                !cfg_test_ranges
                    .iter()
                    .any(|&(start, end)| *line >= start && *line <= end)
            })
            .collect();
        scanned.push(rel.clone());
        for (line, lit) in hits {
            report.push(format!("{rel}:{line}: {lit:?}"));
        }
    }
    for known in [
        "src/ui/settings_view.rs",
        "src/ui/tmdb_filters_view.rs",
        "src/start_screen.rs",
        "src/widgets/player.rs",
    ] {
        assert!(
            scanned.iter().any(|rel| rel == known),
            "expected to read {known}, scanned {scanned:?}"
        );
    }
    assert!(
        report.is_empty(),
        "a character is used as an icon:\n{}",
        report.join("\n")
    );
}

#[derive(Clone)]
struct Segment {
    points: [Pos2; 2],
    width: f32,
}

#[derive(Clone)]
struct Disc {
    center: Pos2,
    radius: f32,
    fill: Color32,
}

fn collect_segments_and_discs(
    shape: &egui::epaint::Shape,
    segs: &mut Vec<Segment>,
    discs: &mut Vec<Disc>,
) {
    match shape {
        egui::epaint::Shape::LineSegment { points, stroke } => segs.push(Segment {
            points: *points,
            width: stroke.width,
        }),
        egui::epaint::Shape::Circle(c) => discs.push(Disc {
            center: c.center,
            radius: c.radius,
            fill: c.fill,
        }),
        egui::epaint::Shape::Vec(v) => {
            for inner in v {
                collect_segments_and_discs(inner, segs, discs);
            }
        }
        _ => {}
    }
}

fn segments_and_discs(out: &egui::FullOutput) -> (Vec<Segment>, Vec<Disc>) {
    let mut segs = Vec::new();
    let mut discs = Vec::new();
    for cs in &out.shapes {
        collect_segments_and_discs(&cs.shape, &mut segs, &mut discs);
    }
    (segs, discs)
}

/// The Close icon is two crossing diagonal segments of `ICON_PLAIN` size; its centre is the
/// centre of the 36 px hit square.
fn close_icon_center(out: &egui::FullOutput, label: &str) -> Pos2 {
    let (segs, _) = segments_and_discs(out);
    let leg = 0.48 * theme::ICON_PLAIN;
    let width = (theme::ICON_PLAIN * 0.07).clamp(1.4, 2.2);
    let mut centres: Vec<Pos2> = Vec::new();
    for s in segs {
        let dx = s.points[1].x - s.points[0].x;
        let dy = s.points[1].y - s.points[0].y;
        if (dx.abs() - leg).abs() > 0.05
            || (dy.abs() - leg).abs() > 0.05
            || (s.width - width).abs() > 0.05
        {
            continue;
        }
        let mid = Pos2::new(
            (s.points[0].x + s.points[1].x) * 0.5,
            (s.points[0].y + s.points[1].y) * 0.5,
        );
        if !centres
            .iter()
            .any(|c| (c.x - mid.x).abs() < 0.05 && (c.y - mid.y).abs() < 0.05)
        {
            centres.push(mid);
        }
    }
    assert_eq!(
        centres.len(),
        1,
        "{label}: expected one close icon, found {} at {centres:?}",
        centres.len()
    );
    centres[0]
}

fn assert_no_x_text(out: &egui::FullOutput, label: &str) {
    let (_, texts) = collect_output(out);
    let x_texts: Vec<String> = texts
        .iter()
        .filter(|t| t.text.trim() == "X")
        .map(|t| format!("{:?} at {:?}", t.text, t.rect))
        .collect();
    assert!(
        x_texts.is_empty(),
        "{label}: painted character X instead of the icon: {x_texts:?}"
    );
}

fn sheet_app(name: &str) -> StreamFastApp {
    let mut app = make_home_app(vec![], vec![]);
    let item = CatalogItem {
        id: "sheet_item".into(),
        media_type: "movie".into(),
        name: name.into(),
        ..Default::default()
    };
    app.items_by_id.insert(item.id.clone(), item);
    app.selected_item_id = Some("sheet_item".into());
    app.show_detail_modal = true;
    app
}

#[test]
fn test_four_windows_close_icons_close_only_their_window() {
    for size in sizes() {
        // Settings.
        {
            let ctx = home_ctx();
            let mut app = make_home_app(vec![], vec![]);
            app.show_settings_modal = true;
            app.show_detail_modal = true;
            app.show_versions_modal = true;
            let out = run_settled_frame(&ctx, size, |ctx| app.render_settings_modal(ctx));
            assert_no_x_text(&out, "settings");
            let center = close_icon_center(&out, "settings");
            click_at(&ctx, size, center, |ctx| app.render_settings_modal(ctx));
            assert!(!app.show_settings_modal, "settings close icon at {size:?}");
            assert!(app.show_detail_modal, "settings close left detail open");
            assert!(app.show_versions_modal, "settings close left versions open");

            app.show_settings_modal = true;
            let _ = run_frame(&ctx, size, vec![], |ctx| app.render_settings_modal(ctx));
            esc_frame(&ctx, size, |ctx| app.render_settings_modal(ctx));
            assert!(!app.show_settings_modal, "Esc must close settings");
        }
        // Open catalog.
        {
            let ctx = home_ctx();
            let mut app = make_home_app(vec![], vec![]);
            app.catalog_modal = Some(("cat".into(), "Catalogo".into()));
            app.show_detail_modal = true;
            app.show_versions_modal = true;
            let out = run_settled_frame(&ctx, size, |ctx| app.render_catalog_modal(ctx));
            assert_no_x_text(&out, "catalog");
            let center = close_icon_center(&out, "catalog");
            click_at(&ctx, size, center, |ctx| app.render_catalog_modal(ctx));
            assert!(app.catalog_modal.is_none(), "catalog close icon at {size:?}");
            assert!(app.show_detail_modal, "catalog close left detail open");
            assert!(app.show_versions_modal, "catalog close left versions open");

            app.catalog_modal = Some(("cat".into(), "Catalogo".into()));
            app.show_detail_modal = false;
            app.show_versions_modal = false;
            let _ = run_frame(&ctx, size, vec![], |ctx| app.render_catalog_modal(ctx));
            esc_frame(&ctx, size, |ctx| app.render_catalog_modal(ctx));
            assert!(app.catalog_modal.is_none(), "Esc must close catalog");
        }
        // Versions.
        {
            let ctx = home_ctx();
            let mut app = make_home_app(vec![], vec![]);
            app.show_versions_modal = true;
            app.show_detail_modal = true;
            app.show_settings_modal = true;
            let out = run_settled_frame(&ctx, size, |ctx| app.render_versions_modal(ctx));
            assert_no_x_text(&out, "versions");
            let center = close_icon_center(&out, "versions");
            click_at(&ctx, size, center, |ctx| app.render_versions_modal(ctx));
            assert!(!app.show_versions_modal, "versions close icon at {size:?}");
            assert!(app.show_detail_modal, "versions close left detail open");
            assert!(app.show_settings_modal, "versions close left settings open");

            app.show_versions_modal = true;
            let _ = run_frame(&ctx, size, vec![], |ctx| app.render_versions_modal(ctx));
            esc_frame(&ctx, size, |ctx| app.render_versions_modal(ctx));
            assert!(!app.show_versions_modal, "Esc must close versions");
        }
        // Title sheet.
        {
            let ctx = home_ctx();
            let mut app = sheet_app("Film Scheda");
            app.show_versions_modal = true;
            let out = run_settled_frame(&ctx, size, |ctx| app.render_detail_modal(ctx));
            assert_no_x_text(&out, "detail");
            let center = close_icon_center(&out, "detail");
            click_at(&ctx, size, center, |ctx| app.render_detail_modal(ctx));
            assert!(!app.show_detail_modal, "detail close icon at {size:?}");
            assert!(app.show_versions_modal, "detail close left versions open");

            let mut app = sheet_app("Film Scheda");
            let _ = run_frame(&ctx, size, vec![], |ctx| app.render_detail_modal(ctx));
            esc_frame(&ctx, size, |ctx| app.render_detail_modal(ctx));
            assert!(!app.show_detail_modal, "Esc must close the title sheet");
        }
        // The sheet close click never reaches the Home under it.
        {
            let ctx = home_ctx();
            let mut app = make_home_app(vec![("c0", "Film")], vec![("c0", vec![
                CatalogItem {
                    id: "under".into(),
                    media_type: "movie".into(),
                    name: "Sotto".into(),
                    ..Default::default()
                },
            ])]);
            let item = CatalogItem {
                id: "sheet_item".into(),
                media_type: "movie".into(),
                name: "Film Scheda".into(),
                ..Default::default()
            };
            app.items_by_id.insert(item.id.clone(), item);
            app.selected_item_id = Some("sheet_item".into());
            app.show_detail_modal = true;
            let out = run_settled_frame(&ctx, size, |ctx| app.draw_frame(ctx));
            let center = close_icon_center(&out, "sheet over home");
            click_at(&ctx, size, center, |ctx| app.draw_frame(ctx));
            let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
            assert!(!app.show_detail_modal, "sheet close at {size:?}");
            assert!(app.catalog_modal.is_none(), "click opened what is under the sheet");
            assert!(app.active_stream_idx.is_none(), "click started playback under the sheet");
            assert_eq!(app.view, View::Browse, "click changed the view under the sheet");
        }
    }
}

#[test]
fn test_sheet_close_icon_fits_and_takes_no_room() {
    let name = "Film Scheda";
    for size in sizes() {
        let ctx = home_ctx();
        let mut app = sheet_app(name);
        let out = run_settled_frame(&ctx, size, |ctx| app.render_detail_modal(ctx));
        let (rects, texts) = collect_output(&out);
        let sheet = rects
            .iter()
            .filter(|r| r.fill == theme::SURFACE && r.rect.width() > 300.0)
            .map(|r| r.rect)
            .max_by(|a, b| a.height().partial_cmp(&b.height()).unwrap())
            .unwrap_or_else(|| panic!("detail sheet not painted at {size:?}"));
        let header = rects
            .iter()
            .filter(|r| r.fill == theme::SURFACE_HOVER && r.rect.width() > 300.0)
            .map(|r| r.rect)
            .max_by(|a, b| a.width().partial_cmp(&b.width()).unwrap())
            .unwrap_or_else(|| panic!("detail header not painted at {size:?}"));
        let modal = theme::sheet_size(size);
        let bd_h = (modal.y * 0.42).clamp(210.0, 320.0 * theme::sheet_scale(modal.x));
        assert!(
            (header.height() - bd_h).abs() <= 0.5,
            "header height {} != bd_h {bd_h} at {size:?}",
            header.height()
        );

        let (_, discs) = segments_and_discs(&out);
        let disc: Vec<&Disc> = discs
            .iter()
            .filter(|d| d.fill == theme::PLAY_DISC && (d.radius - 18.0).abs() <= 0.01)
            .collect();
        assert_eq!(disc.len(), 1, "close disc at {size:?}");
        let expected_center = Pos2::new(header.right() - 30.0, header.top() + 30.0);
        assert!(
            (disc[0].center.x - expected_center.x).abs() <= 0.5
                && (disc[0].center.y - expected_center.y).abs() <= 0.5,
            "disc centre {:?} != {:?} at {size:?}",
            disc[0].center,
            expected_center
        );
        let center = close_icon_center(&out, "sheet");
        assert!(
            (center.x - disc[0].center.x).abs() <= 0.5
                && (center.y - disc[0].center.y).abs() <= 0.5,
            "close icon centre {center:?} != disc centre {:?} at {size:?}",
            disc[0].center
        );
        let square = Rect::from_center_size(center, Vec2::splat(theme::MIN_HIT));
        assert!(
            square.min.x >= sheet.min.x
                && square.min.y >= sheet.min.y
                && square.max.x <= sheet.max.x
                && square.max.y <= sheet.max.y,
            "close square {square:?} outside sheet {sheet:?} at {size:?}"
        );

        // Known header layout: CTA band at the header bottom, title at its top and the
        // Riproduci button one gap constant below the title; the icon takes no room.
        let title = texts
            .iter()
            .find(|t| t.text == name)
            .unwrap_or_else(|| panic!("sheet title not painted at {size:?}"));
        let title_top = header.bottom() - theme::SHEET_TITLE_TOP_FILM;
        assert!(
            (title.rect.top() - title_top).abs() <= 1.0,
            "title top {} != header bottom - {} ({}) at {size:?}",
            title.rect.top(),
            theme::SHEET_TITLE_TOP_FILM,
            title_top
        );
        let play = rects
            .iter()
            .find(|r| {
                r.fill == theme::BUTTON_LIGHT
                    && (r.rect.height() - theme::BUTTON_HEIGHT).abs() <= 0.5
            })
            .unwrap_or_else(|| panic!("Riproduci button not painted at {size:?}"));
        assert!(
            (play.rect.left() - (header.left() + theme::WINDOW_PAD)).abs() <= 0.5,
            "button left {} != header left + pad at {size:?}",
            play.rect.left()
        );
        let gap = theme::SHEET_TITLE_BUTTON_GAP;
        assert!(
            (play.rect.top() - (title.rect.bottom() + gap)).abs() <= 0.5,
            "button top {} != title bottom + {gap} ({}) at {size:?}",
            play.rect.top(),
            title.rect.bottom() + gap
        );
        assert!(
            play.rect.bottom() <= header.bottom() - 8.0 + 0.5,
            "button {:?} outside header {header:?} at {size:?}",
            play.rect
        );
        let meta = texts
            .iter()
            .find(|t| t.text == "Film")
            .unwrap_or_else(|| panic!("meta line not painted at {size:?}"));
        // Content after the header starts 12 px under the title block's bottom (the button),
        // unaffected by the icon.
        let below = play.rect.bottom() + theme::SHEET_HEADER_GAP;
        assert!(
            (meta.rect.top() - below).abs() <= 0.5,
            "meta top {} != button bottom + gap ({below}) at {size:?}",
            meta.rect.top()
        );
    }
}
