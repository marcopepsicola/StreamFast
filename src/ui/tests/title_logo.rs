use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::mock_jellyfin::{
    MockHost, MockJellyfinServer, MOVIE_IMAGES_404, MOVIE_LOGO_DARK, MOVIE_LOGO_PADDED,
    MOVIE_LOGO_TALL, MOVIE_LOGO_WIDE, MOVIE_NO_LOGO,
};
use crate::posters::ImageKey;
use crate::theme;
use crate::title_logo::{BANNER_LOGO_MAX, SHEET_LOGO_MAX};
use crate::types::{CatalogItem, CatalogRef};
use super::*;

fn jellyfin_test_app(server: &MockJellyfinServer) -> StreamFastApp {
    let log = MockLog::default();
    let status = Arc::new(Mutex::new(PlayerStatus::default()));
    let nf = Arc::new(Mutex::new(None));
    let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
    let cfg = server.default_config();
    app.base_url = cfg.base_url;
    app.uuid = cfg.uuid;
    app.password = cfg.password;
    app.active_profile_id = cfg.active_profile_id;
    app.profile_picked = true;
    app
}

fn texture_name(ctx: &egui::Context, id: egui::TextureId) -> String {
    let mgr = ctx.tex_manager();
    let guard = mgr.read();
    guard.meta(id).map(|m| m.name.clone()).unwrap_or_default()
}

fn login_jellyfin_app(server: &MockJellyfinServer, ctx: &egui::Context) -> StreamFastApp {
    let mut app = jellyfin_test_app(server);
    app.connect(ctx);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.process_messages(ctx);
        if app.manifest.is_some()
            && !app.is_loading()
            && !app.profiles.is_empty()
            && (!app.resume_items.is_empty() || app.resume_error.is_some())
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "jellyfin login did not finish: manifest={} loading={} profiles={} resume={}",
            app.manifest.is_some(),
            app.is_loading(),
            app.profiles.len(),
            app.resume_items.len()
        );
        thread::sleep(Duration::from_millis(10));
    }
    app
}

fn primary_url(base: &str, id: &str) -> String {
    format!("{base}/Items/{id}/Images/Primary?maxWidth=300&quality=78")
}

fn logo_url(base: &str, id: &str) -> String {
    format!("{base}/Items/{id}/Images/Logo?maxWidth=500&quality=90")
}

fn make_movie_item(
    base: &str,
    id: &str,
    name: &str,
    logo: Option<String>,
    description: Option<&str>,
) -> CatalogItem {
    let mut item = poster_test_item(id, "movie", name, &primary_url(base, id));
    item.logo = logo;
    item.description = description.map(|d| d.to_string());
    item.release_info = Some("2024".into());
    item
}

fn set_home_item(app: &mut StreamFastApp, item: CatalogItem) {
    app.catalog_rows.clear();
    app.page_titles = PageTitles::default();
    app.items_by_id.clear();
    app.resume_items.clear();
    app.resume_error = None;
    let items = vec![item.clone()];
    app.page_titles.add(&items);
    app.items_by_id.insert(item.id.clone(), item.clone());
    app.catalog_rows.insert("c0".into(), items);
    app.manifest = Some(Manifest {
        id: "m".into(),
        name: "AIO".into(),
        version: "1.0".into(),
        description: None,
        logo: None,
        types: vec!["movie".into()],
        catalogs: vec![CatalogRef {
            media_type: "movie".into(),
            id: "c0".into(),
            name: "Film".into(),
        }],
        search_catalogs: Vec::new(),
    });
    app.manifest_loading = false;
    app.nav = NavFilter::Home;
    app.view = View::Browse;
    app.show_detail_modal = false;
    app.selected_item_id = None;
}

#[derive(Clone, Debug)]
struct PaintedMesh {
    name: String,
    rect: Rect,
    uv: Rect,
}

#[derive(Clone, Debug)]
struct PaintedText {
    text: String,
    rect: Rect,
    size: f32,
    rows: usize,
    elided: bool,
}

fn paint_meshes(out: &egui::FullOutput, ctx: &egui::Context) -> Vec<PaintedMesh> {
    fn walk(shape: &egui::epaint::Shape, ctx: &egui::Context, out: &mut Vec<PaintedMesh>) {
        match shape {
            egui::epaint::Shape::Mesh(m) => {
                let mut uv = Rect::from_min_max(
                    Pos2::new(f32::INFINITY, f32::INFINITY),
                    Pos2::new(f32::NEG_INFINITY, f32::NEG_INFINITY),
                );
                for v in &m.vertices {
                    uv.min.x = uv.min.x.min(v.uv.x);
                    uv.min.y = uv.min.y.min(v.uv.y);
                    uv.max.x = uv.max.x.max(v.uv.x);
                    uv.max.y = uv.max.y.max(v.uv.y);
                }
                out.push(PaintedMesh {
                    name: texture_name(ctx, m.texture_id),
                    rect: m.calc_bounds(),
                    uv,
                });
            }
            egui::epaint::Shape::Rect(r)
                if r.fill_texture_id != egui::TextureId::default() =>
            {
                out.push(PaintedMesh {
                    name: texture_name(ctx, r.fill_texture_id),
                    rect: r.rect,
                    uv: r.uv,
                });
            }
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, ctx, out);
                }
            }
            _ => {}
        }
    }
    let mut meshes = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, ctx, &mut meshes);
    }
    meshes
}

fn paint_texts(out: &egui::FullOutput) -> Vec<PaintedText> {
    fn walk(shape: &egui::epaint::Shape, out: &mut Vec<PaintedText>) {
        match shape {
            egui::epaint::Shape::Text(t) => {
                let size = t
                    .galley
                    .job
                    .sections
                    .first()
                    .map(|s| s.format.font_id.size)
                    .unwrap_or(0.0);
                out.push(PaintedText {
                    text: t.galley.job.text.clone(),
                    rect: Rect::from_min_size(t.pos, t.galley.size()),
                    size,
                    rows: t.galley.rows.len(),
                    elided: t.galley.elided,
                });
            }
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, out);
                }
            }
            _ => {}
        }
    }
    let mut texts = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, &mut texts);
    }
    texts
}

fn rect_inside(inner: Rect, outer: Rect) -> bool {
    inner.min.x >= outer.min.x - 0.5
        && inner.min.y >= outer.min.y - 0.5
        && inner.max.x <= outer.max.x + 0.5
        && inner.max.y <= outer.max.y + 0.5
}

fn banner_rect(out: &egui::FullOutput, size: Vec2) -> Rect {
    let hero_h = crate::theme::hero_height(size.y);
    let (rects, _) = collect_output(out);
    rects
        .iter()
        .filter(|r| {
            r.fill == crate::theme::BG
                && (r.rect.height() - hero_h).abs() < 1.0
                && (r.rect.width() - size.x).abs() < 1.0
        })
        .map(|r| r.rect)
        .max_by(|a, b| a.width().partial_cmp(&b.width()).unwrap())
        .expect("banner background rect painted")
}

fn sheet_header_rect(out: &egui::FullOutput) -> Option<Rect> {
    let (rects, _) = collect_output(out);
    rects
        .iter()
        .filter(|r| {
            r.fill == theme::SURFACE_HOVER && r.rect.height() > 100.0 && r.rect.height() < 459.0
        })
        .map(|r| r.rect)
        .max_by(|a, b| a.width().partial_cmp(&b.width()).unwrap())
}

fn find_mesh_inside(
    out: &egui::FullOutput,
    ctx: &egui::Context,
    target: &str,
    area: Rect,
) -> Option<PaintedMesh> {
    paint_meshes(out, ctx)
        .into_iter()
        .find(|m| m.name == target && rect_inside(m.rect, area))
}

fn find_text_inside(
    out: &egui::FullOutput,
    text: &str,
    size: f32,
    area: Rect,
) -> Option<PaintedText> {
    paint_texts(out)
        .into_iter()
        .find(|t| t.text == text && (t.size - size).abs() < 0.6 && rect_inside(t.rect, area))
}

fn find_text_where(
    out: &egui::FullOutput,
    size: f32,
    area: Rect,
    pred: impl Fn(&str) -> bool,
) -> Option<PaintedText> {
    paint_texts(out)
        .into_iter()
        .find(|t| (t.size - size).abs() < 0.6 && rect_inside(t.rect, area) && pred(&t.text))
}

fn find_banner_name(
    out: &egui::FullOutput,
    name: &str,
    area: Rect,
) -> Option<PaintedText> {
    find_text_inside(out, name, crate::theme::FONT_HERO_TITLE, area).or_else(|| {
        find_text_inside(out, name, crate::theme::FONT_HERO_TITLE_LONG, area)
    })
}

fn run_until(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    timeout: Duration,
    mut cond: impl FnMut(&egui::FullOutput) -> bool,
) -> egui::FullOutput {
    let deadline = Instant::now() + timeout;
    loop {
        let out = run_frame(ctx, size, vec![], |ctx| app.draw_frame(ctx));
        if cond(&out) {
            return out;
        }
        assert!(Instant::now() < deadline, "condition not met before deadline");
        thread::sleep(Duration::from_millis(10));
    }
}

fn check_logo(
    mesh: &PaintedMesh,
    visible_w: f32,
    visible_h: f32,
    max: Vec2,
    area: Rect,
    pixels_per_point: f32,
) {
    let w = mesh.rect.width();
    let h = mesh.rect.height();
    let ratio = w / h;
    let expected = visible_w / visible_h;
    assert!(
        (ratio / expected - 1.0).abs() < 0.01,
        "logo ratio {ratio} differs from visible {expected}: rect {:?}",
        mesh.rect
    );
    assert!(
        w <= max.x + 0.5 && h <= max.y + 0.5,
        "logo {w}x{h} exceeds max {max:?}"
    );
    assert!(
        w <= visible_w / pixels_per_point + 0.5 && h <= visible_h / pixels_per_point + 0.5,
        "logo {w}x{h} larger than real {}x{}",
        visible_w / pixels_per_point,
        visible_h / pixels_per_point
    );
    assert!(
        (mesh.uv.min.x).abs() < 1e-3
            && (mesh.uv.min.y).abs() < 1e-3
            && (mesh.uv.max.x - 1.0).abs() < 1e-3
            && (mesh.uv.max.y - 1.0).abs() < 1e-3,
        "logo uv is not the whole texture: {:?}",
        mesh.uv
    );
    assert!(
        rect_inside(mesh.rect, area),
        "logo rect {:?} is not inside {area:?}",
        mesh.rect
    );
}

#[test]
fn test_logo_banner_and_sheet_keep_ratio_size_and_uv() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let mut app = login_jellyfin_app(&server, &ctx);
    let base = server.base_url().to_string();
    let size = Vec2::new(1240.0, 760.0);
    let specs = [
        (MOVIE_LOGO_WIDE, 430.0_f32, 50.0_f32),
        (MOVIE_LOGO_TALL, 70.0, 240.0),
        (MOVIE_LOGO_PADDED, 200.0, 60.0),
    ];
    for (id, vw, vh) in specs {
        let name = format!("Film {id}");
        let item = make_movie_item(
            &base,
            id,
            &name,
            Some(logo_url(&base, id)),
            None,
        );
        set_home_item(&mut app, item);
        app.title_logos.clear();
        let target = format!("logo_{id}");
        let out = run_until(&mut app, &ctx, size, Duration::from_secs(20), |out| {
            find_mesh_inside(out, &ctx, &target, banner_rect(out, size)).is_some()
        });
        let banner = banner_rect(&out, size);
        let mesh = find_mesh_inside(&out, &ctx, &target, banner)
            .expect("banner logo painted");
        check_logo(&mesh, vw, vh, BANNER_LOGO_MAX, banner, ctx.pixels_per_point());
        assert!(
            find_banner_name(&out, &name, banner).is_none(),
            "written banner name painted while the logo is shown: {name:?}"
        );

        app.open_detail(id.to_string(), &ctx);
        let out = run_until(&mut app, &ctx, size, Duration::from_secs(20), |out| {
            sheet_header_rect(out)
                .is_some_and(|header| find_mesh_inside(out, &ctx, &target, header).is_some())
        });
        let header = sheet_header_rect(&out).expect("sheet header painted");
        let mesh = find_mesh_inside(&out, &ctx, &target, header)
            .expect("sheet logo painted");
        check_logo(&mesh, vw, vh, SHEET_LOGO_MAX, header, ctx.pixels_per_point());
        assert!(
            find_text_inside(&out, &name, theme::FONT_HERO_TITLE_LONG, header).is_none()
                && find_text_inside(&out, &name, theme::FONT_WINDOW_TITLE, header).is_none(),
            "written sheet name painted while the logo is shown: {name:?}"
        );
        app.show_detail_modal = false;
        app.selected_item_id = None;
    }
}

#[test]
fn test_unusable_logo_shows_written_name_in_banner_and_sheet() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let mut app = login_jellyfin_app(&server, &ctx);
    let base = server.base_url().to_string();
    let size = Vec2::new(1240.0, 760.0);
    for id in [MOVIE_LOGO_DARK, MOVIE_IMAGES_404, MOVIE_NO_LOGO] {
        let missing = id == MOVIE_NO_LOGO;
        let name = format!("Titolo {id}");
        let logo = if missing {
            None
        } else {
            Some(logo_url(&base, id))
        };
        let item = make_movie_item(&base, id, &name, logo, None);
        set_home_item(&mut app, item);
        app.title_logos.clear();
        let out = run_until(&mut app, &ctx, size, Duration::from_secs(20), |out| {
            find_banner_name(out, &name, banner_rect(out, size)).is_some()
        });
        assert!(
            find_banner_name(&out, &name, banner_rect(&out, size)).is_some(),
            "banner name not painted for {id}"
        );
        assert!(
            paint_meshes(&out, &ctx)
                .iter()
                .all(|m| !m.name.starts_with("logo_")),
            "a logo texture was painted for {id}: {:?}",
            paint_meshes(&out, &ctx).iter().map(|m| &m.name).collect::<Vec<_>>()
        );
        assert!(app.images.get(ImageKind::Logo, id).is_none());
        if missing {
            let logo_requests: Vec<String> = server
                .requests()
                .iter()
                .filter(|r| {
                    r.host == MockHost::Instance
                        && r.target
                            .contains(&format!("/Items/{id}/Images/Logo"))
                })
                .map(|r| r.target.clone())
                .collect();
            assert!(
                logo_requests.is_empty(),
                "missing logo was requested: {logo_requests:?}"
            );
        }

        app.open_detail(id.to_string(), &ctx);
        let out = run_until(&mut app, &ctx, size, Duration::from_secs(20), |out| {
            sheet_header_rect(out).is_some_and(|header| {
                find_text_inside(out, &name, theme::FONT_HERO_TITLE_LONG, header).is_some()
                    || find_text_inside(out, &name, theme::FONT_WINDOW_TITLE, header).is_some()
            })
        });
        let header = sheet_header_rect(&out).expect("sheet header painted");
        assert!(
            find_text_inside(&out, &name, theme::FONT_HERO_TITLE_LONG, header).is_some()
                || find_text_inside(&out, &name, theme::FONT_WINDOW_TITLE, header).is_some(),
            "sheet name not painted for {id}"
        );
        assert!(
            paint_meshes(&out, &ctx)
                .iter()
                .all(|m| !m.name.starts_with("logo_")),
            "a logo texture was painted in the sheet for {id}"
        );
        app.show_detail_modal = false;
        app.selected_item_id = None;
    }
}

#[derive(Debug, PartialEq)]
struct LayoutRects {
    meta: Rect,
    description: Rect,
    play: Rect,
}

fn capture_layout(out: &egui::FullOutput, size: Vec2, name: &str, desc: &str) -> LayoutRects {
    let banner = banner_rect(out, size);
    let meta = find_text_inside(out, "Film   2024", 13.0, banner)
        .unwrap_or_else(|| panic!("meta line not painted for {name}"))
        .rect;
    let description = find_text_inside(out, desc, 15.0, banner)
        .unwrap_or_else(|| panic!("description not painted for {name}"))
        .rect;
    let play = find_text_inside(out, "Riproduci", 15.0, banner)
        .unwrap_or_else(|| panic!("Riproduci not painted for {name}"))
        .rect;
    LayoutRects {
        meta,
        description,
        play,
    }
}

fn assert_same_layout(a: &LayoutRects, b: &LayoutRects) {
    let close = |x: Rect, y: Rect| {
        (x.min.x - y.min.x).abs() < 0.01
            && (x.min.y - y.min.y).abs() < 0.01
            && (x.max.x - y.max.x).abs() < 0.01
            && (x.max.y - y.max.y).abs() < 0.01
    };
    assert!(close(a.meta, b.meta), "meta moved: {:?} vs {:?}", a.meta, b.meta);
    assert!(
        close(a.description, b.description),
        "description moved: {:?} vs {:?}",
        a.description,
        b.description
    );
    assert!(close(a.play, b.play), "Riproduci moved: {:?} vs {:?}", a.play, b.play);
}

#[test]
fn test_title_states_do_not_move_meta_description_or_button() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let mut app = login_jellyfin_app(&server, &ctx);
    let base = server.base_url().to_string();
    let size = Vec2::new(1240.0, 760.0);
    let id = MOVIE_LOGO_WIDE;
    let name = "Titolo Fisso";
    let desc = "Descrizione di prova";
    let item = make_movie_item(
        &base,
        id,
        name,
        Some(logo_url(&base, id)),
        Some(desc),
    );
    set_home_item(&mut app, item);
    app.title_logos.clear();
    server.set_image_delay(Duration::from_secs(30));
    let target = format!("logo_{id}");

    // Waiting for the logo.
    let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    let banner = banner_rect(&out, size);
    assert!(find_banner_name(&out, name, banner).is_none());
    assert!(find_mesh_inside(&out, &ctx, &target, banner).is_none());
    let waiting = capture_layout(&out, size, name, desc);

    // More than a second later, without waiting: move the wait entry back.
    app.title_logos
        .set_waiting_since(id, Instant::now() - Duration::from_secs(2));
    let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    let banner = banner_rect(&out, size);
    assert!(find_banner_name(&out, name, banner).is_some());
    assert!(find_mesh_inside(&out, &ctx, &target, banner).is_none());
    let named = capture_layout(&out, size, name, desc);

    // Logo arrived: inject a texture with the key and name the shelf expects.
    let tex = ctx.load_texture(
        target.clone(),
        egui::ColorImage::new([430, 50], egui::Color32::from_rgb(200, 100, 50)),
        egui::TextureOptions::LINEAR,
    );
    app.images
        .arrived(ImageKey::new(ImageKind::Logo, id), tex);
    let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    let banner = banner_rect(&out, size);
    assert!(find_mesh_inside(&out, &ctx, &target, banner).is_some());
    assert!(find_banner_name(&out, name, banner).is_none());
    let logo = capture_layout(&out, size, name, desc);

    // The same title without any logo address.
    app.images.clear();
    app.catalog_rows.get_mut("c0").unwrap()[0].logo = None;
    let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    let banner = banner_rect(&out, size);
    assert!(find_banner_name(&out, name, banner).is_some());
    assert!(find_mesh_inside(&out, &ctx, &target, banner).is_none());
    let no_logo = capture_layout(&out, size, name, desc);

    assert_same_layout(&waiting, &named);
    assert_same_layout(&waiting, &logo);
    assert_same_layout(&waiting, &no_logo);
}

#[test]
fn test_slow_logo_waits_then_name_then_logo() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let mut app = login_jellyfin_app(&server, &ctx);
    let base = server.base_url().to_string();
    let size = Vec2::new(1240.0, 760.0);
    let id = MOVIE_LOGO_WIDE;
    let name = "Titolo Lento";
    let item = make_movie_item(
        &base,
        id,
        name,
        Some(logo_url(&base, id)),
        None,
    );
    set_home_item(&mut app, item);
    app.title_logos.clear();
    server.set_image_delay(Duration::from_secs(2));
    let target = format!("logo_{id}");
    let start = Instant::now();
    let deadline = start + Duration::from_secs(20);
    let mut name_rect: Option<Rect> = None;
    let mut saw_name = false;
    loop {
        let frame_start = Instant::now();
        let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        let elapsed = frame_start.duration_since(start);
        let banner = banner_rect(&out, size);
        let painted_name = find_banner_name(&out, name, banner);
        let painted_logo = find_mesh_inside(&out, &ctx, &target, banner);
        assert!(
            !(painted_name.is_some() && painted_logo.is_some()),
            "name and logo painted at the same time"
        );
        if elapsed < Duration::from_millis(800) {
            assert!(
                painted_name.is_none() && painted_logo.is_none(),
                "title area painted {elapsed:?} after open: name={} logo={}",
                painted_name.is_some(),
                painted_logo.is_some()
            );
        }
        if let Some(t) = painted_name {
            saw_name = true;
            if name_rect.is_none() {
                name_rect = Some(t.rect);
            }
        }
        if let Some(mesh) = painted_logo {
            assert!(saw_name, "logo replaced the name before the name was ever shown");
            let nr = name_rect.expect("name rect recorded");
            assert!(
                (mesh.rect.left() - nr.left()).abs() < 0.5,
                "logo left {} is not title left {}",
                mesh.rect.left(),
                nr.left()
            );
            assert!(
                (mesh.rect.bottom() - nr.bottom()).abs() < 0.5,
                "logo bottom {} is not title bottom {}",
                mesh.rect.bottom(),
                nr.bottom()
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "slow logo never arrived: saw_name={saw_name}"
        );
        thread::sleep(Duration::from_millis(10));
    }
    assert!(saw_name, "name was never shown while waiting for the slow logo");
}

fn long_title_name() -> String {
    "Un Titolo Molto Lungo Che Occupa Tre Righe Del Banner Della Home".to_string()
}

fn long_description() -> String {
    let base = "Una descrizione molto lunga che occupa diverse righe nel banner della home. ";
    let mut text = String::new();
    while text.chars().count() < 260 {
        text.push_str(base);
    }
    text.chars().take(260).collect()
}

#[test]
fn test_small_windows_keep_banner_and_sheet_contents_inside() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let mut app = login_jellyfin_app(&server, &ctx);
    let base = server.base_url().to_string();
    let id = MOVIE_LOGO_WIDE;
    let name = long_title_name();
    let desc = long_description();
    assert_eq!(desc.chars().count(), 260);
    let target = format!("logo_{id}");

    for size in [Vec2::new(900.0, 560.0), Vec2::new(640.0, 480.0)] {
        app.images.clear();
        app.title_logos.clear();
        server.set_image_delay(Duration::ZERO);
        let item = make_movie_item(
            &base,
            id,
            &name,
            Some(logo_url(&base, id)),
            Some(&desc),
        );
        set_home_item(&mut app, item);

        let out = run_until(&mut app, &ctx, size, Duration::from_secs(20), |out| {
            find_mesh_inside(out, &ctx, &target, banner_rect(out, size)).is_some()
        });
        let banner = banner_rect(&out, size);
        let logo = find_mesh_inside(&out, &ctx, &target, banner)
            .expect("banner logo painted");
        assert!(
            rect_inside(logo.rect, banner),
            "logo outside banner at {size:?}: {:?}",
            logo.rect
        );
        let meta = find_text_inside(&out, "Film   2024", 13.0, banner)
            .unwrap_or_else(|| panic!("meta outside banner at {size:?}"));
        let description = find_text_where(&out, 15.0, banner, |t| {
            t.starts_with("Una descrizione")
        })
        .unwrap_or_else(|| panic!("description outside banner at {size:?}"));
        let play = find_text_inside(&out, "Riproduci", 15.0, banner)
            .unwrap_or_else(|| panic!("Riproduci outside banner at {size:?}"));
        assert!(
            description.rows >= 1 && description.elided,
            "description was not cut with an ellipsis at {size:?}: rows={} elided={}",
            description.rows,
            description.elided
        );
        assert!(meta.rows >= 1 && play.rows >= 1);
        let loaded_layout = LayoutRects {
            meta: meta.rect,
            description: description.rect,
            play: play.rect,
        };

        // Same title without a logo: three-row written name and same layout.
        app.images.clear();
        app.catalog_rows.get_mut("c0").unwrap()[0].logo = None;
        let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        let banner = banner_rect(&out, size);
        let title = find_banner_name(&out, &name, banner)
            .unwrap_or_else(|| panic!("name outside banner at {size:?}"));
        assert_eq!(title.rows, 2, "name is not two rows at {size:?}");
        assert!(title.elided, "long name was not elided at {size:?}");
        assert!(find_mesh_inside(&out, &ctx, &target, banner).is_none());
        let meta = find_text_inside(&out, "Film   2024", 13.0, banner)
            .unwrap_or_else(|| panic!("meta outside banner without logo at {size:?}"));
        let description = find_text_where(&out, 15.0, banner, |t| {
            t.starts_with("Una descrizione")
        })
        .unwrap_or_else(|| panic!("description outside banner without logo at {size:?}"));
        let play = find_text_inside(&out, "Riproduci", 15.0, banner)
            .unwrap_or_else(|| panic!("Riproduci outside banner without logo at {size:?}"));
        assert!(
            description.rows >= 1 && description.elided,
            "description was not cut with an ellipsis at {size:?}: rows={} elided={}",
            description.rows,
            description.elided
        );
        let absent_layout = LayoutRects {
            meta: meta.rect,
            description: description.rect,
            play: play.rect,
        };
        assert_same_layout(&loaded_layout, &absent_layout);

        // Film sheet: logo, name and Riproduci inside the header.
        app.nav = NavFilter::Movies;
        app.open_detail(id.to_string(), &ctx);
        let out = run_until(&mut app, &ctx, size, Duration::from_secs(20), |out| {
            sheet_header_rect(out)
                .is_some_and(|header| find_mesh_inside(out, &ctx, &target, header).is_some())
        });
        let header = sheet_header_rect(&out).expect("sheet header painted");
        let logo = find_mesh_inside(&out, &ctx, &target, header)
            .expect("sheet logo painted");
        assert!(
            rect_inside(logo.rect, header),
            "sheet logo outside header at {size:?}: {:?} vs {header:?}",
            logo.rect
        );
        assert!(
            find_text_inside(&out, "Riproduci", theme::FONT_BUTTON, header).is_some(),
            "sheet Riproduci outside header at {size:?}"
        );
        let close_rect = Rect::from_center_size(
            Pos2::new(header.right() - 30.0, header.top() + 30.0),
            Vec2::splat(theme::MIN_HIT),
        );
        assert!(
            !logo.rect.intersects(close_rect.expand(1.0)),
            "sheet logo {:?} touches close button {close_rect:?} at {size:?}",
            logo.rect
        );

        // The same film without a logo: the written name sits inside the header.
        app.images.clear();
        if let Some(it) = app.items_by_id.get_mut(id) {
            it.logo = None;
        }
        let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        let header = sheet_header_rect(&out).expect("sheet header painted");
        let header_name = find_text_where(&out, theme::FONT_HERO_TITLE_LONG, header, |t| {
            t.starts_with("Un Titolo Molto Lungo")
        })
        .or_else(|| {
            find_text_where(&out, theme::FONT_WINDOW_TITLE, header, |t| {
                t.starts_with("Un Titolo Molto Lungo")
            })
        })
        .unwrap_or_else(|| panic!("sheet name outside header at {size:?}"));
        assert_eq!(header_name.rows, 1, "sheet name wrapped at {size:?}");
        assert!(
            find_text_inside(&out, "Riproduci", theme::FONT_BUTTON, header).is_some(),
            "sheet Riproduci outside header without logo at {size:?}"
        );
        assert!(
            find_mesh_inside(&out, &ctx, &target, header).is_none(),
            "sheet logo painted without address at {size:?}"
        );
        app.show_detail_modal = false;
        app.selected_item_id = None;
    }
}

#[test]
fn test_short_banner_description_is_painted_whole() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let mut app = login_jellyfin_app(&server, &ctx);
    let base = server.base_url().to_string();
    let size = Vec2::new(1240.0, 760.0);
    let id = MOVIE_LOGO_WIDE;
    let name = "Titolo Breve";
    let desc = "Breve descrizione completa.";
    let item = make_movie_item(&base, id, name, None, Some(desc));
    set_home_item(&mut app, item);
    app.title_logos.clear();
    let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    let banner = banner_rect(&out, size);
    let painted = find_text_inside(&out, desc, 15.0, banner)
        .unwrap_or_else(|| panic!("short description not painted whole"));
    assert_eq!(painted.text, desc);
    assert_eq!(painted.rows, 1);
    assert!(!painted.elided);
}
