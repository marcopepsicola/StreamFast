use eframe::egui::{self, Color32, Pos2, Rect, Rounding, Vec2};

use crate::home_view::draw_poster_grid;
use crate::posters::ImageShelf;
use crate::theme;
use crate::types::CatalogItem;

use super::*;

fn sizes() -> [Vec2; 2] {
    [Vec2::new(1240.0, 760.0), Vec2::new(900.0, 560.0)]
}

fn home_ctx() -> egui::Context {
    let ctx = egui::Context::default();
    theme::load_fonts(&ctx);
    let _ = ctx.run(egui::RawInput::default(), |_| {});
    ctx
}

fn wheel(dy: f32) -> egui::Event {
    egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, dy),
        modifiers: egui::Modifiers::NONE,
    }
}

fn catalog_items(prefix: &str, count: usize) -> Vec<CatalogItem> {
    (0..count)
        .map(|i| {
            let id = format!("{prefix}{i:02}");
            poster_test_item(
                &id,
                "movie",
                &format!("Titolo {i:02}"),
                &format!("/p/{id}.png"),
            )
        })
        .collect()
}

fn catalog_app(prefix: &str, count: usize) -> StreamFastApp {
    let mut app = make_home_app(
        vec![("cat", "Catalogo")],
        vec![("cat", catalog_items(prefix, count))],
    );
    app.catalog_modal = Some(("cat".into(), "Catalogo".into()));
    app
}

fn modal_frame(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let out = run_frame(ctx, size, events, |ctx| app.render_catalog_modal(ctx));
    let _ = app.images.end_frame(false);
    out
}

fn settle_modal(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    frames: usize,
) -> egui::FullOutput {
    let mut out = modal_frame(app, ctx, size, vec![]);
    for _ in 1..frames.max(1) {
        out = modal_frame(app, ctx, size, vec![]);
    }
    out
}

fn browse_frame(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    run_frame(ctx, size, events, |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                app.render_browse(ui, ctx);
            });
    })
}

fn settle_browse(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    frames: usize,
) -> egui::FullOutput {
    let mut out = browse_frame(app, ctx, size, vec![]);
    for _ in 1..frames.max(1) {
        out = browse_frame(app, ctx, size, vec![]);
    }
    out
}

#[derive(Clone, Debug)]
struct PaintedLeafRect {
    rect: Rect,
    fill: Color32,
    rounding: Rounding,
    stroke: egui::Stroke,
}

fn leaf_rects(output: &egui::FullOutput) -> Vec<PaintedLeafRect> {
    fn walk(shape: &egui::epaint::Shape, clip: Rect, out: &mut Vec<PaintedLeafRect>) {
        match shape {
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, clip, out);
                }
            }
            egui::epaint::Shape::Rect(r) => out.push(PaintedLeafRect {
                rect: r.rect,
                fill: r.fill,
                rounding: r.rounding,
                stroke: r.stroke,
            }),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in &output.shapes {
        walk(&cs.shape, cs.clip_rect, &mut out);
    }
    out
}

#[derive(Clone, Debug)]
struct TextShape {
    text: String,
    rect: Rect,
    font: egui::FontId,
    color: Color32,
    rows: usize,
    clip: Rect,
}

fn text_shapes(output: &egui::FullOutput) -> Vec<TextShape> {
    fn walk(shape: &egui::epaint::Shape, clip: Rect, out: &mut Vec<TextShape>) {
        match shape {
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, clip, out);
                }
            }
            egui::epaint::Shape::Text(t) => {
                let (font, color) = t
                    .galley
                    .job
                    .sections
                    .first()
                    .map(|s| (s.format.font_id.clone(), s.format.color))
                    .unwrap_or_else(|| {
                        (
                            egui::FontId::proportional(14.0),
                            t.fallback_color,
                        )
                    });
                out.push(TextShape {
                    text: t.galley.job.text.clone(),
                    rect: Rect::from_min_size(t.pos, t.galley.size()),
                    font,
                    color,
                    rows: t.galley.rows.len(),
                    clip,
                });
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in &output.shapes {
        walk(&cs.shape, cs.clip_rect, &mut out);
    }
    out
}

fn modal_panel(output: &egui::FullOutput, size: Vec2) -> Rect {
    let (rects, _) = collect_output(output);
    rects
        .iter()
        .filter(|r| {
            r.fill.a() == 255
                && r.rect.width() > 200.0
                && r.rect.height() > 150.0
                && !(r.rect.width() >= size.x - 0.5 && r.rect.height() >= size.y - 0.5)
        })
        .map(|r| r.rect)
        .max_by(|a, b| a.area().partial_cmp(&b.area()).unwrap())
        .expect("modal panel not painted")
}

fn poster_rects(output: &egui::FullOutput, panel: Rect) -> Vec<Rect> {
    let (rects, _) = collect_output(output);
    rects
        .iter()
        .filter(|r| {
            let w = r.rect.width();
            let h = r.rect.height();
            w >= 80.0
                && w <= 300.0
                && h >= 120.0
                && h <= 460.0
                && (w / h - 2.0 / 3.0).abs() < 0.05
                && r.rect.right() <= panel.right() + 0.5
                && r.rect.left() >= panel.left() - 0.5
                && r.rect.bottom() > panel.top()
                && r.rect.top() < panel.bottom()
        })
        .map(|r| r.rect)
        .collect()
}

/// Scroll bar shapes: thin, tall painted rectangles inside the panel.
fn bar_rects(output: &egui::FullOutput, panel: Rect) -> Vec<PaintedLeafRect> {
    leaf_rects(output)
        .into_iter()
        .filter(|r| {
            let w = r.rect.width();
            let h = r.rect.height();
            w > 0.5
                && w <= 16.0
                && h >= 20.0
                && r.rect.left() >= panel.left() - 0.5
                && r.rect.right() <= panel.right() + 0.5
                && r.rect.top() >= panel.top() - 0.5
                && r.rect.bottom() <= panel.bottom() + 0.5
        })
        .collect()
}

fn inside(inner: Rect, outer: Rect, tol: f32) -> bool {
    inner.min.x >= outer.min.x - tol
        && inner.max.x <= outer.max.x + tol
        && inner.min.y >= outer.min.y - tol
        && inner.max.y <= outer.max.y + tol
}

fn check_bar_clear_of_posters(out: &egui::FullOutput, size: Vec2, label: &str) {
    let panel = modal_panel(out, size);
    let posters = poster_rects(out, panel);
    assert!(
        !posters.is_empty(),
        "{label}: no poster rectangles painted in the catalog at {size:?}"
    );
    let bars = bar_rects(out, panel);
    assert!(
        bars.len() >= 2,
        "{label}: scroll bar track and handle not both painted at {size:?}: {bars:?}"
    );
    for bar in &bars {
        assert!(
            inside(bar.rect, panel, 0.5),
            "{label}: scroll bar {bar:?} outside panel {panel:?} at {size:?}"
        );
        for poster in &posters {
            assert!(
                !bar.rect.intersect(*poster).is_positive(),
                "{label}: scroll bar {:?} overlaps poster {:?} at {size:?}",
                bar.rect,
                poster
            );
        }
    }
}

// A. the open catalog scroll bar touches no poster, at the top and scrolled.
#[test]
fn test_open_catalog_scroll_bar_overlaps_no_poster() {
    for size in sizes() {
        let ctx = home_ctx();
        let mut app = catalog_app("cat", 40);
        let out = settle_modal(&mut app, &ctx, size, 6);
        let panel = modal_panel(&out, size);
        // Take the bar's place from the painted shapes: its dormant track is the tallest
        // thin rectangle, and the pointer goes over it.
        let rest_bars = bar_rects(&out, panel);
        assert!(
            !rest_bars.is_empty(),
            "scroll bar not painted at rest at {size:?}"
        );
        let track = rest_bars
            .iter()
            .max_by(|a, b| a.rect.height().partial_cmp(&b.rect.height()).unwrap())
            .unwrap();
        let pointer = track.rect.center();
        let mut out = modal_frame(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(pointer)],
        );
        for _ in 0..30 {
            out = modal_frame(&mut app, &ctx, size, vec![]);
        }
        check_bar_clear_of_posters(&out, size, "top");

        for _ in 0..6 {
            let _ = modal_frame(
                &mut app,
                &ctx,
                size,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -80.0),
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        for _ in 0..8 {
            out = modal_frame(&mut app, &ctx, size, vec![]);
        }
        check_bar_clear_of_posters(&out, size, "scrolled");
    }
}

fn expected_panel(size: Vec2) -> Rect {
    let modal_w = (size.x - theme::CATALOG_MARGIN_X)
        .clamp(
            theme::CATALOG_MIN_W,
            theme::CATALOG_MAX_W.max(size.x * theme::CATALOG_SCREEN_W),
        )
        .min((size.x - theme::CATALOG_SCREEN_MARGIN).max(theme::CATALOG_SCREEN_MIN));
    let modal_h = (size.y - theme::CATALOG_MARGIN_Y)
        .clamp(
            theme::CATALOG_MIN_H,
            theme::CATALOG_MAX_H.max(size.y * theme::CATALOG_SCREEN_H),
        )
        .min((size.y - theme::CATALOG_SCREEN_MARGIN).max(theme::CATALOG_SCREEN_MIN));
    Rect::from_center_size(
        Rect::from_min_size(Pos2::ZERO, size).center(),
        Vec2::new(modal_w, modal_h),
    )
}

fn caption_rect(out: &egui::FullOutput, expected: &str) -> Rect {
    text_shapes(out)
        .into_iter()
        .find(|t| t.text == expected)
        .unwrap_or_else(|| panic!("caption {expected:?} not painted"))
        .rect
}

fn list_area(panel: Rect, caption: Rect) -> Rect {
    Rect::from_min_max(
        Pos2::new(panel.left() + theme::WINDOW_PAD, caption.bottom() + theme::CATALOG_CAPTION_GAP),
        Pos2::new(panel.right() - theme::WINDOW_PAD, panel.bottom() - theme::WINDOW_PAD),
    )
}

fn all_leaves(output: &egui::FullOutput) -> Vec<(egui::epaint::Shape, Rect)> {
    fn walk(
        shape: &egui::epaint::Shape,
        clip: Rect,
        out: &mut Vec<(egui::epaint::Shape, Rect)>,
    ) {
        match shape {
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, clip, out);
                }
            }
            other => out.push((other.clone(), clip)),
        }
    }
    let mut out = Vec::new();
    for cs in &output.shapes {
        walk(&cs.shape, cs.clip_rect, &mut out);
    }
    out
}

fn check_panel_clip(
    out: &egui::FullOutput,
    panel: Rect,
    list_top: f32,
    seen: &mut (bool, bool),
    label: &str,
) {
    for (shape, clip) in all_leaves(out) {
        if let egui::epaint::Shape::Rect(r) = &shape {
            if r.fill == theme::SCRIM {
                continue;
            }
            if (r.rect.left() - panel.left()).abs() <= 0.6
                && (r.rect.right() - panel.right()).abs() <= 0.6
                && (r.rect.top() - panel.top()).abs() <= 0.6
                && (r.rect.bottom() - panel.bottom()).abs() <= 0.6
            {
                continue;
            }
        }
        let shape_rect = shape.visual_bounding_rect();
        let drawn = shape_rect.intersect(clip);
        if drawn.width() <= 0.0 || drawn.height() <= 0.0 {
            continue;
        }
        assert!(
            inside(drawn, panel, 0.5),
            "{label}: shape drawn past the catalog panel: {drawn:?} vs {panel:?}"
        );
        if shape_rect.max.y > list_top + 0.5 {
            assert!(
                drawn.min.y >= list_top - 0.5,
                "{label}: scrolling content drawn above the list area: {drawn:?} vs {list_top}"
            );
        }
        if let egui::epaint::Shape::Rect(r) = &shape {
            let w = r.rect.width();
            let h = r.rect.height();
            if w >= 80.0
                && w <= 300.0
                && h >= 120.0
                && h <= 460.0
                && (w / h - 2.0 / 3.0).abs() < 0.05
            {
                let visible = r.rect.intersect(clip);
                if visible.is_positive() {
                    if r.rect.top() < clip.top() - 0.5 {
                        seen.0 = true;
                    }
                    if r.rect.bottom() > clip.bottom() + 0.5 {
                        seen.1 = true;
                    }
                }
            }
        }
    }
}

fn local_text_pos(out: &egui::FullOutput, wanted: &str, area: Rect) -> Option<Pos2> {
    text_shapes(out)
        .into_iter()
        .find(|t| {
            t.text == wanted
                && t.rect.intersect(area).is_positive()
                && t.rect.intersect(t.clip).is_positive()
        })
        .map(|t| t.rect.min)
}

fn click_modal(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    pos: Pos2,
) -> egui::FullOutput {
    let _ = modal_frame(app, ctx, size, vec![egui::Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        let _ = modal_frame(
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
    modal_frame(app, ctx, size, vec![])
}

// B. the open catalog window: borderless, clipped, reaches the end, full height,
// grows with the window, and shows loading, error and empty.
#[test]
fn test_open_catalog_window_look_and_states() {
    for size in sizes() {
        let expected = expected_panel(size);

        // Borderless at rest, square scrim, full panel, caption, scroll to the end.
        let ctx = home_ctx();
        let mut app = catalog_app("cat", 60);
        let out = settle_modal(&mut app, &ctx, size, 6);
        for leaf in leaf_rects(&out) {
            assert!(
                leaf.stroke.width <= 0.0 || leaf.stroke.color.a() == 0,
                "catalog has a visible stroke at rest at {size:?}: {:?}",
                leaf.rect
            );
        }
        let scrim = leaf_rects(&out)
            .into_iter()
            .find(|r| r.rect.width() >= size.x - 0.5 && r.rect.height() >= size.y - 0.5)
            .expect("scrim painted");
        assert_eq!(scrim.fill, theme::SCRIM);
        assert_eq!(scrim.rounding, Rounding::same(theme::SQUARE));

        let panel = modal_panel(&out, size);
        assert!(
            inside(panel, expected, 1.0) && inside(expected, panel, 1.0),
            "panel {panel:?} != expected {expected:?} at {size:?}"
        );
        let caption = caption_rect(&out, "(60 titoli)");
        let list = list_area(panel, caption);
        assert!(
            (list.bottom() - (panel.bottom() - theme::WINDOW_PAD)).abs() <= 0.5,
            "list area does not reach the panel's inner bottom at {size:?}"
        );

        let pointer = list.center();
        let mut out = modal_frame(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(pointer)],
        );
        let list_top = list.top();
        let mut seen = (false, false);
        check_panel_clip(&out, panel, list_top, &mut seen, "start");
        let mut reached = local_text_pos(&out, "Titolo 59", list).is_some();
        for _ in 0..600 {
            if reached {
                break;
            }
            let w = modal_frame(&mut app, &ctx, size, vec![wheel(-40.0)]);
            check_panel_clip(&w, panel, list_top, &mut seen, "wheel");
            reached = local_text_pos(&w, "Titolo 59", list).is_some();
            out = w;
            for _ in 0..8 {
                out = modal_frame(&mut app, &ctx, size, vec![]);
                check_panel_clip(&out, panel, list_top, &mut seen, "scroll");
                if local_text_pos(&out, "Titolo 59", list).is_some() {
                    reached = true;
                }
            }
        }
        assert!(reached, "last title never reached at {size:?}");
        assert!(
            seen.0 && seen.1,
            "a card never crossed the top and bottom list edges while scrolling at {size:?}: {seen:?}"
        );

        // Click the last card: it is in the last column for both sizes (59 % cols == cols - 1).
        let text_rect = text_shapes(&out)
            .into_iter()
            .find(|t| t.text == "Titolo 59")
            .unwrap()
            .rect;
        let _ = click_modal(&mut app, &ctx, size, text_rect.center());
        assert_eq!(
            app.selected_item_id.as_deref(),
            Some("cat59"),
            "click on the last-column card did not open its sheet at {size:?}"
        );
        assert!(app.show_detail_modal);

        // Few titles: the panel has the same full rect.
        let ctx = home_ctx();
        let mut app = catalog_app("few", 2);
        let out = settle_modal(&mut app, &ctx, size, 6);
        let few_panel = modal_panel(&out, size);
        assert!(
            inside(few_panel, expected, 1.0) && inside(expected, few_panel, 1.0),
            "few-titles panel {few_panel:?} != {expected:?} at {size:?}"
        );
        caption_rect(&out, "(2 titoli)");

        // Loading, error and empty keep the same panel rect and show no caption.
        let ctx = home_ctx();
        let mut app = make_home_app(vec![("cat", "Catalogo")], vec![]);
        app.catalog_modal = Some(("cat".into(), "Catalogo".into()));
        let out = settle_modal(&mut app, &ctx, size, 6);
        let loading_panel = modal_panel(&out, size);
        assert!(inside(loading_panel, expected, 1.0));
        let texts = text_shapes(&out);
        let loading = texts
            .iter()
            .find(|t| t.text == "Caricamento cataloghi...")
            .expect("catalog loading message");
        assert_eq!(loading.color, theme::TEXT_MUTED);
        assert!((loading.font.size - theme::FONT_BODY).abs() <= 0.5);
        assert!(
            !texts.iter().any(|t| t.text.ends_with(" titoli)")),
            "caption painted without titles at {size:?}"
        );

        let ctx = home_ctx();
        let mut app = make_home_app(vec![("cat", "Catalogo")], vec![]);
        app.catalog_modal = Some(("cat".into(), "Catalogo".into()));
        app.catalog_errors.insert("cat".into(), "Non risponde.".into());
        let out = settle_modal(&mut app, &ctx, size, 6);
        let error_panel = modal_panel(&out, size);
        assert!(inside(error_panel, expected, 1.0));
        let texts = text_shapes(&out);
        let err = texts
            .iter()
            .find(|t| t.text == "Impossibile caricare il catalogo \"Catalogo\". Non risponde.")
            .expect("catalog error message");
        assert_eq!(err.color, theme::ERROR);
        assert!((err.font.size - theme::FONT_BODY).abs() <= 0.5);
        assert!((err.rect.left() - (error_panel.left() + theme::WINDOW_PAD)).abs() <= 0.5);

        let ctx = home_ctx();
        let mut app = make_home_app(vec![("cat", "Catalogo")], vec![("cat", vec![])]);
        app.catalog_modal = Some(("cat".into(), "Catalogo".into()));
        let out = settle_modal(&mut app, &ctx, size, 6);
        let empty_panel = modal_panel(&out, size);
        assert!(inside(empty_panel, expected, 1.0));
        let texts = text_shapes(&out);
        let empty = texts
            .iter()
            .find(|t| t.text == "Nessun risultato trovato.")
            .expect("catalog empty message");
        assert_eq!(empty.color, theme::TEXT_MUTED);
        assert!((empty.font.size - theme::FONT_BODY).abs() <= 0.5);
        assert!((empty.rect.left() - (empty_panel.left() + theme::WINDOW_PAD)).abs() <= 0.5);
        assert!(
            !texts.iter().any(|t| t.text.ends_with(" titoli)")),
            "caption painted without titles at {size:?}"
        );
    }

    // Growing the app window from 900x560 to 1240x760 gives the same panel as opening there.
    let small = Vec2::new(900.0, 560.0);
    let big = Vec2::new(1240.0, 760.0);
    let ctx = home_ctx();
    let mut app = catalog_app("grow", 60);
    let _ = settle_modal(&mut app, &ctx, small, 6);
    let mut out = modal_frame(&mut app, &ctx, big, vec![]);
    for _ in 0..5 {
        out = modal_frame(&mut app, &ctx, big, vec![]);
    }
    let grown = modal_panel(&out, big);
    let ctx2 = home_ctx();
    let mut fresh = catalog_app("grow", 60);
    let out2 = settle_modal(&mut fresh, &ctx2, big, 6);
    let opened = modal_panel(&out2, big);
    assert!(
        inside(grown, opened, 1.0) && inside(opened, grown, 1.0),
        "grown panel {grown:?} != opened-at-big panel {opened:?}"
    );
}

// C. the page titles share left edge, top, font size, family and colour.
#[test]
fn test_page_titles_share_look() {
    for size in sizes() {
        let ctx = home_ctx();
        let bold = theme::bold_family(&ctx);

        let mut film_app = make_home_app(vec![], vec![]);
        film_app.nav = NavFilter::Movies;
        let film_out = settle_browse(&mut film_app, &ctx, size, 4);
        let film = text_shapes(&film_out)
            .into_iter()
            .find(|t| t.text == "Film")
            .expect("Film title painted");

        let mut series_app = make_home_app(vec![], vec![]);
        series_app.nav = NavFilter::Series;
        let series_out = settle_browse(&mut series_app, &ctx, size, 4);
        let series = text_shapes(&series_out)
            .into_iter()
            .find(|t| t.text == "Serie TV")
            .expect("Serie TV title painted");

        let mut search_app = make_home_app(vec![], vec![]);
        search_app.search_submitted = "prova".into();
        let search_out = settle_browse(&mut search_app, &ctx, size, 4);
        let search = text_shapes(&search_out)
            .into_iter()
            .find(|t| t.text == "Risultati per \"prova\"")
            .expect("search title painted");

        let pad = theme::page_padding(size.x);
        for (label, title) in [("Film", &film), ("Serie TV", &series), ("search", &search)] {
            assert!(
                (title.rect.left() - pad).abs() <= 0.5,
                "{label} title left {} != pad {pad} at {size:?}",
                title.rect.left()
            );
            assert!(
                (title.font.size - theme::FONT_HERO_TITLE_LONG).abs() <= 0.5,
                "{label} title size {} != FONT_HERO_TITLE_LONG at {size:?}",
                title.font.size
            );
            assert_eq!(title.font.family, bold, "{label} title family at {size:?}");
            assert_eq!(title.color, theme::TEXT_PRIMARY, "{label} title colour at {size:?}");
        }
        for (other_label, other) in [("Serie TV", &series), ("search", &search)] {
            assert!(
                (other.rect.top() - film.rect.top()).abs() <= 0.5,
                "{other_label} title top {} != Film title top {} at {size:?}",
                other.rect.top(),
                film.rect.top()
            );
            assert!(
                (other.rect.left() - film.rect.left()).abs() <= 0.5,
                "{other_label} title left != Film title left at {size:?}"
            );
            assert_eq!(other.font.size, film.font.size);
            assert_eq!(other.font.family, film.font.family);
            assert_eq!(other.color, film.color);
        }
    }
}

fn check_page_message(
    out: &egui::FullOutput,
    text: &str,
    pad: f32,
    right_edge: f32,
    kind_color: Color32,
    loading: bool,
    label: &str,
) -> TextShape {
    let texts = text_shapes(out);
    let t = texts
        .iter()
        .find(|t| t.text == text)
        .unwrap_or_else(|| {
            panic!(
                "{label}: message {text:?} not painted: {:?}",
                texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
            )
        });
    let want_left = if loading {
        pad + theme::SPINNER + theme::SPINNER_GAP
    } else {
        pad
    };
    assert!(
        (t.rect.left() - want_left).abs() <= 0.6,
        "{label}: message left {} != {want_left} ({text:?})",
        t.rect.left()
    );
    assert!(
        (t.font.size - theme::FONT_BODY).abs() <= 0.5,
        "{label}: message size {} != FONT_BODY ({text:?})",
        t.font.size
    );
    assert_eq!(t.color, kind_color, "{label}: message colour ({text:?})");
    assert!(
        t.rect.right() <= right_edge + 0.5,
        "{label}: message right {} past {right_edge} ({text:?})",
        t.rect.right()
    );
    t.clone()
}

// D. messages in every page keep the page margin, FONT_BODY and their kind's colour;
// a long error wraps inside both margins.
#[test]
fn test_page_messages_look_and_wrap() {
    for size in sizes() {
        let pad = theme::page_padding(size.x);
        let right = size.x - pad;

        // Home: loading and resume error.
        let ctx = home_ctx();
        let mut app = make_home_app(vec![("c", "Cat")], vec![]);
        app.manifest_loading = true;
        let out = settle_browse(&mut app, &ctx, size, 4);
        check_page_message(
            &out,
            "Caricamento cataloghi...",
            pad,
            right,
            theme::TEXT_MUTED,
            true,
            "Home loading",
        );

        let ctx = home_ctx();
        let mut app = make_home_app(vec![("c", "Cat")], vec![]);
        app.resume_error = Some("Impossibile caricare Continua a guardare.".into());
        let out = settle_browse(&mut app, &ctx, size, 4);
        check_page_message(
            &out,
            "Impossibile caricare Continua a guardare.",
            pad,
            right,
            theme::ERROR,
            false,
            "Home error",
        );

        // Film: loading, error, empty, long error.
        let ctx = home_ctx();
        let mut app = make_catalogs_app();
        app.nav = NavFilter::Movies;
        let out = settle_browse(&mut app, &ctx, size, 4);
        check_page_message(
            &out,
            "Caricamento cataloghi...",
            pad,
            right,
            theme::TEXT_MUTED,
            true,
            "Film loading",
        );

        let ctx = home_ctx();
        let mut app = make_catalogs_app();
        app.nav = NavFilter::Movies;
        let long = format!("Non risponde. {}", "Parola lunga ".repeat(120));
        send_catalog(&mut app, &ctx, "movies", Err("Irraggiungibile.".into()));
        send_catalog(&mut app, &ctx, "new", Err(long.clone()));
        let out = settle_browse(&mut app, &ctx, size, 4);
        check_page_message(
            &out,
            "Impossibile caricare il catalogo \"Film popolari\". Irraggiungibile.",
            pad,
            right,
            theme::ERROR,
            false,
            "Film error",
        );
        let long_text = format!("Impossibile caricare il catalogo \"Film nuovi\". {long}");
        let wrapped = check_page_message(
            &out,
            &long_text,
            pad,
            right,
            theme::ERROR,
            false,
            "Film long error",
        );
        assert!(
            wrapped.rows > 1,
            "long Film error did not wrap at {size:?}: rows {}",
            wrapped.rows
        );

        let ctx = home_ctx();
        let mut app = make_catalogs_app();
        app.nav = NavFilter::Movies;
        send_catalog(&mut app, &ctx, "movies", Ok(vec![]));
        send_catalog(&mut app, &ctx, "new", Ok(vec![]));
        let out = settle_browse(&mut app, &ctx, size, 4);
        check_page_message(
            &out,
            "Nessun film disponibile nei cataloghi caricati.",
            pad,
            right,
            theme::TEXT_MUTED,
            false,
            "Film empty",
        );

        // Serie: loading, error, empty.
        let ctx = home_ctx();
        let mut app = make_catalogs_app();
        app.nav = NavFilter::Series;
        let out = settle_browse(&mut app, &ctx, size, 4);
        check_page_message(
            &out,
            "Caricamento cataloghi...",
            pad,
            right,
            theme::TEXT_MUTED,
            true,
            "Serie loading",
        );

        let ctx = home_ctx();
        let mut app = make_catalogs_app();
        app.nav = NavFilter::Series;
        send_catalog(&mut app, &ctx, "series", Err("Non risponde.".into()));
        let out = settle_browse(&mut app, &ctx, size, 4);
        check_page_message(
            &out,
            "Impossibile caricare il catalogo \"Serie popolari\". Non risponde.",
            pad,
            right,
            theme::ERROR,
            false,
            "Serie error",
        );

        let ctx = home_ctx();
        let mut app = make_catalogs_app();
        app.nav = NavFilter::Series;
        send_catalog(&mut app, &ctx, "series", Ok(vec![]));
        let out = settle_browse(&mut app, &ctx, size, 4);
        check_page_message(
            &out,
            "Nessuna serie disponibile nei cataloghi caricati.",
            pad,
            right,
            theme::TEXT_MUTED,
            false,
            "Serie empty",
        );

        // Search: loading, error, empty, long error.
        let ctx = home_ctx();
        let mut app = make_home_app(vec![], vec![]);
        app.search_submitted = "prova".into();
        app.search_loading = true;
        let out = settle_browse(&mut app, &ctx, size, 4);
        check_page_message(
            &out,
            "Ricerca in corso...",
            pad,
            right,
            theme::TEXT_MUTED,
            true,
            "search loading",
        );

        let ctx = home_ctx();
        let mut app = make_home_app(vec![], vec![]);
        app.search_submitted = "prova".into();
        let long = "Errore di ricerca molto lungo ".repeat(40);
        app.search_error = Some(long.clone());
        let out = settle_browse(&mut app, &ctx, size, 4);
        let wrapped = check_page_message(
            &out,
            &long,
            pad,
            right,
            theme::ERROR,
            false,
            "search long error",
        );
        assert!(
            wrapped.rows > 1,
            "long search error did not wrap at {size:?}: rows {}",
            wrapped.rows
        );

        let ctx = home_ctx();
        let mut app = make_home_app(vec![], vec![]);
        app.search_submitted = "prova".into();
        let out = settle_browse(&mut app, &ctx, size, 4);
        check_page_message(
            &out,
            "Nessun risultato trovato.",
            pad,
            right,
            theme::TEXT_MUTED,
            false,
            "search empty",
        );

        // Open catalog: its messages start at its own inner edge.
        let panel = expected_panel(size);
        let inner_left = panel.left() + theme::WINDOW_PAD;
        let inner_right = panel.right() - theme::WINDOW_PAD;
        let ctx = home_ctx();
        let mut app = make_home_app(vec![("cat", "Catalogo")], vec![]);
        app.catalog_modal = Some(("cat".into(), "Catalogo".into()));
        let out = settle_modal(&mut app, &ctx, size, 6);
        check_page_message(
            &out,
            "Caricamento cataloghi...",
            inner_left,
            inner_right,
            theme::TEXT_MUTED,
            true,
            "catalog loading",
        );

        let ctx = home_ctx();
        let mut app = make_home_app(vec![("cat", "Catalogo")], vec![]);
        app.catalog_modal = Some(("cat".into(), "Catalogo".into()));
        let long = format!("Non risponde. {}", "Parola lunga ".repeat(120));
        app.catalog_errors.insert("cat".into(), long.clone());
        let out = settle_modal(&mut app, &ctx, size, 6);
        let wrapped = check_page_message(
            &out,
            &format!("Impossibile caricare il catalogo \"Catalogo\". {long}"),
            inner_left,
            inner_right,
            theme::ERROR,
            false,
            "catalog long error",
        );
        assert!(
            wrapped.rows > 1,
            "long catalog error did not wrap at {size:?}: rows {}",
            wrapped.rows
        );

        let ctx = home_ctx();
        let mut app = make_home_app(vec![("cat", "Catalogo")], vec![("cat", vec![])]);
        app.catalog_modal = Some(("cat".into(), "Catalogo".into()));
        let out = settle_modal(&mut app, &ctx, size, 6);
        check_page_message(
            &out,
            "Nessun risultato trovato.",
            inner_left,
            inner_right,
            theme::TEXT_MUTED,
            false,
            "catalog empty",
        );
    }
}

fn visible_titles(out: &egui::FullOutput) -> Vec<(String, Pos2)> {
    visible_texts_with_pos(out)
        .into_iter()
        .filter(|(t, _)| t.starts_with("Film ") || t.starts_with("Catalogo "))
        .collect()
}

fn scroll_browse_to_offset(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    delta: f32,
) -> egui::FullOutput {
    let pointer = Pos2::new(size.x * 0.5, size.y * 0.5);
    let _ = browse_frame(app, ctx, size, vec![egui::Event::PointerMoved(pointer)]);
    let mut out = browse_frame(
        app,
        ctx,
        size,
        vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, -delta),
            modifiers: egui::Modifiers::NONE,
        }],
    );
    for _ in 0..12 {
        out = browse_frame(app, ctx, size, vec![]);
    }
    out
}

fn same_title_still(before: &[(String, Pos2)], after: &[(String, Pos2)], label: &str) {
    let mut checked = 0;
    for (text, pos) in before {
        if let Some((_, now)) = after.iter().find(|(t, _)| t == text) {
            assert!(
                (now.y - pos.y).abs() <= 1.0,
                "{label}: {text:?} moved from y {} to {}",
                pos.y,
                now.y
            );
            checked += 1;
        }
    }
    assert!(checked > 0, "{label}: no title visible before and after");
}

// E. messages coming or going keep the page still.
#[test]
fn test_message_changes_keep_the_page_still() {
    let size = Vec2::new(1240.0, 760.0);

    // Film at the very end while "Caricamento altri titoli..." shows, then the last
    // catalog answers with nothing: the posters do not move.
    {
        let ctx = home_ctx();
        let mut app = make_catalogs_app();
        app.nav = NavFilter::Movies;
        let films: Vec<CatalogItem> = (0..60)
            .map(|i| make_resume_card_item(&format!("m{i:02}"), "movie", &format!("Film {i:02}")))
            .collect();
        send_catalog(&mut app, &ctx, "movies", Ok(films));
        let pointer = Pos2::new(size.x * 0.5, size.y * 0.5);
        let _ = browse_frame(&mut app, &ctx, size, vec![egui::Event::PointerMoved(pointer)]);
        for _ in 0..3 {
            let _ = browse_frame(
                &mut app,
                &ctx,
                size,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -100000.0),
                    modifiers: egui::Modifiers::NONE,
                }],
            );
            for _ in 0..10 {
                let _ = browse_frame(&mut app, &ctx, size, vec![]);
            }
        }
        let mut out = browse_frame(&mut app, &ctx, size, vec![]);
        for _ in 0..10 {
            out = browse_frame(&mut app, &ctx, size, vec![]);
        }
        let texts = text_shapes(&out);
        assert!(
            texts.iter().any(|t| t.text == "Caricamento altri titoli..."),
            "loading-more indicator not shown at the end"
        );
        let before = visible_titles(&out);
        assert!(!before.is_empty(), "no film title visible at the end");
        assert!(
            before.iter().any(|(t, _)| t == "Film 59"),
            "last film not visible at the end: {before:?}"
        );
        send_catalog(&mut app, &ctx, "new", Ok(vec![]));
        let mut after_out = browse_frame(&mut app, &ctx, size, vec![]);
        for _ in 0..6 {
            after_out = browse_frame(&mut app, &ctx, size, vec![]);
        }
        let after_texts = text_shapes(&after_out);
        assert!(
            !after_texts
                .iter()
                .any(|t| t.text == "Caricamento altri titoli..."),
            "loading-more indicator did not go"
        );
        let after = visible_titles(&after_out);
        same_title_still(&before, &after, "Film end message gone");
    }

    // Home scrolled past the loading block when it goes: same title, same place.
    {
        let ctx = home_ctx();
        let catalogs: Vec<(&str, &str)> = (0..8)
            .map(|i| match i {
                0 => ("c0", "Catalogo 0"),
                1 => ("c1", "Catalogo 1"),
                2 => ("c2", "Catalogo 2"),
                3 => ("c3", "Catalogo 3"),
                4 => ("c4", "Catalogo 4"),
                5 => ("c5", "Catalogo 5"),
                6 => ("c6", "Catalogo 6"),
                _ => ("c7", "Catalogo 7"),
            })
            .collect();
        let mut app = make_home_app(catalogs, vec![]);
        app.manifest_loading = true;
        let _ = settle_browse(&mut app, &ctx, size, 4);
        let out = scroll_browse_to_offset(&mut app, &ctx, size, 300.0);
        assert!(
            !visible_texts_with_pos(&out)
                .iter()
                .any(|(t, _)| t == "Caricamento cataloghi..."),
            "Home loading block still visible after scrolling past it"
        );
        assert!(
            app.hero_item().is_none(),
            "no banner may appear in the Home still test"
        );
        let before = visible_titles(&out);
        assert!(!before.is_empty(), "no Home row title visible");
        app.manifest_loading = false;
        let mut after_out = browse_frame(&mut app, &ctx, size, vec![]);
        for _ in 0..6 {
            after_out = browse_frame(&mut app, &ctx, size, vec![]);
        }
        assert!(
            !text_shapes(&after_out)
                .iter()
                .any(|t| t.text == "Caricamento cataloghi..."),
            "Home loading block did not go"
        );
        let after = visible_titles(&after_out);
        same_title_still(&before, &after, "Home loading block gone");
    }

    // Home scrolled past the resume error when it goes: same title, same place.
    {
        let ctx = home_ctx();
        let catalogs: Vec<(&str, &str)> = (0..8)
            .map(|i| match i {
                0 => ("c0", "Catalogo 0"),
                1 => ("c1", "Catalogo 1"),
                2 => ("c2", "Catalogo 2"),
                3 => ("c3", "Catalogo 3"),
                4 => ("c4", "Catalogo 4"),
                5 => ("c5", "Catalogo 5"),
                6 => ("c6", "Catalogo 6"),
                _ => ("c7", "Catalogo 7"),
            })
            .collect();
        let mut app = make_home_app(catalogs, vec![]);
        app.resume_error = Some("Impossibile caricare Continua a guardare.".into());
        let _ = settle_browse(&mut app, &ctx, size, 4);
        let out = scroll_browse_to_offset(&mut app, &ctx, size, 300.0);
        assert!(
            !visible_texts_with_pos(&out)
                .iter()
                .any(|(t, _)| t == "Impossibile caricare Continua a guardare."),
            "Home resume error still visible after scrolling past it"
        );
        assert!(app.hero_item().is_none(), "no banner may appear in the resume test");
        let before = visible_titles(&out);
        assert!(!before.is_empty(), "no Home row title visible");
        app.resume_error = None;
        let mut after_out = browse_frame(&mut app, &ctx, size, vec![]);
        for _ in 0..6 {
            after_out = browse_frame(&mut app, &ctx, size, vec![]);
        }
        assert!(
            !text_shapes(&after_out)
                .iter()
                .any(|t| t.text == "Impossibile caricare Continua a guardare."),
            "Home resume error did not go"
        );
        let after = visible_titles(&after_out);
        same_title_still(&before, &after, "Home resume error gone");
    }
}

// G. right-click menu: entries, order, width, height, hover fill and click.
fn same_action(a: &ItemAction, b: &ItemAction) -> bool {
    match (a, b) {
        (ItemAction::Favorite(x), ItemAction::Favorite(y)) => x == y,
        (ItemAction::Played(x), ItemAction::Played(y)) => x == y,
        (ItemAction::Like(x), ItemAction::Like(y)) => x == y,
        (ItemAction::RemoveResume, ItemAction::RemoveResume) => true,
        _ => false,
    }
}

fn menu_expected() -> Vec<(&'static str, ItemAction)> {
    vec![
        ("Aggiungi ai preferiti", ItemAction::Favorite(true)),
        ("Mi piace", ItemAction::Like(Some(true))),
        ("Non mi piace", ItemAction::Like(Some(false))),
        ("Segna come visto", ItemAction::Played(true)),
        ("Segna come non visto", ItemAction::Played(false)),
        (
            "Rimuovi da Continua a guardare",
            ItemAction::RemoveResume,
        ),
        ("Rimuovi dai preferiti", ItemAction::Favorite(false)),
        ("Rimuovi voto", ItemAction::Like(None)),
    ]
}

fn publish_item_menu_state(ctx: &egui::Context, item_id: &str) {
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::new("item_menu_state"),
            ItemMenuState {
                item_id: item_id.to_string(),
                favorite: true,
                voted: true,
                in_continue: true,
            },
        );
    });
}

fn grid_frame(
    ctx: &egui::Context,
    size: Vec2,
    events: Vec<egui::Event>,
    items: &[CatalogItem],
    shelf: &mut ImageShelf,
) -> egui::FullOutput {
    let out = run_frame(ctx, size, events, |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                ui.set_clip_rect(Rect::from_min_size(Pos2::ZERO, size));
                let _ = draw_poster_grid(ui, items, shelf, &mut PosterLabels::new(), 20.0, false);
            });
    });
    let _ = shelf.end_frame(false);
    out
}

fn open_card_menu(
    ctx: &egui::Context,
    size: Vec2,
    items: &[CatalogItem],
    shelf: &mut ImageShelf,
) -> (Rect, Vec<TextShape>) {
    let out = grid_frame(ctx, size, vec![], items, shelf);
    let card = poster_rects(&out, Rect::from_min_size(Pos2::ZERO, size));
    let pos = text_shapes(&out)
        .into_iter()
        .find(|t| t.text == items[0].name)
        .map(|t| t.rect.center())
        .unwrap_or_else(|| Pos2::new(120.0, 160.0));
    let _ = grid_frame(
        ctx,
        size,
        vec![egui::Event::PointerMoved(pos)],
        items,
        shelf,
    );
    for pressed in [true, false] {
        let _ = grid_frame(
            ctx,
            size,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }],
            items,
            shelf,
        );
    }
    let mut out = grid_frame(ctx, size, vec![], items, shelf);
    for _ in 0..10 {
        if text_shapes(&out)
            .iter()
            .any(|t| t.text == "Aggiungi ai preferiti")
        {
            break;
        }
        out = grid_frame(ctx, size, vec![], items, shelf);
    }
    // Let the menu sizing pass settle to its widest entry.
    for _ in 0..3 {
        out = grid_frame(ctx, size, vec![], items, shelf);
    }
    let anchor = card.first().copied().unwrap_or(Rect::from_min_size(pos, Vec2::splat(10.0)));
    (anchor, text_shapes(&out))
}

#[test]
fn test_item_menu_entries_width_hover_and_clicks() {
    for size in sizes() {
        for progress in [false, true] {
            let expected = menu_expected();
            let mut item = poster_test_item("menu0", "movie", "Titolo Menu", "/p/menu0.png");
            if progress {
                item.progress_percent = Some(40.0);
            }
            let items = vec![item.clone()];

            // Entries in order, and all the same width and height when hovered.
            let ctx = home_ctx();
            publish_item_menu_state(&ctx, "menu0");
            let mut shelf = ImageShelf::new();
            let (_, texts) = open_card_menu(&ctx, size, &items, &mut shelf);
            // Only the expected menu labels are painted, in top-to-bottom order.
            for (label, _) in &expected {
                assert!(
                    texts.iter().any(|t| t.text == *label),
                    "menu entry {label:?} missing at {size:?} (progress={progress})"
                );
            }
            let mut by_y: Vec<(&str, Rect)> = expected
                .iter()
                .map(|(label, _)| {
                    (
                        *label,
                        texts.iter().find(|t| t.text == *label).unwrap().rect,
                    )
                })
                .collect();
            by_y.sort_by(|a, b| a.1.top().partial_cmp(&b.1.top()).unwrap());
            let order: Vec<&str> = by_y.iter().map(|(label, _)| *label).collect();
            let want_order: Vec<&str> = expected.iter().map(|(label, _)| *label).collect();
            assert_eq!(order, want_order, "menu order at {size:?} (progress={progress})");

            let mut hover_widths = Vec::new();
            for (label, _) in &expected {
                let rect = texts
                    .iter()
                    .find(|t| t.text == *label)
                    .unwrap()
                    .rect;
                let out = grid_frame(
                    &ctx,
                    size,
                    vec![egui::Event::PointerMoved(rect.center())],
                    &items,
                    &mut shelf,
                );
                let hover = leaf_rects(&out)
                    .into_iter()
                    .find(|r| {
                        r.fill == theme::CONTROL_HOVER
                            && r.rounding == Rounding::same(theme::RADIUS_CONTROL)
                            && r.rect.contains(rect.center())
                    })
                    .unwrap_or_else(|| {
                        panic!(
                            "menu entry {label:?} has no menu_item hover fill at {size:?} (progress={progress})"
                        )
                    });
                assert!(
                    (hover.rect.height() - theme::MIN_HIT).abs() <= 0.5,
                    "menu entry {label:?} height {} != MIN_HIT at {size:?}",
                    hover.rect.height()
                );
                hover_widths.push(hover.rect.width());
            }
            for w in &hover_widths {
                assert!(
                    (w - hover_widths[0]).abs() <= 0.5,
                    "menu entries differ in width at {size:?} (progress={progress}): {hover_widths:?}"
                );
            }
        }
    }

    // One click stores the right action and closes the menu, for every entry.
    for progress in [false, true] {
        for (label, action) in menu_expected() {
            let size = Vec2::new(1240.0, 760.0);
            let ctx = home_ctx();
            publish_item_menu_state(&ctx, "menu0");
            let mut item = poster_test_item("menu0", "movie", "Titolo Menu", "/p/menu0.png");
            if progress {
                item.progress_percent = Some(40.0);
            }
            let items = vec![item];
            let mut shelf = ImageShelf::new();
            let (_, texts) = open_card_menu(&ctx, size, &items, &mut shelf);
            let rect = texts
                .iter()
                .find(|t| t.text == label)
                .unwrap_or_else(|| panic!("menu entry {label:?} not painted"))
                .rect;
            let pos = rect.center();
            let _ = grid_frame(
                &ctx,
                size,
                vec![egui::Event::PointerMoved(pos)],
                &items,
                &mut shelf,
            );
            for pressed in [true, false] {
                let _ = grid_frame(
                    &ctx,
                    size,
                    vec![egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    &items,
                    &mut shelf,
                );
            }
            let id = egui::Id::new("pending_item_action");
            let pending = ctx.data_mut(|d| {
                let v = d.get_temp::<(String, ItemAction)>(id);
                if v.is_some() {
                    d.remove::<(String, ItemAction)>(id);
                }
                v
            });
            let (pending_id, pending_action) = pending
                .unwrap_or_else(|| panic!("click on {label:?} stored no pending_item_action"));
            assert_eq!(pending_id, "menu0", "click on {label:?} stored wrong item");
            assert!(
                same_action(&pending_action, &action),
                "click on {label:?} stored {pending_action:?}"
            );
            let out = grid_frame(&ctx, size, vec![], &items, &mut shelf);
            let after = text_shapes(&out);
            assert!(
                !after.iter().any(|t| t.text == label),
                "menu stayed open after clicking {label:?}: {:?}",
                after.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
            );
        }
    }
}
