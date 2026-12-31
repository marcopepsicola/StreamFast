use std::collections::{HashMap, HashSet};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::mock_jellyfin::{MockHost, MockJellyfinServer, MOVIE_IMAGES_404, MOVIE_LOGO_WIDE};
use crate::posters::ImageKey;
use crate::types::{CatalogItem, Episode, Season};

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

fn primary_url(base: &str, n: usize) -> String {
    format!(
        "{base}/Items/{MOVIE_LOGO_WIDE}/Images/Primary?maxWidth=500&n={n}"
    )
}

fn backdrop_url(base: &str, n: usize) -> String {
    format!(
        "{base}/Items/{MOVIE_LOGO_WIDE}/Images/Backdrop/0?maxWidth=960&n={n}"
    )
}

fn not_found_primary_url(base: &str, n: usize) -> String {
    format!(
        "{base}/Items/{MOVIE_IMAGES_404}/Images/Primary?maxWidth=500&n={n}"
    )
}

fn request_n(target: &str) -> Option<(&'static str, usize)> {
    let path = target.split('?').next().unwrap_or(target);
    let kind = if path.contains("/Images/Primary") {
        "primary"
    } else if path.contains("/Images/Backdrop") {
        "backdrop"
    } else {
        return None;
    };
    let query = target.split('?').nth(1)?;
    let n = query
        .split('&')
        .find_map(|part| part.strip_prefix("n=")?.parse().ok())?;
    Some((kind, n))
}

fn instance_image_requests(server: &MockJellyfinServer) -> Vec<(&'static str, usize)> {
    server
        .requests()
        .iter()
        .filter(|r| r.host == MockHost::Instance)
        .filter_map(|r| request_n(&r.target))
        .collect()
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

struct SynthHome {
    hero_id: String,
    poster_n: HashMap<String, usize>,
    names: HashMap<String, String>,
}

fn synth_home(
    app: &mut StreamFastApp,
    base: &str,
    rows: usize,
    cols: usize,
    n_base: usize,
    hero_backdrop_n: Option<usize>,
) -> SynthHome {
    app.catalog_rows.clear();
    app.page_titles = PageTitles::default();
    app.items_by_id.clear();
    app.resume_items.clear();
    app.resume_error = None;
    let mut catalogs = Vec::new();
    let mut poster_n = HashMap::new();
    let mut names = HashMap::new();
    for r in 0..rows {
        let cat_id = format!("c{r:02}");
        catalogs.push(crate::types::CatalogRef {
            media_type: "movie".into(),
            id: cat_id.clone(),
            name: format!("Row {r}"),
        });
        let items: Vec<CatalogItem> = (0..cols)
            .map(|i| {
                let id = format!("r{r:02}_{i:02}");
                let n = n_base + r * cols + i;
                let name = format!("Title {r}-{i}");
                poster_n.insert(id.clone(), n);
                names.insert(id.clone(), name.clone());
                let mut item =
                    poster_test_item(&id, "movie", &name, &primary_url(base, n));
                if r == 0 && i == 0 {
                    item.backdrop = hero_backdrop_n.map(|bn| backdrop_url(base, bn));
                }
                app.items_by_id.insert(id.clone(), item.clone());
                item
            })
            .collect();
        app.page_titles.add(&items);
        app.catalog_rows.insert(cat_id, items);
    }
    app.manifest = Some(Manifest {
        id: "m".into(),
        name: "AIO".into(),
        version: "1.0".into(),
        description: None,
        logo: None,
        types: vec!["movie".into()],
        catalogs,
        search_catalogs: Vec::new(),
    });
    app.manifest_loading = false;
    SynthHome {
        hero_id: "r00_00".into(),
        poster_n,
        names,
    }
}

fn install_series(
    app: &mut StreamFastApp,
    base: &str,
    series_id: &str,
    episodes: usize,
    poster_n: usize,
    backdrop_n: usize,
    ep_n_base: usize,
) -> Vec<usize> {
    let mut item = poster_test_item(
        series_id,
        "series",
        &format!("Serie {series_id}"),
        &primary_url(base, poster_n),
    );
    item.backdrop = Some(backdrop_url(base, backdrop_n));
    item.description = None;
    app.items_by_id.insert(series_id.to_string(), item);
    let season = Season {
        id: "s1".into(),
        number: 1,
        name: "Stagione 1".into(),
    };
    app.seasons_cache
        .insert(series_id.to_string(), vec![season]);
    let mut eps = Vec::new();
    let mut ns = Vec::new();
    for i in 0..episodes {
        let n = ep_n_base + i;
        ns.push(n);
        eps.push(Episode {
            id: format!("{series_id}_ep{i:02}"),
            season_number: 1,
            episode_number: (i + 1) as u32,
            name: format!("Episode {i:02}"),
            description: None,
            runtime_minutes: None,
            image_url: Some(primary_url(base, n)),
            premiere_date: None,
        });
    }
    app.episodes_cache
        .insert(format!("{series_id}:s1"), eps);
    ns
}

fn card_rect_for_name(out: &egui::FullOutput, name: &str, size: Vec2) -> Option<Rect> {
    let poster = theme::poster_size(size);
    let (rects, texts) = collect_output(out);
    let posters: Vec<Rect> = rects
        .iter()
        .filter(|r| {
            (r.rect.width() - poster.x).abs() < 0.5
                && (r.rect.height() - poster.y).abs() < 0.5
        })
        .map(|r| r.rect)
        .collect();
    texts.iter().filter(|t| t.text == name).find_map(|t| {
        posters
            .iter()
            .copied()
            .find(|r| r.contains(t.rect.center()))
    })
}

fn in_view_texture_ids(out: &egui::FullOutput, screen: Rect) -> Vec<egui::TextureId> {
    fn push(
        bounds: Rect,
        clip: Rect,
        screen: Rect,
        id: egui::TextureId,
        out: &mut Vec<egui::TextureId>,
    ) {
        let visible = bounds.intersect(clip).intersect(screen);
        if visible.width() > 0.0 && visible.height() > 0.0 {
            out.push(id);
        }
    }
    fn walk(
        shape: &egui::epaint::Shape,
        clip: Rect,
        screen: Rect,
        out: &mut Vec<egui::TextureId>,
    ) {
        match shape {
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, clip, screen, out);
                }
            }
            egui::epaint::Shape::Mesh(m) => {
                push(m.calc_bounds(), clip, screen, m.texture_id, out);
            }
            egui::epaint::Shape::Rect(r) => {
                if r.fill_texture_id != egui::TextureId::default() && r.uv.is_positive() {
                    push(r.rect, clip, screen, r.fill_texture_id, out);
                }
            }
            _ => {}
        }
    }
    let mut ids = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, cs.clip_rect, screen, &mut ids);
    }
    ids
}

fn key_from_texture_name(name: &str) -> Option<ImageKey> {
    let (kind, rest) = if let Some(rest) = name.strip_prefix("poster_") {
        (ImageKind::Poster, rest)
    } else if let Some(rest) = name.strip_prefix("bd_") {
        (ImageKind::Backdrop, rest)
    } else if let Some(rest) = name.strip_prefix("logo_") {
        (ImageKind::Logo, rest)
    } else if let Some(rest) = name.strip_prefix("land_") {
        (ImageKind::Landscape, rest)
    } else if let Some(rest) = name.strip_prefix("ep_") {
        (ImageKind::Episode, rest)
    } else {
        return None;
    };
    Some(ImageKey::new(kind, rest))
}

fn assert_painted_in_screen_held(
    app: &StreamFastApp,
    ctx: &egui::Context,
    out: &egui::FullOutput,
    screen: Rect,
) {
    for id in in_view_texture_ids(out, screen) {
        if id == egui::TextureId::default() {
            continue;
        }
        let name = texture_name(ctx, id);
        if let Some(key) = key_from_texture_name(&name) {
            assert!(
                app.images.get(key.kind, &key.id).is_some(),
                "painted picture {name:?} inside the screen is not held by the shelf"
            );
        }
    }
}

fn wheel(dy: f32) -> egui::Event {
    egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, dy),
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn test_cap_and_kinds_on_synthetic_home_with_sheet() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_image_delay(Duration::from_millis(60));
    let ctx = egui::Context::default();
    let mut app = login_jellyfin_app(&server, &ctx);
    server.clear_requests();
    app.images.clear();
    let base = server.base_url().to_string();
    let home = synth_home(&mut app, &base, 12, 16, 1, Some(5000));
    let series_id = "series_big";
    let ep_ns = install_series(&mut app, &base, series_id, 30, 6000, 6001, 7000);
    let size = Vec2::new(1000.0, 760.0);
    let pointer = Pos2::new(500.0, 300.0);

    let _ = run_frame(&ctx, size, vec![egui::Event::PointerMoved(pointer)], |ctx| {
        app.draw_frame(ctx)
    });
    let _ = run_frame(&ctx, size, vec![wheel(-500.0)], |ctx| app.draw_frame(ctx));
    let _ = run_frame(&ctx, size, vec![wheel(-500.0)], |ctx| app.draw_frame(ctx));
    assert!(
        app.images.in_flight() > 0,
        "posters should still be downloading before the sheet opens"
    );

    app.open_detail(series_id.to_string(), &ctx);
    app.expanded_seasons.insert(format!("{series_id}:s1"));
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut sheet_steps = 0usize;
    loop {
        let events = if sheet_steps % 2 == 0 {
            vec![egui::Event::PointerMoved(pointer)]
        } else {
            vec![wheel(-400.0)]
        };
        let _ = run_frame(&ctx, size, events, |ctx| app.draw_frame(ctx));
        sheet_steps += 1;
        let reqs = instance_image_requests(&server);
        let has_backdrop = reqs.iter().any(|(kind, n)| *kind == "backdrop" && *n == 6001);
        let has_episode = ep_ns
            .iter()
            .any(|en| reqs.iter().any(|(kind, n)| *kind == "primary" && n == en));
        if has_backdrop && has_episode {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "sheet pictures were not requested: {reqs:?}"
        );
        thread::sleep(Duration::from_millis(10));
    }
    app.show_detail_modal = false;
    app.selected_item_id = None;
    for _ in 0..3 {
        let _ = run_frame(&ctx, size, vec![wheel(-500.0)], |ctx| app.draw_frame(ctx));
    }

    let deadline = Instant::now() + Duration::from_secs(40);
    let mut quiet_frames = 0;
    loop {
        let before = server.requests().len();
        let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        let wanted = app.images.wanted();
        let loaded_all = !wanted.is_empty()
            && wanted
                .iter()
                .all(|job| app.images.get(job.key.kind, &job.key.id).is_some());
        if loaded_all && app.images.in_flight() == 0 && server.requests().len() == before {
            quiet_frames += 1;
            if quiet_frames >= 3 {
                break;
            }
        } else {
            quiet_frames = 0;
        }
        if Instant::now() >= deadline {
            panic!(
                "queue did not go quiet: in_flight={} wanted={} requests={}",
                app.images.in_flight(),
                wanted.len(),
                server.requests().len()
            );
        }
        thread::sleep(Duration::from_millis(10));
    }

    assert_eq!(server.max_open_image_requests(), 10);
    let requests = instance_image_requests(&server);
    let primary_ns: HashSet<usize> = requests
        .iter()
        .filter(|(kind, _)| *kind == "primary")
        .map(|(_, n)| *n)
        .collect();
    let backdrop_ns: HashSet<usize> = requests
        .iter()
        .filter(|(kind, _)| *kind == "backdrop")
        .map(|(_, n)| *n)
        .collect();
    assert!(
        home.poster_n.values().any(|n| primary_ns.contains(n)),
        "no poster was requested"
    );
    assert!(
        backdrop_ns.contains(&5000),
        "banner backdrop was not requested: {backdrop_ns:?}"
    );
    assert!(
        backdrop_ns.contains(&6001),
        "series sheet backdrop was not requested: {backdrop_ns:?}"
    );
    assert!(
        ep_ns.iter().any(|n| primary_ns.contains(n)),
        "no episode picture was requested: {primary_ns:?}"
    );
    let wanted = app.images.wanted();
    assert!(!wanted.is_empty());
    assert!(app.images.in_flight() == 0);
}

#[test]
fn test_all_five_kinds_load_through_shelf_with_cap() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_image_delay(Duration::from_millis(30));
    let log = MockLog::default();
    let status = Arc::new(Mutex::new(PlayerStatus::default()));
    let nf = Arc::new(Mutex::new(None));
    let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
    app.client = Some(Arc::new(AioStreamsClient::new(server.default_config())));
    let ctx = egui::Context::default();
    let base = server.base_url().to_string();
    let kinds = [
        ImageKind::Poster,
        ImageKind::Backdrop,
        ImageKind::Logo,
        ImageKind::Landscape,
        ImageKind::Episode,
    ];
    let mut jobs: Vec<(ImageKey, Vec<String>)> = Vec::new();
    let mut n = 1usize;
    let mut fallback_n = 0usize;
    for kind in kinds {
        for i in 0..4 {
            let id = format!("{kind:?}_{i}").to_lowercase();
            let key = ImageKey::new(kind, id);
            let good = if kind == ImageKind::Landscape {
                format!("{base}/Items/{MOVIE_LOGO_WIDE}/Images/Thumb?maxWidth=560&n={n}")
            } else {
                primary_url(&base, n)
            };
            let urls = if kind == ImageKind::Poster && i == 3 {
                fallback_n = n;
                vec![not_found_primary_url(&base, n), good]
            } else {
                vec![good]
            };
            n += 1;
            jobs.push((key, urls));
        }
    }
    let want_all = |app: &mut StreamFastApp| {
        for (key, urls) in &jobs {
            app.images
                .want(key.kind, &key.id, urls.as_slice(), Priority::Visible);
        }
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        want_all(&mut app);
        app.load_wanted_images(&ctx);
        app.process_messages(&ctx);
        if jobs
            .iter()
            .all(|(key, _)| app.images.get(key.kind, &key.id).is_some())
        {
            break;
        }
        if Instant::now() >= deadline {
            let missing: Vec<String> = jobs
                .iter()
                .filter(|(key, _)| app.images.get(key.kind, &key.id).is_none())
                .map(|(key, _)| key.texture_name())
                .collect();
            panic!("images did not arrive: {missing:?}");
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(app.images.in_flight(), 0);
    assert!(
        server.max_open_image_requests() <= 10,
        "more than 10 image downloads open together: {}",
        server.max_open_image_requests()
    );
    let failed_first = server.requests().iter().any(|r| {
        r.host == MockHost::Instance
            && r.target.contains(MOVIE_IMAGES_404)
            && request_n(&r.target) == Some(("primary", fallback_n))
    });
    assert!(
        failed_first,
        "the 404 first address was not tried before the fallback"
    );
    for (key, _) in &jobs {
        let tex = app.images.get(key.kind, &key.id).expect("image arrived");
        assert_eq!(texture_name(&ctx, tex.id()), key.texture_name());
    }
}

#[test]
fn test_wanted_order_banner_and_sheet_before_page_visible_before_near() {
    let ctx = egui::Context::default();
    let base = "http://127.0.0.1:9/jellyfin";
    let page_items = |base: &str, prefix: &str, n_base: usize| -> Vec<CatalogItem> {
        (0..8)
            .map(|i| {
                let id = format!("{prefix}{i}");
                let mut item = poster_test_item(
                    &id,
                    "movie",
                    &format!("Card {prefix}{i}"),
                    &primary_url(base, n_base + i),
                );
                if prefix == "p" && i == 0 {
                    item.backdrop = Some(backdrop_url(base, 9001));
                    item.name = "Hero Banner".into();
                }
                item
            })
            .collect()
    };
    let row0 = page_items(base, "p", 100);
    let row1 = page_items(base, "q", 200);
    let mut app = make_home_app(
        vec![("c0", "Row 0"), ("c1", "Row 1")],
        vec![("c0", row0.clone()), ("c1", row1.clone())],
    );
    for item in row0.iter().chain(row1.iter()) {
        app.items_by_id.insert(item.id.clone(), item.clone());
    }
    let series_id = "sheet";
    install_series(&mut app, base, series_id, 3, 800, 9002, 700);
    app.open_detail(series_id.to_string(), &ctx);
    let size = Vec2::new(1000.0, 760.0);
    let pointer = Pos2::new(500.0, 300.0);
    let mut out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    for _ in 0..2 {
        out = run_frame(
            &ctx,
            size,
            vec![egui::Event::PointerMoved(pointer)],
            |ctx| app.draw_frame(ctx),
        );
    }

    let wanted = app.images.wanted();
    let index_of = |kind: ImageKind, id: &str| -> Option<usize> {
        wanted
            .iter()
            .position(|job| job.key.kind == kind && job.key.id == id)
    };
    let mut banner_and_sheet = Vec::new();
    for key in [
        (ImageKind::Backdrop, "p0"),
        (ImageKind::Poster, "p0"),
        (ImageKind::Backdrop, series_id),
        (ImageKind::Episode, "sheet_ep00"),
        (ImageKind::Episode, "sheet_ep01"),
        (ImageKind::Episode, "sheet_ep02"),
    ] {
        let idx = index_of(key.0, key.1)
            .unwrap_or_else(|| panic!("banner/sheet picture {:?} not wanted", key));
        banner_and_sheet.push(idx);
    }
    assert!(
        index_of(ImageKind::Poster, series_id).is_none(),
        "sheet asked its poster while its backdrop was loading"
    );
    let mut page_cards: Vec<(usize, String)> = Vec::new();
    for job in wanted {
        if job.key.kind == ImageKind::Poster
            && (job.key.id.starts_with('p') || job.key.id.starts_with('q'))
            && job.key.id != "p0"
        {
            let idx = index_of(ImageKind::Poster, &job.key.id).unwrap();
            page_cards.push((idx, job.key.id.clone()));
        }
    }
    assert!(!page_cards.is_empty(), "no page card was wanted");
    let last_banner_sheet = *banner_and_sheet.iter().max().unwrap();
    let first_page = page_cards.iter().map(|(idx, _)| *idx).min().unwrap();
    assert!(
        last_banner_sheet < first_page,
        "banner/sheet pictures must come before page cards: banner {banner_and_sheet:?}, page {page_cards:?}"
    );

    let central_clip = Rect::from_min_max(Pos2::new(0.0, 60.0), Pos2::new(1000.0, 760.0));
    let poster = theme::poster_size(size);
    let card_size = poster;
    let pad = theme::page_padding(size.x);
    let origin = {
        let (rects, _) = collect_output(&out);
        rects
            .iter()
            .filter(|r| {
                r.fill == theme::SURFACE
                    && (r.rect.width() - poster.x).abs() < 0.5
                    && (r.rect.height() - poster.y).abs() < 0.5
                    && (r.rect.left() - pad).abs() < 0.5
            })
            .map(|r| r.rect)
            .min_by(|a, b| a.top().partial_cmp(&b.top()).unwrap())
            .expect("first page card not painted")
    };
    let card_rect = |id: &str| -> Rect {
        let prefix = id.chars().next().unwrap();
        let idx: usize = id[1..].parse().unwrap();
        let row = if prefix == 'p' { 0.0 } else { 1.0 };
        let top = origin.top()
            + row * (crate::home_view::catalog_row_h(size) + theme::SECTION_GAP);
        let left = origin.left()
            + idx as f32 * (poster.x + theme::POSTER_GAP_DESKTOP);
        Rect::from_min_size(Pos2::new(left, top), card_size)
    };
    let mut visible = Vec::new();
    let mut near = Vec::new();
    for (idx, id) in &page_cards {
        let rect = card_rect(id);
        if rect.intersects(central_clip) {
            visible.push((*idx, id.clone()));
        } else {
            near.push((*idx, id.clone()));
        }
    }
    assert!(!visible.is_empty(), "no visible page card classified");
    assert!(!near.is_empty(), "no near page card classified");
    let last_visible = visible.iter().map(|(idx, _)| *idx).max().unwrap();
    let first_near = near.iter().map(|(idx, _)| *idx).min().unwrap();
    assert!(
        last_visible < first_near,
        "visible page cards must come before near ones: visible {visible:?}, near {near:?}"
    );
}

#[test]
fn test_wanted_cards_left_before_starting_are_not_downloaded() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_image_delay(Duration::from_millis(300));
    let ctx = egui::Context::default();
    let mut app = login_jellyfin_app(&server, &ctx);
    server.clear_requests();
    app.images.clear();
    let base = server.base_url().to_string();
    let home = synth_home(&mut app, &base, 12, 16, 1, Some(9000));
    let size = Vec2::new(1000.0, 1200.0);
    let pointer = Pos2::new(500.0, 400.0);
    let out = run_frame(
        &ctx,
        size,
        vec![egui::Event::PointerMoved(pointer)],
        |ctx| app.draw_frame(ctx),
    );
    let wanted = app.images.wanted().to_vec();
    assert!(wanted.len() > 10, "expected more wanted jobs than slots");
    let started: Vec<ImageKey> = wanted
        .iter()
        .filter(|job| !job.urls.is_empty())
        .take(10)
        .map(|job| job.key.clone())
        .collect();
    assert_eq!(started.len(), 10, "ten downloads should have started");
    assert_eq!(app.images.in_flight(), 10);
    let started_keys: HashSet<ImageKey> = started.into_iter().collect();
    let central_clip = Rect::from_min_max(Pos2::new(0.0, 60.0), Pos2::new(1000.0, 1200.0));
    let mut unstarted_in_view = Vec::new();
    for job in &wanted {
        if job.key.kind != ImageKind::Poster || job.key.id == home.hero_id {
            continue;
        }
        let Some(name) = home.names.get(&job.key.id) else {
            continue;
        };
        let Some(rect) = card_rect_for_name(&out, name, size) else {
            continue;
        };
        if rect.intersects(central_clip) && !started_keys.contains(&job.key) {
            unstarted_in_view.push(job.key.clone());
        }
    }
    assert!(
        !unstarted_in_view.is_empty(),
        "top view had no card left waiting"
    );

    let _ = run_frame(&ctx, size, vec![wheel(-100000.0)], |ctx| {
        app.draw_frame(ctx)
    });

    let deadline = Instant::now() + Duration::from_secs(40);
    let mut quiet_frames = 0;
    loop {
        let before = server.requests().len();
        let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        let wanted = app.images.wanted();
        let loaded_all = !wanted.is_empty()
            && wanted
                .iter()
                .all(|job| app.images.get(job.key.kind, &job.key.id).is_some());
        if loaded_all && app.images.in_flight() == 0 && server.requests().len() == before {
            quiet_frames += 1;
            if quiet_frames >= 2 {
                break;
            }
        } else {
            quiet_frames = 0;
        }
        if Instant::now() >= deadline {
            panic!(
                "queue did not go quiet: in_flight={} requests={}",
                app.images.in_flight(),
                server.requests().len()
            );
        }
        thread::sleep(Duration::from_millis(10));
    }

    let requested_ns: HashSet<usize> = instance_image_requests(&server)
        .into_iter()
        .map(|(_, n)| n)
        .collect();
    for key in &unstarted_in_view {
        let n = home.poster_n.get(&key.id).expect("poster n");
        assert!(
            !requested_ns.contains(n),
            "card {} left before starting was downloaded",
            key.id
        );
    }
}

#[test]
fn test_memory_painted_pictures_held_and_top_evicted_then_returns() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_image_delay(Duration::from_millis(15));
    let ctx = egui::Context::default();
    let mut app = login_jellyfin_app(&server, &ctx);
    server.clear_requests();
    app.images.clear();
    let base = server.base_url().to_string();
    synth_home(&mut app, &base, 8, 12, 100, Some(9999));
    let max_bytes = 4 * 300 * 450 * 4;
    app.images = ImageShelf::with_limits(max_bytes, 10);
    let size = Vec2::new(1000.0, 760.0);
    let pointer = Pos2::new(500.0, 400.0);
    let screen = Rect::from_min_size(Pos2::ZERO, size);

    let settled = |app: &mut StreamFastApp, deadline: Duration| {
        let deadline = Instant::now() + deadline;
        let mut stable = 0;
        loop {
            let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
            assert_painted_in_screen_held(app, &ctx, &out, screen);
            let wanted = app.images.wanted();
            let loaded_all = !wanted.is_empty()
                && wanted
                    .iter()
                    .all(|job| app.images.get(job.key.kind, &job.key.id).is_some());
            if loaded_all && app.images.in_flight() == 0 {
                stable += 1;
                if stable >= 2 {
                    break out;
                }
            } else {
                stable = 0;
            }
            assert!(
                Instant::now() < deadline,
                "queue did not settle: in_flight={} wanted={}",
                app.images.in_flight(),
                app.images.wanted().len()
            );
            thread::sleep(Duration::from_millis(10));
        }
    };

    let out = run_frame(
        &ctx,
        size,
        vec![egui::Event::PointerMoved(pointer)],
        |ctx| app.draw_frame(ctx),
    );
    assert_painted_in_screen_held(&app, &ctx, &out, screen);
    let top_out = settled(&mut app, Duration::from_secs(30));
    let mut top_keys: HashSet<ImageKey> = HashSet::new();
    for id in in_view_texture_ids(&top_out, screen) {
        let name = texture_name(&ctx, id);
        if let Some(key) = key_from_texture_name(&name) {
            top_keys.insert(key);
        }
    }
    assert!(!top_keys.is_empty(), "no top picture was painted");
    let top_posters: Vec<ImageKey> = top_keys
        .iter()
        .filter(|key| key.kind == ImageKind::Poster)
        .cloned()
        .collect();
    assert!(!top_posters.is_empty(), "no top poster was painted");

    let mut saw_bottom = false;
    for _ in 0..80 {
        let out = run_frame(&ctx, size, vec![wheel(-400.0)], |ctx| app.draw_frame(ctx));
        assert_painted_in_screen_held(&app, &ctx, &out, screen);
        for _ in 0..3 {
            let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
            assert_painted_in_screen_held(&app, &ctx, &out, screen);
        }
        let wanted = app.images.wanted();
        if wanted.iter().any(|job| job.key.id.starts_with("r07_")) {
            saw_bottom = true;
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert!(saw_bottom, "never scrolled to the bottom row");
    let _ = settled(&mut app, Duration::from_secs(30));
    for key in &top_keys {
        assert!(
            app.images.get(key.kind, &key.id).is_none(),
            "top picture {:?} was not evicted at the bottom",
            key
        );
    }

    let out = run_frame(&ctx, size, vec![wheel(100000.0)], |ctx| {
        app.draw_frame(ctx)
    });
    assert_painted_in_screen_held(&app, &ctx, &out, screen);
    let _ = settled(&mut app, Duration::from_secs(30));
    for key in &top_keys {
        assert!(
            app.images.get(key.kind, &key.id).is_some(),
            "top picture {:?} did not come back",
            key
        );
    }
}

#[test]
fn test_resume_card_loaded_landscape_wanted_stays_and_no_download_starts() {
    let ctx = egui::Context::default();
    let base = "http://127.0.0.1:9/jellyfin";
    let mut app = make_home_app(vec![], vec![]);
    app.nav = NavFilter::Home;
    let id = "res_land";
    let land_url = format!("{base}/Items/{MOVIE_LOGO_WIDE}/Images/Thumb?maxWidth=560");
    let mut item = poster_test_item(id, "movie", "Film Ripresa", &primary_url(base, 1));
    item.backdrop = Some(backdrop_url(base, 2));
    item.landscape = vec![land_url.clone()];
    app.items_by_id.insert(id.to_string(), item.clone());
    app.resume_items = vec![item];
    app.client = Some(Arc::new(AioStreamsClient::new(closed_port_config())));
    app.images = ImageShelf::with_limits(1, 10);
    let land_tex = ctx.load_texture(
        "land_res_land",
        ColorImage::new([1, 1], Color32::WHITE),
        TextureOptions::LINEAR,
    );
    app.images.want(
        ImageKind::Landscape,
        id,
        &[land_url],
        Priority::Visible,
    );
    let _ = app.images.end_frame(false);
    app.images
        .arrived(ImageKey::new(ImageKind::Landscape, id), land_tex);
    assert!(app.images.get(ImageKind::Landscape, id).is_some());

    let size = Vec2::new(1000.0, 760.0);
    let _ = run_frame(
        &ctx,
        size,
        vec![egui::Event::PointerMoved(Pos2::new(500.0, 300.0))],
        |ctx| app.draw_frame(ctx),
    );
    assert_eq!(
        app.images.in_flight(),
        0,
        "a download started for a loaded landscape picture"
    );
    {
        let wanted = app.images.wanted();
        let keys: Vec<ImageKey> = wanted.iter().map(|job| job.key.clone()).collect();
        assert!(
            keys.contains(&ImageKey::new(ImageKind::Landscape, id)),
            "loaded landscape not wanted while card in view: {keys:?}"
        );
        assert!(
            !keys.contains(&ImageKey::new(ImageKind::Poster, id)),
            "card with loaded landscape asked its poster: {keys:?}"
        );
        assert!(
            !keys.contains(&ImageKey::new(ImageKind::Backdrop, id)),
            "card with loaded landscape asked its backdrop: {keys:?}"
        );
    }
    assert!(
        app.images.get(ImageKind::Landscape, id).is_some(),
        "loaded landscape was evicted under a 1-byte limit"
    );
    for _ in 0..3 {
        let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        assert_eq!(app.images.in_flight(), 0);
        assert!(app.images.get(ImageKind::Landscape, id).is_some());
        let wanted = app.images.wanted();
        let keys: Vec<ImageKey> = wanted.iter().map(|job| job.key.clone()).collect();
        assert!(
            !keys.contains(&ImageKey::new(ImageKind::Poster, id)),
            "poster asked on a later frame: {keys:?}"
        );
        assert!(
            !keys.contains(&ImageKey::new(ImageKind::Backdrop, id)),
            "backdrop asked on a later frame: {keys:?}"
        );
    }
}

#[test]
fn test_episode_rows_ask_only_in_view_or_near_and_scrolling_asks_later() {
    let ctx = egui::Context::default();
    let base = "http://127.0.0.1:9/jellyfin";
    let log = MockLog::default();
    let status = Arc::new(Mutex::new(PlayerStatus::default()));
    let nf = Arc::new(Mutex::new(None));
    let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
    let series_id = "series_eps";
    install_series(&mut app, base, series_id, 30, 800, 801, 1000);
    let season_key = format!("{series_id}:s1");
    app.seasons = vec![Season {
        id: "s1".into(),
        number: 1,
        name: "Stagione 1".into(),
    }];
    app.seasons_series_id = Some(series_id.to_string());
    app.selected_season_idx = 0;
    app.selected_season_id = Some("s1".into());
    app.episodes = app
        .episodes_cache
        .get(&season_key)
        .cloned()
        .expect("episodes cached");
    assert_eq!(app.episodes.len(), 30);
    app.expanded_seasons.insert(season_key);
    app.selected_item_id = Some(series_id.to_string());
    app.show_detail_modal = true;
    let size = Vec2::new(1000.0, 760.0);
    let pointer = Pos2::new(500.0, 380.0);
    let frame = |app: &mut StreamFastApp, events: Vec<egui::Event>| -> egui::FullOutput {
        run_frame(&ctx, size, events, |ctx| {
            app.render_detail_modal(ctx);
            let _ = app.images.end_frame(false);
        })
    };
    let asked_episodes = |app: &StreamFastApp| -> HashSet<String> {
        app.images
            .wanted()
            .iter()
            .filter(|job| job.key.kind == ImageKind::Episode)
            .map(|job| job.key.id.clone())
            .collect()
    };

    let _ = frame(&mut app, vec![egui::Event::PointerMoved(pointer)]);
    let _ = frame(&mut app, vec![]);
    let first = asked_episodes(&app);
    assert!(!first.is_empty(), "no episode row was asked");
    assert!(
        first.len() <= 20,
        "too many episode rows asked at once: {}",
        first.len()
    );
    assert!(
        first.contains(&format!("{series_id}_ep00")),
        "first episode row was not asked: {first:?}"
    );
    for i in 20..30 {
        assert!(
            !first.contains(&format!("{series_id}_ep{i:02}")),
            "far episode row ep{i:02} was asked at the top: {first:?}"
        );
    }

    let mut saw_last = false;
    for _ in 0..60 {
        let _ = frame(&mut app, vec![wheel(-400.0)]);
        if asked_episodes(&app).contains(&format!("{series_id}_ep29")) {
            saw_last = true;
            break;
        }
    }
    assert!(
        saw_last,
        "scrolling the episode list did not ask the later rows"
    );
}

#[test]
fn test_old_generation_image_answers_with_backdrop_and_episode_store_nothing_and_free_places() {
    let log = MockLog::default();
    let status = Arc::new(Mutex::new(PlayerStatus::default()));
    let nf = Arc::new(Mutex::new(None));
    let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
    let ctx = egui::Context::default();
    let url = "/p/x.png".to_string();
    let live = [
        ImageKey::new(ImageKind::Backdrop, "live_bd1"),
        ImageKey::new(ImageKind::Backdrop, "live_bd2"),
        ImageKey::new(ImageKind::Episode, "live_ep1"),
        ImageKey::new(ImageKind::Episode, "live_ep2"),
    ];
    for key in &live {
        app.images
            .want(key.kind, &key.id, std::slice::from_ref(&url), Priority::Visible);
    }
    assert_eq!(app.images.end_frame(true).len(), 4);
    assert_eq!(app.images.in_flight(), 4);
    let old_gen = app.generation.wrapping_sub(1);
    let one_px = || ImageRgba {
        width: 1,
        height: 1,
        pixels: vec![255, 255, 255, 255],
    };
    app.tx
        .send(WorkerMsg::ImageLoaded {
            gen: old_gen,
            key: ImageKey::new(ImageKind::Backdrop, "old_bd"),
            image: one_px(),
        })
        .unwrap();
    app.tx
        .send(WorkerMsg::ImageLoaded {
            gen: old_gen,
            key: ImageKey::new(ImageKind::Episode, "old_ep"),
            image: one_px(),
        })
        .unwrap();
    app.tx
        .send(WorkerMsg::ImageFailed {
            gen: old_gen,
            key: ImageKey::new(ImageKind::Backdrop, "old_fail_bd"),
            cache_only: false,
        })
        .unwrap();
    app.tx
        .send(WorkerMsg::ImageFailed {
            gen: old_gen,
            key: ImageKey::new(ImageKind::Episode, "old_fail_ep"),
            cache_only: false,
        })
        .unwrap();
    app.process_messages(&ctx);
    assert_eq!(
        app.images.in_flight(),
        0,
        "old answers did not free their places"
    );
    assert!(app.images.is_empty(), "old answers stored an image");
    assert!(app.images.get(ImageKind::Backdrop, "old_bd").is_none());
    assert!(app.images.get(ImageKind::Episode, "old_ep").is_none());
}
