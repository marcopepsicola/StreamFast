//! TMDB facts for poster labels, from a real session to the saved file.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui;
use serde_json::{json, Value};

use crate::image_cache::ImageCache;
use crate::mock_jellyfin::{
    MockJellyfinServer, TmdbKeys, MOCK_TMDB_ACCESS_TOKEN, MOCK_TMDB_API_KEY, MOVIE_LOGO_DARK,
    MOVIE_LOGO_TALL, MOVIE_LOGO_WIDE,
};
use crate::posters::ImageKind;
use crate::tmdb::TmdbKeyState;
use crate::tmdb_search::{FactsOutcome, FactsQuery, Query};
use crate::types::{CatalogItem, CatalogRef, Manifest};
use crate::watch_positions::WatchStore;

use super::saved_start::{
    click_painted_text, frame, frames_until, new_ctx, reopened_app, temp_dir,
};
use super::tmdb_fallback::{
    api_requests, fake_hosts, fallback_home_app, login_tmdb_app, request_path, run_draw_frame,
    wait_key_state, wait_login_ready,
};
use super::watched_labels::{inside, text_rects, texture_rects};
use super::*;

const SIZE: Vec2 = Vec2::new(1000.0, 900.0);

pub(super) fn is_facts_path(path: &str) -> bool {
    let segs: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    segs.len() == 3 && segs[0] == "3" && matches!(segs[1], "tv" | "movie" | "find")
}

/// The two trending rankings are one pair for the whole app; `is_facts_path`
/// leaves them out and tests count them explicitly with `trending_requests`.
pub(super) fn is_trending_path(path: &str) -> bool {
    path == "/3/trending/movie/week" || path == "/3/trending/tv/week"
}

fn facts_requests(server: &MockJellyfinServer) -> Vec<String> {
    api_requests(server)
        .into_iter()
        .map(|r| request_path(&r.target).to_string())
        .filter(|path| is_facts_path(path))
        .collect()
}

fn trending_requests(server: &MockJellyfinServer) -> Vec<String> {
    api_requests(server)
        .into_iter()
        .map(|r| request_path(&r.target).to_string())
        .filter(|path| is_trending_path(path))
        .collect()
}

/// Says in memory that both trending rankings are fresh, so a test about
/// title facts does not send the trending pair.
fn seed_fresh_trending(app: &mut StreamFastApp) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut facts = crate::label_facts::LabelFacts::default();
    for series in [false, true] {
        let query = FactsQuery::Trending { series };
        assert!(facts.start(&query));
        facts.finish(
            &query,
            &FactsOutcome::Answer(crate::tmdb_search::FactsAnswer::Trending(Vec::new())),
            now,
            Instant::now(),
        );
    }
    facts.mark_saved();
    app.poster_labels.set_facts(facts);
}

fn today_days() -> i64 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    (secs / 86_400) as i64
}

fn days_ago(days: i64) -> String {
    crate::tmdb_titles::date_from_days(today_days() - days)
}

fn current_year() -> String {
    crate::tmdb_titles::today()[..4].to_string()
}

fn poster_url(server: &MockJellyfinServer) -> String {
    format!(
        "{}/Items/{MOVIE_LOGO_WIDE}/Images/Primary?maxWidth=500&quality=78",
        server.base_url()
    )
}

fn hero_item(server: &MockJellyfinServer) -> CatalogItem {
    CatalogItem {
        id: "hero".into(),
        media_type: "movie".into(),
        name: "Eroe di Prova".into(),
        poster: Some(poster_url(server)),
        directors: vec!["Eroina".into()],
        cast: vec!["Eroe".into()],
        release_date: Some(days_ago(400)),
        ..Default::default()
    }
}

fn series_item(server: &MockJellyfinServer, id: &str, name: &str, tmdb: &str) -> CatalogItem {
    CatalogItem {
        id: id.into(),
        media_type: "series".into(),
        name: name.into(),
        poster: Some(poster_url(server)),
        tmdb_id: Some(tmdb.into()),
        ..Default::default()
    }
}

fn film_item(server: &MockJellyfinServer, id: &str, name: &str, tmdb: &str) -> CatalogItem {
    CatalogItem {
        id: id.into(),
        media_type: "movie".into(),
        name: name.into(),
        poster: Some(poster_url(server)),
        tmdb_id: Some(tmdb.into()),
        ..Default::default()
    }
}

fn tmdb_series_answer(server: &MockJellyfinServer, tmdb: &str, last_episode: &str, first_air: &str) {
    server.set_tmdb_title(
        true,
        tmdb,
        json!({
            "first_air_date": first_air,
            "last_episode_to_air": {"air_date": last_episode},
        }),
    );
}

fn tmdb_film_answer(
    server: &MockJellyfinServer,
    tmdb: &str,
    release_date: &str,
    directors: &[&str],
    cast: &[&str],
) {
    let crew: Vec<Value> = directors
        .iter()
        .map(|name| json!({"job": "Director", "name": name}))
        .collect();
    let cast: Vec<Value> = cast
        .iter()
        .enumerate()
        .map(|(i, name)| json!({"order": i, "name": name}))
        .collect();
    server.set_tmdb_title(
        false,
        tmdb,
        json!({
            "release_date": release_date,
            "credits": {"crew": crew, "cast": cast},
        }),
    );
}

/// Replaces the Home shown with the given rows.
fn set_home_rows(app: &mut StreamFastApp, rows: Vec<(&str, &str, Vec<CatalogItem>)>) {
    app.catalog_queue.clear();
    app.catalog_rows.clear();
    app.page_titles = PageTitles::default();
    app.resume_items.clear();
    app.resume_error = None;
    app.items_by_id.clear();
    app.selected_item_id = None;
    app.selected_episode_id = None;
    app.show_detail_modal = false;
    app.start_screen = None;
    app.images.clear();
    let mut catalogs = Vec::new();
    for (id, name, items) in rows {
        let media_type = items
            .first()
            .map(|it| it.media_type.clone())
            .unwrap_or_else(|| "movie".into());
        catalogs.push(CatalogRef {
            media_type,
            id: id.into(),
            name: name.into(),
        });
        app.page_titles.add(&items);
        for item in &items {
            app.items_by_id.insert(item.id.clone(), item.clone());
        }
        app.catalog_rows.insert(id.into(), items);
    }
    app.manifest = Some(Manifest {
        id: "m".into(),
        name: "AIO".into(),
        version: "1.0".into(),
        description: None,
        logo: None,
        types: vec!["movie".into(), "series".into()],
        catalogs,
        search_catalogs: Vec::new(),
    });
    app.manifest_loading = false;
    app.nav = NavFilter::Home;
    app.view = View::Browse;
    app.show_detail_modal = false;
    app.selected_item_id = None;
    app.home_from_disk = false;
    app.manifest_from_disk = false;
}

fn poster_rect(out: &egui::FullOutput, app: &StreamFastApp, item_id: &str) -> Option<Rect> {
    let tex = app.images.get(ImageKind::Poster, item_id)?;
    texture_rects(out, tex.id()).into_iter().next()
}

fn label_inside(out: &egui::FullOutput, app: &StreamFastApp, item_id: &str, label: &str) -> bool {
    let Some(poster) = poster_rect(out, app, item_id) else {
        return false;
    };
    text_rects(out, label)
        .iter()
        .any(|rect| inside(*rect, poster))
}

#[test]
fn tmdb_date_fills_a_january_first_film_and_tmdb_director_gives_by_director() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let year = current_year();
    tmdb_film_answer(&server, "820001", &days_ago(10), &[], &[]);
    tmdb_film_answer(&server, "820002", &days_ago(400), &["Regista Visto"], &[]);
    let hero = hero_item(&server);
    let mut january = film_item(&server, "f_jan", "Film di Gennaio", "820001");
    january.release_date = Some(format!("{year}-01-01"));
    let mut director = film_item(&server, "f_dir", "Film del Regista", "820002");
    director.release_date = Some(days_ago(400));
    let items = vec![hero.clone(), january.clone(), director.clone()];
    let mut app = fallback_home_app(&server, vec![("c0", "Film")], vec![("c0", items)]);
    let watched_film = CatalogItem {
        id: "w_dir".into(),
        media_type: "movie".into(),
        name: "Visto".into(),
        directors: vec!["Regista Visto".into()],
        release_date: Some(days_ago(500)),
        ..Default::default()
    };
    app.seen = WatchedTitles::from_items(&crate::tmdb_titles::today(), &[watched_film]);
    app.people_dirty = true;

    let deadline = Instant::now() + Duration::from_secs(20);
    let out = loop {
        let out = run_draw_frame(&mut app, &ctx, SIZE);
        let all_posters = [&hero, &january, &director]
            .iter()
            .all(|it| poster_rect(&out, &app, &it.id).is_some());
        if all_posters
            && label_inside(&out, &app, &january.id, "Nuova uscita")
            && label_inside(&out, &app, &director.id, "Dal regista Regista Visto")
        {
            break out;
        }
        assert!(Instant::now() < deadline, "the TMDB labels never appeared");
        thread::sleep(Duration::from_millis(15));
    };
    assert!(label_inside(&out, &app, &january.id, "Nuova uscita"));
    assert!(label_inside(&out, &app, &director.id, "Dal regista Regista Visto"));
    assert!(!label_inside(&out, &app, &hero.id, "Nuova uscita"));
    let facts = facts_requests(&server);
    assert!(facts.contains(&"/3/movie/820001".to_string()), "facts: {facts:?}");
    assert!(facts.contains(&"/3/movie/820002".to_string()), "facts: {facts:?}");
}

fn in_view_items(out: &egui::FullOutput, ctx: &egui::Context, screen: Rect) -> Vec<String> {
    let mut ids: Vec<String> = super::image_timing::in_view_texture_ids(out, screen)
        .into_iter()
        .filter_map(|id| {
            let name = super::image_timing::texture_name(ctx, id);
            name.strip_prefix("poster_").map(str::to_string)
        })
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

fn fact_title_ids(server: &MockJellyfinServer) -> Vec<String> {
    let mut ids: Vec<String> = facts_requests(server)
        .iter()
        .filter_map(|path| path.rsplit('/').next().map(str::to_string))
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

fn facts_file_path(dir: &Path) -> PathBuf {
    dir.join("tmdb-labels.json")
}

fn file_app(server: &MockJellyfinServer, dir: &Path) -> (StreamFastApp, egui::Context) {
    let ctx = new_ctx();
    let mut app = super::image_timing::jellyfin_test_app(server);
    app.catalogs_dir = Some(dir.to_path_buf());
    app.image_cache = Some(Arc::new(ImageCache::new(dir.to_path_buf())));
    app.watch_store = Some(WatchStore::open(dir.to_path_buf()));
    app.tmdb_hosts = Some(fake_hosts(server));
    app.connect(&ctx);
    wait_login_ready(&mut app, &ctx);
    wait_key_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
    (app, ctx)
}

fn reopened_file_app(server: &MockJellyfinServer, dir: &Path) -> (StreamFastApp, egui::Context) {
    let ctx = new_ctx();
    let mut app = reopened_app(server, dir);
    app.tmdb_hosts = Some(fake_hosts(server));
    app.connect(&ctx);
    wait_login_ready(&mut app, &ctx);
    wait_key_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
    // The manifest and profiles shown from disk let wait_login_ready return before the
    // server's arrive; wait until both are applied so they cannot overwrite the rows or
    // the view the test sets next.
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.process_messages(&ctx);
        if !app.manifest_from_disk
            && app.held_manifest.is_none()
            && !app.is_loading()
            && !app.profiles_from_disk
            && app.held_profiles.is_none()
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "server manifest or profiles not applied: manifest_from_disk={} held_manifest={} loading={} profiles_from_disk={} held_profiles={}",
            app.manifest_from_disk,
            app.held_manifest.is_some(),
            app.is_loading(),
            app.profiles_from_disk,
            app.held_profiles.is_some()
        );
        thread::sleep(Duration::from_millis(10));
    }
    (app, ctx)
}

fn wheel(dy: f32) -> egui::Event {
    egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, dy),
        modifiers: egui::Modifiers::NONE,
    }
}

fn scroll_by(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    dy: f32,
) -> egui::FullOutput {
    run_frame(ctx, size, vec![wheel(dy)], |ctx| app.draw_frame(ctx))
}

#[test]
fn reopened_file_answers_still_fresh_titles_and_expired_ones_are_asked_again() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let dir = temp_dir("label_reopen_fresh");
    tmdb_series_answer(&server, "890001", &days_ago(3), &days_ago(300));
    tmdb_film_answer(&server, "890002", &days_ago(10), &[], &[]);
    let hero = hero_item(&server);
    let fresh = series_item(&server, "fresh", "Serie Fresca", "890001");
    let nothing = series_item(&server, "nothing", "Serie Senza Dati", "890003");
    let mut film = film_item(&server, "film_date", "Film con Data", "890002");
    film.release_date = None;
    film.release_info = Some(current_year());
    let items = vec![hero.clone(), fresh.clone(), nothing.clone(), film.clone()];
    let (mut app, ctx) = file_app(&server, &dir);
    set_home_rows(&mut app, vec![("c0", "Righe", items.clone())]);
    let path = facts_file_path(&dir);
    let saved = frames_until(&mut app, &ctx, Duration::from_secs(20), |_| {
        fs::read_to_string(&path)
            .map(|raw| {
                raw.contains("series:890001")
                    && raw.contains("series:890003")
                    && raw.contains("film:890002")
            })
            .unwrap_or(false)
    });
    assert!(saved, "the facts file was not written with all three answers");
    drop(app);

    // Changed answers and a refusing server: the file still gives the labels, no request.
    tmdb_series_answer(&server, "890001", &days_ago(30), &days_ago(300));
    tmdb_film_answer(&server, "890002", &days_ago(400), &[], &[]);
    server.set_tmdb_rejects(true);
    server.clear_requests();
    let (mut app2, ctx2) = reopened_file_app(&server, &dir);
    set_home_rows(&mut app2, vec![("c0", "Righe", items)]);
    let first = run_draw_frame(&mut app2, &ctx2, SIZE);
    assert!(
        !text_rects(&first, "Nuovi episodi").is_empty(),
        "the series label was not painted in the first Home frame: view={:?} keys={:?} open={} file={:?} texts={:?} manifest={:?} rows={:?}",
        app2.view,
        app2.poster_labels.facts().titles.keys().collect::<Vec<_>>(),
        app2.label_file_open,
        fs::read_to_string(&path).map_err(|e| e.to_string()),
        super::saved_start::painted_texts(&first),
        app2.manifest
            .as_ref()
            .map(|m| m.catalogs.iter().map(|c| c.id.clone()).collect::<Vec<_>>()),
        app2.catalog_rows
            .iter()
            .map(|(id, items)| (id.clone(), items.iter().map(|it| it.id.clone()).collect::<Vec<_>>()))
            .collect::<Vec<_>>(),
    );
    assert!(
        !text_rects(&first, "Nuova uscita").is_empty(),
        "the film label was not painted in the first Home frame"
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    let out = loop {
        let out = run_draw_frame(&mut app2, &ctx2, SIZE);
        if poster_rect(&out, &app2, &fresh.id).is_some()
            && poster_rect(&out, &app2, &film.id).is_some()
            && label_inside(&out, &app2, &fresh.id, "Nuovi episodi")
            && label_inside(&out, &app2, &film.id, "Nuova uscita")
        {
            break out;
        }
        assert!(Instant::now() < deadline, "posters or labels missing after reopening");
        thread::sleep(Duration::from_millis(15));
    };
    assert!(label_inside(&out, &app2, &fresh.id, "Nuovi episodi"));
    assert!(label_inside(&out, &app2, &film.id, "Nuova uscita"));
    assert!(
        !label_inside(&out, &app2, &nothing.id, "Nuovi episodi"),
        "a nothing answer must not give a label"
    );
    let nothing_ref = crate::label_facts::TitleRef {
        series: true,
        tmdb_id: Some("890003".into()),
        imdb_id: None,
    };
    assert!(
        app2.poster_labels.facts().dates_for(&nothing_ref).is_some(),
        "the nothing answer was not loaded from the file"
    );
    assert!(
        facts_requests(&server).is_empty(),
        "fresh titles asked again: {:?}",
        facts_requests(&server)
    );
    server.set_tmdb_rejects(false);
    drop(app2);
    let _ = fs::remove_dir_all(&dir);

    // Expiry at load: 25 hours for a series, 31 days for a film; 29 days for a film is fresh.
    let dir2 = temp_dir("label_reopen_expiry");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let file = json!({
        "titles": {
            "series:890101": {
                "at": now - 25 * 3600,
                "dates": {"last_episode_date": days_ago(3)},
            },
            "film:890102": {
                "at": now - 31 * 86_400,
                "dates": {"release_date": days_ago(10)},
            },
            "film:890103": {
                "at": now - 29 * 86_400,
                "dates": {"release_date": days_ago(10)},
            },
        },
        "ids": {}
    });
    fs::write(facts_file_path(&dir2), serde_json::to_vec(&file).unwrap()).unwrap();
    let server2 = MockJellyfinServer::start().expect("mock jellyfin");
    tmdb_series_answer(&server2, "890101", &days_ago(3), &days_ago(300));
    tmdb_film_answer(&server2, "890102", &days_ago(10), &[], &[]);
    tmdb_film_answer(&server2, "890103", &days_ago(10), &[], &[]);
    let hero = hero_item(&server2);
    let s25 = series_item(&server2, "s25", "Serie 25 Ore", "890101");
    let mut f31 = film_item(&server2, "f31", "Film 31 Giorni", "890102");
    f31.release_date = None;
    f31.release_info = Some(current_year());
    let mut f29 = film_item(&server2, "f29", "Film 29 Giorni", "890103");
    f29.release_date = None;
    f29.release_info = Some(current_year());
    let (mut app3, ctx3) = file_app(&server2, &dir2);
    set_home_rows(
        &mut app3,
        vec![("c0", "Righe", vec![hero, s25.clone(), f31.clone(), f29.clone()])],
    );
    let deadline = Instant::now() + Duration::from_secs(20);
    let out = loop {
        let out = run_draw_frame(&mut app3, &ctx3, SIZE);
        let facts = facts_requests(&server2);
        let asked_stale = facts.contains(&"/3/tv/890101".to_string())
            && facts.contains(&"/3/movie/890102".to_string());
        let fresh_label = poster_rect(&out, &app3, &f29.id).is_some()
            && label_inside(&out, &app3, &f29.id, "Nuova uscita");
        if asked_stale && fresh_label {
            break out;
        }
        assert!(
            Instant::now() < deadline,
            "stale titles not asked or fresh film unlabelled: facts {facts:?}"
        );
        thread::sleep(Duration::from_millis(15));
    };
    assert!(label_inside(&out, &app3, &f29.id, "Nuova uscita"));
    let facts = facts_requests(&server2);
    assert!(
        !facts.iter().any(|p| p.contains("890103")),
        "a 29-day-old film answer was asked again: {facts:?}"
    );
    let _ = fs::remove_dir_all(&dir2);
}

#[test]
fn a_failed_facts_request_leaves_no_label_message_or_file_and_is_asked_again() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let dir = temp_dir("label_failed");
    // The trending pair goes first and both fail as well: the title is the third question.
    server.fail_next_tmdb_facts(3);
    tmdb_series_answer(&server, "900001", &days_ago(3), &days_ago(300));
    let hero = hero_item(&server);
    let item = series_item(&server, "fail_net", "Serie Errore Rete", "900001");
    let items = vec![hero.clone(), item.clone()];
    let (mut app, ctx) = file_app(&server, &dir);
    set_home_rows(&mut app, vec![("c0", "Serie", items.clone())]);
    let started = Instant::now();
    let mut last = run_draw_frame(&mut app, &ctx, SIZE);
    while started.elapsed() < Duration::from_millis(1300) {
        last = run_draw_frame(&mut app, &ctx, SIZE);
        thread::sleep(Duration::from_millis(15));
    }
    assert_eq!(facts_requests(&server).len(), 1, "the failed request did not leave once");
    let mut trends = trending_requests(&server);
    trends.sort();
    assert_eq!(
        trends,
        vec![
            "/3/trending/movie/week".to_string(),
            "/3/trending/tv/week".to_string()
        ],
        "the trending pair was not part of the failed requests"
    );
    assert!(!label_inside(&last, &app, &item.id, "Nuovi episodi"));
    assert!(app.notice.is_none());
    assert!(app.info_notice.is_none());
    assert!(app.error_text.is_none());
    assert!(
        !facts_file_path(&dir).exists(),
        "a failed request wrote a facts file"
    );
    drop(app);

    let (mut app2, ctx2) = reopened_file_app(&server, &dir);
    set_home_rows(&mut app2, vec![("c0", "Serie", items)]);
    let deadline = Instant::now() + Duration::from_secs(20);
    let out = loop {
        let out = run_draw_frame(&mut app2, &ctx2, SIZE);
        if label_inside(&out, &app2, &item.id, "Nuovi episodi") {
            break out;
        }
        assert!(Instant::now() < deadline, "the failed title was not asked again");
        thread::sleep(Duration::from_millis(15));
    };
    assert!(label_inside(&out, &app2, &item.id, "Nuovi episodi"));
    let facts = facts_requests(&server);
    assert_eq!(
        facts.iter().filter(|p| *p == "/3/tv/900001").count(),
        2,
        "facts paths: {facts:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn facts_file_bytes_hold_no_key_token_password_or_address() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let dir = temp_dir("label_secrets");
    tmdb_series_answer(&server, "910001", &days_ago(3), &days_ago(300));
    let hero = hero_item(&server);
    let item = series_item(&server, "secret_title", "Serie Segreta", "910001");
    let (mut app, ctx) = file_app(&server, &dir);
    set_home_rows(&mut app, vec![("c0", "Serie", vec![hero, item])]);
    let path = facts_file_path(&dir);
    let saved = frames_until(&mut app, &ctx, Duration::from_secs(20), |_| {
        fs::read_to_string(&path)
            .map(|raw| raw.contains("series:910001"))
            .unwrap_or(false)
    });
    assert!(saved, "the facts file was not written");
    let raw = fs::read_to_string(&path).expect("read facts file");
    assert!(raw.contains("series:910001"));
    let password = server.default_config().password;
    let forbidden = [
        ("api key", MOCK_TMDB_API_KEY.to_string()),
        ("access token", MOCK_TMDB_ACCESS_TOKEN.to_string()),
        ("password", password.clone()),
        ("encoded password", crate::aiostreams::percent_encode(&password)),
        ("server address", server.base_url().to_string()),
        ("origin", server.origin().to_string()),
    ];
    for (what, secret) in &forbidden {
        assert!(!secret.is_empty(), "{what} is empty");
        assert!(
            !raw.contains(secret.as_str()),
            "facts file leaks the {what}: {raw}"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn tmdb_facts_stay_at_two_open_requests() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let size = Vec2::new(2400.0, 900.0);
    server.set_tmdb_facts_delay(Duration::from_millis(200));
    let hero = hero_item(&server);
    let mut items = vec![hero];
    for i in 0..7 {
        let tmdb = format!("86000{i}");
        tmdb_series_answer(&server, &tmdb, &days_ago(30), &days_ago(300));
        items.push(series_item(&server, &format!("many_{i}"), &format!("Serie {i}"), &tmdb));
    }
    let mut app = fallback_home_app(&server, vec![("c0", "Serie")], vec![("c0", items)]);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let _ = run_draw_frame(&mut app, &ctx, size);
        if facts_requests(&server).len() >= 6 {
            break;
        }
        assert!(Instant::now() < deadline, "too few facts requests: {:?}", facts_requests(&server));
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        server.max_open_tmdb_facts(),
        2,
        "TMDB facts open together: {}",
        server.max_open_tmdb_facts()
    );
    server.set_tmdb_facts_delay(Duration::from_millis(0));
}

#[test]
fn tmdb_facts_wait_for_pictures_and_picture_searches() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let size = Vec2::new(1400.0, 900.0);
    server.set_image_delay(Duration::from_millis(200));
    let hero = hero_item(&server);
    let mut items = vec![hero];
    for i in 0..4 {
        let tmdb = format!("87000{i}");
        tmdb_series_answer(&server, &tmdb, &days_ago(30), &days_ago(300));
        items.push(series_item(&server, &format!("pic_{i}"), &format!("Serie {i}"), &tmdb));
    }
    let mut app = fallback_home_app(&server, vec![("c0", "Serie")], vec![("c0", items)]);
    let started = Instant::now();
    let mut seen_busy = false;
    let mut prev_facts = 0usize;
    let mut first_facts_at = None;
    while started.elapsed() < Duration::from_secs(6) && first_facts_at.is_none() {
        let _ = run_draw_frame(&mut app, &ctx, size);
        let in_flight = app.images.in_flight();
        if in_flight > 0 {
            seen_busy = true;
        }
        thread::sleep(Duration::from_millis(5));
        let count = facts_requests(&server).len();
        if count > prev_facts {
            assert_eq!(
                in_flight, 0,
                "a facts request left while {in_flight} pictures were in flight"
            );
            prev_facts = count;
            first_facts_at = Some(Instant::now());
        }
    }
    assert!(seen_busy, "no picture was ever in flight");
    assert!(first_facts_at.is_some(), "no facts request left after the pictures");
    let requests = server.requests();
    let first_facts = requests
        .iter()
        .position(|r| is_facts_path(request_path(&r.target)))
        .expect("facts request recorded");
    let image_positions: Vec<usize> = requests
        .iter()
        .enumerate()
        .filter(|(_, r)| request_path(&r.target).starts_with("/t/p/"))
        .map(|(i, _)| i)
        .collect();
    assert!(!image_positions.is_empty());
    assert!(
        image_positions.iter().all(|&at| at < first_facts),
        "a picture was asked after the first facts request: {image_positions:?} vs {first_facts}"
    );
    server.set_image_delay(Duration::from_millis(0));

    // A pending TMDB picture search also holds the facts back.
    let server2 = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx2 = egui::Context::default();
    tmdb_series_answer(&server2, "870100", &days_ago(3), &days_ago(300));
    let hero2 = hero_item(&server2);
    let item = series_item(&server2, "held", "Serie Trattenuta", "870100");
    let mut app2 = fallback_home_app(
        &server2,
        vec![("c0", "Serie")],
        vec![("c0", vec![hero2, item.clone()])],
    );
    let search = Query::Title {
        series: false,
        tmdb_id: "870999".into(),
    };
    assert!(app2.tmdb_searches.start(&search, Instant::now()));
    let held = Instant::now();
    while held.elapsed() < Duration::from_millis(900) {
        let _ = run_draw_frame(&mut app2, &ctx2, SIZE);
        thread::sleep(Duration::from_millis(15));
    }
    assert!(
        facts_requests(&server2).is_empty(),
        "facts left while a picture search was open: {:?}",
        facts_requests(&server2)
    );
    app2.tmdb_searches.finish_stale(&search);
    let deadline = Instant::now() + Duration::from_secs(20);
    let out = loop {
        let out = run_draw_frame(&mut app2, &ctx2, SIZE);
        if label_inside(&out, &app2, &item.id, "Nuovi episodi") {
            break out;
        }
        assert!(Instant::now() < deadline, "the held title was never asked");
        thread::sleep(Duration::from_millis(15));
    };
    assert!(label_inside(&out, &app2, &item.id, "Nuovi episodi"));
}

#[test]
fn no_facts_without_key_rejected_labels_off_or_during_pause() {
    // No TMDB client at all.
    {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        let ctx = egui::Context::default();
        tmdb_series_answer(&server, "880001", &days_ago(3), &days_ago(300));
        let hero = hero_item(&server);
        let item = series_item(&server, "nokey", "Serie Senza Chiave", "880001");
        let mut app = fallback_home_app(
            &server,
            vec![("c0", "Serie")],
            vec![("c0", vec![hero, item])],
        );
        app.tmdb_key = TmdbKeyState::NotRead;
        app.tmdb_client = None;
        app.tmdb_hosts = None;
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(900) {
            let _ = run_draw_frame(&mut app, &ctx, SIZE);
            thread::sleep(Duration::from_millis(15));
        }
        assert!(facts_requests(&server).is_empty());
    }

    // Missing key from the instance.
    {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        server.set_tmdb_keys(TmdbKeys::None);
        let ctx = egui::Context::default();
        tmdb_series_answer(&server, "880002", &days_ago(3), &days_ago(300));
        let mut app = login_tmdb_app(&server, &ctx);
        wait_key_state(&mut app, &ctx, |s| *s == TmdbKeyState::Missing);
        let hero = hero_item(&server);
        let item = series_item(&server, "missing", "Serie Chiave Mancante", "880002");
        set_home_rows(&mut app, vec![("c0", "Serie", vec![hero, item])]);
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(900) {
            let _ = run_draw_frame(&mut app, &ctx, SIZE);
            thread::sleep(Duration::from_millis(15));
        }
        assert!(facts_requests(&server).is_empty());
    }

    // Rejected key: a 401 on a facts request leaves nothing more.
    {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        server.set_tmdb_rejects(true);
        let ctx = egui::Context::default();
        let mut app = login_tmdb_app(&server, &ctx);
        wait_key_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
        seed_fresh_trending(&mut app);
        let hero = hero_item(&server);
        let item = series_item(&server, "rejected", "Serie Rifiutata", "880003");
        set_home_rows(&mut app, vec![("c0", "Serie", vec![hero, item])]);
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let _ = run_draw_frame(&mut app, &ctx, SIZE);
            if app.tmdb_key == TmdbKeyState::Rejected {
                break;
            }
            assert!(Instant::now() < deadline, "the facts 401 did not reject the key");
            thread::sleep(Duration::from_millis(15));
        }
        assert!(app.tmdb_client.is_none());
        let rejected_at = facts_requests(&server).len();
        assert!(rejected_at >= 1);
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(900) {
            let _ = run_draw_frame(&mut app, &ctx, SIZE);
            thread::sleep(Duration::from_millis(15));
        }
        assert_eq!(facts_requests(&server).len(), rejected_at, "requests after rejection");
        assert!(app.notice.is_none());
        assert!(app.info_notice.is_none());
        assert!(app.error_text.is_none());
    }

    // Labels off for the whole session, then switched on: they start after 500 ms.
    {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        let ctx = egui::Context::default();
        tmdb_series_answer(&server, "880004", &days_ago(3), &days_ago(300));
        let mut app = login_tmdb_app(&server, &ctx);
        wait_key_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
        seed_fresh_trending(&mut app);
        app.poster_labels_enabled = false;
        let hero = hero_item(&server);
        let item = series_item(&server, "off", "Serie Spenta", "880004");
        set_home_rows(&mut app, vec![("c0", "Serie", vec![hero, item.clone()])]);
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(900) {
            let _ = run_draw_frame(&mut app, &ctx, SIZE);
            thread::sleep(Duration::from_millis(15));
        }
        assert!(facts_requests(&server).is_empty(), "labels off asked facts");
        assert!(trending_requests(&server).is_empty(), "labels off asked trending");
        app.poster_labels_enabled = true;
        let switched_at = Instant::now();
        let deadline = Instant::now() + Duration::from_secs(20);
        let out = loop {
            let out = run_draw_frame(&mut app, &ctx, SIZE);
            if label_inside(&out, &app, &item.id, "Nuovi episodi") {
                break out;
            }
            assert!(Instant::now() < deadline, "switched-on labels never asked");
            thread::sleep(Duration::from_millis(15));
        };
        assert!(label_inside(&out, &app, &item.id, "Nuovi episodi"));
        assert!(
            switched_at.elapsed() >= Duration::from_millis(450),
            "facts asked before the half second after switching labels on"
        );
    }

    // Labels switched off while a question is in flight: its answer still lands.
    {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        server.set_tmdb_facts_delay(Duration::from_millis(500));
        let ctx = egui::Context::default();
        tmdb_series_answer(&server, "880005", &days_ago(3), &days_ago(300));
        let hero = hero_item(&server);
        let item = series_item(&server, "inflight_off", "Serie In Volo", "880005");
        let mut app = fallback_home_app(
            &server,
            vec![("c0", "Serie")],
            vec![("c0", vec![hero, item.clone()])],
        );
        seed_fresh_trending(&mut app);
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let _ = run_draw_frame(&mut app, &ctx, SIZE);
            if !facts_requests(&server).is_empty() {
                break;
            }
            assert!(Instant::now() < deadline, "no facts request left");
            thread::sleep(Duration::from_millis(15));
        }
        app.poster_labels_enabled = false;
        let off_at = Instant::now();
        let reference = crate::label_facts::TitleRef {
            series: true,
            tmdb_id: Some("880005".into()),
            imdb_id: None,
        };
        while off_at.elapsed() < Duration::from_millis(800) {
            let out = run_draw_frame(&mut app, &ctx, SIZE);
            assert!(!label_inside(&out, &app, &item.id, "Nuovi episodi"));
            thread::sleep(Duration::from_millis(15));
        }
        assert!(
            app.poster_labels.facts().dates_for(&reference).is_some(),
            "the in-flight answer did not end as usual"
        );
        app.poster_labels_enabled = true;
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let out = run_draw_frame(&mut app, &ctx, SIZE);
            if label_inside(&out, &app, &item.id, "Nuovi episodi") {
                break;
            }
            assert!(Instant::now() < deadline, "label did not come from the landed facts");
            thread::sleep(Duration::from_millis(15));
        }
        assert_eq!(facts_requests(&server).len(), 1, "facts asked again");
        server.set_tmdb_facts_delay(Duration::from_millis(0));
    }

    // 429 pause: at most two requests, none during the pause, then the same titles.
    {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        server.set_tmdb_limited(true);
        let ctx = egui::Context::default();
        tmdb_series_answer(&server, "880006", &days_ago(3), &days_ago(300));
        tmdb_series_answer(&server, "880007", &days_ago(3), &days_ago(300));
        let mut app = login_tmdb_app(&server, &ctx);
        wait_key_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
        seed_fresh_trending(&mut app);
        let hero = hero_item(&server);
        let first = series_item(&server, "pause_a", "Serie Uno", "880006");
        let second = series_item(&server, "pause_b", "Serie Due", "880007");
        set_home_rows(&mut app, vec![("c0", "Serie", vec![hero, first.clone(), second.clone()])]);
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let _ = run_draw_frame(&mut app, &ctx, SIZE);
            if app.tmdb_searches.paused_for(Instant::now()).is_some() {
                break;
            }
            assert!(Instant::now() < deadline, "the 429 pause was not set");
            thread::sleep(Duration::from_millis(15));
        }
        // Both allowed questions left together; the pause can set before the second answer lands.
        let settled = Instant::now() + Duration::from_secs(20);
        loop {
            let _ = run_draw_frame(&mut app, &ctx, SIZE);
            if app.poster_labels.facts().open_count() == 0 {
                break;
            }
            assert!(Instant::now() < settled, "both answers did not land before the pause");
            thread::sleep(Duration::from_millis(15));
        }
        let during_pause = facts_requests(&server).len();
        assert!(
            (1..=2).contains(&during_pause),
            "requests before the pause: {during_pause}"
        );
        let paused_for = Instant::now();
        while paused_for.elapsed() < Duration::from_millis(900) {
            let out = run_draw_frame(&mut app, &ctx, SIZE);
            assert!(!label_inside(&out, &app, &first.id, "Nuovi episodi"));
            assert!(!label_inside(&out, &app, &second.id, "Nuovi episodi"));
            thread::sleep(Duration::from_millis(15));
        }
        assert_eq!(
            facts_requests(&server).len(),
            during_pause,
            "requests continued during the pause"
        );
        server.set_tmdb_limited(false);
        app.tmdb_searches.clear_pause();
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut labelled = [false, false];
        while labelled.iter().any(|done| !done) {
            let out = run_draw_frame(&mut app, &ctx, SIZE);
            if label_inside(&out, &app, &first.id, "Nuovi episodi") {
                labelled[0] = true;
            }
            if label_inside(&out, &app, &second.id, "Nuovi episodi") {
                labelled[1] = true;
            }
            assert!(Instant::now() < deadline, "labels did not come after the pause");
            thread::sleep(Duration::from_millis(15));
        }
        let facts = facts_requests(&server);
        for tmdb in ["880006", "880007"] {
            let path = format!("/3/tv/{tmdb}");
            let count = facts.iter().filter(|p| **p == path).count();
            assert_eq!(count, 2, "title {tmdb} asked {count} times: {facts:?}");
        }
    }
}

#[test]
fn only_posters_in_view_for_half_a_second_ask_tmdb() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let size = Vec2::new(1000.0, 650.0);
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let mut rows: Vec<Vec<CatalogItem>> = Vec::new();
    let mut tmdb_of: Vec<(String, String)> = Vec::new();
    let mut all_tmdb: Vec<String> = Vec::new();
    for row in 0..3 {
        let mut items = Vec::new();
        for i in 0..12 {
            let tmdb = format!("83{row}{i:02}");
            tmdb_series_answer(&server, &tmdb, &days_ago(30), &days_ago(300));
            let id = format!("r{row}_i{i:02}");
            let item = series_item(&server, &id, &format!("Serie {row} {i}"), &tmdb);
            items.push(item);
            tmdb_of.push((id, tmdb.clone()));
            all_tmdb.push(tmdb);
        }
        rows.push(items);
    }
    tmdb_of.sort();
    all_tmdb.sort();
    let row_of = |id: &str| id[..2].to_string();
    let to_tmdb = |ids: &[String]| -> Vec<String> {
        let mut out: Vec<String> = ids
            .iter()
            .filter_map(|id| {
                tmdb_of
                    .iter()
                    .find(|(item, _)| item == id)
                    .map(|(_, tmdb)| tmdb.clone())
            })
            .collect();
        out.sort();
        out.dedup();
        out
    };
    let mut app = fallback_home_app(
        &server,
        vec![("c0", "Riga 0"), ("c1", "Riga 1"), ("c2", "Riga 2")],
        vec![("c0", rows[0].clone()), ("c1", rows[1].clone()), ("c2", rows[2].clone())],
    );
    let shown_at = Instant::now();
    let _ = run_draw_frame(&mut app, &ctx, size);
    thread::sleep(Duration::from_millis(120));
    let _ = run_draw_frame(&mut app, &ctx, size);
    assert!(
        facts_requests(&server).is_empty(),
        "facts asked before 500 ms in view: {:?}",
        facts_requests(&server)
    );

    // Wait until every poster in view was asked, and no other.
    let deadline = shown_at + Duration::from_secs(20);
    let initial_view: Vec<String>;
    loop {
        let out = run_draw_frame(&mut app, &ctx, size);
        let view = to_tmdb(&in_view_items(&out, &ctx, screen));
        let asked = fact_title_ids(&server);
        if shown_at.elapsed() >= Duration::from_millis(650)
            && !view.is_empty()
            && asked == view
        {
            initial_view = view;
            break;
        }
        assert!(
            Instant::now() < deadline,
            "asked {asked:?} never matched the view {view:?}"
        );
        thread::sleep(Duration::from_millis(15));
    }
    let initial_items = in_view_items(
        &run_draw_frame(&mut app, &ctx, size),
        &ctx,
        screen,
    );
    assert!(!initial_view.is_empty());
    assert!(
        initial_items.iter().all(|id| row_of(id) == "r0"),
        "initial view should be the first row only: {initial_items:?}"
    );
    assert!(
        initial_view.len() < rows[0].len(),
        "posters beside the view must not be asked: {initial_view:?}"
    );
    // Long after the answers, nothing else is asked.
    for _ in 0..20 {
        let _ = run_draw_frame(&mut app, &ctx, size);
        thread::sleep(Duration::from_millis(15));
    }
    assert_eq!(fact_title_ids(&server), initial_view);

    // Scroll to the middle row for less than 500 ms and come back: never asked.
    let _ = run_frame(
        &ctx,
        size,
        vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
        |ctx| app.draw_frame(ctx),
    );
    let mut rapid: Vec<String> = Vec::new();
    let mid_started = Instant::now();
    let mut mid_frames = 0;
    while mid_started.elapsed() < Duration::from_millis(200) {
        let out = if mid_frames == 0 {
            scroll_by(&mut app, &ctx, size, -380.0)
        } else {
            run_draw_frame(&mut app, &ctx, size)
        };
        mid_frames += 1;
        let ids = in_view_items(&out, &ctx, screen);
        if ids.iter().any(|id| row_of(id) == "r1") {
            rapid.extend(ids.into_iter().filter(|id| row_of(id) == "r1"));
            rapid.sort();
            rapid.dedup();
        }
        thread::sleep(Duration::from_millis(15));
    }
    assert!(!rapid.is_empty(), "the scroll did not show the middle row");
    scroll_by(&mut app, &ctx, size, 100000.0);
    let back = run_draw_frame(&mut app, &ctx, size);
    let back_items = in_view_items(&back, &ctx, screen);
    assert!(
        back_items.iter().all(|id| row_of(id) == "r0"),
        "scrolling back did not leave the middle row: {back_items:?}"
    );
    let wait_deadline = Instant::now() + Duration::from_millis(800);
    while Instant::now() < wait_deadline {
        let _ = run_draw_frame(&mut app, &ctx, size);
        thread::sleep(Duration::from_millis(15));
    }
    let rapid_tmdb = to_tmdb(&rapid);
    assert_eq!(fact_title_ids(&server), initial_view);
    assert!(
        rapid_tmdb.iter().all(|id| !initial_view.contains(id)),
        "fixture overlap between rows"
    );

    // Scrolling there and staying: only the new ones in view are asked.
    let stay_started = Instant::now();
    let mid_deadline = stay_started + Duration::from_secs(20);
    let mid_view: Vec<String>;
    loop {
        let out = if stay_started.elapsed() < Duration::from_millis(40) {
            scroll_by(&mut app, &ctx, size, -380.0)
        } else {
            run_draw_frame(&mut app, &ctx, size)
        };
        let view = to_tmdb(&in_view_items(&out, &ctx, screen));
        let mut expected = initial_view.clone();
        expected.extend(view.iter().cloned());
        expected.sort();
        expected.dedup();
        let asked = fact_title_ids(&server);
        if stay_started.elapsed() >= Duration::from_millis(750)
            && view.iter().any(|id| rapid_tmdb.contains(id))
            && asked == expected
            && asked.iter().any(|id| !initial_view.contains(id))
        {
            mid_view = view;
            break;
        }
        assert!(
            Instant::now() < mid_deadline,
            "after scrolling asked {asked:?} did not match {expected:?}"
        );
        thread::sleep(Duration::from_millis(15));
    }
    let new_after_scroll: Vec<String> = fact_title_ids(&server)
        .into_iter()
        .filter(|id| !initial_view.contains(id))
        .collect();
    assert!(!new_after_scroll.is_empty());
    assert!(
        new_after_scroll.iter().all(|id| mid_view.contains(id)),
        "asked after scrolling a title not in view: {new_after_scroll:?} vs {mid_view:?}"
    );

    // Scrolling to the bottom asks only what newly came into view.
    let bottom_started = Instant::now();
    let bottom_deadline = bottom_started + Duration::from_secs(20);
    let before_bottom = fact_title_ids(&server);
    loop {
        let out = if bottom_started.elapsed() < Duration::from_millis(40) {
            scroll_by(&mut app, &ctx, size, -100000.0)
        } else {
            run_draw_frame(&mut app, &ctx, size)
        };
        let view = to_tmdb(&in_view_items(&out, &ctx, screen));
        let mut expected = before_bottom.clone();
        expected.extend(view.iter().cloned());
        expected.sort();
        expected.dedup();
        let asked = fact_title_ids(&server);
        if bottom_started.elapsed() >= Duration::from_millis(750)
            && asked == expected
            && view.iter().any(|id| row_of(&item_id_for(&tmdb_of, id)) == "r2")
        {
            break;
        }
        assert!(
            Instant::now() < bottom_deadline,
            "at the bottom asked {asked:?} did not match {expected:?}"
        );
        thread::sleep(Duration::from_millis(15));
    }
    let raw = facts_requests(&server);
    let mut unique = raw.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(raw.len(), unique.len(), "a title was asked twice: {raw:?}");
    assert!(
        unique.iter().all(|path| all_tmdb.iter().any(|id| path == &format!("/3/tv/{id}"))),
        "unexpected facts paths: {unique:?}"
    );
}

fn item_id_for(pairs: &[(String, String)], tmdb: &str) -> String {
    pairs
        .iter()
        .find(|(_, id)| id == tmdb)
        .map(|(item, _)| item.clone())
        .unwrap_or_default()
}

#[test]
fn only_the_cases_that_need_tmdb_ask_for_facts() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let size = Vec2::new(1800.0, 900.0);
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let year: i64 = current_year().parse().expect("year");
    let hero = hero_item(&server);
    let mut ended = series_item(&server, "ended", "Serie Finita", "840001");
    ended.series_ended = true;
    tmdb_series_answer(&server, "840001", &days_ago(30), &days_ago(300));
    let mut recent = series_item(&server, "recent_series", "Serie Recente", "840002");
    recent.release_date = Some(days_ago(10));
    tmdb_series_answer(&server, "840002", &days_ago(3), &days_ago(300));
    let mut good_film = film_item(&server, "good_film", "Film Completo", "840003");
    good_film.release_date = Some(days_ago(400));
    good_film.directors = vec!["Bea".into()];
    good_film.cast = vec!["Alice".into()];
    tmdb_film_answer(&server, "840003", &days_ago(3), &[], &[]);
    let mut old_january = film_item(&server, "old_january", "Film Vecchio", "840004");
    old_january.release_date = Some(format!("{}-01-01", year - 3));
    old_january.directors = vec!["Bea".into()];
    old_january.cast = vec!["Alice".into()];
    tmdb_film_answer(&server, "840004", &days_ago(3), &[], &[]);
    let mut no_year = film_item(&server, "no_year", "Film Senza Anno", "840005");
    no_year.release_date = None;
    no_year.release_info = None;
    tmdb_film_answer(&server, "840005", &days_ago(3), &[], &[]);
    let mut no_people = film_item(&server, "no_people", "Film Senza Gente", "840006");
    no_people.release_date = Some(days_ago(400));
    no_people.directors.clear();
    no_people.cast.clear();
    tmdb_film_answer(&server, "840006", &days_ago(3), &["Qualcuno"], &[]);
    let items = vec![
        hero.clone(),
        ended.clone(),
        recent.clone(),
        good_film.clone(),
        old_january.clone(),
        no_year.clone(),
        no_people.clone(),
    ];
    let ids: Vec<String> = items.iter().map(|it| it.id.clone()).collect();
    let mut app = fallback_home_app(&server, vec![("c0", "Film")], vec![("c0", items)]);
    let waited = Instant::now();
    let mut all_in_view = false;
    while waited.elapsed() < Duration::from_millis(1800) {
        let out = run_draw_frame(&mut app, &ctx, size);
        if ids.iter().all(|id| in_view_items(&out, &ctx, screen).contains(id)) {
            all_in_view = true;
        }
        thread::sleep(Duration::from_millis(15));
    }
    assert!(all_in_view, "not every poster was in view: {ids:?}");
    assert_eq!(
        facts_requests(&server),
        vec!["/3/tv/840001".to_string()],
        "only the ended series needs TMDB facts now"
    );
    let mut trends = trending_requests(&server);
    trends.sort();
    assert_eq!(
        trends,
        vec![
            "/3/trending/movie/week".to_string(),
            "/3/trending/tv/week".to_string()
        ],
        "the trending pair was not asked once for the posters in view"
    );
    let out = run_draw_frame(&mut app, &ctx, size);
    for label in ["Nuovi episodi", "Dal regista"] {
        let texts: Vec<String> = collect_output(&out)
            .1
            .into_iter()
            .map(|t| t.text)
            .filter(|t| t.contains(label))
            .collect();
        assert!(texts.is_empty(), "unexpected label {label}: {texts:?}");
    }
}

#[test]
fn a_title_is_asked_once_also_under_two_ids_and_imdb_only() {
    // Same title in two rows and under two item ids.
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let size = Vec2::new(1000.0, 1500.0);
    tmdb_series_answer(&server, "850001", &days_ago(3), &days_ago(300));
    let hero = hero_item(&server);
    let first = series_item(&server, "dup_a", "Serie Doppia A", "850001");
    let second = series_item(&server, "dup_b", "Serie Doppia B", "850001");
    let mut app = fallback_home_app(
        &server,
        vec![("c0", "Riga 0"), ("c1", "Riga 1")],
        vec![("c0", vec![hero.clone(), first.clone()]), ("c1", vec![second.clone()])],
    );
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let out = run_draw_frame(&mut app, &ctx, size);
        if label_inside(&out, &app, &first.id, "Nuovi episodi")
            && label_inside(&out, &app, &second.id, "Nuovi episodi")
        {
            break;
        }
        assert!(Instant::now() < deadline, "the twice-shown title never labelled");
        thread::sleep(Duration::from_millis(15));
    }
    for _ in 0..40 {
        let _ = run_draw_frame(&mut app, &ctx, size);
        thread::sleep(Duration::from_millis(15));
    }
    let facts = facts_requests(&server);
    assert_eq!(
        facts,
        vec!["/3/tv/850001".to_string()],
        "same title asked more than once: {facts:?}"
    );

    // A title with only an IMDb id: one find, one title request, never again.
    let server2 = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx2 = egui::Context::default();
    server2.set_tmdb_found(true, "tt77777777", Some("850002"));
    tmdb_series_answer(&server2, "850002", &days_ago(3), &days_ago(300));
    let hero2 = hero_item(&server2);
    let mut imdb_only = series_item(&server2, "imdb_only", "Serie Solo IMDb", "");
    imdb_only.tmdb_id = None;
    imdb_only.imdb_id = Some("tt77777777".into());
    let mut app2 = fallback_home_app(
        &server2,
        vec![("c0", "Riga")],
        vec![("c0", vec![hero2.clone(), imdb_only.clone()])],
    );
    let deadline = Instant::now() + Duration::from_secs(20);
    let out = loop {
        let out = run_draw_frame(&mut app2, &ctx2, SIZE);
        if label_inside(&out, &app2, &imdb_only.id, "Nuovi episodi") {
            break out;
        }
        assert!(Instant::now() < deadline, "the IMDb-only title never labelled");
        thread::sleep(Duration::from_millis(15));
    };
    assert!(label_inside(&out, &app2, &imdb_only.id, "Nuovi episodi"));
    for _ in 0..40 {
        let _ = run_draw_frame(&mut app2, &ctx2, SIZE);
        thread::sleep(Duration::from_millis(15));
    }
    let mut facts = facts_requests(&server2);
    facts.sort();
    assert_eq!(
        facts,
        vec![
            "/3/find/tt77777777".to_string(),
            "/3/tv/850002".to_string(),
        ],
        "IMDb-only title asked wrong: {facts:?}"
    );
}

#[test]
fn new_episodes_label_from_tmdb_lands_on_the_right_poster_only() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    tmdb_series_answer(&server, "810001", &days_ago(3), &days_ago(200));
    tmdb_series_answer(&server, "810002", &days_ago(30), &days_ago(200));
    tmdb_series_answer(&server, "810003", &days_ago(30), &days_ago(200));
    tmdb_film_answer(&server, "810004", &days_ago(3), &[], &[]);
    let hero = hero_item(&server);
    let fresh = series_item(&server, "s_new", "Serie Nuova", "810001");
    let stale = series_item(&server, "s_old", "Serie Vecchia", "810002");
    let mut ended = series_item(&server, "s_ended", "Serie Finita", "810003");
    ended.series_ended = true;
    let mut film = film_item(&server, "f_old", "Film Vecchio", "810004");
    film.release_date = Some(days_ago(400));
    film.directors = vec!["Bea".into()];
    film.cast = vec!["Alice".into()];
    let items = vec![
        hero.clone(),
        fresh.clone(),
        stale.clone(),
        ended.clone(),
        film.clone(),
    ];
    let mut app = login_tmdb_app(&server, &ctx);
    wait_key_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
    set_home_rows(&mut app, vec![("c0", "Righe", items)]);

    let ended_ref = crate::label_facts::TitleRef {
        series: true,
        tmdb_id: Some("810003".into()),
        imdb_id: None,
    };
    let deadline = Instant::now() + Duration::from_secs(20);
    let out = loop {
        let out = run_draw_frame(&mut app, &ctx, SIZE);
        let all_posters = [&hero, &fresh, &stale, &ended, &film]
            .iter()
            .all(|it| poster_rect(&out, &app, &it.id).is_some());
        if all_posters
            && label_inside(&out, &app, &fresh.id, "Nuovi episodi")
            && app.poster_labels.facts().dates_for(&ended_ref).is_some()
        {
            break out;
        }
        assert!(Instant::now() < deadline, "the new episodes label never appeared");
        thread::sleep(Duration::from_millis(15));
    };
    assert!(label_inside(&out, &app, &fresh.id, "Nuovi episodi"));
    for other in [&hero, &stale, &ended, &film] {
        assert!(
            !label_inside(&out, &app, &other.id, "Nuovi episodi"),
            "label painted on poster {}",
            other.id
        );
    }
    let facts = facts_requests(&server);
    assert!(facts.contains(&"/3/tv/810001".to_string()), "facts: {facts:?}");
    assert!(
        facts.contains(&"/3/tv/810003".to_string()),
        "ended series not asked for miniseries dates: {facts:?}"
    );
    assert!(
        !facts.iter().any(|p| p.contains("810004")),
        "film with a good date asked: {facts:?}"
    );
}

const USER1_ID: &str = "b1000000000000000000000000000001";
const USER2_ID: &str = "b1000000000000000000000000000002";
const MARCO: &str = "Marco";
const GIULIA: &str = "Giulia";

fn click_text_anywhere(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    label: &str,
) -> egui::FullOutput {
    let out = frame(app, ctx, Vec::new());
    let (_, texts) = collect_output(&out);
    let pos = texts
        .iter()
        .find(|t| t.text == label)
        .unwrap_or_else(|| panic!("text {label:?} not painted"))
        .rect
        .center();
    let _ = frame(app, ctx, vec![egui::Event::PointerMoved(pos)]);
    let _ = frame(
        app,
        ctx,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    frame(
        app,
        ctx,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    )
}

fn assert_no_marco_label(out: &egui::FullOutput) {
    for t in collect_output(out).1 {
        assert!(
            !t.text.contains("Ludovico Ferrante"),
            "Marco's director label painted for Giulia: {:?}",
            t.text
        );
        assert!(
            !t.text.contains("Corrado Lampredi"),
            "Marco's actor label painted for Giulia: {:?}",
            t.text
        );
    }
}

#[test]
fn switching_profile_while_facts_request_is_in_flight_keeps_marco_people_off_giulia() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    // MOVIE_LOGO_DARK (ordinal 2) has director Ludovico Ferrante; MOVIE_LOGO_TALL
    // (ordinal 1) has director Giovanna Sartori.
    server.set_profile_watched(USER1_ID, &[MOVIE_LOGO_DARK]);
    server.set_profile_watched(USER2_ID, &[MOVIE_LOGO_TALL]);
    tmdb_film_answer(
        &server,
        "960001",
        &days_ago(400),
        &["Ludovico Ferrante", "Giovanna Sartori"],
        &[],
    );
    server.set_tmdb_facts_delay(Duration::from_millis(1200));
    let dir = temp_dir("label_profile_in_flight");
    let seed_now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    fs::write(
        facts_file_path(&dir),
        serde_json::to_vec(&json!({
            "trending_films": {"at": seed_now, "titles": []},
            "trending_series": {"at": seed_now, "titles": []},
        }))
        .unwrap(),
    )
    .unwrap();
    let ctx = new_ctx();
    let mut app = super::image_timing::jellyfin_test_app(&server);
    app.catalogs_dir = Some(dir.clone());
    app.image_cache = Some(Arc::new(ImageCache::new(dir.clone())));
    app.watch_store = Some(WatchStore::open(dir.clone()));
    app.tmdb_hosts = Some(fake_hosts(&server));
    app.connect(&ctx);
    wait_login_ready(&mut app, &ctx);
    wait_key_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));

    let mut target = film_item(&server, "free_film", "Film Libero", "960001");
    target.release_date = Some(days_ago(400));
    let mut ludo_film = film_item(&server, "ludo_film", "Film del Regista", "960002");
    ludo_film.release_date = Some(days_ago(400));
    ludo_film.directors = vec!["Ludovico Ferrante".into()];
    ludo_film.cast = vec!["Attrice di Marco".into()];
    let items = vec![hero_item(&server), ludo_film.clone(), target.clone()];
    set_home_rows(&mut app, vec![("c0", "Film", items.clone())]);
    app.profile_textures.clear();
    let target_ref = crate::label_facts::TitleRef {
        series: false,
        tmdb_id: Some("960001".into()),
        imdb_id: None,
    };
    let target_path = "/3/movie/960001".to_string();
    let target_requests = |server: &MockJellyfinServer| {
        facts_requests(server)
            .iter()
            .filter(|p| **p == target_path)
            .count()
    };

    // Marco's question leaves while his director labels are on screen.
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let out = frame(&mut app, &ctx, Vec::new());
        if target_requests(&server) >= 1
            && label_inside(&out, &app, &ludo_film.id, "Dal regista Ludovico Ferrante")
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "Marco's facts question did not leave: {:?}",
            facts_requests(&server)
        );
        thread::sleep(Duration::from_millis(15));
    }
    assert_eq!(app.poster_labels.facts().open_count(), 1);
    let _ = click_text_anywhere(&mut app, &ctx, MARCO);
    assert!(app.show_profile_menu, "profile menu did not open");
    let out = click_text_anywhere(&mut app, &ctx, GIULIA);
    assert_eq!(
        app.active_profile_id.as_deref(),
        Some(USER2_ID),
        "Giulia not picked"
    );
    assert_no_marco_label(&out);
    let marco_answered = server
        .requests()
        .iter()
        .find(|r| request_path(&r.target) == target_path && r.answered_at.is_some())
        .is_some();
    assert!(!marco_answered, "Marco's answer arrived before the switch");

    // Wait for Giulia's connection, then put the same Home back under her profile.
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let out = frame(&mut app, &ctx, Vec::new());
        assert_no_marco_label(&out);
        if app.manifest.is_some() && !app.home_from_disk {
            break;
        }
        assert!(Instant::now() < deadline, "Giulia's home did not load");
        thread::sleep(Duration::from_millis(15));
    }
    set_home_rows(&mut app, vec![("c0", "Film", items)]);

    // The title is asked again only after the late answer is dropped: memory and
    // the facts file stay empty, then Giulia's own answer labels it.
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut saw_second_request = false;
    loop {
        let out = frame(&mut app, &ctx, Vec::new());
        assert_no_marco_label(&out);
        assert!(
            !app.seen.titles.iter().flatten().any(|k| k.contains("500002")),
            "Marco's watched film is in Giulia's seen"
        );
        if !saw_second_request && target_requests(&server) >= 2 {
            saw_second_request = true;
            assert!(
                app.poster_labels.facts().dates_for(&target_ref).is_none(),
                "the late answer changed the facts memory"
            );
            let on_disk = fs::read_to_string(facts_file_path(&dir)).unwrap_or_default();
            assert!(
                !on_disk.contains("960001"),
                "the late answer wrote tmdb-labels.json: {on_disk}"
            );
        }
        if label_inside(&out, &app, &target.id, "Dal regista Giovanna Sartori") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "Giulia's label never appeared: requests {:?}, dates {:?}",
            facts_requests(&server),
            app.poster_labels.facts().dates_for(&target_ref)
        );
        thread::sleep(Duration::from_millis(15));
    }
    assert!(saw_second_request, "the title was not asked again for Giulia");
    assert_no_marco_label(&out);
    assert!(
        app.poster_labels.facts().dates_for(&target_ref).is_some(),
        "Giulia's answer did not reach the facts memory"
    );
    assert_eq!(target_requests(&server), 2, "asked more than twice");
    server.set_tmdb_facts_delay(Duration::from_millis(0));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn late_rejection_or_limit_from_the_old_key_read_leaves_the_new_key_alone() {
    for outcome in [
        FactsOutcome::Rejected,
        FactsOutcome::Limited(Duration::from_secs(7)),
    ] {
        let rejected = matches!(outcome, FactsOutcome::Rejected);
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        let ctx = egui::Context::default();
        tmdb_series_answer(&server, "930001", &days_ago(3), &days_ago(300));
        server.set_tmdb_facts_delay(Duration::from_millis(700));
        let hero = hero_item(&server);
        let item = series_item(&server, "late_key", "Serie Chiave", "930001");
        let mut app = fallback_home_app(
            &server,
            vec![("c0", "Serie")],
            vec![("c0", vec![hero, item])],
        );
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let _ = run_draw_frame(&mut app, &ctx, SIZE);
            if !facts_requests(&server).is_empty()
                && app.poster_labels.facts().open_count() == 1
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "facts question did not leave: {:?}",
                facts_requests(&server)
            );
            thread::sleep(Duration::from_millis(10));
        }
        let old_read = app.tmdb_read;
        let old_gen = app.generation;
        app.read_tmdb_key(&ctx);
        wait_key_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
        assert_ne!(app.tmdb_read, old_read, "the new key read reused the old read");
        assert!(matches!(app.tmdb_key, TmdbKeyState::Present(_)));
        assert!(app.tmdb_client.is_some(), "new key has no client");
        assert_eq!(app.poster_labels.facts().open_count(), 1);
        // The mock decides 401 and 429 before its facts delay, so send the late
        // answer of the old read at once, as the old worker thread would.
        let _ = app.tx.send(WorkerMsg::LabelFacts {
            read: old_read,
            gen: old_gen,
            query: FactsQuery::Title {
                series: true,
                tmdb_id: "930001".into(),
            },
            outcome,
        });
        app.process_messages(&ctx);
        assert!(
            matches!(app.tmdb_key, TmdbKeyState::Present(_)),
            "a late answer of the old read changed the new key"
        );
        assert!(app.tmdb_client.is_some(), "a late answer dropped the new client");
        assert!(
            app.tmdb_searches.paused_for(Instant::now()).is_none(),
            "a late answer of the old read paused the new key"
        );
        assert_eq!(
            app.poster_labels.facts().open_count(),
            0,
            "a late answer did not give its place back"
        );
        assert!(
            app.poster_labels
                .facts()
                .dates_for(&crate::label_facts::TitleRef {
                    series: true,
                    tmdb_id: Some("930001".into()),
                    imdb_id: None,
                })
                .is_none(),
            "a late answer stored its facts ({rejected})"
        );
        server.set_tmdb_facts_delay(Duration::from_millis(0));
    }
}

#[test]
fn disconnect_login_and_cache_clear_keep_the_facts_cap_and_file_clean() {
    // Two questions in flight, "Disconnetti", a new login at once.
    {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        tmdb_series_answer(&server, "940001", &days_ago(3), &days_ago(300));
        tmdb_series_answer(&server, "940002", &days_ago(3), &days_ago(300));
        server.set_tmdb_facts_delay(Duration::from_millis(2000));
        let dir = temp_dir("label_two_in_flight_logout");
        let (mut app, ctx) = file_app(&server, &dir);
        let hero = hero_item(&server);
        let first = series_item(&server, "two_a", "Serie Due A", "940001");
        let second = series_item(&server, "two_b", "Serie Due B", "940002");
        let items = vec![hero, first, second];
        set_home_rows(&mut app, vec![("c0", "Serie", items.clone())]);
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let _ = frame(&mut app, &ctx, Vec::new());
            if facts_requests(&server).len() >= 2
                && app.poster_labels.facts().open_count() == 2
            {
                break;
            }
            assert!(Instant::now() < deadline, "two questions did not leave together");
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            server.requests().iter().all(|r| {
                !is_facts_path(request_path(&r.target)) || r.answered_at.is_none()
            }),
            "a question answered before Disconnetti"
        );
        app.show_settings_modal = true;
        app.settings_tab = 5;
        let _ = frame(&mut app, &ctx, Vec::new());
        let _ = frame(&mut app, &ctx, Vec::new());
        click_painted_text(&mut app, &ctx, "Disconnetti");
        assert_eq!(app.view, View::Login);
        assert_eq!(
            app.poster_labels.facts().open_count(),
            2,
            "logout dropped the open questions from the cap"
        );
        click_painted_text(&mut app, &ctx, "Connetti");
        wait_login_ready(&mut app, &ctx);
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let out = frame(&mut app, &ctx, Vec::new());
            let painted = collect_output(&out)
                .1
                .iter()
                .any(|t| t.text == MARCO && t.rect.min.y >= crate::theme::TOP_BAR_HEIGHT);
            if painted {
                break;
            }
            assert!(Instant::now() < deadline, "Marco tile did not appear after login");
            thread::sleep(Duration::from_millis(15));
        }
        click_painted_text(&mut app, &ctx, "Marco");
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let _ = frame(&mut app, &ctx, Vec::new());
            if app.view == View::Browse && app.manifest.is_some() {
                break;
            }
            assert!(Instant::now() < deadline, "Marco's home did not open after login");
            thread::sleep(Duration::from_millis(15));
        }
        set_home_rows(&mut app, vec![("c0", "Serie", items)]);
        let count_of = |server: &MockJellyfinServer, tmdb: &str| {
            let path = format!("/3/tv/{tmdb}");
            facts_requests(server)
                .iter()
                .filter(|p| **p == path)
                .count()
        };
        let deadline = Instant::now() + Duration::from_secs(20);
        while count_of(&server, "940001") < 2 || count_of(&server, "940002") < 2 {
            let _ = frame(&mut app, &ctx, Vec::new());
            assert!(Instant::now() < deadline, "the new session did not ask both titles");
            thread::sleep(Duration::from_millis(15));
        }
        assert_eq!(
            server.max_open_tmdb_facts(),
            2,
            "TMDB facts open together across logout: {}",
            server.max_open_tmdb_facts()
        );
        server.set_tmdb_facts_delay(Duration::from_millis(0));
        let _ = fs::remove_dir_all(&dir);
    }

    // One question in flight, then "Disconnetti": no file and no facts in memory.
    {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        tmdb_series_answer(&server, "950001", &days_ago(3), &days_ago(300));
        server.set_tmdb_facts_delay(Duration::from_millis(700));
        let dir = temp_dir("label_one_in_flight_logout");
        let (mut app, ctx) = file_app(&server, &dir);
        let hero = hero_item(&server);
        let item = series_item(&server, "one_in_flight", "Serie in Volo", "950001");
        set_home_rows(&mut app, vec![("c0", "Serie", vec![hero, item])]);
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let _ = frame(&mut app, &ctx, Vec::new());
            if !facts_requests(&server).is_empty()
                && app.poster_labels.facts().open_count() == 1
            {
                break;
            }
            assert!(Instant::now() < deadline, "the question did not leave");
            thread::sleep(Duration::from_millis(10));
        }
        app.show_settings_modal = true;
        app.settings_tab = 5;
        let _ = frame(&mut app, &ctx, Vec::new());
        let _ = frame(&mut app, &ctx, Vec::new());
        click_painted_text(&mut app, &ctx, "Disconnetti");
        assert_eq!(app.view, View::Login);
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let _ = frame(&mut app, &ctx, Vec::new());
            let answered = server
                .requests()
                .iter()
                .any(|r| is_facts_path(request_path(&r.target)) && r.answered_at.is_some());
            if answered && app.poster_labels.facts().open_count() == 0 {
                break;
            }
            assert!(Instant::now() < deadline, "the late answer was not processed");
            thread::sleep(Duration::from_millis(15));
        }
        for _ in 0..8 {
            let _ = frame(&mut app, &ctx, Vec::new());
            thread::sleep(Duration::from_millis(15));
        }
        assert!(
            !facts_file_path(&dir).exists(),
            "the answer after Disconnetti wrote tmdb-labels.json"
        );
        let title_ref = crate::label_facts::TitleRef {
            series: true,
            tmdb_id: Some("950001".into()),
            imdb_id: None,
        };
        assert!(
            app.poster_labels.facts().dates_for(&title_ref).is_none(),
            "the answer after Disconnetti landed in memory"
        );
        server.set_tmdb_facts_delay(Duration::from_millis(0));
        let _ = fs::remove_dir_all(&dir);
    }

    // A normal session writes the file; "Svuota cache" deletes it and it stays gone.
    {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        tmdb_series_answer(&server, "960001", &days_ago(3), &days_ago(300));
        let dir = temp_dir("label_session_cache_clear");
        let (mut app, ctx) = file_app(&server, &dir);
        let hero = hero_item(&server);
        let item = series_item(&server, "session_file", "Serie File", "960001");
        set_home_rows(&mut app, vec![("c0", "Serie", vec![hero, item])]);
        let path = facts_file_path(&dir);
        let saved = frames_until(&mut app, &ctx, Duration::from_secs(20), |_| {
            fs::read_to_string(&path)
                .map(|raw| raw.contains("series:960001"))
                .unwrap_or(false)
        });
        assert!(saved, "the normal session wrote no facts file");
        let requests_before = facts_requests(&server).len();
        app.show_settings_modal = true;
        app.settings_tab = 6;
        let _ = frame(&mut app, &ctx, Vec::new());
        let _ = frame(&mut app, &ctx, Vec::new());
        click_painted_text(&mut app, &ctx, "Svuota cache");
        assert!(!path.exists(), "Svuota cache did not delete tmdb-labels.json");
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(5300) {
            let _ = frame(&mut app, &ctx, Vec::new());
            thread::sleep(Duration::from_millis(15));
        }
        assert!(
            !path.exists(),
            "tmdb-labels.json came back without a new answer"
        );
        assert_eq!(
            facts_requests(&server).len(),
            requests_before,
            "Svuota cache asked the titles again"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn settled_labels_request_no_repaint() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    tmdb_series_answer(&server, "970001", &days_ago(3), &days_ago(300));
    tmdb_series_answer(&server, "970002", &days_ago(3), &days_ago(300));
    let dir = temp_dir("label_stillness");
    let (mut app, ctx) = file_app(&server, &dir);
    let hero = hero_item(&server);
    let first = series_item(&server, "still_a", "Serie Ferma A", "970001");
    let second = series_item(&server, "still_b", "Serie Ferma B", "970002");
    set_home_rows(&mut app, vec![("c0", "Serie", vec![hero, first.clone(), second.clone()])]);
    let path = facts_file_path(&dir);
    let saved = frames_until(&mut app, &ctx, Duration::from_secs(20), |_| {
        fs::read_to_string(&path)
            .map(|raw| raw.contains("series:970001") && raw.contains("series:970002"))
            .unwrap_or(false)
    });
    assert!(saved, "both answers were not saved");
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut out = loop {
        let out = frame(&mut app, &ctx, Vec::new());
        if label_inside(&out, &app, &first.id, "Nuovi episodi")
            && label_inside(&out, &app, &second.id, "Nuovi episodi")
            && app.poster_labels.facts().open_count() == 0
            && !app.poster_labels.facts().is_dirty()
            && app.images.in_flight() == 0
        {
            break out;
        }
        assert!(Instant::now() < deadline, "labels did not settle");
        thread::sleep(Duration::from_millis(15));
    };
    for _ in 0..10 {
        out = frame(&mut app, &ctx, Vec::new());
        thread::sleep(Duration::from_millis(15));
    }
    let delay_on = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    let requests_on = facts_requests(&server).len();
    for _ in 0..10 {
        out = frame(&mut app, &ctx, Vec::new());
        thread::sleep(Duration::from_millis(15));
    }
    let delay_on_later = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert_eq!(
        delay_on, delay_on_later,
        "labels kept asking repaints after settling: first {delay_on:?}, then {delay_on_later:?}"
    );
    assert_eq!(
        facts_requests(&server).len(),
        requests_on,
        "settled labels asked facts again"
    );
    app.poster_labels_enabled = false;
    for _ in 0..5 {
        out = frame(&mut app, &ctx, Vec::new());
    }
    let delay_off = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert_eq!(
        delay_on, delay_off,
        "settled labels requested a repaint: labels on {delay_on:?}, labels off {delay_off:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn limit_or_rejection_after_a_profile_change_still_counts_for_the_same_key() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let query = FactsQuery::Title {
        series: true,
        tmdb_id: "970001".into(),
    };
    for outcome in [
        FactsOutcome::Limited(Duration::from_secs(7)),
        FactsOutcome::Rejected,
    ] {
        let mut app = fallback_home_app(&server, vec![("c0", "Serie")], vec![("c0", vec![])]);
        // What a profile change does to the labels when the connection stays the same.
        app.poster_labels.forget();
        let (read, gen) = (app.tmdb_read, app.generation);
        app.on_label_facts(read, gen, query.clone(), outcome.clone());
        if outcome == FactsOutcome::Rejected {
            assert_eq!(app.tmdb_key, TmdbKeyState::Rejected);
            assert!(app.tmdb_client.is_none());
        } else {
            assert!(app.tmdb_searches.paused_for(Instant::now()).is_some());
        }
        assert_eq!(app.poster_labels.facts().open_count(), 0);
    }
}

fn season_answer(server: &MockJellyfinServer, tmdb: &str) {
    server.set_tmdb_title(
        true,
        tmdb,
        json!({
            "first_air_date": days_ago(300),
            "last_episode_to_air": {"air_date": days_ago(1), "season_number": 2},
            "seasons": [
                {"season_number": 1, "air_date": days_ago(300)},
                {"season_number": 2, "air_date": days_ago(10)}
            ],
            "type": "Scripted",
            "status": "Returning Series"
        }),
    );
}

fn miniseries_answer(server: &MockJellyfinServer, tmdb: &str) {
    server.set_tmdb_title(
        true,
        tmdb,
        json!({
            "first_air_date": days_ago(300),
            "last_episode_to_air": {"air_date": days_ago(30), "season_number": 1},
            "seasons": [
                {"season_number": 0, "air_date": days_ago(310)},
                {"season_number": 1, "air_date": days_ago(300)}
            ],
            "type": "Miniseries",
            "status": "Ended"
        }),
    );
}

#[test]
fn new_season_trending_and_miniseries_labels_appear_from_tmdb() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let hero = hero_item(&server);
    season_answer(&server, "920001");
    let season = series_item(&server, "s_season", "Serie Nuova Stagione", "920001");
    server.set_tmdb_trending(
        false,
        json!({
            "results": [{"id": 920002, "title": "Film di Tendenza", "original_title": "Trending Film"}]
        }),
    );
    let mut trending_film = film_item(&server, "f_trend", "Film di Tendenza", "920002");
    trending_film.release_date = Some(days_ago(400));
    miniseries_answer(&server, "920003");
    let mut mini = series_item(&server, "s_mini", "Serie Miniserie", "920003");
    mini.series_ended = true;
    let items = vec![hero.clone(), season.clone(), trending_film.clone(), mini.clone()];
    let mut app = fallback_home_app(&server, vec![("c0", "Righe")], vec![("c0", items)]);
    let deadline = Instant::now() + Duration::from_secs(20);
    let out = loop {
        let out = run_draw_frame(&mut app, &ctx, SIZE);
        let all = [&hero, &season, &trending_film, &mini]
            .iter()
            .all(|it| poster_rect(&out, &app, &it.id).is_some());
        if all
            && label_inside(&out, &app, &season.id, "Nuova stagione")
            && label_inside(&out, &app, &trending_film.id, "Di tendenza")
            && label_inside(&out, &app, &mini.id, "Miniserie")
        {
            break out;
        }
        assert!(
            Instant::now() < deadline,
            "the three new labels never appeared: facts {:?}",
            facts_requests(&server)
        );
        thread::sleep(Duration::from_millis(15));
    };
    assert!(label_inside(&out, &app, &season.id, "Nuova stagione"));
    assert!(!label_inside(&out, &app, &season.id, "Nuovi episodi"));
    assert!(label_inside(&out, &app, &trending_film.id, "Di tendenza"));
    assert!(label_inside(&out, &app, &mini.id, "Miniserie"));
    assert!(!label_inside(&out, &app, &hero.id, "Di tendenza"));
    assert!(!label_inside(&out, &app, &hero.id, "Nuova stagione"));
    assert!(!label_inside(&out, &app, &hero.id, "Miniserie"));
    let facts = facts_requests(&server);
    assert!(facts.contains(&"/3/tv/920001".to_string()), "facts: {facts:?}");
    assert!(facts.contains(&"/3/tv/920003".to_string()), "facts: {facts:?}");
    let mut trends = trending_requests(&server);
    trends.sort();
    assert_eq!(
        trends,
        vec![
            "/3/trending/movie/week".to_string(),
            "/3/trending/tv/week".to_string()
        ],
        "the trending pair was not asked once"
    );
}

#[test]
fn three_new_labels_missing_without_key_no_request_no_error() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_tmdb_keys(TmdbKeys::None);
    let ctx = egui::Context::default();
    season_answer(&server, "921001");
    server.set_tmdb_trending(
        false,
        json!({"results": [{"id": 921002, "title": "Film di Tendenza"}]}),
    );
    miniseries_answer(&server, "921003");
    let hero = hero_item(&server);
    let season = series_item(&server, "no_key_season", "Serie Nuova Stagione", "921001");
    let mut trending_film = film_item(&server, "no_key_trend", "Film di Tendenza", "921002");
    trending_film.release_date = Some(days_ago(400));
    let mut mini = series_item(&server, "no_key_mini", "Serie Miniserie", "921003");
    mini.series_ended = true;
    let items = vec![hero, season, trending_film, mini];
    let mut app = login_tmdb_app(&server, &ctx);
    wait_key_state(&mut app, &ctx, |s| *s == TmdbKeyState::Missing);
    server.clear_requests();
    set_home_rows(&mut app, vec![("c0", "Righe", items)]);
    let started = Instant::now();
    let mut last = run_draw_frame(&mut app, &ctx, SIZE);
    while started.elapsed() < Duration::from_millis(900) {
        last = run_draw_frame(&mut app, &ctx, SIZE);
        thread::sleep(Duration::from_millis(15));
    }
    let texts: Vec<String> = collect_output(&last).1.into_iter().map(|t| t.text).collect();
    for label in ["Nuova stagione", "Di tendenza", "Miniserie"] {
        assert!(
            !texts.iter().any(|t| t.contains(label)),
            "label {label} painted without a key"
        );
    }
    assert!(
        api_requests(&server).is_empty(),
        "TMDB asked without a key: {:?}",
        api_requests(&server)
            .iter()
            .map(|r| &r.target)
            .collect::<Vec<_>>()
    );
    assert!(app.error_text.is_none());
    assert!(app.notice.is_none());
}

#[test]
fn trending_pair_asked_once_over_scrolling_and_page_change_and_not_on_reopen() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let dir = temp_dir("label_trending_once");
    server.set_tmdb_trending(
        false,
        json!({"results": [{"id": 922001, "title": "Film in Tendenza"}]}),
    );
    let poster = poster_url(&server);
    let mut rows = Vec::new();
    for row in 0..3 {
        let mut items = Vec::new();
        for i in 0..8 {
            let mut item = CatalogItem {
                id: format!("r{row}_i{i}"),
                media_type: "movie".into(),
                name: format!("Titolo {row} {i}"),
                poster: Some(poster.clone()),
                release_date: Some(days_ago(400)),
                directors: vec!["Bea".into()],
                cast: vec!["Alice".into()],
                ..Default::default()
            };
            if row == 0 && i == 1 {
                item.tmdb_id = Some("922001".into());
                item.name = "Film in Tendenza".into();
            }
            items.push(item);
        }
        rows.push(items);
    }
    let view_size = Vec2::new(1000.0, 650.0);
    let (mut app, ctx) = file_app(&server, &dir);
    set_home_rows(
        &mut app,
        vec![
            ("c0", "Riga 0", rows[0].clone()),
            ("c1", "Riga 1", rows[1].clone()),
            ("c2", "Riga 2", rows[2].clone()),
        ],
    );
    let _ = run_frame(&ctx, view_size, vec![], |ctx| app.draw_frame(ctx));
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let _ = run_draw_frame(&mut app, &ctx, view_size);
        let _ = scroll_by(&mut app, &ctx, view_size, -250.0);
        let _ = scroll_by(&mut app, &ctx, view_size, 250.0);
        if !trending_requests(&server).is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "trending pair never asked: {:?}",
            trending_requests(&server)
        );
        thread::sleep(Duration::from_millis(15));
    }
    let path = facts_file_path(&dir);
    let saved = frames_until(&mut app, &ctx, Duration::from_secs(20), |_| {
        fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .is_some_and(|saved| {
                saved.get("trending_films").is_some_and(|v| !v.is_null())
                    && saved.get("trending_series").is_some_and(|v| !v.is_null())
            })
    });
    assert!(saved, "the trending rankings were not saved");
    // Scroll to the other rows and change page (Movies).
    let _ = run_frame(
        &ctx,
        view_size,
        vec![egui::Event::PointerMoved(Pos2::new(500.0, 350.0))],
        |ctx| app.draw_frame(ctx),
    );
    for _ in 0..8 {
        let _ = scroll_by(&mut app, &ctx, view_size, -300.0);
        thread::sleep(Duration::from_millis(20));
    }
    app.nav = NavFilter::Movies;
    let page_started = Instant::now();
    while page_started.elapsed() < Duration::from_millis(700) {
        let _ = run_draw_frame(&mut app, &ctx, view_size);
        thread::sleep(Duration::from_millis(15));
    }
    let mut trends = trending_requests(&server);
    trends.sort();
    assert_eq!(
        trends,
        vec![
            "/3/trending/movie/week".to_string(),
            "/3/trending/tv/week".to_string()
        ],
        "the trending pair was asked again over scrolling or a page change"
    );
    drop(app);

    // Reopening within the day keeps the rankings from the file, no request.
    server.clear_requests();
    let (mut app2, ctx2) = reopened_file_app(&server, &dir);
    set_home_rows(
        &mut app2,
        vec![
            ("c0", "Riga 0", rows[0].clone()),
            ("c1", "Riga 1", rows[1].clone()),
            ("c2", "Riga 2", rows[2].clone()),
        ],
    );
    let deadline = Instant::now() + Duration::from_secs(20);
    let out = loop {
        let out = run_draw_frame(&mut app2, &ctx2, view_size);
        if label_inside(&out, &app2, "r0_i1", "Di tendenza") {
            break out;
        }
        assert!(
            Instant::now() < deadline,
            "saved trending label missing after reopen: trends {:?} facts {:?}",
            trending_requests(&server),
            facts_requests(&server)
        );
        thread::sleep(Duration::from_millis(15));
    };
    assert!(label_inside(&out, &app2, "r0_i1", "Di tendenza"));
    let quiet = Instant::now();
    while quiet.elapsed() < Duration::from_millis(800) {
        let _ = run_draw_frame(&mut app2, &ctx2, view_size);
        thread::sleep(Duration::from_millis(15));
    }
    assert!(
        trending_requests(&server).is_empty(),
        "trending asked again on reopening: {:?}",
        trending_requests(&server)
    );
    assert!(
        facts_requests(&server).is_empty(),
        "facts asked on reopening: {:?}",
        facts_requests(&server)
    );
    drop(app2);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn imdb_only_film_matching_trending_name_asks_only_find() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    server.set_tmdb_trending(
        false,
        json!({
            "results": [{"id": 923001, "title": "Il Film Trovato", "original_title": "The Found Film"}]
        }),
    );
    server.set_tmdb_found(false, "tt923001", Some("923001"));
    let hero = hero_item(&server);
    let film = CatalogItem {
        id: "imdb_only_trend".into(),
        media_type: "movie".into(),
        name: "  il   FILM trovato ".into(),
        poster: Some(poster_url(&server)),
        imdb_id: Some("tt923001".into()),
        release_date: Some(days_ago(400)),
        directors: vec!["Bea".into()],
        cast: vec!["Alice".into()],
        ..Default::default()
    };
    let items = vec![hero, film.clone()];
    let mut app = fallback_home_app(&server, vec![("c0", "Righe")], vec![("c0", items)]);
    let deadline = Instant::now() + Duration::from_secs(20);
    let out = loop {
        let out = run_draw_frame(&mut app, &ctx, SIZE);
        if label_inside(&out, &app, &film.id, "Di tendenza") {
            break out;
        }
        assert!(
            Instant::now() < deadline,
            "trending label missing for the IMDb-only film: facts {:?} trends {:?}",
            facts_requests(&server),
            trending_requests(&server)
        );
        thread::sleep(Duration::from_millis(15));
    };
    assert!(label_inside(&out, &app, &film.id, "Di tendenza"));
    assert_eq!(
        facts_requests(&server),
        vec!["/3/find/tt923001".to_string()],
        "an id-only film asked title facts or more than one find"
    );
    let reference = crate::label_facts::TitleRef {
        series: false,
        tmdb_id: None,
        imdb_id: Some("tt923001".into()),
    };
    assert_eq!(
        app.poster_labels.facts().tmdb_id_of(&reference),
        Some("923001")
    );
    for _ in 0..30 {
        let _ = run_draw_frame(&mut app, &ctx, SIZE);
        thread::sleep(Duration::from_millis(15));
    }
    assert_eq!(
        facts_requests(&server),
        vec!["/3/find/tt923001".to_string()],
        "a movie details request followed the find"
    );
}

#[test]
fn same_trending_name_with_another_id_gives_no_label() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    server.set_tmdb_trending(
        false,
        json!({"results": [{"id": 923002, "title": "Il Film Trovato"}]}),
    );
    server.set_tmdb_found(false, "tt923002", Some("923999"));
    let hero = hero_item(&server);
    let film = CatalogItem {
        id: "imdb_other_id".into(),
        media_type: "movie".into(),
        name: "Il Film Trovato".into(),
        poster: Some(poster_url(&server)),
        imdb_id: Some("tt923002".into()),
        release_date: Some(days_ago(400)),
        directors: vec!["Bea".into()],
        cast: vec!["Alice".into()],
        ..Default::default()
    };
    let items = vec![hero, film.clone()];
    let mut app = fallback_home_app(&server, vec![("c0", "Righe")], vec![("c0", items)]);
    let reference = crate::label_facts::TitleRef {
        series: false,
        tmdb_id: None,
        imdb_id: Some("tt923002".into()),
    };
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let out = run_draw_frame(&mut app, &ctx, SIZE);
        if app.poster_labels.facts().tmdb_id_of(&reference) == Some("923999")
            && app
                .poster_labels
                .facts()
                .trending_name(false, "Il Film Trovato")
        {
            assert!(!label_inside(&out, &app, &film.id, "Di tendenza"));
            break;
        }
        assert!(
            Instant::now() < deadline,
            "mapping or ranking never arrived: facts {:?}",
            facts_requests(&server)
        );
        thread::sleep(Duration::from_millis(15));
    }
    let quiet = Instant::now();
    while quiet.elapsed() < Duration::from_millis(700) {
        let out = run_draw_frame(&mut app, &ctx, SIZE);
        assert!(
            !label_inside(&out, &app, &film.id, "Di tendenza"),
            "the same name with another id got the trending label"
        );
        thread::sleep(Duration::from_millis(15));
    }
    assert_eq!(
        facts_requests(&server),
        vec!["/3/find/tt923002".to_string()],
        "the other-id film asked more than the find"
    );
    let out = run_draw_frame(&mut app, &ctx, SIZE);
    let texts: Vec<String> = collect_output(&out).1.into_iter().map(|t| t.text).collect();
    assert!(!texts.iter().any(|t| t == "Di tendenza"));
}

#[test]
fn labels_off_ask_no_trending_or_facts_for_the_new_labels() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    season_answer(&server, "924001");
    server.set_tmdb_trending(
        false,
        json!({"results": [{"id": 924002, "title": "Film di Tendenza"}]}),
    );
    miniseries_answer(&server, "924003");
    let hero = hero_item(&server);
    let season = series_item(&server, "off_season", "Serie Nuova Stagione", "924001");
    let mut trending_film = film_item(&server, "off_trend", "Film di Tendenza", "924002");
    trending_film.release_date = Some(days_ago(400));
    let mut mini = series_item(&server, "off_mini", "Serie Miniserie", "924003");
    mini.series_ended = true;
    let items = vec![hero, season, trending_film, mini];
    let mut app = fallback_home_app(&server, vec![("c0", "Righe")], vec![("c0", items)]);
    app.poster_labels_enabled = false;
    let started = Instant::now();
    let mut last = run_draw_frame(&mut app, &ctx, SIZE);
    while started.elapsed() < Duration::from_millis(900) {
        last = run_draw_frame(&mut app, &ctx, SIZE);
        thread::sleep(Duration::from_millis(15));
    }
    assert!(
        api_requests(&server).is_empty(),
        "labels off asked TMDB: {:?}",
        api_requests(&server)
            .iter()
            .map(|r| &r.target)
            .collect::<Vec<_>>()
    );
    let texts: Vec<String> = collect_output(&last).1.into_iter().map(|t| t.text).collect();
    for label in ["Nuova stagione", "Di tendenza", "Miniserie"] {
        assert!(
            !texts.iter().any(|t| t.contains(label)),
            "label {label} painted with labels off"
        );
    }
}
