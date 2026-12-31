use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::mock_jellyfin::MockJellyfinServer;

use super::*;

fn size() -> Vec2 {
    Vec2::new(1000.0, 700.0)
}

fn catalog_app(server: &MockJellyfinServer) -> StreamFastApp {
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

fn wait_manifest(app: &mut StreamFastApp, ctx: &egui::Context) {
    assert!(
        pump_until(app, ctx, Duration::from_secs(20), |a| a.manifest.is_some()),
        "manifest did not arrive"
    );
}

fn page_catalog_ids(app: &StreamFastApp, want_series: bool) -> Vec<String> {
    app.page_catalogs(want_series)
        .into_iter()
        .map(|c| c.id)
        .collect()
}

fn requests_for_ids(server: &MockJellyfinServer, ids: &[String]) -> usize {
    server
        .requests()
        .into_iter()
        .filter(|r| {
            r.method == "GET"
                && ids
                    .iter()
                    .any(|id| r.target.contains(&format!("ParentId={id}")))
        })
        .count()
}

fn max_open_catalog_requests(server: &MockJellyfinServer) -> usize {
    let mut events: Vec<(Instant, i32)> = Vec::new();
    for r in server.requests() {
        if r.method == "GET" && r.target.contains("ParentId=") {
            let end = r.answered_at.unwrap_or_else(Instant::now);
            events.push((r.received_at, 1));
            events.push((end, -1));
        }
    }
    events.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut open = 0;
    let mut max = 0;
    for (_, delta) in events {
        open += delta;
        if open > max {
            max = open;
        }
    }
    max as usize
}

fn make_failed_due(app: &mut StreamFastApp) {
    let Some(manifest) = app.manifest.as_ref() else {
        return;
    };
    let ids: Vec<String> = manifest.catalogs.iter().map(|c| c.id.clone()).collect();
    let now = Instant::now();
    for id in ids {
        if app.catalog_pages.retry_at(&id).is_some() {
            app.catalog_pages.set_retry_at(&id, now);
        }
    }
}

fn run_page_until(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    done: impl Fn(&StreamFastApp) -> bool,
    make_due: bool,
    timeout: Duration,
) {
    let _ = browse_frame_with_events(
        app,
        ctx,
        size(),
        vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
    );
    let deadline = Instant::now() + timeout;
    loop {
        if make_due {
            make_failed_due(app);
        }
        app.process_messages(ctx);
        let _ = browse_frame_with_events(
            app,
            ctx,
            size(),
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -100_000.0),
                modifiers: egui::Modifiers::NONE,
            }],
        );
        app.process_messages(ctx);
        if done(app) && !app.catalog_queue.is_busy() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "page did not finish: films {} series {} rows {} errors {:?} busy {}",
            app.page_titles.titles(false).len(),
            app.page_titles.titles(true).len(),
            app.catalog_rows.len(),
            app.catalog_errors.keys().collect::<Vec<_>>(),
            app.catalog_queue.is_busy()
        );
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn test_film_and_series_pages_reach_every_title_once_with_at_most_four_open() {
    for (nav, want_series, label) in [
        (NavFilter::Movies, false, "film"),
        (NavFilter::Series, true, "serie"),
    ] {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        server.set_catalog_size(130);
        server.set_max_page(50);
        server.set_catalog_delay(Duration::from_millis(5));
        let mut app = catalog_app(&server);
        let ctx = egui::Context::default();
        app.connect(&ctx);
        wait_manifest(&mut app, &ctx);
        app.nav = nav;
        let ids = page_catalog_ids(&app, want_series);
        let expected = ids.len() * 130;
        run_page_until(
            &mut app,
            &ctx,
            |a| a.page_titles.titles(want_series).len() >= expected,
            false,
            Duration::from_secs(90),
        );
        let titles = app.page_titles.titles(want_series);
        assert_eq!(
            titles.len(),
            expected,
            "{label}: reached {} of {}",
            titles.len(),
            expected
        );
        let unique: HashSet<&str> = titles.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(unique.len(), expected, "{label}: a title arrived twice");
        let max_open = max_open_catalog_requests(&server);
        assert!(
            max_open <= MAX_OPEN_CATALOGS,
            "{label}: {max_open} catalog requests open at once"
        );
        assert!(max_open > 1, "{label}: requests never overlapped");
    }
}

#[test]
fn test_server_ignoring_start_index_ends_without_asking_for_ever() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_catalog_size(60);
    server.set_max_page(20);
    server.set_ignores_start_index(true);
    server.set_catalog_delay(Duration::from_millis(2));
    let mut app = catalog_app(&server);
    let ctx = egui::Context::default();
    app.connect(&ctx);
    wait_manifest(&mut app, &ctx);
    app.nav = NavFilter::Movies;
    let ids = page_catalog_ids(&app, false);
    let expected_unique = ids.len() * 20;
    run_page_until(
        &mut app,
        &ctx,
        |a| ids.iter().all(|id| a.catalog_pages.is_ended(id)),
        false,
        Duration::from_secs(60),
    );
    assert_eq!(app.page_titles.titles(false).len(), expected_unique);
    assert_eq!(
        requests_for_ids(&server, &ids),
        ids.len() * 2,
        "each catalog must stop after the repeated page"
    );
    let before = server.requests().len();
    let deadline = Instant::now() + Duration::from_millis(300);
    while Instant::now() < deadline {
        let _ = browse_frame_with_events(&mut app, &ctx, size(), vec![]);
        app.process_messages(&ctx);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        server.requests().len(),
        before,
        "server ignoring StartIndex was asked again after ending"
    );
}

#[test]
fn test_failed_answers_are_asked_again_and_every_film_arrives() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_catalog_size(50);
    server.set_max_page(20);
    server.set_catalog_delay(Duration::from_millis(3));
    let mut app = catalog_app(&server);
    let ctx = egui::Context::default();
    app.connect(&ctx);
    wait_manifest(&mut app, &ctx);
    app.nav = NavFilter::Movies;
    let ids = page_catalog_ids(&app, false);
    let expected = ids.len() * 50;
    // Let the first four catalogs arrive, then fail the next two catalog requests.
    let _ = browse_frame_with_events(
        &mut app,
        &ctx,
        size(),
        vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
    );
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.process_messages(&ctx);
        let _ = browse_frame_with_events(&mut app, &ctx, size(), vec![]);
        app.process_messages(&ctx);
        if !app.catalog_queue.is_busy() && !app.page_titles.titles(false).is_empty() {
            break;
        }
        assert!(Instant::now() < deadline, "initial catalogs did not settle");
        thread::sleep(Duration::from_millis(2));
    }
    let before_fail = requests_for_ids(&server, &ids);
    server.fail_next_catalog_requests(2);
    run_page_until(
        &mut app,
        &ctx,
        |a| {
            a.page_titles.titles(false).len() >= expected && a.catalog_errors.is_empty()
        },
        true,
        Duration::from_secs(90),
    );
    let titles = app.page_titles.titles(false);
    assert_eq!(titles.len(), expected);
    let unique: HashSet<&str> = titles.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(unique.len(), expected);
    let requests = requests_for_ids(&server, &ids);
    assert!(
        requests > before_fail + ids.len(),
        "failed requests were not repeated: {before_fail} then {requests}"
    );
}

#[test]
fn test_first_cards_do_not_move_when_pages_arrive() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_catalog_size(60);
    server.set_max_page(20);
    server.set_catalog_delay(Duration::from_millis(3));
    let mut app = catalog_app(&server);
    let ctx = egui::Context::default();
    app.connect(&ctx);
    wait_manifest(&mut app, &ctx);
    app.nav = NavFilter::Movies;
    let ids = page_catalog_ids(&app, false);
    let first_page_total = ids.len() * 20;
    let _ = browse_frame_with_events(
        &mut app,
        &ctx,
        size(),
        vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
    );
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.process_messages(&ctx);
        let _ = browse_frame_with_events(&mut app, &ctx, size(), vec![]);
        app.process_messages(&ctx);
        if !app.catalog_queue.is_busy() && !app.page_titles.titles(false).is_empty() {
            break;
        }
        assert!(Instant::now() < deadline, "initial catalogs did not settle");
        thread::sleep(Duration::from_millis(2));
    }
    let first_name = app.page_titles.titles(false)[0].name.clone();
    let painted_before = browse_painted_texts(&mut app, &ctx, size());
    let top_before = painted_before
        .iter()
        .find(|t| t.text == "Film")
        .expect("page header not painted")
        .rect
        .min
        .y;
    let before = painted_before
        .iter()
        .find(|t| t.text == first_name)
        .unwrap_or_else(|| {
            panic!(
                "first card {first_name:?} not painted: {:?}",
                painted_before.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
            )
        })
        .rect
        .min;
    run_page_until(
        &mut app,
        &ctx,
        |a| a.page_titles.titles(false).len() > first_page_total,
        false,
        Duration::from_secs(90),
    );
    // Back to the top: the test scrolls with wheel events whose smoothed input delta must
    // cancel and decay, so wait for the scroll to be back at the top, with no scroll delta
    // left and the catalog queue idle.
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut last_label_y: Option<f32> = None;
    let painted_after = loop {
        app.process_messages(&ctx);
        let at_top_now = last_label_y.is_some_and(|y| (y - top_before).abs() <= 0.5);
        let events = if at_top_now {
            Vec::new()
        } else {
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, 100_000.0),
                modifiers: egui::Modifiers::NONE,
            }]
        };
        let out = browse_frame_with_events(&mut app, &ctx, size(), events);
        app.process_messages(&ctx);
        let (_, texts) = collect_output(&out);
        let label_y = texts
            .iter()
            .find(|t| t.text == "Film")
            .map(|t| t.rect.min.y);
        last_label_y = label_y;
        let at_top = label_y.is_some_and(|y| (y - top_before).abs() <= 0.5);
        let scroll_delta = ctx.input(|i| i.smooth_scroll_delta);
        let scroll_idle = scroll_delta.y.abs() < 0.001;
        let queue_idle = !app.catalog_queue.is_busy();
        if at_top && scroll_idle && queue_idle {
            break texts;
        }
        assert!(
            Instant::now() < deadline,
            "did not get back to the top: label {label_y:?} vs {top_before}, scroll delta {scroll_delta:?}, queue idle {queue_idle}"
        );
        thread::sleep(Duration::from_millis(2));
    };
    let after = painted_after
        .iter()
        .find(|t| t.text == first_name)
        .unwrap_or_else(|| {
            panic!(
                "first card {first_name:?} not painted after paging: {:?}",
                painted_after.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
            )
        })
        .rect
        .min;
    assert!(
        (before - after).length() <= 1.0,
        "first card moved: before {before:?}, after {after:?}"
    );
}

#[test]
fn test_saved_catalogs_and_catalog_rows_hold_only_the_first_page() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_catalog_size(40);
    server.set_max_page(15);
    server.set_catalog_delay(Duration::from_millis(3));
    let dir = catalogs_temp_dir("catalog_pages");
    let mut app = catalog_app(&server);
    app.catalogs_dir = Some(dir.clone());
    let account = crate::saved_home::account_key(&app.base_url, &app.uuid);
    let saved_path = dir
        .join("home")
        .join(format!("cat-{}.json", crate::cache::hash_key(&account)));
    let ctx = egui::Context::default();
    app.connect(&ctx);
    wait_manifest(&mut app, &ctx);
    app.nav = NavFilter::Movies;
    let ids = page_catalog_ids(&app, false);
    let first_page_total = ids.len() * 15;
    run_page_until(
        &mut app,
        &ctx,
        |a| a.page_titles.titles(false).len() > first_page_total,
        false,
        Duration::from_secs(60),
    );
    // Back to the top so the page stops asking and the first-page save can finish.
    let _ = browse_frame_with_events(
        &mut app,
        &ctx,
        size(),
        vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, 100_000.0),
            modifiers: egui::Modifiers::NONE,
        }],
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        app.process_messages(&ctx);
        let _ = browse_frame_with_events(&mut app, &ctx, size(), vec![]);
        app.process_messages(&ctx);
        if !app.catalog_queue.is_busy()
            && !app.catalogs_dirty
            && app.catalogs_saver.is_none()
            && saved_path.exists()
        {
            break;
        }
        assert!(Instant::now() < deadline, "catalogs were not saved");
        thread::sleep(Duration::from_millis(5));
    }
    let films = app.page_titles.titles(false).len();
    let mut rows_total = 0;
    for id in &ids {
        let row = app
            .catalog_rows
            .get(id)
            .unwrap_or_else(|| panic!("movie catalog {id} missing from rows"));
        assert_eq!(row.len(), 15, "row {id} took later pages");
        rows_total += row.len();
    }
    assert!(
        films > rows_total,
        "later page titles did not arrive: films {films}, rows {rows_total}"
    );
    let saved = crate::saved_home::load_catalogs_in(&dir, &account)
        .expect("saved home readable");
    for id in &ids {
        let saved_row = saved
            .rows
            .get(id)
            .unwrap_or_else(|| panic!("movie catalog {id} missing from saved file"));
        let row = &app.catalog_rows[id];
        let saved_ids: Vec<&str> = saved_row.iter().map(|it| it.id.as_str()).collect();
        let row_ids: Vec<&str> = row.iter().map(|it| it.id.as_str()).collect();
        assert_eq!(saved_ids, row_ids, "saved row {id} changed");
        assert_eq!(saved_row.len(), 15, "saved row {id} took later pages");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_opening_a_title_of_a_later_page_works() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_catalog_size(40);
    server.set_max_page(15);
    server.set_catalog_delay(Duration::from_millis(3));
    let mut app = catalog_app(&server);
    let ctx = egui::Context::default();
    app.connect(&ctx);
    wait_manifest(&mut app, &ctx);
    app.nav = NavFilter::Movies;
    let ids = page_catalog_ids(&app, false);
    let first_page_total = ids.len() * 15;
    run_page_until(
        &mut app,
        &ctx,
        |a| a.page_titles.titles(false).len() > first_page_total,
        false,
        Duration::from_secs(60),
    );
    let first_ids: HashSet<String> = app
        .catalog_rows
        .values()
        .flat_map(|row| row.iter().map(|it| it.id.clone()))
        .collect();
    // Let the smooth scroll and any in-flight answers settle before locating the card.
    for _ in 0..20 {
        let _ = browse_frame_with_events(&mut app, &ctx, size(), vec![]);
        app.process_messages(&ctx);
        thread::sleep(Duration::from_millis(2));
    }
    let out = browse_frame_with_events(&mut app, &ctx, size(), vec![]);
    let visible = visible_texts_with_pos(&out);
    let later = app
        .page_titles
        .titles(false)
        .iter()
        .find(|it| {
            !first_ids.contains(&it.id)
                && visible.iter().any(|(text, _)| text == &it.name)
        })
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "no later-page title visible; painted: {:?}",
                visible.iter().map(|(t, _)| t.clone()).collect::<Vec<_>>()
            )
        });
    assert!(app.items_by_id.contains_key(&later.id));
    let (_, pos) = visible
        .iter()
        .find(|(text, _)| text == &later.name)
        .unwrap()
        .clone();
    let click_at = Pos2::new(pos.x + 6.0, pos.y + 6.0);
    let _ = browse_frame_with_events(
        &mut app,
        &ctx,
        size(),
        vec![egui::Event::PointerMoved(click_at)],
    );
    for pressed in [true, false] {
        let _ = browse_frame_with_events(
            &mut app,
            &ctx,
            size(),
            vec![egui::Event::PointerButton {
                pos: click_at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        app.process_messages(&ctx);
    }
    assert_eq!(app.selected_item_id.as_deref(), Some(later.id.as_str()));
    assert!(app.show_detail_modal, "detail modal did not open");
}

#[test]
fn test_home_error_below_the_top_is_asked_again() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let mut app = catalog_app(&server);
    let ctx = egui::Context::default();
    server.fail_next_catalog_requests(1);
    app.connect(&ctx);
    wait_manifest(&mut app, &ctx);
    let _ = browse_frame_with_events(
        &mut app,
        &ctx,
        size(),
        vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
    );
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.process_messages(&ctx);
        let _ = browse_frame_with_events(&mut app, &ctx, size(), vec![]);
        app.process_messages(&ctx);
        if !app.catalog_errors.is_empty() && !app.catalog_queue.is_busy() {
            break;
        }
        assert!(Instant::now() < deadline, "failed catalog did not answer");
        thread::sleep(Duration::from_millis(2));
    }
    let failed_id = app
        .catalog_errors
        .keys()
        .next()
        .cloned()
        .expect("no error");
    let failed_name = app
        .manifest
        .as_ref()
        .unwrap()
        .catalogs
        .iter()
        .find(|c| c.id == failed_id)
        .map(|c| c.name.clone())
        .expect("failed catalog in manifest");
    let prefix = format!("Impossibile caricare il catalogo \"{failed_name}\".");
    // Scroll down until the error row is painted below the top of the visible area.
    let mut error_y = None;
    for _ in 0..40 {
        let out = browse_frame_with_events(&mut app, &ctx, size(), vec![]);
        app.process_messages(&ctx);
        let texts = visible_texts_with_pos(&out);
        if let Some((_, pos)) = texts.iter().find(|(text, _)| text.starts_with(&prefix)) {
            if pos.y > 20.0 {
                error_y = Some(pos.y);
                break;
            }
        }
        let _ = browse_frame_with_events(
            &mut app,
            &ctx,
            size(),
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -80.0),
                modifiers: egui::Modifiers::NONE,
            }],
        );
        thread::sleep(Duration::from_millis(5));
    }
    assert!(
        error_y.is_some(),
        "error row did not appear below the visible top"
    );
    let before_requests = requests_for_ids(&server, &[failed_id.clone()]);
    // Error text stays while the retry has not happened yet.
    let out = browse_frame_with_events(&mut app, &ctx, size(), vec![]);
    let texts: Vec<String> = visible_texts_with_pos(&out)
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    assert!(
        texts.iter().any(|t| t.starts_with(&prefix)),
        "error text disappeared before the retry"
    );
    app.catalog_pages
        .set_retry_at(&failed_id, Instant::now());
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let _ = browse_frame_with_events(&mut app, &ctx, size(), vec![]);
        app.process_messages(&ctx);
        if app.catalog_rows.contains_key(&failed_id) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "error row below the top was not asked again (requests {})",
            requests_for_ids(&server, &[failed_id.clone()])
        );
        thread::sleep(Duration::from_millis(5));
    }
    assert!(
        requests_for_ids(&server, &[failed_id.clone()]) > before_requests,
        "no new request for the failed catalog"
    );
    assert!(!app.catalog_errors.contains_key(&failed_id));
}

#[test]
fn test_home_without_scrolling_does_not_ask_the_last_catalog() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let mut app = catalog_app(&server);
    let ctx = egui::Context::default();
    app.connect(&ctx);
    wait_manifest(&mut app, &ctx);
    app.nav = NavFilter::Home;
    let _ = browse_frame_with_events(
        &mut app,
        &ctx,
        size(),
        vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut last_state = (usize::MAX, usize::MAX);
    loop {
        app.process_messages(&ctx);
        let _ = browse_frame_with_events(&mut app, &ctx, size(), vec![]);
        app.process_messages(&ctx);
        let catalog_requests = server
            .requests()
            .into_iter()
            .filter(|r| r.method == "GET" && r.target.contains("ParentId="))
            .count();
        let state = (catalog_requests, app.catalog_rows.len());
        if !app.catalog_queue.is_busy()
            && app.catalog_rows.len() >= FIRST_CATALOGS
            && state == last_state
        {
            break;
        }
        last_state = state;
        assert!(
            Instant::now() < deadline,
            "home catalogs did not settle: rows {} requests {} busy {}",
            app.catalog_rows.len(),
            catalog_requests,
            app.catalog_queue.is_busy()
        );
        thread::sleep(Duration::from_millis(2));
    }
    let catalogs = app.manifest.as_ref().unwrap().catalogs.clone();
    assert!(
        catalogs.len() > FIRST_CATALOGS + 1,
        "too few catalogs in the manifest: {}",
        catalogs.len()
    );
    let asked: Vec<String> = server
        .requests()
        .into_iter()
        .filter(|r| r.method == "GET" && r.target.contains("ParentId="))
        .map(|r| r.target)
        .collect();
    assert!(!asked.is_empty(), "no catalog was asked on Home");
    let last_id = catalogs.last().unwrap().id.clone();
    assert!(
        !asked
            .iter()
            .any(|target| target.contains(&format!("ParentId={last_id}"))),
        "last catalog {last_id} was asked without scrolling: {asked:?}"
    );
    assert!(
        app.catalog_rows.len() < catalogs.len(),
        "every catalog arrived without scrolling: {}",
        app.catalog_rows.len()
    );
}
