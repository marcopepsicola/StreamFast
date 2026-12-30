use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::mock_jellyfin::{
    MockHost, MockJellyfinServer, EPISODE_WITH_IMAGE, EPISODE_WITHOUT_IMAGE, MOVIE_IMAGES_404,
    MOVIE_LOGO_WIDE, MOVIE_NO_IMAGES, MOVIE_ONLY_BACKDROP, MOVIE_WITH_THUMB,
};
use crate::posters::ImageKey;
use crate::types::CatalogItem;

use super::*;

fn landscape_size() -> Vec2 {
    let w = theme::LANDSCAPE_W;
    Vec2::new(w, w * 9.0 / 16.0)
}

fn picture_rect(card: Rect) -> Rect {
    Rect::from_min_size(card.min, landscape_size())
}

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

fn texture_size(ctx: &egui::Context, id: egui::TextureId) -> [usize; 2] {
    let mgr = ctx.tex_manager();
    let guard = mgr.read();
    guard.meta(id).map(|m| m.size).unwrap_or([0, 0])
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

/// Logged-in app whose home shows only the Continue Watching row from the server.
fn resume_only_home(server: &MockJellyfinServer, ctx: &egui::Context) -> StreamFastApp {
    let mut app = login_jellyfin_app(server, ctx);
    let deadline = Instant::now() + Duration::from_secs(20);
    while app.catalog_queue.is_busy() {
        app.process_messages(ctx);
        assert!(Instant::now() < deadline, "catalogs did not finish loading");
        thread::sleep(Duration::from_millis(10));
    }
    app.catalog_queue.clear();
    app.catalog_rows.clear();
    app.page_titles = PageTitles::default();
    if let Some(manifest) = app.manifest.as_mut() {
        manifest.catalogs.clear();
    }
    app.images.clear();
    app
}

#[derive(Clone, Debug)]
struct PaintedMesh {
    id: egui::TextureId,
    name: String,
    rect: Rect,
}

fn paint_meshes(out: &egui::FullOutput, ctx: &egui::Context) -> Vec<PaintedMesh> {
    fn walk(shape: &egui::epaint::Shape, ctx: &egui::Context, out: &mut Vec<PaintedMesh>) {
        match shape {
            egui::epaint::Shape::Mesh(m) => out.push(PaintedMesh {
                id: m.texture_id,
                name: texture_name(ctx, m.texture_id),
                rect: m.calc_bounds(),
            }),
            egui::epaint::Shape::Rect(r)
                if r.fill_texture_id != egui::TextureId::default() =>
            {
                out.push(PaintedMesh {
                    id: r.fill_texture_id,
                    name: texture_name(ctx, r.fill_texture_id),
                    rect: r.rect,
                })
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

fn rect_inside(inner: Rect, outer: Rect) -> bool {
    inner.min.x >= outer.min.x - 0.5
        && inner.min.y >= outer.min.y - 0.5
        && inner.max.x <= outer.max.x + 0.5
        && inner.max.y <= outer.max.y + 0.5
}

fn rect_near(a: Rect, b: Rect) -> bool {
    (a.min.x - b.min.x).abs() < 0.5
        && (a.min.y - b.min.y).abs() < 0.5
        && (a.max.x - b.max.x).abs() < 0.5
        && (a.max.y - b.max.y).abs() < 0.5
}

fn sheet_header_rect(out: &egui::FullOutput) -> Option<Rect> {
    let (rects, _) = collect_output(out);
    rects
        .iter()
        .filter(|r| {
            r.fill == BG_HERO && r.rect.height() > 100.0 && r.rect.height() < 459.0
        })
        .map(|r| r.rect)
        .max_by(|a, b| a.width().partial_cmp(&b.width()).unwrap())
}

fn is_picture(name: &str) -> bool {
    name.starts_with("poster_") || name.starts_with("bd_") || name.starts_with("land_")
}

fn painted_pictures_inside(
    out: &egui::FullOutput,
    ctx: &egui::Context,
    area: Rect,
) -> Vec<PaintedMesh> {
    paint_meshes(out, ctx)
        .into_iter()
        .filter(|m| is_picture(&m.name) && rect_inside(m.rect, area))
        .collect()
}

fn painted_picture_names(out: &egui::FullOutput, ctx: &egui::Context, area: Rect) -> Vec<String> {
    painted_pictures_inside(out, ctx, area)
        .into_iter()
        .map(|m| m.name)
        .collect()
}

fn card_rect_from_title(out: &egui::FullOutput, name: &str, card_w: f32, card_h: f32) -> Rect {
    let (_, texts) = collect_output(out);
    let text = texts
        .iter()
        .filter(|t| t.text == name)
        .max_by(|a, b| a.rect.top().partial_cmp(&b.rect.top()).unwrap())
        .unwrap_or_else(|| {
            panic!(
                "card title {name:?} not painted: {:?}",
                texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
            )
        });
    let left = text.rect.left() - 2.0;
    let top = text.rect.top() - card_h - 6.0;
    Rect::from_min_size(Pos2::new(left, top), Vec2::new(card_w, card_h + 28.0))
}

fn landscape_card_rect(out: &egui::FullOutput, name: &str) -> Rect {
    let (_, texts) = collect_output(out);
    let title = texts
        .iter()
        .filter(|t| t.text == name)
        .max_by(|a, b| a.rect.top().partial_cmp(&b.rect.top()).unwrap())
        .unwrap_or_else(|| {
            panic!(
                "card title {name:?} not painted: {:?}",
                texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
            )
        });
    let size = landscape_size();
    let left = title.rect.left();
    let top = title.rect.top() - theme::CARD_TEXT_GAP - size.y;
    Rect::from_min_size(
        Pos2::new(left, top),
        Vec2::new(
            size.x,
            size.y + theme::CARD_TEXT_GAP + title.rect.height() + 20.0,
        ),
    )
}

fn poster_card_rect(out: &egui::FullOutput, name: &str) -> Rect {
    card_rect_from_title(out, name, POSTER_W, POSTER_H)
}

fn primary_url_of(base: &str, film: &str) -> String {
    format!("{base}/Items/{film}/Images/Primary?maxWidth=560&quality=85")
}

fn thumb_url_of(base: &str, film: &str) -> String {
    format!("{base}/Items/{film}/Images/Thumb?maxWidth=560&quality=85")
}

fn backdrop_url_of(base: &str, film: &str) -> String {
    format!("{base}/Items/{film}/Images/Backdrop/0?maxWidth=960&quality=85")
}

fn missing_backdrop_url(base: &str) -> String {
    format!(
        "{base}/Items/{MOVIE_IMAGES_404}/Images/Backdrop/0?maxWidth=960&quality=85"
    )
}

fn wide_item(id: &str, name: &str) -> CatalogItem {
    CatalogItem {
        id: id.into(),
        media_type: "movie".into(),
        name: name.into(),
        ..Default::default()
    }
}

fn home_with_items(server: &MockJellyfinServer, items: Vec<CatalogItem>) -> StreamFastApp {
    let mut app = make_home_app(vec![], vec![]);
    app.client = Some(Arc::new(AioStreamsClient::new(server.default_config())));
    for item in &items {
        app.items_by_id.insert(item.id.clone(), item.clone());
    }
    app.resume_items = items;
    app
}

fn wanted_kinds_for(app: &StreamFastApp, id: &str) -> Vec<ImageKind> {
    app.images
        .wanted()
        .iter()
        .filter(|job| job.key.id == id)
        .map(|job| job.key.kind)
        .collect()
}

fn settle_home(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    timeout: Duration,
) -> egui::FullOutput {
    let deadline = Instant::now() + timeout;
    let mut quiet = 0;
    loop {
        let out = run_frame(ctx, size, vec![], |ctx| app.draw_frame(ctx));
        let (all_done, in_flight, wanted_desc) = {
            let wanted = app.images.wanted();
            let all_done = !wanted.is_empty()
                && wanted.iter().all(|job| {
                    app.images.get(job.key.kind, &job.key.id).is_some()
                        || app.images.has_failed(job.key.kind, &job.key.id)
                });
            let wanted_desc: Vec<(ImageKind, String)> = wanted
                .iter()
                .map(|job| (job.key.kind, job.key.id.clone()))
                .collect();
            (all_done, app.images.in_flight(), wanted_desc)
        };
        if all_done && in_flight == 0 {
            quiet += 1;
            if quiet >= 3 {
                return out;
            }
        } else {
            quiet = 0;
        }
        assert!(
            Instant::now() < deadline,
            "home images did not settle: in_flight={in_flight} wanted={wanted_desc:?}"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[derive(Clone, Copy, Debug)]
enum Surface {
    Sheet,
    Start,
}

fn surface_area(out: &egui::FullOutput, surface: Surface, size: Vec2) -> Option<Rect> {
    match surface {
        Surface::Sheet => sheet_header_rect(out),
        Surface::Start => Some(Rect::from_min_size(Pos2::ZERO, size)),
    }
}

fn open_surface_app(
    server: &MockJellyfinServer,
    surface: Surface,
    item: CatalogItem,
) -> StreamFastApp {
    let id = item.id.clone();
    let name = item.name.clone();
    let mut app = make_home_app(vec![], vec![]);
    app.client = Some(Arc::new(AioStreamsClient::new(server.default_config())));
    app.items_by_id.insert(id.clone(), item);
    match surface {
        Surface::Sheet => {
            app.selected_item_id = Some(id);
            app.show_detail_modal = true;
        }
        Surface::Start => {
            app.view = View::Browse;
            app.start_screen = Some(StartScreen::new(id, name));
        }
    }
    app
}

fn preload_picture(app: &mut StreamFastApp, ctx: &egui::Context, kind: ImageKind, id: &str) {
    let name = ImageKey::new(kind, id).texture_name();
    let size = match kind {
        ImageKind::Poster => [300, 450],
        ImageKind::Backdrop => [960, 540],
        ImageKind::Landscape => [560, 315],
        _ => [1, 1],
    };
    let tex = ctx.load_texture(
        name,
        ColorImage::new(size, Color32::WHITE),
        TextureOptions::LINEAR,
    );
    app.images.arrived(ImageKey::new(kind, id), tex);
}

fn step(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    surface: Surface,
) -> (egui::FullOutput, Option<Rect>) {
    let out = run_frame(ctx, size, vec![], |ctx| app.draw_frame(ctx));
    let area = surface_area(&out, surface, size);
    (out, area)
}

fn step_until_area(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    surface: Surface,
) -> (egui::FullOutput, Rect) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let (out, area) = step(app, ctx, size, surface);
        if let Some(area) = area {
            return (out, area);
        }
        assert!(
            Instant::now() < deadline,
            "{surface:?} area was not painted"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn pump_until_pictures(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    surface: Surface,
    expected: &[&str],
    id: &str,
    forbid_poster: bool,
    timeout: Duration,
) -> (egui::FullOutput, Rect) {
    let deadline = Instant::now() + timeout;
    loop {
        let (out, area) = step(app, ctx, size, surface);
        if forbid_poster {
            assert!(
                !wanted_kinds_for(app, id).contains(&ImageKind::Poster),
                "{surface:?} {id}: poster was wanted while another picture was available: {:?}",
                wanted_kinds_for(app, id)
            );
        }
        if let Some(area) = area {
            let names = painted_picture_names(&out, ctx, area);
            let shown: Vec<&str> = names.iter().map(String::as_str).collect();
            if shown == expected {
                return (out, area);
            }
            if forbid_poster {
                assert!(
                    !names.iter().any(|n| n.starts_with("poster_")),
                    "{surface:?} {id}: poster painted: {names:?}"
                );
            }
        }
        assert!(
            Instant::now() < deadline,
            "{surface:?} {id}: expected pictures {expected:?} were not painted"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn check_card_chrome(
    out: &egui::FullOutput,
    ctx: &egui::Context,
    name: &str,
    picture: Option<(&str, [usize; 2])>,
) {
    let card = landscape_card_rect(out, name);
    let p_rect = picture_rect(card);
    let pics = painted_pictures_inside(out, ctx, card);
    match picture {
        Some((expected, size)) => {
            assert_eq!(
                pics.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
                vec![expected],
                "{name} pictures"
            );
            assert_eq!(texture_size(ctx, pics[0].id), size, "{name} picture size");
            for pic in &pics {
                assert!(rect_inside(pic.rect, card), "{name} picture outside card");
            }
        }
        None => assert!(
            pics.is_empty(),
            "{name} painted pictures: {:?}",
            pics.iter().map(|m| &m.name).collect::<Vec<_>>()
        ),
    }
    let (_, texts) = collect_output(out);
    let title = texts
        .iter()
        .filter(|t| t.text == name)
        .max_by(|a, b| a.rect.top().partial_cmp(&b.rect.top()).unwrap())
        .unwrap_or_else(|| panic!("{name} title not painted"));
    assert!(
        (title.rect.top() - (p_rect.bottom() + theme::CARD_TEXT_GAP)).abs() < 0.5,
        "{name} title not 9 px below the picture: {:?} vs {:?}",
        title.rect,
        p_rect
    );
    let bars: Vec<(Rect, egui::epaint::RectShape)> = collect_clipped_rects(out)
        .into_iter()
        .filter(|(clip, r)| {
            r.fill == theme::ACCENT
                && (clip.height() - theme::PROGRESS_HEIGHT).abs() < 0.01
                && rect_inside(*clip, p_rect)
        })
        .collect();
    assert_eq!(bars.len(), 1, "{name} progress bars: {bars:?}");
    let (clip, shape) = &bars[0];
    assert!(
        (clip.width() - theme::LANDSCAPE_W * 0.4).abs() < 0.5,
        "{name} progress bar width {}",
        clip.width()
    );
    assert!(
        (clip.left() - p_rect.left()).abs() < 0.5,
        "{name} bar left"
    );
    assert!(
        (clip.bottom() - p_rect.bottom()).abs() < 0.5,
        "{name} bar bottom"
    );
    assert!(rect_near(shape.rect, p_rect), "{name} bar is not the picture rect");
}

#[test]
fn test_resume_row_paints_only_landscape_pictures() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let mut app = resume_only_home(&server, &ctx);
    let ids: Vec<String> = app.resume_items.iter().map(|i| i.id.clone()).collect();
    assert_eq!(
        ids,
        vec![
            EPISODE_WITH_IMAGE.to_string(),
            MOVIE_WITH_THUMB.to_string(),
            EPISODE_WITHOUT_IMAGE.to_string(),
            MOVIE_ONLY_BACKDROP.to_string(),
            MOVIE_NO_IMAGES.to_string(),
        ]
    );
    let size = Vec2::new(1700.0, 760.0);
    let out = settle_home(&mut app, &ctx, size, Duration::from_secs(20));

    let expected: [(&str, Option<[usize; 2]>); 5] = [
        (EPISODE_WITH_IMAGE, Some([360, 203])),
        (MOVIE_WITH_THUMB, Some([560, 315])),
        (EPISODE_WITHOUT_IMAGE, Some([640, 360])),
        (MOVIE_ONLY_BACKDROP, Some([640, 360])),
        (MOVIE_NO_IMAGES, None),
    ];
    for (id, expected_size) in expected {
        let item = app
            .resume_items
            .iter()
            .find(|i| i.id == id)
            .unwrap_or_else(|| panic!("resume item {id} missing"));
        let title = crate::home_view::continue_texts(item).0;
        let card = landscape_card_rect(&out, &title);
        let p_rect = picture_rect(card);
        let pics = painted_pictures_inside(&out, &ctx, card);
        let wanted = wanted_kinds_for(&app, id);
        assert!(
            !wanted.contains(&ImageKind::Poster),
            "{id} poster wanted: {wanted:?}"
        );
        assert!(
            !wanted.contains(&ImageKind::Backdrop),
            "{id} backdrop wanted: {wanted:?}"
        );
        match expected_size {
            Some(exp) => {
                let name = format!("land_{id}");
                assert_eq!(
                    pics.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
                    vec![name.as_str()],
                    "{id} pictures"
                );
                assert_eq!(texture_size(&ctx, pics[0].id), exp, "{id} picture size");
                assert!(rect_inside(pics[0].rect, card), "{id} picture outside card");
            }
            None => {
                assert!(
                    pics.is_empty(),
                    "{id} painted: {:?}",
                    pics.iter().map(|m| &m.name).collect::<Vec<_>>()
                );
                let (rects, texts) = collect_output(&out);
                assert!(
                    rects
                        .iter()
                        .any(|r| r.fill == theme::SURFACE && rect_near(r.rect, p_rect)),
                    "{id} picture area is not on SURFACE"
                );
                assert!(
                    texts.iter().any(|t| {
                        t.text == title
                            && (t.rect.top() - (p_rect.bottom() + theme::CARD_TEXT_GAP)).abs() < 0.5
                    }),
                    "{id} title not painted under the picture"
                );
                if item.name != title {
                    assert!(
                        !texts.iter().any(|t| t.text == item.name),
                        "{id} joined name painted on the card"
                    );
                }
            }
        }
    }
}

#[test]
fn test_loaded_poster_and_backdrop_ignored_by_resume_cards() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let mut app = resume_only_home(&server, &ctx);
    for id in [EPISODE_WITH_IMAGE, MOVIE_NO_IMAGES] {
        preload_picture(&mut app, &ctx, ImageKind::Poster, id);
        preload_picture(&mut app, &ctx, ImageKind::Backdrop, id);
        assert!(app.images.get(ImageKind::Poster, id).is_some());
        assert!(app.images.get(ImageKind::Backdrop, id).is_some());
    }
    let size = Vec2::new(1700.0, 760.0);
    let out = settle_home(&mut app, &ctx, size, Duration::from_secs(20));

    let ep = app
        .resume_items
        .iter()
        .find(|i| i.id == EPISODE_WITH_IMAGE)
        .cloned()
        .expect("episode resume item");
    let ep_title = crate::home_view::continue_texts(&ep).0;
    let ep_card = landscape_card_rect(&out, &ep_title);
    let ep_pics = painted_pictures_inside(&out, &ctx, ep_card);
    let ep_name = format!("land_{EPISODE_WITH_IMAGE}");
    assert_eq!(
        ep_pics.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
        vec![ep_name.as_str()]
    );
    assert_eq!(texture_size(&ctx, ep_pics[0].id), [360, 203]);
    assert!(!wanted_kinds_for(&app, EPISODE_WITH_IMAGE).contains(&ImageKind::Poster));
    assert!(!wanted_kinds_for(&app, EPISODE_WITH_IMAGE).contains(&ImageKind::Backdrop));

    let no = app
        .resume_items
        .iter()
        .find(|i| i.id == MOVIE_NO_IMAGES)
        .cloned()
        .expect("no-image film resume item");
    let no_title = crate::home_view::continue_texts(&no).0;
    let no_card = landscape_card_rect(&out, &no_title);
    let no_p_rect = picture_rect(no_card);
    let no_pics = painted_pictures_inside(&out, &ctx, no_card);
    assert!(
        no_pics.is_empty(),
        "no-image film painted pictures: {:?}",
        no_pics.iter().map(|m| &m.name).collect::<Vec<_>>()
    );
    assert!(!wanted_kinds_for(&app, MOVIE_NO_IMAGES).contains(&ImageKind::Poster));
    assert!(!wanted_kinds_for(&app, MOVIE_NO_IMAGES).contains(&ImageKind::Backdrop));
    let (rects, texts) = collect_output(&out);
    assert!(
        texts.iter().any(|t| {
            t.text == no_title
                && (t.rect.top() - (no_p_rect.bottom() + theme::CARD_TEXT_GAP)).abs() < 0.5
        }),
        "no-image film title not painted under the picture"
    );
    assert!(
        rects
            .iter()
            .any(|r| r.fill == theme::SURFACE && rect_near(r.rect, no_p_rect)),
        "no-image film picture area is not on SURFACE"
    );
}

#[test]
fn test_landscape_tries_next_address_when_taller_than_wide() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let base = server.base_url().to_string();
    let two = CatalogItem {
        id: "tall_two".into(),
        media_type: "movie".into(),
        name: "Due Indirizzi".into(),
        landscape: vec![
            primary_url_of(&base, MOVIE_WITH_THUMB),
            thumb_url_of(&base, MOVIE_WITH_THUMB),
        ],
        ..Default::default()
    };
    let only = CatalogItem {
        id: "tall_only".into(),
        media_type: "movie".into(),
        name: "Solo Verticale".into(),
        landscape: vec![primary_url_of(&base, MOVIE_ONLY_BACKDROP)],
        ..Default::default()
    };
    let mut app = home_with_items(&server, vec![two.clone(), only.clone()]);
    let size = Vec2::new(1000.0, 760.0);
    let deadline = Instant::now() + Duration::from_secs(20);
    let out = loop {
        let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        let two_card = landscape_card_rect(&out, &two.name);
        let painted_two = painted_picture_names(&out, &ctx, two_card);
        if painted_two == vec!["land_tall_two".to_string()]
            && app.images.has_failed(ImageKind::Landscape, "tall_only")
            && app.images.in_flight() == 0
        {
            break out;
        }
        assert!(
            Instant::now() < deadline,
            "vertical landscape case did not settle: painted={painted_two:?} failed={} in_flight={}",
            app.images.has_failed(ImageKind::Landscape, "tall_only"),
            app.images.in_flight()
        );
        thread::sleep(Duration::from_millis(10));
    };

    let two_card = landscape_card_rect(&out, &two.name);
    let pics = painted_pictures_inside(&out, &ctx, two_card);
    assert_eq!(pics.len(), 1, "tall_two pictures: {:?}", pics.iter().map(|m| &m.name).collect::<Vec<_>>());
    assert_eq!(pics[0].name, "land_tall_two");
    assert_eq!(texture_size(&ctx, pics[0].id), [560, 315]);
    assert!(app.images.get(ImageKind::Poster, "tall_two").is_none());

    let only_card = landscape_card_rect(&out, &only.name);
    let only_p_rect = picture_rect(only_card);
    assert!(
        painted_pictures_inside(&out, &ctx, only_card).is_empty(),
        "tall_only painted a picture"
    );
    assert!(app.images.has_failed(ImageKind::Landscape, "tall_only"));
    assert!(app.images.get(ImageKind::Landscape, "tall_only").is_none());
    let (rects, texts) = collect_output(&out);
    assert!(
        texts.iter().any(|t| {
            t.text == only.name
                && (t.rect.top() - (only_p_rect.bottom() + theme::CARD_TEXT_GAP)).abs() < 0.5
        }),
        "tall_only title not painted under the picture"
    );
    assert!(
        rects
            .iter()
            .any(|r| r.fill == theme::SURFACE && rect_near(r.rect, only_p_rect)),
        "tall_only picture area is not on SURFACE"
    );

    let reqs: Vec<String> = server
        .requests()
        .iter()
        .filter(|r| r.host == MockHost::Instance)
        .map(|r| r.target.clone())
        .collect();
    let pos = |needle: &str| reqs.iter().position(|t| t.contains(needle));
    let primary_needle = format!("/Items/{MOVIE_WITH_THUMB}/Images/Primary");
    let thumb_needle = format!("/Items/{MOVIE_WITH_THUMB}/Images/Thumb");
    let p_primary = pos(&primary_needle)
        .unwrap_or_else(|| panic!("primary not requested: {reqs:?}"));
    let p_thumb = pos(&thumb_needle).unwrap_or_else(|| panic!("thumb not requested: {reqs:?}"));
    assert!(
        p_primary < p_thumb,
        "primary was not tried before thumb: {reqs:?}"
    );
    assert_eq!(
        reqs.iter().filter(|t| t.contains(&primary_needle)).count(),
        1
    );
    assert_eq!(reqs.iter().filter(|t| t.contains(&thumb_needle)).count(), 1);
    let only_needle = format!("/Items/{MOVIE_ONLY_BACKDROP}/Images/Primary");
    assert_eq!(
        reqs.iter().filter(|t| t.contains(&only_needle)).count(),
        1,
        "requests: {reqs:?}"
    );
    assert!(
        !reqs.iter().any(|t| t.contains("/Images/Backdrop")),
        "backdrop requested: {reqs:?}"
    );
}

fn resume_two_app(server: &MockJellyfinServer) -> StreamFastApp {
    let base = server.base_url().to_string();
    let with = CatalogItem {
        id: "rc_with".into(),
        media_type: "movie".into(),
        name: "Scheda Con Foto".into(),
        landscape: vec![thumb_url_of(&base, MOVIE_WITH_THUMB)],
        progress_percent: Some(40.0),
        ..Default::default()
    };
    let without = CatalogItem {
        id: "rc_without".into(),
        media_type: "movie".into(),
        name: "Scheda Senza Foto".into(),
        progress_percent: Some(40.0),
        ..Default::default()
    };
    home_with_items(server, vec![with, without])
}

#[test]
fn test_resume_cards_menu_and_click_work_with_and_without_picture() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let size = Vec2::new(1000.0, 760.0);

    let ctx = egui::Context::default();
    let mut app = resume_two_app(&server);
    let out = settle_home(&mut app, &ctx, size, Duration::from_secs(20));
    check_card_chrome(
        &out,
        &ctx,
        "Scheda Con Foto",
        Some(("land_rc_with", [560, 315])),
    );
    check_card_chrome(&out, &ctx, "Scheda Senza Foto", None);

    for name in ["Scheda Con Foto", "Scheda Senza Foto"] {
        let ctx = egui::Context::default();
        let mut app = resume_two_app(&server);
        let out = settle_home(&mut app, &ctx, size, Duration::from_secs(20));
        let card = landscape_card_rect(&out, name);
        let p_rect = picture_rect(card);
        let pos = p_rect.center();
        let _ = run_frame(
            &ctx,
            size,
            vec![egui::Event::PointerMoved(pos)],
            |ctx| app.draw_frame(ctx),
        );
        let _ = run_frame(
            &ctx,
            size,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.draw_frame(ctx),
        );
        let _ = run_frame(
            &ctx,
            size,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.draw_frame(ctx),
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
            let (_, texts) = collect_output(&out);
            if texts
                .iter()
                .any(|t| t.text == "Rimuovi da Continua a guardare")
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "{name}: context menu missing: {:?}",
                texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    for (name, id) in [
        ("Scheda Con Foto", "rc_with"),
        ("Scheda Senza Foto", "rc_without"),
    ] {
        let ctx = egui::Context::default();
        let mut app = resume_two_app(&server);
        app.streams_cache.insert(id.into(), make_versions(3));
        app.last_versions
            .entry("p1".into())
            .or_default()
            .insert(id.into(), remembered_v2());
        click_text(&ctx, size, name, |ctx| app.draw_frame(ctx));
        assert_eq!(app.view, View::Player, "{name}: click did not start the title");
        assert_eq!(app.active_stream_idx, Some(1), "{name}: remembered version");
        assert_eq!(
            app.streams[1].version_id.as_deref(),
            Some("v2"),
            "{name}: remembered stream"
        );
        assert!(
            app.start_screen
                .as_ref()
                .is_some_and(|ss| ss.opened && ss.item_id == id),
            "{name}: start screen not opened"
        );
    }
}

#[test]
fn test_wide_picture_backdrop_wins_on_sheet_and_start() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let base = server.base_url().to_string();
    let size = Vec2::new(1000.0, 760.0);
    for surface in [Surface::Sheet, Surface::Start] {
        let ctx = egui::Context::default();
        let id = match surface {
            Surface::Sheet => "wide_a_sheet",
            Surface::Start => "wide_a_start",
        };
        let mut item = wide_item(id, "Titolo Backdrop");
        item.backdrop = Some(backdrop_url_of(&base, MOVIE_LOGO_WIDE));
        item.landscape = vec![thumb_url_of(&base, MOVIE_WITH_THUMB)];
        item.poster = Some(primary_url_of(&base, MOVIE_LOGO_WIDE));
        let mut app = open_surface_app(&server, surface, item);
        preload_picture(&mut app, &ctx, ImageKind::Backdrop, id);
        let (out, area) = step_until_area(&mut app, &ctx, size, surface);
        let pics = painted_picture_names(&out, &ctx, area);
        assert_eq!(pics, vec![format!("bd_{id}")], "{surface:?}");
        let kinds = wanted_kinds_for(&app, id);
        assert!(
            kinds.contains(&ImageKind::Backdrop),
            "{surface:?}: backdrop not wanted: {kinds:?}"
        );
        assert!(
            !kinds.contains(&ImageKind::Landscape),
            "{surface:?}: landscape wanted with backdrop there: {kinds:?}"
        );
        assert!(
            !kinds.contains(&ImageKind::Poster),
            "{surface:?}: poster wanted with backdrop there: {kinds:?}"
        );
    }
}

#[test]
fn test_wide_picture_backdrop_404_shows_landscape_on_sheet_and_start() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let base = server.base_url().to_string();
    let size = Vec2::new(1000.0, 760.0);
    for (surface, tag) in [(Surface::Sheet, "sheet"), (Surface::Start, "start")] {
        for case in ["404", "none"] {
            server.clear_requests();
            let ctx = egui::Context::default();
            let id = format!("wide_b_{tag}_{case}");
            let mut item = wide_item(&id, "Titolo Landscape");
            item.backdrop = if case == "404" {
                Some(missing_backdrop_url(&base))
            } else {
                None
            };
            item.landscape = vec![thumb_url_of(&base, MOVIE_WITH_THUMB)];
            item.poster = Some(primary_url_of(&base, MOVIE_LOGO_WIDE));
            let mut app = open_surface_app(&server, surface, item);
            let land_name = format!("land_{id}");
            let (out, area) = pump_until_pictures(
                &mut app,
                &ctx,
                size,
                surface,
                &[land_name.as_str()],
                &id,
                true,
                Duration::from_secs(20),
            );
            let pics = painted_pictures_inside(&out, &ctx, area);
            assert_eq!(pics.len(), 1, "{surface:?} {case}");
            assert_eq!(pics[0].name, land_name);
            assert_eq!(texture_size(&ctx, pics[0].id), [560, 315]);
            assert!(
                app.images.get(ImageKind::Poster, &id).is_none(),
                "{surface:?} {case}: poster loaded"
            );
            let poster_needle = format!("/Items/{MOVIE_LOGO_WIDE}/Images/Primary");
            let poster_hits = server
                .requests()
                .iter()
                .filter(|r| r.host == MockHost::Instance && r.target.contains(&poster_needle))
                .count();
            assert_eq!(
                poster_hits, 0,
                "{surface:?} {case}: poster was requested"
            );
        }
    }
}

#[test]
fn test_wide_picture_poster_last_resort_and_nothing_missing_on_sheet_and_start() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let base = server.base_url().to_string();
    let size = Vec2::new(1000.0, 760.0);
    for (surface, tag) in [(Surface::Sheet, "sheet"), (Surface::Start, "start")] {
        for case in ["portrait", "absent"] {
            let ctx = egui::Context::default();
            let id = format!("wide_d_{tag}_{case}");
            let mut item = wide_item(&id, "Titolo Poster");
            item.backdrop = Some(missing_backdrop_url(&base));
            item.landscape = if case == "portrait" {
                vec![primary_url_of(&base, MOVIE_WITH_THUMB)]
            } else {
                Vec::new()
            };
            item.poster = Some(primary_url_of(&base, MOVIE_LOGO_WIDE));
            let mut app = open_surface_app(&server, surface, item);
            let poster_name = format!("poster_{id}");
            let (out, area) = pump_until_pictures(
                &mut app,
                &ctx,
                size,
                surface,
                &[poster_name.as_str()],
                &id,
                false,
                Duration::from_secs(20),
            );
            let pics = painted_pictures_inside(&out, &ctx, area);
            assert_eq!(pics.len(), 1, "{surface:?} {case}");
            assert_eq!(pics[0].name, poster_name);
            assert_eq!(texture_size(&ctx, pics[0].id), [300, 450]);
            assert!(wanted_kinds_for(&app, &id).contains(&ImageKind::Poster));
            if case == "portrait" {
                assert!(
                    app.images.has_failed(ImageKind::Landscape, &id),
                    "{surface:?}: portrait landscape was not discarded"
                );
            }
        }

        let ctx = egui::Context::default();
        let id = format!("wide_e_{tag}");
        let item = wide_item(&id, "Titolo Vuoto");
        let mut app = open_surface_app(&server, surface, item);
        let (out, area) = step_until_area(&mut app, &ctx, size, surface);
        assert!(
            painted_pictures_inside(&out, &ctx, area).is_empty(),
            "{surface:?}: all-missing item painted a picture"
        );
        assert!(
            wanted_kinds_for(&app, &id).is_empty(),
            "{surface:?}: all-missing item wanted {:?}",
            wanted_kinds_for(&app, &id)
        );
        for _ in 0..3 {
            let (out, area) = step(&mut app, &ctx, size, surface);
            let area = area.expect("surface area disappeared");
            assert!(
                painted_pictures_inside(&out, &ctx, area).is_empty(),
                "{surface:?}: all-missing item painted a picture later"
            );
        }
    }
}

#[test]
fn test_wide_picture_waits_for_loading_backdrop_on_sheet_and_start() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let base = server.base_url().to_string();
    let size = Vec2::new(1000.0, 760.0);
    for (surface, tag) in [(Surface::Sheet, "sheet"), (Surface::Start, "start")] {
        // Backdrop still loading with the poster already in memory.
        {
            server.set_image_delay(Duration::from_secs(30));
            let ctx = egui::Context::default();
            let id = format!("wide_f_{tag}");
            let mut item = wide_item(&id, "Titolo Attesa Poster");
            item.backdrop = Some(backdrop_url_of(&base, MOVIE_LOGO_WIDE));
            item.poster = Some(primary_url_of(&base, MOVIE_LOGO_WIDE));
            let mut app = open_surface_app(&server, surface, item);
            preload_picture(&mut app, &ctx, ImageKind::Poster, &id);
            for frame in 0..3 {
                let (out, area) = step(&mut app, &ctx, size, surface);
                let kinds = wanted_kinds_for(&app, &id);
                assert!(
                    kinds.contains(&ImageKind::Backdrop),
                    "{surface:?} frame {frame}: backdrop not wanted: {kinds:?}"
                );
                assert!(
                    !kinds.contains(&ImageKind::Poster),
                    "{surface:?} frame {frame}: poster wanted while backdrop loading: {kinds:?}"
                );
                assert!(
                    !kinds.contains(&ImageKind::Landscape),
                    "{surface:?} frame {frame}: landscape wanted while backdrop loading: {kinds:?}"
                );
                if let Some(area) = area {
                    let pics = painted_picture_names(&out, &ctx, area);
                    assert!(
                        pics.is_empty(),
                        "{surface:?} frame {frame}: painted while backdrop loading: {pics:?}"
                    );
                }
            }
            assert!(
                app.images.in_flight() > 0,
                "{surface:?}: backdrop download did not start"
            );
            assert!(
                app.images.get(ImageKind::Poster, &id).is_some(),
                "{surface:?}: preloaded poster lost"
            );
        }
        // Backdrop still loading with the landscape in memory: landscape now, backdrop once it arrives.
        {
            server.set_image_delay(Duration::from_secs(1));
            let ctx = egui::Context::default();
            let id = format!("wide_g_{tag}");
            let mut item = wide_item(&id, "Titolo Attesa Backdrop");
            item.backdrop = Some(backdrop_url_of(&base, MOVIE_LOGO_WIDE));
            item.landscape = vec![thumb_url_of(&base, MOVIE_WITH_THUMB)];
            item.poster = Some(primary_url_of(&base, MOVIE_LOGO_WIDE));
            let mut app = open_surface_app(&server, surface, item);
            preload_picture(&mut app, &ctx, ImageKind::Landscape, &id);
            let land_name = format!("land_{id}");
            let bd_name = format!("bd_{id}");
            let (out, area) = step_until_area(&mut app, &ctx, size, surface);
            let pics = painted_picture_names(&out, &ctx, area);
            assert_eq!(
                pics,
                vec![land_name.clone()],
                "{surface:?}: landscape not painted while the backdrop loads"
            );
            let kinds = wanted_kinds_for(&app, &id);
            assert!(kinds.contains(&ImageKind::Backdrop), "{surface:?}: {kinds:?}");
            assert!(kinds.contains(&ImageKind::Landscape), "{surface:?}: {kinds:?}");
            assert!(!kinds.contains(&ImageKind::Poster), "{surface:?}: {kinds:?}");
            assert!(
                app.images.in_flight() > 0,
                "{surface:?}: backdrop is not loading"
            );
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                let (out, area) = step(&mut app, &ctx, size, surface);
                assert!(
                    !wanted_kinds_for(&app, &id).contains(&ImageKind::Poster),
                    "{surface:?}: poster wanted while waiting for the backdrop"
                );
                let area = area.expect("surface area disappeared");
                let pics = painted_picture_names(&out, &ctx, area);
                assert!(
                    pics.iter().all(|n| n == &land_name || n == &bd_name),
                    "{surface:?}: unexpected picture {pics:?}"
                );
                if pics == vec![bd_name.clone()] {
                    break;
                }
                assert!(Instant::now() < deadline, "{surface:?}: backdrop did not arrive");
                thread::sleep(Duration::from_millis(10));
            }
        }
    }
    server.set_image_delay(Duration::ZERO);
}

#[test]
fn test_poster_row_card_still_paints_poster_with_backdrop_and_landscape_loaded() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let base = server.base_url().to_string();
    let hero = CatalogItem {
        id: "row_hero".into(),
        media_type: "movie".into(),
        name: "Grande Titolo".into(),
        ..Default::default()
    };
    let target = CatalogItem {
        id: "row_target".into(),
        media_type: "movie".into(),
        name: "Scheda Poster".into(),
        poster: Some(primary_url_of(&base, MOVIE_LOGO_WIDE)),
        backdrop: Some(backdrop_url_of(&base, MOVIE_WITH_THUMB)),
        landscape: vec![thumb_url_of(&base, MOVIE_WITH_THUMB)],
        ..Default::default()
    };
    let mut app = make_home_app(
        vec![("c0", "Film")],
        vec![("c0", vec![hero.clone(), target.clone()])],
    );
    app.client = Some(Arc::new(AioStreamsClient::new(server.default_config())));
    for item in [&hero, &target] {
        app.items_by_id.insert(item.id.clone(), item.clone());
    }
    preload_picture(&mut app, &ctx, ImageKind::Backdrop, "row_target");
    preload_picture(&mut app, &ctx, ImageKind::Landscape, "row_target");
    let size = Vec2::new(1000.0, 1400.0);
    let out = settle_home(&mut app, &ctx, size, Duration::from_secs(20));
    let card = poster_card_rect(&out, "Scheda Poster");
    let pics = painted_pictures_inside(&out, &ctx, card);
    assert_eq!(
        pics.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
        vec!["poster_row_target"]
    );
    assert_eq!(texture_size(&ctx, pics[0].id), [300, 450]);
    let kinds = wanted_kinds_for(&app, "row_target");
    assert!(kinds.contains(&ImageKind::Poster), "{kinds:?}");
    assert!(!kinds.contains(&ImageKind::Backdrop), "{kinds:?}");
    assert!(!kinds.contains(&ImageKind::Landscape), "{kinds:?}");
    assert!(app.images.get(ImageKind::Backdrop, "row_target").is_some());
    assert!(app.images.get(ImageKind::Landscape, "row_target").is_some());
}
