use eframe::egui::{self, Color32, Pos2, Rect, Rounding, Stroke, Vec2};

use crate::theme;
use crate::types::Profile;
use crate::updater;

use super::*;

const ONE_LINE_ERROR: &str = "Inserisci o scegli l'URL dell'istanza AIOStreams.";
const THREE_LINE_ERROR: &str = "Errore di connessione: il server non risponde. Controlla che l'indirizzo \
    dell'istanza AIOStreams sia corretto e che il server sia raggiungibile dalla rete.";
const BANNER_TEXT: &str = "Scaricamento v1.4.0...";
const LONG_BANNER_TEXT: &str =
    "Scaricamento v1.4.0: download in corso con molti dettagli sul pacchetto e sulla verifica della firma del file scaricato e sulla sostituzione dell'eseguibile in corso, attendere la fine dell'operazione senza chiudere l'applicazione.";
const INFO_NOTICE_TEXT: &str = "Nota informativa di prova";
const CLOSED_PORT_URL: &str = "http://127.0.0.1:9/jellyfin";

fn sizes() -> [Vec2; 2] {
    [Vec2::new(1240.0, 760.0), Vec2::new(900.0, 560.0)]
}

fn page_ctx() -> egui::Context {
    let ctx = egui::Context::default();
    theme::load_fonts(&ctx);
    theme::apply_theme(&ctx);
    let _ = ctx.run(egui::RawInput::default(), |_| {});
    ctx
}

fn login_app() -> StreamFastApp {
    let log = MockLog::default();
    let status = Arc::new(Mutex::new(PlayerStatus::default()));
    let nf = Arc::new(Mutex::new(None));
    let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
    app.view = View::Login;
    app.profiles.clear();
    app.active_profile_id = None;
    app.manifest = None;
    app.base_url = CLOSED_PORT_URL.into();
    app
}

fn profile(id: &str, name: &str) -> Profile {
    Profile {
        id: id.into(),
        name: name.into(),
        uuid: String::new(),
        password: None,
        avatar_url: None,
        avatar_rgba: None,
    }
}

fn test_texture(ctx: &egui::Context, name: &str) -> egui::TextureHandle {
    let img = ImageRgba {
        width: 2,
        height: 2,
        pixels: vec![180; 16],
    };
    texture_from_rgba(ctx, name, &img)
}

fn profiles_app(count: usize, with_pictures: bool, ctx: &egui::Context) -> StreamFastApp {
    let mut app = make_home_app(vec![], vec![]);
    app.view = View::Profiles;
    app.profiles = (1..=count)
        .map(|i| profile(&format!("p{i}"), &format!("Profilo {i}")))
        .collect();
    app.active_profile_id = Some("p1".into());
    app.base_url = CLOSED_PORT_URL.into();
    if with_pictures {
        for i in 1..=count {
            let tex = test_texture(ctx, &format!("prof_pic_{i}"));
            app.profile_textures.insert(format!("p{i}"), tex);
        }
    }
    app
}

fn menu_app(count: usize, with_pictures: bool, ctx: &egui::Context) -> StreamFastApp {
    let mut app = make_home_app(vec![], vec![]);
    app.profiles = (1..=count)
        .map(|i| profile(&format!("p{i}"), &format!("Profilo {i}")))
        .collect();
    app.active_profile_id = Some("p2".into());
    app.show_profile_menu = true;
    app.base_url = CLOSED_PORT_URL.into();
    if with_pictures {
        for i in 1..=count {
            let tex = test_texture(ctx, &format!("menu_pic_{i}"));
            app.profile_textures.insert(format!("p{i}"), tex);
        }
    }
    app
}

fn settle(app: &mut StreamFastApp, ctx: &egui::Context, size: Vec2) -> egui::FullOutput {
    run_settled_frame(ctx, size, |ctx| app.draw_frame(ctx))
}

fn frame(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    run_frame(ctx, size, events, |ctx| app.draw_frame(ctx))
}

fn pointer_click(app: &mut StreamFastApp, ctx: &egui::Context, size: Vec2, pos: Pos2) {
    let _ = frame(app, ctx, size, vec![egui::Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        let _ = frame(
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

fn hover(app: &mut StreamFastApp, ctx: &egui::Context, size: Vec2, pos: Pos2) {
    let _ = frame(app, ctx, size, vec![egui::Event::PointerMoved(pos)]);
    let _ = frame(app, ctx, size, vec![]);
    let _ = frame(app, ctx, size, vec![]);
}

#[derive(Clone, Debug)]
struct VisibleText {
    text: String,
    rect: Rect,
    rows: usize,
    first_row_h: f32,
    clip: Rect,
    color: Color32,
    size: f32,
    family: egui::FontFamily,
    elided: bool,
}

fn text_shapes_with_clip(output: &egui::FullOutput) -> Vec<VisibleText> {
    fn walk(shape: &egui::epaint::Shape, clip: Rect, out: &mut Vec<VisibleText>) {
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
                        (egui::FontId::proportional(14.0), t.fallback_color)
                    });
                let first_row_h = t
                    .galley
                    .rows
                    .first()
                    .map(|r| r.rect.height())
                    .unwrap_or(0.0);
                out.push(VisibleText {
                    text: t.galley.job.text.clone(),
                    rect: Rect::from_min_size(t.pos, t.galley.size()),
                    rows: t.galley.rows.len(),
                    first_row_h,
                    clip,
                    color,
                    size: font.size,
                    family: font.family,
                    elided: t.galley.elided,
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

fn find_text<'a>(texts: &'a [VisibleText], wanted: &str) -> Vec<&'a VisibleText> {
    texts.iter().filter(|t| t.text == wanted).collect()
}

fn page_text<'a>(texts: &'a [VisibleText], wanted: &str, size: Vec2) -> &'a VisibleText {
    let top = theme::TOP_BAR_HEIGHT - 0.5;
    let found: Vec<&VisibleText> = texts
        .iter()
        .filter(|t| {
            t.text == wanted && t.rect.top() >= top && t.rect.top() < size.y + 0.5
        })
        .collect();
    assert_eq!(
        found.len(),
        1,
        "expected one page text {wanted:?}, got {:?}",
        found.iter().map(|t| t.rect).collect::<Vec<_>>()
    );
    found[0]
}

fn inside(inner: Rect, outer: Rect, tol: f32) -> bool {
    inner.min.x >= outer.min.x - tol
        && inner.max.x <= outer.max.x + tol
        && inner.min.y >= outer.min.y - tol
        && inner.max.y <= outer.max.y + tol
}

fn column_rect(size: Vec2) -> Rect {
    Rect::from_min_max(
        Pos2::new(size.x * 0.5 - 220.0, 0.0),
        Pos2::new(size.x * 0.5 + 220.0, size.y),
    )
}

fn first_line_visible(t: &VisibleText) -> bool {
    let first_bottom = t.rect.top() + t.first_row_h;
    t.rect.top() >= t.clip.top() - 0.5 && first_bottom <= t.clip.bottom() + 0.5
}

#[derive(Clone, Debug)]
struct LeafRect {
    rect: Rect,
    fill: Color32,
    stroke: Stroke,
    rounding: Rounding,
    textured: bool,
    clip: Rect,
}

fn leaf_rects(output: &egui::FullOutput) -> Vec<LeafRect> {
    fn walk(shape: &egui::epaint::Shape, clip: Rect, out: &mut Vec<LeafRect>) {
        match shape {
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, clip, out);
                }
            }
            egui::epaint::Shape::Rect(r) => out.push(LeafRect {
                rect: r.rect,
                fill: r.fill,
                stroke: r.stroke,
                rounding: r.rounding,
                textured: r.fill_texture_id != egui::TextureId::default(),
                clip,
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

fn leaf_rects_in(output: &egui::FullOutput, area: Rect) -> Vec<LeafRect> {
    leaf_rects(output)
        .into_iter()
        .filter(|r| r.rect.intersect(area).is_positive() || inside(r.rect, area, 1.0))
        .collect()
}

fn collect_colors(shape: &egui::Shape, out: &mut Vec<Color32>) {
    match shape {
        egui::Shape::Vec(v) => {
            for s in v {
                collect_colors(s, out);
            }
        }
        egui::Shape::Circle(c) => {
            out.push(c.fill);
            out.push(c.stroke.color);
        }
        egui::Shape::LineSegment { stroke, .. } => {
            if let egui::epaint::ColorMode::Solid(c) = stroke.color {
                out.push(c);
            }
        }
        egui::Shape::Path(p) => {
            out.push(p.fill);
            if let egui::epaint::ColorMode::Solid(c) = p.stroke.color {
                out.push(c);
            }
        }
        egui::Shape::Rect(r) => {
            out.push(r.fill);
            out.push(r.stroke.color);
        }
        egui::Shape::Text(t) => {
            for s in &t.galley.job.sections {
                out.push(s.format.color);
            }
            out.push(t.fallback_color);
            if let Some(c) = t.override_text_color {
                out.push(c);
            }
        }
        egui::Shape::Mesh(m) => {
            for v in &m.vertices {
                out.push(v.color);
            }
        }
        _ => {}
    }
}

fn assert_no_color(output: &egui::FullOutput, color: Color32, label: &str) {
    let mut colors = Vec::new();
    for cs in &output.shapes {
        collect_colors(&cs.shape, &mut colors);
    }
    assert!(
        colors.iter().all(|c| *c != color),
        "{label}: forbidden colour {color:?} painted"
    );
}

pub(super) fn spinner_count(output: &egui::FullOutput) -> usize {
    fn walk(shape: &egui::epaint::Shape, out: &mut usize) {
        match shape {
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, out);
                }
            }
            egui::epaint::Shape::Path(p) => {
                if let egui::epaint::ColorMode::Solid(c) = p.stroke.color {
                    if p.stroke.width > 0.0 && c == theme::TEXT_MUTED {
                        *out += 1;
                    }
                }
            }
            _ => {}
        }
    }
    let mut count = 0;
    for cs in &output.shapes {
        walk(&cs.shape, &mut count);
    }
    count
}

fn all_texts(output: &egui::FullOutput) -> Vec<String> {
    fn walk(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
        match shape {
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, out);
                }
            }
            egui::epaint::Shape::Text(t) => out.push(t.galley.job.text.clone()),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in &output.shapes {
        walk(&cs.shape, &mut out);
    }
    out
}

fn field_boxes(output: &egui::FullOutput, col_w: f32) -> Vec<Rect> {
    let mut rects: Vec<Rect> = leaf_rects(output)
        .into_iter()
        .filter(|r| {
            r.fill == theme::CONTROL
                && r.rounding == Rounding::same(theme::RADIUS_BTN)
                && (r.rect.height() - theme::FIELD_HEIGHT).abs() < 0.75
                && (r.rect.width() - col_w).abs() < 2.0
        })
        .map(|r| r.rect)
        .collect();
    rects.sort_by(|a, b| a.top().partial_cmp(&b.top()).unwrap());
    rects
}

fn button_rect(output: &egui::FullOutput, fill: Color32) -> Rect {
    let mut rects: Vec<Rect> = leaf_rects(output)
        .into_iter()
        .filter(|r| {
            r.fill == fill
                && r.rounding == Rounding::same(theme::RADIUS_BTN)
                && r.rect.height() > theme::BUTTON_HEIGHT - 1.0
        })
        .map(|r| r.rect)
        .collect();
    rects.sort_by(|a, b| a.top().partial_cmp(&b.top()).unwrap());
    assert_eq!(rects.len(), 1, "expected one button rect {fill:?}: {rects:?}");
    rects[0]
}

fn visible_in_window(rect: Rect, clip: Rect, size: Vec2) -> bool {
    let window = Rect::from_min_size(Pos2::ZERO, size);
    inside(rect, window, 0.5) && inside(rect, clip, 0.5)
}

fn click_text_on_page(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    wanted: &str,
) {
    let out = settle(app, ctx, size);
    let texts = text_shapes_with_clip(&out);
    let top = theme::TOP_BAR_HEIGHT - 0.5;
    let pos = texts
        .iter()
        .find(|t| {
            t.text == wanted
                && t.rect.top() >= top
                && t.rect.intersect(t.clip).is_positive()
                && t.rect.top() < size.y
        })
        .unwrap_or_else(|| panic!("page text {wanted:?} not painted"))
        .rect
        .center();
    pointer_click(app, ctx, size, pos);
}

// A. login at 900x560 with a one-line, three-line error and the update banner: the
// connect button stays whole inside the window and a click starts connecting.
#[test]
fn test_login_connect_and_error_stay_visible_at_small_size() {
    let size = Vec2::new(900.0, 560.0);
    let window = Rect::from_min_size(Pos2::ZERO, size);
    let column = column_rect(size);

    for (label, error, with_banner) in [
        ("three lines + banner", THREE_LINE_ERROR, true),
        ("one line", ONE_LINE_ERROR, false),
        ("three lines", THREE_LINE_ERROR, false),
    ] {
        let ctx = page_ctx();
        let mut app = login_app();
        app.error_text = Some(error.to_string());
        if with_banner {
            app.update_status = Some(BANNER_TEXT.into());
        }
        let out = settle(&mut app, &ctx, size);
        let texts = text_shapes_with_clip(&out);

        let connect = find_text(&texts, "Connetti");
        assert!(!connect.is_empty(), "{label}: Connetti not painted");
        let connect = connect[0];
        assert!(
            visible_in_window(connect.rect, connect.clip, size),
            "{label}: Connetti outside the window: {:?}",
            connect.rect
        );

        let err = find_text(&texts, error);
        assert!(!err.is_empty(), "{label}: error not painted");
        let err = err[0];
        if with_banner {
            assert!(
                err.rect.left() >= column.left() - 0.5
                    && err.rect.right() <= column.right() + 0.5,
                "{label}: error outside the column: {:?}",
                err.rect
            );
            assert!(
                first_line_visible(err),
                "{label}: first line of the error not visible: {:?} clip {:?}",
                err.rect,
                err.clip
            );
        } else {
            assert!(
                inside(err.rect, window, 0.5),
                "{label}: error outside the window: {:?}",
                err.rect
            );
            assert!(
                inside(err.rect, column, 0.5),
                "{label}: error outside the column: {:?}",
                err.rect
            );
            assert!(
                err.rows > 1 || error == ONE_LINE_ERROR,
                "{label}: three-line error did not wrap: rows={}",
                err.rows
            );
            assert!(
                inside(err.rect, err.clip, 0.5),
                "{label}: whole error not visible: {:?} clip {:?}",
                err.rect,
                err.clip
            );
        }

        let generation = app.generation;
        click_text_on_page(&mut app, &ctx, size, "Connetti");
        assert!(
            app.manifest_loading || app.generation > generation,
            "{label}: clicking Connetti did not start connecting (manifest_loading={}, gen {} -> {})",
            app.manifest_loading,
            generation,
            app.generation
        );
    }
}

// B. login look: texts in order, centred 440 column, common left edge, no stroke, no accent,
// buttons fixed with or without the error, password hidden, spinner only while loading.
#[test]
fn test_login_look_column_texts_buttons_password_and_spinner() {
    for size in sizes() {
        let ctx = page_ctx();
        let mut app = login_app();
        app.base_url.clear();
        app.uuid.clear();
        app.password.clear();
        app.selected_instance_idx = 0;
        app.error_text = Some(ONE_LINE_ERROR.to_string());
        let out = settle(&mut app, &ctx, size);
        let texts = text_shapes_with_clip(&out);
        let column = column_rect(size);
        let col_left = (size.x - theme::LOGIN_W) * 0.5;
        assert!((column.left() - col_left).abs() < 0.01);

        let footer = format!(
            "StreamFast v{} — Credenziali salvate automaticamente in locale",
            updater::CURRENT_VERSION
        );
        let expected = [
            "StreamFast",
            "Accedi alla tua istanza AIOStreams",
            "Istanza rapida",
            "Personalizzato...",
            "URL Istanza",
            "https://esempio.me/jellyfin",
            "UUID / Username",
            "Inserisci UUID",
            "Password",
            "Inserisci password",
            "Connetti",
            "Demo Mock",
            ONE_LINE_ERROR,
            footer.as_str(),
        ];
        let mut page: Vec<&VisibleText> = texts
            .iter()
            .filter(|t| {
                t.rect.top() >= theme::TOP_BAR_HEIGHT - 0.5
                    && t.rect.top() < size.y
                    && !t.text.is_empty()
            })
            .collect();
        page.sort_by(|a, b| {
            a.rect
                .top()
                .partial_cmp(&b.rect.top())
                .unwrap()
                .then(a.rect.left().partial_cmp(&b.rect.left()).unwrap())
        });
        let font_of = |wanted: &str| -> &VisibleText {
            page.iter()
                .copied()
                .find(|t| t.text == wanted)
                .unwrap_or_else(|| panic!("missing text {wanted:?} at {size:?}"))
        };
        let mut last_idx = 0usize;
        for wanted in expected {
            let idx = page
                .iter()
                .position(|t| t.text == wanted)
                .unwrap_or_else(|| {
                    panic!(
                        "text {wanted:?} not painted at {size:?}: {:?}",
                        page.iter().map(|t| &t.text).collect::<Vec<_>>()
                    )
                });
            assert!(
                idx >= last_idx,
                "text {wanted:?} out of order at {size:?}: {idx} < {last_idx}"
            );
            last_idx = idx;
        }
        let _ = font_of;

        // Centred 440 column: field boxes are LOGIN_W wide at the column's left edge.
        let boxes = field_boxes(&out, theme::LOGIN_W);
        assert_eq!(boxes.len(), 4, "field boxes at {size:?}: {boxes:?}");
        for b in &boxes {
            assert!((b.left() - col_left).abs() <= 0.75, "field box left {b:?}");
            assert!((b.width() - theme::LOGIN_W).abs() <= 1.0, "field box width {b:?}");
            assert!((b.right() - column.right()).abs() <= 1.0, "field box right {b:?}");
        }

        // Common left edge for title, labels, error, footer and first button.
        let title = page_text(&texts, "StreamFast", size);
        assert!((title.rect.left() - col_left).abs() <= 0.75, "title left {:?}", title.rect);
        assert_eq!(title.size, theme::FONT_HERO_TITLE_LONG);
        assert_eq!(title.family, theme::bold_family(&ctx));
        assert_eq!(title.color, theme::TEXT_PRIMARY);
        for label in ["Istanza rapida", "URL Istanza", "UUID / Username", "Password"] {
            let t = page_text(&texts, label, size);
            assert!((t.rect.left() - col_left).abs() <= 0.75, "label {label:?} left {:?}", t.rect);
            assert_eq!(t.size, theme::FONT_META);
            assert_eq!(t.color, theme::TEXT_MUTED);
        }
        let err_text = page_text(&texts, ONE_LINE_ERROR, size);
        assert!((err_text.rect.left() - col_left).abs() <= 0.75, "error left {:?}", err_text.rect);
        assert_eq!(err_text.color, theme::ERROR);
        assert_eq!(err_text.size, theme::FONT_BODY);
        let footer_shape = page_text(&texts, &footer, size);
        assert!(
            (footer_shape.rect.left() - col_left).abs() <= 0.75,
            "footer left {:?}",
            footer_shape.rect
        );
        assert_eq!(footer_shape.size, theme::FONT_META);
        assert_eq!(footer_shape.color, theme::TEXT_MUTED);

        // No visible stroke at rest and no ACCENT anywhere.
        for leaf in leaf_rects(&out) {
            assert!(
                leaf.stroke.width <= 0.0 || leaf.stroke.color.a() == 0,
                "login has a stroke at rest at {size:?}: {:?}",
                leaf.rect
            );
        }
        assert_no_color(&out, theme::ACCENT, "login");

        // Buttons keep their rectangles whether the error is present or not.
        let primary = button_rect(&out, theme::BUTTON_LIGHT);
        let secondary = button_rect(&out, theme::BUTTON_SOFT);
        assert!((primary.left() - col_left).abs() <= 0.75, "first button left {primary:?}");
        assert!(!inside(primary, column, 0.5) || primary.width() <= column.width());
        assert!(primary.right() <= column.right() + 0.75);
        assert!(secondary.left() > primary.right());

        app.error_text = None;
        let out_no_err = settle(&mut app, &ctx, size);
        let primary_no_err = button_rect(&out_no_err, theme::BUTTON_LIGHT);
        let secondary_no_err = button_rect(&out_no_err, theme::BUTTON_SOFT);
        assert!(
            inside(primary, primary_no_err, 0.01) && inside(primary_no_err, primary, 0.01),
            "primary button moved with error: {primary:?} vs {primary_no_err:?}"
        );
        assert!(
            inside(secondary, secondary_no_err, 0.01)
                && inside(secondary_no_err, secondary, 0.01),
            "secondary button moved with error: {secondary:?} vs {secondary_no_err:?}"
        );

        // Spinner only while loading.
        assert_eq!(spinner_count(&out), 0, "spinner painted at rest at {size:?}");
        app.manifest_loading = true;
        let out_loading = settle(&mut app, &ctx, size);
        assert!(
            spinner_count(&out_loading) > 0,
            "loading spinner not painted at {size:?}"
        );
        app.manifest_loading = false;

        // Password typed in is never painted in clear.
        let boxes = field_boxes(&out_no_err, theme::LOGIN_W);
        let pw_box = boxes[3];
        pointer_click(&mut app, &ctx, size, pw_box.center());
        let secret = "Segreto123";
        let _ = frame(&mut app, &ctx, size, vec![egui::Event::Text(secret.into())]);
        let out_pw = settle(&mut app, &ctx, size);
        assert_eq!(app.password, secret, "typed password not stored");
        for text in all_texts(&out_pw) {
            assert!(
                !text.contains(secret) && !text.contains("Segreto"),
                "password painted in clear at {size:?}: {text:?}"
            );
        }
    }
}

// C. login actions with real events: preset selection, custom entry, URL typing, Enter and
// Demo Mock.
#[test]
fn test_login_actions_with_real_events() {
    let size = Vec2::new(900.0, 560.0);

    // Pick a preset from the open list.
    {
        let ctx = page_ctx();
        let mut app = login_app();
        app.base_url.clear();
        let out = settle(&mut app, &ctx, size);
        let boxes = field_boxes(&out, theme::LOGIN_W);
        let select_box = boxes[0];
        pointer_click(&mut app, &ctx, size, select_box.center());
        let out = settle(&mut app, &ctx, size);
        let nth = PUBLIC_INSTANCES[1].0;
        let texts = text_shapes_with_clip(&out);
        let option = texts
            .iter()
            .find(|t| t.text == nth && t.rect.top() > select_box.bottom())
            .unwrap_or_else(|| panic!("preset {nth:?} not in the open list"));
        let pos = option.rect.center();
        pointer_click(&mut app, &ctx, size, pos);
        assert_eq!(app.selected_instance_idx, 1);
        assert_eq!(app.base_url, PUBLIC_INSTANCES[1].1);

        // Clicking the already chosen entry sets its URL again.
        app.base_url = CLOSED_PORT_URL.into();
        let out = settle(&mut app, &ctx, size);
        let boxes = field_boxes(&out, theme::LOGIN_W);
        let select_box = boxes[0];
        pointer_click(&mut app, &ctx, size, select_box.center());
        let out = settle(&mut app, &ctx, size);
        let texts = text_shapes_with_clip(&out);
        let option = texts
            .iter()
            .find(|t| t.text == nth && t.rect.top() > select_box.bottom())
            .unwrap_or_else(|| panic!("chosen preset {nth:?} not in the open list"));
        let pos = option.rect.center();
        pointer_click(&mut app, &ctx, size, pos);
        assert_eq!(app.selected_instance_idx, 1);
        assert_eq!(app.base_url, PUBLIC_INSTANCES[1].1);

        // Personalizzato... leaves base_url alone.
        app.base_url = CLOSED_PORT_URL.into();
        app.selected_instance_idx = 1;
        let out = settle(&mut app, &ctx, size);
        let boxes = field_boxes(&out, theme::LOGIN_W);
        let select_box = boxes[0];
        pointer_click(&mut app, &ctx, size, select_box.center());
        let out = settle(&mut app, &ctx, size);
        let texts = text_shapes_with_clip(&out);
        let option = texts
            .iter()
            .find(|t| t.text == "Personalizzato..." && t.rect.top() > select_box.bottom())
            .unwrap_or_else(|| panic!("Personalizzato... not in the open list"));
        let pos = option.rect.center();
        pointer_click(&mut app, &ctx, size, pos);
        assert_eq!(app.selected_instance_idx, 0);
        assert_eq!(app.base_url, CLOSED_PORT_URL);
    }

    // Typing in the URL field re-selects the matching preset or 0.
    {
        let ctx = page_ctx();
        let mut app = login_app();
        app.base_url.clear();
        app.selected_instance_idx = 1;
        let out = settle(&mut app, &ctx, size);
        let boxes = field_boxes(&out, theme::LOGIN_W);
        let url_box = boxes[1];
        pointer_click(&mut app, &ctx, size, url_box.center());
        let preset = PUBLIC_INSTANCES[2].1;
        let _ = frame(&mut app, &ctx, size, vec![egui::Event::Text(preset.into())]);
        let _ = settle(&mut app, &ctx, size);
        assert_eq!(app.base_url, preset);
        assert_eq!(app.selected_instance_idx, 2, "matching preset re-selected");
        let _ = frame(&mut app, &ctx, size, vec![egui::Event::Text("x".into())]);
        let _ = settle(&mut app, &ctx, size);
        assert_eq!(app.selected_instance_idx, 0, "unknown URL selects 0");
    }

    // Enter in Password connects, Enter in the URL does not.
    {
        let ctx = page_ctx();
        let mut app = login_app();
        app.base_url = CLOSED_PORT_URL.into();
        app.profile_picked = true;
        let out = settle(&mut app, &ctx, size);
        let boxes = field_boxes(&out, theme::LOGIN_W);
        pointer_click(&mut app, &ctx, size, boxes[1].center());
        let generation = app.generation;
        let _ = frame(&mut app, &ctx, size, vec![key_event(egui::Key::Enter)]);
        let _ = frame(&mut app, &ctx, size, vec![]);
        assert_eq!(app.generation, generation, "Enter in URL must not connect");
        assert!(!app.manifest_loading, "Enter in URL must not connect");
        assert!(app.profile_picked, "Enter in URL must not touch profile_picked");

        let out = settle(&mut app, &ctx, size);
        let boxes = field_boxes(&out, theme::LOGIN_W);
        pointer_click(&mut app, &ctx, size, boxes[3].center());
        let generation = app.generation;
        let _ = frame(&mut app, &ctx, size, vec![key_event(egui::Key::Enter)]);
        assert!(
            app.generation > generation || app.manifest_loading,
            "Enter in Password did not connect (gen {generation} -> {})",
            app.generation
        );
        assert!(!app.profile_picked, "connect clears profile_picked first");
    }

    // Connetti click clears profile_picked and connects.
    {
        let ctx = page_ctx();
        let mut app = login_app();
        app.profile_picked = true;
        let generation = app.generation;
        click_text_on_page(&mut app, &ctx, size, "Connetti");
        assert!(app.generation > generation || app.manifest_loading);
        assert!(!app.profile_picked, "connect clears profile_picked first");
    }

    // Demo Mock starts the mock server.
    {
        let ctx = page_ctx();
        let mut app = login_app();
        app.profile_picked = true;
        let generation = app.generation;
        click_text_on_page(&mut app, &ctx, size, "Demo Mock");
        assert!(app.mock_server.is_some(), "Demo Mock did not start the mock server");
        assert!(
            app.base_url.starts_with("http://127.0.0.1:"),
            "mock base_url: {}",
            app.base_url
        );
        assert_ne!(app.base_url, CLOSED_PORT_URL);
        assert!(app.generation > generation);
        assert!(!app.profile_picked);
    }
}

fn tile_pictures(output: &egui::FullOutput, with_pictures: bool) -> Vec<Rect> {
    leaf_rects(output)
        .into_iter()
        .filter(|r| {
            r.rounding == Rounding::same(theme::RADIUS_CARD)
                && (r.rect.width() - r.rect.height()).abs() < 0.05
                && r.rect.width() >= theme::PROFILE_TILE_MIN - 0.5
                && r.rect.width() <= theme::PROFILE_TILE_MAX + 0.5
                && if with_pictures {
                    r.textured
                } else {
                    !r.textured && r.fill == theme::SURFACE
                }
        })
        .map(|r| r.rect)
        .collect()
}

fn check_rows_centred(output: &egui::FullOutput, size: Vec2, with_pictures: bool, label: &str) {
    let mut pics = tile_pictures(output, with_pictures);
    assert!(!pics.is_empty(), "{label}: no tiles painted");
    pics.sort_by(|a, b| a.top().partial_cmp(&b.top()).unwrap().then(a.left().partial_cmp(&b.left()).unwrap()));
    let mut rows: Vec<Vec<Rect>> = Vec::new();
    for pic in pics {
        match rows.last_mut() {
            Some(row) if (row[0].top() - pic.top()).abs() <= 0.5 => row.push(pic),
            _ => rows.push(vec![pic]),
        }
    }
    for row in rows {
        let left = row.iter().map(|r| r.left()).fold(f32::INFINITY, f32::min);
        let right = row.iter().map(|r| r.right()).fold(f32::NEG_INFINITY, f32::max);
        let centre = (left + right) * 0.5;
        assert!(
            (centre - size.x * 0.5).abs() <= 1.0,
            "{label}: row not centred: centre {centre} vs {} at {size:?}",
            size.x * 0.5
        );
        for pic in &row {
            assert!(
                pic.left() >= 0.0 && pic.right() <= size.x,
                "{label}: tile outside page: {pic:?} at {size:?}"
            );
        }
    }
}

// D. profiles: 1, 2 and 13 profiles with and without pictures, centred rows, strokes on hover
// and Tab, long name, click, scrolling, loading title height.
#[test]
fn test_profiles_tiles_layout_states_and_actions() {
    for size in sizes() {
        for count in [1usize, 2, 13] {
            for with_pictures in [false, true] {
                let ctx = page_ctx();
                let mut app = profiles_app(count, with_pictures, &ctx);
                let out = settle(&mut app, &ctx, size);
                let label = format!("{count} profiles pictures={with_pictures} at {size:?}");
                check_rows_centred(&out, size, with_pictures, &label);
                for leaf in leaf_rects(&out) {
                    assert!(
                        leaf.stroke.width <= 0.0 || leaf.stroke.color.a() == 0,
                        "{label}: stroke at rest: {:?}",
                        leaf.rect
                    );
                }
                assert_no_color(&out, theme::ACCENT, &label);
            }
        }
    }

    // Hover and keyboard focus (Tab) draw a ring around the picture.
    for size in sizes() {
        let ctx = page_ctx();
        let mut app = profiles_app(2, false, &ctx);
        let out = settle(&mut app, &ctx, size);
        let pics = tile_pictures(&out, false);
        assert!(pics.len() >= 2);
        let pic = pics[0];
        hover(&mut app, &ctx, size, pic.center());
        let out_h = frame(&mut app, &ctx, size, vec![]);
        let ring = leaf_rects(&out_h).into_iter().find(|r| {
            r.stroke.width == theme::FOCUS_WIDTH && r.stroke.color == theme::TEXT_PRIMARY
        });
        let ring = ring.unwrap_or_else(|| panic!("no hover stroke at {size:?}"));
        assert!(
            inside(ring.rect, pic.expand(theme::FOCUS_WIDTH * 0.5), 0.75),
            "hover ring {:?} not around picture {pic:?}",
            ring.rect
        );
        let texts = text_shapes_with_clip(&out_h);
        let name = page_text(&texts, "Profilo 1", size);
        assert_eq!(name.color, theme::TEXT_PRIMARY, "hovered name colour");

        // Keyboard focus through Tab: pointer moved away first.
        let _ = frame(&mut app, &ctx, size, vec![egui::Event::PointerMoved(Pos2::new(2.0, 2.0))]);
        let _ = settle(&mut app, &ctx, size);
        let mut focused = None;
        for _ in 0..40 {
            let out_t = frame(&mut app, &ctx, size, vec![key_event(egui::Key::Tab)]);
            let ring = leaf_rects(&out_t).into_iter().find(|r| {
                r.stroke.width == theme::FOCUS_WIDTH && r.stroke.color == theme::TEXT_PRIMARY
            });
            if let Some(ring) = ring {
                if pics.iter().any(|p| inside(ring.rect, p.expand(1.0), 0.75)) {
                    focused = Some((ring.rect, ring.clip));
                    break;
                }
            }
        }
        let (ring_rect, ring_clip) =
            focused.unwrap_or_else(|| panic!("Tab never focused a profile tile at {size:?}"));
        assert!(
            inside(ring_rect, ring_clip, 0.5),
            "focus ring {ring_rect:?} cut by clip {ring_clip:?}"
        );
    }

    // A long name stays inside its tile and is elided.
    for size in sizes() {
        let ctx = page_ctx();
        let mut app = profiles_app(2, false, &ctx);
        let long = "Un nome di profilo estremamente lungo che non entra nella tessera";
        app.profiles[1] = profile("p2", long);
        let out = settle(&mut app, &ctx, size);
        let texts = text_shapes_with_clip(&out);
        let shape = page_text(&texts, long, size);
        let pics = tile_pictures(&out, false);
        let pic = pics
            .iter()
            .copied()
            .find(|p| shape.rect.center().x >= p.left() - 1.0 && shape.rect.center().x <= p.right() + 1.0)
            .unwrap_or_else(|| panic!("tile for long name not found at {size:?}"));
        assert!(
            shape.rect.left() >= pic.left() - 0.5 && shape.rect.right() <= pic.right() + 0.5,
            "long name {:?} escapes tile {pic:?}",
            shape.rect
        );
        assert!(shape.elided, "long name was not cut with an ellipsis");
    }

    // A click chooses that profile.
    {
        let ctx = page_ctx();
        let size = Vec2::new(900.0, 560.0);
        let mut app = profiles_app(2, false, &ctx);
        settle(&mut app, &ctx, size);
        click_text_on_page(&mut app, &ctx, size, "Profilo 2");
        assert_eq!(app.active_profile_id.as_deref(), Some("p2"));
        assert!(app.profile_picked);
    }

    // The last of 13 profiles is reachable by scrolling at 900x560.
    {
        let ctx = page_ctx();
        let size = Vec2::new(900.0, 560.0);
        let mut app = profiles_app(13, false, &ctx);
        let _ = settle(&mut app, &ctx, size);
        let _ = frame(&mut app, &ctx, size, vec![egui::Event::PointerMoved(Pos2::new(450.0, 300.0))]);
        let mut last_visible = false;
        for _ in 0..80 {
            let _ = frame(
                &mut app,
                &ctx,
                size,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -120.0),
                    modifiers: egui::Modifiers::NONE,
                }],
            );
            let out = frame(&mut app, &ctx, size, vec![]);
            let texts = text_shapes_with_clip(&out);
            if let Some(t) = texts
                .iter()
                .find(|t| t.text == "Profilo 13" && t.rect.top() >= theme::TOP_BAR_HEIGHT)
            {
                if visible_in_window(t.rect, t.clip, size) {
                    last_visible = true;
                    break;
                }
            }
        }
        assert!(last_visible, "last profile not reachable by scrolling");
        // Scrolled rows are still centred.
        let out = settle(&mut app, &ctx, size);
        check_rows_centred(&out, size, false, "scrolled 13 profiles");
        click_text_on_page(&mut app, &ctx, size, "Profilo 13");
        assert_eq!(app.active_profile_id.as_deref(), Some("p13"));
    }

    // Loading title sits at the same height as with 2 profiles.
    for size in sizes() {
        let ctx = page_ctx();
        let mut loading = profiles_app(0, false, &ctx);
        let out_loading = settle(&mut loading, &ctx, size);
        let texts = text_shapes_with_clip(&out_loading);
        let title_l = page_text(&texts, "Chi sta guardando?", size);
        assert_eq!(title_l.size, theme::FONT_HERO_TITLE_LONG);
        assert_eq!(title_l.family, theme::bold_family(&ctx));
        assert_eq!(title_l.color, theme::TEXT_PRIMARY);
        assert!(text_shapes_with_clip(&out_loading)
            .iter()
            .any(|t| t.text == "Caricamento profili..."));
        assert!(spinner_count(&out_loading) > 0, "loading line spinner missing");

        let mut two = profiles_app(2, false, &ctx);
        let out_two = settle(&mut two, &ctx, size);
        let texts_two = text_shapes_with_clip(&out_two);
        let title_t = page_text(&texts_two, "Chi sta guardando?", size);
        assert!(
            (title_l.rect.top() - title_t.rect.top()).abs() <= 1.0,
            "loading title moved: {} vs {} at {size:?}",
            title_l.rect.top(),
            title_t.rect.top()
        );
    }
}

fn menu_frame_rect(output: &egui::FullOutput) -> Rect {
    let frames: Vec<Rect> = leaf_rects(output)
        .into_iter()
        .filter(|r| {
            r.fill == theme::SURFACE
                && r.rounding == Rounding::same(theme::RADIUS_BTN)
                && (r.rect.width() - (theme::PROFILE_MENU_W + 2.0 * theme::POPUP_PAD)).abs() <= 1.5
                && r.rect.height() > theme::MIN_HIT as f32
        })
        .map(|r| r.rect)
        .collect();
    assert_eq!(frames.len(), 1, "expected one profile menu frame: {frames:?}");
    frames[0]
}

fn menu_texts<'a>(
    texts: &'a [VisibleText],
    frame: Rect,
    size: Vec2,
) -> Vec<&'a VisibleText> {
    let mut out: Vec<&VisibleText> = texts
        .iter()
        .filter(|t| {
            t.rect.intersect(frame).is_positive()
                && t.rect.top() >= theme::TOP_BAR_HEIGHT - 0.5
                && t.rect.top() < size.y
        })
        .collect();
    out.sort_by(|a, b| {
        a.rect
            .top()
            .partial_cmp(&b.rect.top())
            .unwrap()
            .then(a.rect.left().partial_cmp(&b.rect.left()).unwrap())
    });
    out
}

// E. profile drop-down: entries in order, active SELECTION, no stroke, 2 and 20 profiles at
// both sizes, scrolling inside the list, all entries work, above the update banner.
#[test]
fn test_profile_menu_look_order_actions_and_banner() {
    for size in sizes() {
        for count in [2usize, 20] {
            for with_pictures in [false, true] {
                let ctx = page_ctx();
                let mut app = menu_app(count, with_pictures, &ctx);
                let out = settle(&mut app, &ctx, size);
                let frame_rect = menu_frame_rect(&out);
                let screen = Rect::from_min_size(Pos2::ZERO, size);
                assert!(
                    inside(frame_rect, screen, 0.5),
                    "menu {frame_rect:?} outside screen {size:?}"
                );
                assert!(
                    frame_rect.bottom() <= size.y - theme::POPUP_MARGIN + 0.5,
                    "menu passes the bottom margin at {count} profiles {size:?}: {frame_rect:?}"
                );
                assert!(
                    frame_rect.top() >= theme::TOP_BAR_HEIGHT - 0.5,
                    "menu above top bar: {frame_rect:?}"
                );
                let expected_right = size.x - theme::page_padding(size.x);
                assert!(
                    (frame_rect.right() - expected_right).abs() <= 1.0,
                    "menu right {} != {expected_right}",
                    frame_rect.right()
                );

                let texts = text_shapes_with_clip(&out);
                let ordered = menu_texts(&texts, frame_rect, size);
                let mut expected: Vec<String> =
                    (1..=count).map(|i| format!("Profilo {i}")).collect();
                expected.push("Cambia profilo".into());
                expected.push("Impostazioni".into());
                expected.push("Disconnetti / Cambia istanza".into());
                let visible_names: Vec<String> = ordered
                    .iter()
                    .map(|t| t.text.clone())
                    .filter(|t| expected.contains(t))
                    .collect();
                // The first profiles and the three fixed entries remain in order.
                for pair in visible_names.windows(2) {
                    let a = expected.iter().position(|e| *e == pair[0]).unwrap();
                    let b = expected.iter().position(|e| *e == pair[1]).unwrap();
                    assert!(a < b, "menu entries out of order: {:?}", visible_names);
                }
                for fixed in ["Cambia profilo", "Impostazioni", "Disconnetti / Cambia istanza"] {
                    let t = ordered
                        .iter()
                        .find(|t| t.text == fixed)
                        .unwrap_or_else(|| panic!("menu entry {fixed:?} missing"));
                    assert!(!t.elided, "{fixed:?} elided at {size:?}");
                    assert!(
                        visible_in_window(t.rect, t.clip, size),
                        "{fixed:?} not visible at {count} profiles {size:?}: {:?} clip {:?}",
                        t.rect,
                        t.clip
                    );
                    assert!(
                        inside(t.rect, frame_rect, 1.0),
                        "{fixed:?} outside menu frame"
                    );
                }

                // Active profile has SELECTION and only it; no stroke.
                let selections: Vec<Rect> = leaf_rects(&out)
                    .into_iter()
                    .filter(|r| r.fill == theme::SELECTION)
                    .map(|r| r.rect)
                    .collect();
                assert_eq!(
                    selections.len(),
                    1,
                    "one selected row expected at {size:?} {count} profiles: {selections:?}"
                );
                let active_text = ordered
                    .iter()
                    .find(|t| t.text == "Profilo 2")
                    .unwrap_or_else(|| panic!("active profile not visible at {count} {size:?}"));
                assert!(
                    (selections[0].center().y - active_text.rect.center().y).abs() <= 1.0,
                    "SELECTION not on the active profile"
                );
                assert!(
                    (selections[0].width() - theme::PROFILE_MENU_W).abs() <= 1.0,
                    "row width {} != {}",
                    selections[0].width(),
                    theme::PROFILE_MENU_W
                );
                for leaf in leaf_rects_in(&out, frame_rect.expand(2.0)) {
                    assert!(
                        leaf.stroke.width <= 0.0 || leaf.stroke.color.a() == 0,
                        "menu stroke at rest at {size:?}: {:?}",
                        leaf.rect
                    );
                }
                assert_no_color(&out, theme::ACCENT, "profile menu");

                // Picture squares and text offsets.
                let pics: Vec<LeafRect> = leaf_rects(&out)
                    .into_iter()
                    .filter(|r| {
                        r.rounding == Rounding::same(theme::RADIUS_CONTROL)
                            && (r.rect.width() - theme::PROFILE_MENU_PIC).abs() <= 0.5
                            && (r.rect.height() - theme::PROFILE_MENU_PIC).abs() <= 0.5
                            && r.rect.intersect(frame_rect).is_positive()
                    })
                    .collect();
                let visible_profiles = ordered
                    .iter()
                    .filter(|t| t.text.starts_with("Profilo ") && t.rect.intersect(t.clip).is_positive())
                    .count();
                assert!(
                    pics.len() >= visible_profiles.min(count),
                    "profile pictures missing: {} vs {}",
                    pics.len(),
                    visible_profiles
                );
                let pic_x = frame_rect.left() + theme::POPUP_PAD + theme::ITEM_PAD;
                for pic in &pics {
                    assert!(
                        (pic.rect.left() - pic_x).abs() <= 0.75,
                        "picture left {} != {pic_x}",
                        pic.rect.left()
                    );
                    if with_pictures {
                        assert!(pic.textured, "picture not textured in the menu");
                    } else {
                        assert_eq!(pic.fill, theme::CONTROL);
                    }
                }
                let first_profile = ordered
                    .iter()
                    .find(|t| t.text == "Profilo 1")
                    .unwrap_or_else(|| panic!("first profile missing at {count} {size:?}"));
                let expected_text_x =
                    frame_rect.left() + theme::POPUP_PAD + theme::ITEM_PAD + theme::PROFILE_MENU_PIC + theme::PROFILE_MENU_PIC_GAP;
                assert!(
                    (first_profile.rect.left() - expected_text_x).abs() <= 0.75,
                    "profile name left {} != {expected_text_x}",
                    first_profile.rect.left()
                );
                let change = ordered
                    .iter()
                    .find(|t| t.text == "Cambia profilo")
                    .unwrap();
                let expected_menu_x = frame_rect.left() + theme::POPUP_PAD + theme::ITEM_PAD;
                assert!(
                    (change.rect.left() - expected_menu_x).abs() <= 0.75,
                    "menu entry left {} != {expected_menu_x}",
                    change.rect.left()
                );
            }
        }
    }

    // Each entry does what it does today.
    let size = Vec2::new(1000.0, 700.0);
    {
        let ctx = page_ctx();
        let mut app = menu_app(3, false, &ctx);
        app.active_profile_id = Some("p1".into());
        let out = settle(&mut app, &ctx, size);
        let frame_rect = menu_frame_rect(&out);
        let texts = text_shapes_with_clip(&out);
        let ordered = menu_texts(&texts, frame_rect, size);
        let pos = ordered
            .iter()
            .find(|t| t.text == "Profilo 2")
            .unwrap()
            .rect
            .center();
        pointer_click(&mut app, &ctx, size, pos);
        assert_eq!(app.active_profile_id.as_deref(), Some("p2"));
        assert!(!app.show_profile_menu);
        assert_eq!(app.view, View::Browse);
    }
    for (entry, check) in [
        ("Cambia profilo", 0),
        ("Impostazioni", 1),
        ("Disconnetti / Cambia istanza", 2),
    ] {
        let ctx = page_ctx();
        let mut app = menu_app(2, false, &ctx);
        app.manifest_loading = true;
        app.catalog_queue.request("open".into());
        app.catalog_queue.next();
        let generation = app.generation;
        let out = settle(&mut app, &ctx, size);
        let frame_rect = menu_frame_rect(&out);
        let texts = text_shapes_with_clip(&out);
        let pos = menu_texts(&texts, frame_rect, size)
            .iter()
            .find(|t| t.text == entry)
            .unwrap_or_else(|| panic!("menu entry {entry:?} missing"))
            .rect
            .center();
        pointer_click(&mut app, &ctx, size, pos);
        assert!(!app.show_profile_menu, "{entry}: menu stays open");
        match check {
            0 => {
                assert_eq!(app.view, View::Profiles);
                assert!(app.show_versions_modal == false);
            }
            1 => {
                assert!(app.show_settings_modal);
                assert!(!app.show_detail_modal);
                assert!(!app.show_versions_modal);
            }
            _ => {
                assert_eq!(app.view, View::Login);
                assert!(app.generation > generation);
                assert!(!app.manifest_loading);
                assert_eq!(app.catalog_queue.open_count(), 0);
                assert!(!app.profile_picked);
            }
        }
    }

    // With the update banner shown the drop-down paints above it and stays clickable.
    for size in sizes() {
        let ctx = page_ctx();
        let mut app = menu_app(2, false, &ctx);
        app.update_status = Some(LONG_BANNER_TEXT.into());
        let out = settle(&mut app, &ctx, size);
        let frame_rect = menu_frame_rect(&out);
        let banner_box = leaf_rects(&out)
            .into_iter()
            .filter(|r| {
                r.fill == theme::SURFACE_HOVER
                    && r.rounding == Rounding::same(theme::RADIUS_CARD)
                    && r.rect.top() < theme::TOP_BAR_HEIGHT + 150.0
                    && r.rect.width() > 120.0
            })
            .map(|r| r.rect)
            .max_by(|a, b| a.area().partial_cmp(&b.area()).unwrap())
            .expect("update banner box");
        let texts = text_shapes_with_clip(&out);
        let first = menu_texts(&texts, frame_rect, size)
            .iter()
            .find(|t| t.text == "Profilo 1")
            .unwrap_or_else(|| panic!("first profile missing with banner at {size:?}"))
            .rect;
        assert!(
            first.intersect(banner_box).is_positive(),
            "test setup: first profile row should overlap the long banner: {first:?} vs {banner_box:?}"
        );
        // The menu frame is painted after the banner shape.
        let frame_idx = rect_paint_order(&out, theme::SURFACE, frame_rect)
            .expect("menu frame shape");
        let banner_idx = rect_paint_order(&out, theme::SURFACE_HOVER, banner_box)
            .expect("banner shape");
        assert!(
            frame_idx > banner_idx,
            "menu painted before banner at {size:?}: {frame_idx} <= {banner_idx}"
        );
        pointer_click(&mut app, &ctx, size, first.center());
        assert_eq!(
            app.active_profile_id.as_deref(),
            Some("p1"),
            "menu item above the banner is not clickable at {size:?}"
        );
    }
}

fn rect_paint_order(output: &egui::FullOutput, fill: Color32, rect: Rect) -> Option<usize> {
    fn walk(
        shape: &egui::epaint::Shape,
        fill: Color32,
        rect: Rect,
        counter: &mut usize,
        found: &mut Option<usize>,
    ) {
        match shape {
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, fill, rect, counter, found);
                }
            }
            egui::epaint::Shape::Rect(r) => {
                if found.is_none() && r.fill == fill && r.rect == rect {
                    *found = Some(*counter);
                }
                *counter += 1;
            }
            _ => *counter += 1,
        }
    }
    let mut counter = 0usize;
    let mut found = None;
    for cs in &output.shapes {
        walk(&cs.shape, fill, rect, &mut counter, &mut found);
    }
    found
}

fn notice_close_pos(rect: Rect, rows: usize) -> Pos2 {
    let y = if rows > 1 {
        rect.top() + theme::MIN_HIT * 0.5
    } else {
        rect.center().y
    };
    Pos2::new(rect.right() - theme::MIN_HIT * 0.5, y)
}

// F. update banner and bottom info notice beside login, profiles and the open drop-down:
// both painted whole, no overlap with page contents, close buttons work.
#[test]
fn test_update_banner_and_info_notice_on_access_pages() {
    for size in sizes() {
        for page in ["login", "profiles", "menu"] {
            let ctx = page_ctx();
            let mut app = match page {
                "login" => {
                    let mut app = login_app();
                    app.base_url.clear();
                    app
                }
                "profiles" => profiles_app(2, false, &ctx),
                _ => {
                    let mut app = profiles_app(2, false, &ctx);
                    app.show_profile_menu = true;
                    app
                }
            };
            app.update_status = Some(BANNER_TEXT.into());
            app.info_notice = Some((
                INFO_NOTICE_TEXT.into(),
                Instant::now() + Duration::from_secs(30),
            ));
            let out = settle(&mut app, &ctx, size);
            let screen = Rect::from_min_size(Pos2::ZERO, size);
            let texts = text_shapes_with_clip(&out);
            let banner_text = texts
                .iter()
                .find(|t| t.text == BANNER_TEXT)
                .unwrap_or_else(|| panic!("{page}: banner text missing at {size:?}"));
            let notice_text = texts
                .iter()
                .find(|t| t.text == INFO_NOTICE_TEXT)
                .unwrap_or_else(|| panic!("{page}: info notice text missing at {size:?}"));
            assert!(
                visible_in_window(banner_text.rect, banner_text.clip, size),
                "{page}: banner not painted whole at {size:?}"
            );
            assert!(
                visible_in_window(notice_text.rect, notice_text.clip, size),
                "{page}: info notice not painted whole at {size:?}"
            );

            let boxes: Vec<Rect> = leaf_rects(&out)
                .into_iter()
                .filter(|r| {
                    r.fill == theme::SURFACE_HOVER
                        && r.rounding == Rounding::same(theme::RADIUS_CARD)
                        && r.rect.width() > 120.0
                        && r.rect.height() >= theme::MIN_HIT - 0.5
                })
                .map(|r| r.rect)
                .collect();
            assert_eq!(boxes.len(), 2, "{page}: notice boxes at {size:?}: {boxes:?}");
            let banner_box = *boxes
                .iter()
                .min_by(|a, b| a.top().partial_cmp(&b.top()).unwrap())
                .unwrap();
            let notice_box = *boxes
                .iter()
                .max_by(|a, b| a.top().partial_cmp(&b.top()).unwrap())
                .unwrap();
            assert!(inside(banner_box, screen, 0.5), "{page}: banner box outside");
            assert!(inside(notice_box, screen, 0.5), "{page}: notice box outside");
            assert!(inside(banner_text.rect, banner_box, 1.0));
            assert!(inside(notice_text.rect, notice_box, 1.0));

            let menu_rect = if page == "menu" {
                Some(menu_frame_rect(&out))
            } else {
                None
            };
            // Page contents do not overlap banner or bottom notice.
            for t in &texts {
                if t.rect.top() < theme::TOP_BAR_HEIGHT - 0.5 {
                    continue;
                }
                if t.text == BANNER_TEXT || t.text == INFO_NOTICE_TEXT {
                    continue;
                }
                if let Some(menu) = menu_rect {
                    if inside(t.rect, menu, 1.0) {
                        continue;
                    }
                }
                assert!(
                    !t.rect.intersect(banner_box).is_positive(),
                    "{page}: page text {:?} overlaps banner at {size:?}",
                    t.text
                );
            }
            if let Some(menu) = menu_rect {
                for t in menu_texts(&texts, menu, size) {
                    assert!(
                        visible_in_window(t.rect, t.clip, size),
                        "{page}: menu text {:?} not visible with banner at {size:?}",
                        t.text
                    );
                }
            }

            // Close the banner.
            let pos = notice_close_pos(banner_box, banner_text.rows);
            pointer_click(&mut app, &ctx, size, pos);
            assert!(
                app.update_status.is_none(),
                "{page}: banner close did not clear update_status at {size:?}"
            );
            let out = settle(&mut app, &ctx, size);
            let texts = text_shapes_with_clip(&out);
            let notice_text = texts
                .iter()
                .find(|t| t.text == INFO_NOTICE_TEXT)
                .unwrap_or_else(|| panic!("{page}: info notice gone after banner close"));
            let notice_box = leaf_rects(&out)
                .into_iter()
                .find(|r| {
                    r.fill == theme::SURFACE_HOVER
                        && r.rounding == Rounding::same(theme::RADIUS_CARD)
                        && r.rect.width() > 120.0
                        && r.rect.height() >= theme::MIN_HIT - 0.5
                })
                .expect("remaining notice box")
                .rect;
            let pos = notice_close_pos(notice_box, notice_text.rows);
            pointer_click(&mut app, &ctx, size, pos);
            assert!(
                app.info_notice.is_none(),
                "{page}: notice close did not clear info_notice at {size:?}"
            );
        }
    }
}

// G. source check: config::clear_config() only inside the Normal-mode guard.
#[test]
fn test_profiles_view_clears_config_only_in_normal_mode() {
    let src = include_str!("../profiles_view.rs");
    let guard = "if self.mode == AppMode::Normal";
    let guard_pos = src.find(guard).expect("Normal-mode guard missing");
    let mut search = 0usize;
    let mut found = 0usize;
    while let Some(rel) = src[search..].find("config::clear_config()") {
        let pos = search + rel;
        found += 1;
        assert!(
            pos > guard_pos,
            "config::clear_config() appears before {guard:?}"
        );
        let between = &src[guard_pos..pos];
        assert!(
            !between.contains('}'),
            "config::clear_config() outside the {guard:?} block"
        );
        search = pos + 1;
    }
    assert_eq!(found, 1, "expected one config::clear_config() call");
}
