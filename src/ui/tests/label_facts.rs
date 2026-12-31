//! TMDB facts for poster labels, from a real session to the saved file.

use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui;
use serde_json::{json, Value};

use crate::mock_jellyfin::{MockJellyfinServer, MOVIE_LOGO_WIDE};
use crate::posters::ImageKind;
use crate::tmdb::TmdbKeyState;
use crate::types::{CatalogItem, CatalogRef, Manifest};

use super::tmdb_fallback::{
    api_requests, fallback_home_app, login_tmdb_app, request_path, run_draw_frame,
    wait_key_state,
};
use super::watched_labels::{inside, text_rects, texture_rects};
use super::*;

const SIZE: Vec2 = Vec2::new(1000.0, 900.0);

pub(super) fn is_facts_path(path: &str) -> bool {
    let segs: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    segs.len() == 3 && segs[0] == "3" && matches!(segs[1], "tv" | "movie" | "find")
}

fn facts_requests(server: &MockJellyfinServer) -> Vec<String> {
    api_requests(server)
        .into_iter()
        .map(|r| request_path(&r.target).to_string())
        .filter(|path| is_facts_path(path))
        .collect()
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

#[test]
fn new_episodes_label_from_tmdb_lands_on_the_right_poster_only() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    tmdb_series_answer(&server, "810001", &days_ago(3), &days_ago(200));
    tmdb_series_answer(&server, "810002", &days_ago(30), &days_ago(200));
    tmdb_series_answer(&server, "810003", &days_ago(3), &days_ago(200));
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

    let deadline = Instant::now() + Duration::from_secs(20);
    let out = loop {
        let out = run_draw_frame(&mut app, &ctx, SIZE);
        let all_posters = [&hero, &fresh, &stale, &ended, &film]
            .iter()
            .all(|it| poster_rect(&out, &app, &it.id).is_some());
        if all_posters && label_inside(&out, &app, &fresh.id, "Nuovi episodi") {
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
        !facts.iter().any(|p| p.contains("810003")),
        "ended series asked: {facts:?}"
    );
    assert!(
        !facts.iter().any(|p| p.contains("810004")),
        "film with a good date asked: {facts:?}"
    );
}
