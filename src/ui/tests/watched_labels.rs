use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::aiostreams::AioStreamsClient;
use crate::mock_jellyfin::{
    MockJellyfinServer, MOCK_TMDB_ACCESS_TOKEN, MOCK_TMDB_API_KEY, MOVIE_IMAGES_404,
    MOVIE_LOGO_DARK, MOVIE_LOGO_PADDED, MOVIE_LOGO_TALL, MOVIE_WITH_THUMB,
};
use crate::posters::ImageKind;

use super::saved_start::{
    click_painted_text, first_session, frame, frames_until, new_ctx, paint_frames, reopened_app,
    resume_owner, temp_dir, upload_profile_textures,
};
use super::*;

const USER1_ID: &str = "b1000000000000000000000000000001";
const USER2_ID: &str = "b1000000000000000000000000000002";
const MARCO: &str = "Marco";
const GIULIA: &str = "Giulia";
const FIRST_CATALOG: &str = "catalogo-film-01";
const FIRST_SERIES_CATALOG: &str = "catalogo-serie-01";

fn catalog_items(server: &MockJellyfinServer, media_type: &str, catalog_id: &str) -> Vec<CatalogItem> {
    AioStreamsClient::new(server.default_config())
        .fetch_catalog(media_type, catalog_id)
        .expect("fetch catalog")
}

fn watched_requests(server: &MockJellyfinServer) -> usize {
    server
        .requests()
        .iter()
        .filter(|r| r.target.contains("Filters=IsPlayed"))
        .count()
}

fn watched_answered(server: &MockJellyfinServer) -> usize {
    server
        .requests()
        .iter()
        .filter(|r| r.target.contains("Filters=IsPlayed") && r.answered_at.is_some())
        .count()
}

fn watched_user_requests(server: &MockJellyfinServer, user_id: &str) -> usize {
    let needle = format!("/Users/{user_id}/");
    server
        .requests()
        .iter()
        .filter(|r| r.target.contains("Filters=IsPlayed") && r.target.contains(&needle))
        .count()
}

fn watched_done(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    server: &MockJellyfinServer,
    n: usize,
) -> bool {
    frames_until(app, ctx, Duration::from_secs(20), |a| {
        watched_answered(server) >= n && a.seen_asking.is_empty()
    })
}

fn home_ready(app: &mut StreamFastApp, ctx: &egui::Context) -> bool {
    frames_until(app, ctx, Duration::from_secs(20), |a| {
        a.manifest.is_some() && !a.is_loading() && !a.home_from_disk
    })
}

fn frame_texts(out: &egui::FullOutput) -> Vec<String> {
    collect_output(out).1.into_iter().map(|t| t.text).collect()
}

pub(super) fn text_rects(out: &egui::FullOutput, text: &str) -> Vec<Rect> {
    collect_output(out)
        .1
        .into_iter()
        .filter(|t| t.text == text)
        .map(|t| t.rect)
        .collect()
}

pub(super) fn texture_rects(out: &egui::FullOutput, tex: egui::TextureId) -> Vec<Rect> {
    fn walk(shape: &egui::epaint::Shape, tex: egui::TextureId, rects: &mut Vec<Rect>) {
        match shape {
            egui::epaint::Shape::Rect(r) if r.fill_texture_id == tex => rects.push(r.rect),
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, tex, rects);
                }
            }
            _ => {}
        }
    }
    let mut rects = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, tex, &mut rects);
    }
    rects
}

pub(super) fn inside(inner: Rect, outer: Rect) -> bool {
    inner.min.x >= outer.min.x - 0.5
        && inner.min.y >= outer.min.y - 0.5
        && inner.max.x <= outer.max.x + 0.5
        && inner.max.y <= outer.max.y + 0.5
}

fn seen_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir.join("home")) else {
        return Vec::new();
    };
    rd.flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("seen-"))
        })
        .collect()
}

/// Paints frames until `texts` contain `label` and the poster of `item_id` is painted;
/// returns the frame output and that poster's rects inside it.
fn paint_until_label(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    label: &str,
    item_id: &str,
) -> Option<(egui::FullOutput, Vec<Rect>)> {
    for _ in 0..800 {
        let out = frame(app, ctx, Vec::new());
        let texts = frame_texts(&out);
        if texts.iter().any(|t| t == label) {
            if let Some(tex) = app.images.get(ImageKind::Poster, item_id) {
                let rects = texture_rects(&out, tex.id());
                if !rects.is_empty() && !text_rects(&out, label).is_empty() {
                    return Some((out, rects));
                }
            }
        }
        thread::sleep(Duration::from_millis(16));
    }
    None
}

fn click_text_any(app: &mut StreamFastApp, ctx: &egui::Context, label: &str) -> Vec<egui::FullOutput> {
    let out = frame(app, ctx, Vec::new());
    let (_, texts) = collect_output(&out);
    let pos = texts
        .iter()
        .find(|t| t.text == label)
        .unwrap_or_else(|| panic!("testo {label:?} non dipinto"))
        .rect
        .center();
    let mut outs = vec![out];
    outs.push(frame(app, ctx, vec![egui::Event::PointerMoved(pos)]));
    outs.push(frame(
        app,
        ctx,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
    ));
    outs.push(frame(
        app,
        ctx,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    ));
    outs
}

fn assert_no_marco(
    app: &StreamFastApp,
    out: &egui::FullOutput,
    films: &[CatalogItem],
    names: &[&str],
) {
    for t in frame_texts(out) {
        for name in names {
            assert!(
                !t.contains(name),
                "Marco's people text {t:?} painted for another profile"
            );
        }
    }
    for film in films {
        assert!(
            !app.seen.contains(film),
            "Marco's film {} in app.seen while Giulia is active",
            film.id
        );
    }
}

fn click_text_marco_free(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    label: &str,
    films: &[CatalogItem],
    names: &[&str],
) {
    let out = frame(app, ctx, Vec::new());
    assert_no_marco(app, &out, films, names);
    let (_, texts) = collect_output(&out);
    let pos = texts
        .iter()
        .find(|t| t.text == label)
        .unwrap_or_else(|| panic!("testo {label:?} non dipinto"))
        .rect
        .center();
    for ev in [
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ] {
        let out = frame(app, ctx, vec![ev]);
        assert_no_marco(app, &out, films, names);
    }
}

#[test]
fn watched_films_paint_director_and_actor_labels_on_home_posters() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let films = catalog_items(&server, "movie", FIRST_CATALOG);
    assert_eq!(films[13].directors, vec!["Giovanna Sartori".to_string()]);
    assert_eq!(films[17].directors, vec!["Ornella Bragaglia".to_string()]);
    assert!(films[13].cast.iter().any(|n| n == "Ilaria Bellandri"));
    assert!(films[17].cast.iter().any(|n| n == "Ilaria Bellandri"));
    server.set_profile_watched(USER1_ID, &[films[13].id.as_str(), films[17].id.as_str()]);
    let dir = temp_dir("watched_labels_home");
    let ctx = new_ctx();
    let mut app = first_session(&server, &dir);
    assert!(watched_done(&mut app, &ctx, &server, 1), "watched request not processed");

    let (out, _) = paint_until_label(
        &mut app,
        &ctx,
        "Dal regista Giovanna Sartori",
        MOVIE_LOGO_TALL,
    )
    .expect("director label not painted");
    let texts = frame_texts(&out);
    assert!(
        texts.iter().any(|t| t == "Con Ilaria Bellandri"),
        "actor label not painted: {texts:?}"
    );
    let tex_tall = app
        .images
        .get(ImageKind::Poster, MOVIE_LOGO_TALL)
        .expect("tall poster texture")
        .id();
    let tex_padded = app
        .images
        .get(ImageKind::Poster, MOVIE_LOGO_PADDED)
        .expect("padded poster texture")
        .id();
    let tall_cards = texture_rects(&out, tex_tall);
    let padded_cards = texture_rects(&out, tex_padded);
    let director = text_rects(&out, "Dal regista Giovanna Sartori");
    let actor = text_rects(&out, "Con Ilaria Bellandri");
    assert!(
        director
            .iter()
            .any(|label| tall_cards.iter().any(|card| inside(*label, *card))),
        "director label {director:?} not inside poster {tall_cards:?}"
    );
    assert!(
        actor
            .iter()
            .any(|label| padded_cards.iter().any(|card| inside(*label, *card))),
        "actor label {actor:?} not inside poster {padded_cards:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn watched_and_started_films_of_same_director_have_no_director_or_actor_label() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    server.set_profile_watched(USER1_ID, &[MOVIE_LOGO_DARK]);
    server.set_profile_resume(USER1_ID, &[MOVIE_IMAGES_404]);
    let dir = temp_dir("watched_started_same_director");
    let ctx = new_ctx();
    let mut app = first_session(&server, &dir);
    assert!(watched_done(&mut app, &ctx, &server, 1), "watched request not processed");
    let _ = paint_frames(&mut app, &ctx, 4);
    let watched_item = app
        .items_by_id
        .get(MOVIE_LOGO_DARK)
        .cloned()
        .expect("watched film in memory");
    let started_item = app
        .items_by_id
        .get(MOVIE_IMAGES_404)
        .cloned()
        .expect("started film in memory");
    assert_eq!(watched_item.directors, vec!["Ludovico Ferrante".to_string()]);
    assert_eq!(started_item.directors, vec!["Ludovico Ferrante".to_string()]);
    assert_eq!(
        app.poster_labels.text_for(&watched_item),
        None,
        "a watched film must show no label"
    );
    assert_eq!(
        app.poster_labels.text_for(&started_item),
        None,
        "a started film must show no label"
    );
    let out = frame(&mut app, &ctx, Vec::new());
    let texts = frame_texts(&out);
    assert!(
        !texts
            .iter()
            .any(|t| t.starts_with("Dal regista Ludovico")),
        "watched and started films must not give a director label: {texts:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn series_in_continue_watching_and_watched_film_share_actor_and_watched_resume_counts_once() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let films = catalog_items(&server, "movie", FIRST_CATALOG);
    let series = catalog_items(&server, "series", FIRST_SERIES_CATALOG);
    let film = &films[12];
    let show = &series[4];
    assert_eq!(film.directors, vec!["Ettore Baldassini".to_string()]);
    assert!(film.cast.iter().any(|n| n == "Corrado Lampredi"));
    assert!(show.cast.iter().any(|n| n == "Corrado Lampredi"));
    assert_eq!(
        films[5].directors,
        vec!["Ornella Bragaglia".to_string()],
        "MOVIE_WITH_THUMB is ordinal 5"
    );
    assert_eq!(MOVIE_WITH_THUMB, films[5].id);
    server.set_profile_watched(USER1_ID, &[film.id.as_str(), MOVIE_WITH_THUMB]);
    server.set_profile_resume(USER1_ID, &[show.id.as_str(), MOVIE_WITH_THUMB]);
    let dir = temp_dir("watched_series_resume");
    let ctx = new_ctx();
    let mut app = first_session(&server, &dir);
    assert!(watched_done(&mut app, &ctx, &server, 1), "watched request not processed");

    let (out, cards) = paint_until_label(&mut app, &ctx, "Con Corrado Lampredi", MOVIE_LOGO_DARK)
        .expect("actor label from series and watched film not painted");
    let label = text_rects(&out, "Con Corrado Lampredi");
    assert!(
        label.iter().any(|l| cards.iter().any(|card| inside(*l, *card))),
        "actor label {label:?} not inside poster {cards:?}"
    );
    let texts = frame_texts(&out);
    assert!(
        !texts.iter().any(|t| t == "Con Fiamma Rinaldi"),
        "a film watched and in Continua a guardare must count once: {texts:?}"
    );
    let tall = app
        .items_by_id
        .get(MOVIE_LOGO_TALL)
        .cloned()
        .expect("tall film in memory");
    assert_eq!(
        app.poster_labels.text_for(&tall),
        None,
        "the shared-film actor must count once"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn watched_request_waits_for_first_catalogs_and_profile_pick() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    server.set_profile_watched(USER1_ID, &[MOVIE_LOGO_DARK]);
    server.set_catalog_delay(Duration::from_millis(250));
    let dir = temp_dir("watched_loading_delay");
    let ctx = new_ctx();
    let mut app = super::image_timing::jellyfin_test_app(&server);
    app.catalogs_dir = Some(dir.clone());
    app.image_cache = Some(Arc::new(ImageCache::new(dir.clone())));
    app.watch_store = Some(WatchStore::open(dir.clone()));
    app.connect(&ctx);

    let deadline = Instant::now() + Duration::from_secs(20);
    let mut saw_loading = false;
    while Instant::now() < deadline {
        let _ = frame(&mut app, &ctx, Vec::new());
        if app.is_loading() {
            saw_loading = true;
            assert_eq!(
                watched_requests(&server),
                0,
                "watched request left while first catalogs were loading"
            );
        }
        if app.manifest.is_some() && !app.is_loading() {
            break;
        }
        thread::sleep(Duration::from_millis(16));
    }
    assert!(saw_loading, "catalog delay never made the Home load");
    assert!(
        watched_done(&mut app, &ctx, &server, 1),
        "watched request not sent after the first catalogs"
    );
    assert_eq!(watched_requests(&server), 1, "exactly one watched request");

    // None before the profile is picked.
    server.set_catalog_delay(Duration::from_millis(0));
    server.clear_requests();
    let dir2 = temp_dir("watched_before_pick");
    let ctx2 = new_ctx();
    let mut app2 = super::image_timing::jellyfin_test_app(&server);
    app2.profile_picked = false;
    app2.view = View::Profiles;
    app2.catalogs_dir = Some(dir2.clone());
    app2.image_cache = Some(Arc::new(ImageCache::new(dir2.clone())));
    app2.watch_store = Some(WatchStore::open(dir2.clone()));
    app2.connect(&ctx2);
    assert!(frames_until(
        &mut app2,
        &ctx2,
        Duration::from_secs(20),
        |a| a.manifest.is_some() && !a.is_loading()
    ));
    let _ = paint_frames(&mut app2, &ctx2, 10);
    assert_eq!(
        watched_requests(&server),
        0,
        "watched request left before the profile was picked"
    );
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
fn watched_request_is_one_a_day_per_profile_and_again_when_the_day_is_past() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    server.set_profile_watched(USER1_ID, &[MOVIE_LOGO_DARK]);
    server.set_profile_watched(USER2_ID, &[MOVIE_WITH_THUMB]);
    let dir = temp_dir("watched_once_a_day");
    let ctx = new_ctx();
    let mut app = first_session(&server, &dir);
    assert!(watched_done(&mut app, &ctx, &server, 1));
    assert_eq!(watched_requests(&server), 1);
    let _ = paint_frames(&mut app, &ctx, 8);
    assert_eq!(watched_requests(&server), 1, "more frames send no other request");

    // A reconnection on the same day sends no other.
    app.connect(&ctx);
    assert!(home_ready(&mut app, &ctx));
    let _ = paint_frames(&mut app, &ctx, 8);
    assert_eq!(watched_requests(&server), 1, "reconnection sends no other request");
    drop(app);

    // A reopening on the same folder sends no other.
    let ctx2 = new_ctx();
    let mut app2 = reopened_app(&server, &dir);
    upload_profile_textures(&mut app2, &ctx2);
    app2.connect(&ctx2);
    let _ = paint_frames(&mut app2, &ctx2, 3);
    click_painted_text(&mut app2, &ctx2, MARCO);
    assert!(home_ready(&mut app2, &ctx2));
    let _ = paint_frames(&mut app2, &ctx2, 8);
    assert_eq!(watched_requests(&server), 1, "reopening sends no other request");

    // The other profile sends its own one.
    app2.profile_textures.clear();
    let _ = click_text_any(&mut app2, &ctx2, MARCO);
    let _ = frame(&mut app2, &ctx2, Vec::new());
    assert!(app2.show_profile_menu, "profile menu did not open");
    click_painted_text(&mut app2, &ctx2, GIULIA);
    assert!(watched_done(&mut app2, &ctx2, &server, 2), "Giulia's request not processed");
    let _ = paint_frames(&mut app2, &ctx2, 8);
    assert_eq!(watched_requests(&server), 2);
    assert_eq!(watched_user_requests(&server, USER1_ID), 1);
    assert_eq!(watched_user_requests(&server, USER2_ID), 1);
    drop(app2);

    // A file whose day is yesterday sends one.
    let server2 = MockJellyfinServer::start().expect("start mock jellyfin");
    server2.set_profile_watched(USER1_ID, &[MOVIE_LOGO_DARK]);
    let dir2 = temp_dir("watched_yesterday");
    let ctx3 = new_ctx();
    let mut a = first_session(&server2, &dir2);
    assert!(watched_done(&mut a, &ctx3, &server2, 1));
    assert_eq!(watched_requests(&server2), 1);
    let owner = resume_owner(&a, USER1_ID);
    let mut saved = saved_home::load_watched_in(&dir2, &owner);
    let today_str = crate::tmdb_titles::today();
    assert_eq!(saved.day, today_str);
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let yesterday = crate::tmdb_titles::date_from_days((secs / 86_400) as i64 - 1);
    saved.day = yesterday;
    saved_home::save_watched_in(&dir2, &owner, &saved, &[]);
    drop(a);
    server2.clear_requests();
    let ctx4 = new_ctx();
    let mut b = reopened_app(&server2, &dir2);
    upload_profile_textures(&mut b, &ctx4);
    b.connect(&ctx4);
    let _ = paint_frames(&mut b, &ctx4, 3);
    click_painted_text(&mut b, &ctx4, MARCO);
    assert!(
        watched_done(&mut b, &ctx4, &server2, 1),
        "yesterday's file sent no request"
    );
    assert_eq!(watched_requests(&server2), 1);
    let saved_again = saved_home::load_watched_in(&dir2, &resume_owner(&b, USER1_ID));
    assert_eq!(saved_again.day, today_str, "the saved day becomes today");
    drop(b);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
fn labels_off_send_no_request_and_switching_them_on_sends_one() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    server.set_profile_watched(USER1_ID, &[MOVIE_LOGO_DARK]);
    let dir = temp_dir("watched_labels_off");
    let ctx = new_ctx();
    let mut app = super::image_timing::jellyfin_test_app(&server);
    app.poster_labels_enabled = false;
    app.catalogs_dir = Some(dir.clone());
    app.image_cache = Some(Arc::new(ImageCache::new(dir.clone())));
    app.watch_store = Some(WatchStore::open(dir.clone()));
    app.connect(&ctx);
    assert!(home_ready(&mut app, &ctx));
    let painted = paint_frames(&mut app, &ctx, 20);
    assert_eq!(watched_requests(&server), 0, "labels off sent a watched request");
    assert!(
        painted
            .texts
            .iter()
            .all(|t| !t.starts_with("Dal regista") && !t.starts_with("Con ")),
        "labels off painted people labels"
    );
    assert!(app.seen.day.is_empty(), "labels off marked the day");
    app.poster_labels_enabled = true;
    assert!(
        watched_done(&mut app, &ctx, &server, 1),
        "switching labels on sent no request"
    );
    let _ = paint_frames(&mut app, &ctx, 6);
    assert_eq!(watched_requests(&server), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reopening_with_silent_server_paints_labels_from_the_file() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let films = catalog_items(&server, "movie", FIRST_CATALOG);
    server.set_profile_watched(USER1_ID, &[films[13].id.as_str()]);
    let dir = temp_dir("watched_silent_reopen");
    let ctx = new_ctx();
    let mut first = first_session(&server, &dir);
    assert!(watched_done(&mut first, &ctx, &server, 1));
    let owner = resume_owner(&first, USER1_ID);
    assert!(
        frames_until(&mut first, &ctx, Duration::from_secs(10), |_| {
            !saved_home::load_watched_in(&dir, &owner).titles.is_empty()
        }),
        "the seen file was not written"
    );
    drop(first);

    server.clear_requests();
    server.set_hold_answers(true);
    let ctx2 = new_ctx();
    let mut app = reopened_app(&server, &dir);
    upload_profile_textures(&mut app, &ctx2);
    app.connect(&ctx2);
    let _ = paint_frames(&mut app, &ctx2, 3);
    click_painted_text(&mut app, &ctx2, MARCO);
    let painted = paint_until_label(
        &mut app,
        &ctx2,
        "Dal regista Giovanna Sartori",
        MOVIE_LOGO_TALL,
    );
    assert!(
        painted.is_some(),
        "labels from the seen file were not painted with the server silent"
    );
    assert_eq!(watched_requests(&server), 0, "the file needed no watched request");
    server.set_hold_answers(false);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn switching_profile_while_watched_request_is_in_flight_keeps_marco_people_off_giulia() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let films = catalog_items(&server, "movie", FIRST_CATALOG);
    let marco_films = vec![films[13].clone(), films[17].clone()];
    let giulia_film = films[15].clone();
    server.set_profile_watched(USER1_ID, &[films[13].id.as_str(), films[17].id.as_str()]);
    server.set_profile_watched(USER2_ID, &[films[15].id.as_str()]);
    server.set_watched_delay(Duration::from_millis(900));
    let dir = temp_dir("watched_in_flight_switch");
    let ctx = new_ctx();
    let mut app = super::image_timing::jellyfin_test_app(&server);
    app.catalogs_dir = Some(dir.clone());
    app.image_cache = Some(Arc::new(ImageCache::new(dir.clone())));
    app.watch_store = Some(WatchStore::open(dir.clone()));
    app.connect(&ctx);
    assert!(
        frames_until(&mut app, &ctx, Duration::from_secs(20), |a| {
            watched_requests(&server) == 1 && !a.seen_asking.is_empty()
        }),
        "Marco's watched request did not leave"
    );
    let marco_names = [
        "Giovanna Sartori",
        "Ornella Bragaglia",
        "Ilaria Bellandri",
        "Dalia Ferretti",
        "Beatrice Moretti",
    ];
    app.profile_textures.clear();
    click_text_marco_free(&mut app, &ctx, MARCO, &marco_films, &marco_names);
    let out = frame(&mut app, &ctx, Vec::new());
    assert_no_marco(&app, &out, &marco_films, &marco_names);
    assert!(app.show_profile_menu, "profile menu did not open");
    click_text_marco_free(&mut app, &ctx, GIULIA, &marco_films, &marco_names);
    assert_eq!(app.active_profile_id.as_deref(), Some(USER2_ID), "Giulia not picked");
    let marco_answered = server
        .requests()
        .iter()
        .find(|r| r.target.contains("Filters=IsPlayed") && r.target.contains(USER1_ID))
        .and_then(|r| r.answered_at)
        .is_some();
    assert!(!marco_answered, "Marco's answer arrived before the switch");

    let deadline = Instant::now() + Duration::from_secs(20);
    let mut done_frames = 0usize;
    while Instant::now() < deadline {
        let out = frame(&mut app, &ctx, Vec::new());
        assert_no_marco(&app, &out, &marco_films, &marco_names);
        if watched_answered(&server) >= 2
            && app.seen_asking.is_empty()
            && app.seen.contains(&giulia_film)
        {
            done_frames += 1;
            if done_frames >= 8 {
                break;
            }
        }
        thread::sleep(Duration::from_millis(16));
    }
    assert!(done_frames >= 8, "answers not processed while on Giulia");

    let owner_marco = resume_owner(&app, USER1_ID);
    let owner_giulia = resume_owner(&app, USER2_ID);
    let marco_file = saved_home::load_watched_in(&dir, &owner_marco);
    let giulia_file = saved_home::load_watched_in(&dir, &owner_giulia);
    assert!(
        marco_file.contains(&marco_films[0]) && marco_file.contains(&marco_films[1]),
        "Marco's file lacks his films"
    );
    assert!(!marco_file.contains(&giulia_film), "Marco's file holds Giulia's film");
    assert!(giulia_file.contains(&giulia_film), "Giulia's file lacks her film");
    assert!(
        !giulia_file.contains(&marco_films[0]) && !giulia_file.contains(&marco_films[1]),
        "Giulia's file holds Marco's films"
    );

    // Back to Marco: his labels come back with no new request.
    click_text_marco_free(&mut app, &ctx, GIULIA, &marco_films, &marco_names);
    let out = frame(&mut app, &ctx, Vec::new());
    assert_no_marco(&app, &out, &marco_films, &marco_names);
    assert!(app.show_profile_menu, "profile menu did not open for Giulia");
    let _ = click_text_any(&mut app, &ctx, MARCO);
    assert_eq!(app.active_profile_id.as_deref(), Some(USER1_ID), "Marco not picked");
    let painted = paint_until_label(
        &mut app,
        &ctx,
        "Dal regista Giovanna Sartori",
        MOVIE_LOGO_TALL,
    );
    assert!(painted.is_some(), "Marco's labels did not come back");
    let _ = paint_frames(&mut app, &ctx, 10);
    assert_eq!(watched_requests(&server), 2, "coming back to Marco sent a new request");
    assert!(app.seen.contains(&marco_films[0]));
    server.set_watched_delay(Duration::from_millis(0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cache_clear_and_disconnect_while_watched_request_is_in_flight_leave_no_file() {
    // In flight and then "Svuota cache".
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    server.set_profile_watched(USER1_ID, &[MOVIE_LOGO_DARK]);
    server.set_watched_delay(Duration::from_millis(1200));
    let dir = temp_dir("watched_inflight_cache_clear");
    let ctx = new_ctx();
    let mut app = super::image_timing::jellyfin_test_app(&server);
    app.catalogs_dir = Some(dir.clone());
    app.image_cache = Some(Arc::new(ImageCache::new(dir.clone())));
    app.watch_store = Some(WatchStore::open(dir.clone()));
    app.connect(&ctx);
    assert!(frames_until(&mut app, &ctx, Duration::from_secs(20), |a| {
        watched_requests(&server) == 1 && !a.seen_asking.is_empty()
    }));
    app.show_settings_modal = true;
    app.settings_tab = 6;
    let _ = paint_frames(&mut app, &ctx, 2);
    assert_eq!(watched_answered(&server), 0, "the request answered before Svuota cache");
    click_painted_text(&mut app, &ctx, "Svuota cache");
    assert!(watched_done(&mut app, &ctx, &server, 1), "in-flight answer not processed");
    let _ = paint_frames(&mut app, &ctx, 8);
    assert!(
        seen_files(&dir).is_empty(),
        "the answer after Svuota cache wrote a seen file"
    );
    assert_eq!(watched_requests(&server), 1, "no new request after Svuota cache");
    drop(app);

    // In flight and then "Disconnetti".
    let server2 = MockJellyfinServer::start().expect("start mock jellyfin");
    server2.set_profile_watched(USER1_ID, &[MOVIE_LOGO_DARK]);
    server2.set_watched_delay(Duration::from_millis(1200));
    let dir2 = temp_dir("watched_inflight_logout");
    let ctx2 = new_ctx();
    let mut app2 = super::image_timing::jellyfin_test_app(&server2);
    app2.catalogs_dir = Some(dir2.clone());
    app2.image_cache = Some(Arc::new(ImageCache::new(dir2.clone())));
    app2.watch_store = Some(WatchStore::open(dir2.clone()));
    app2.connect(&ctx2);
    assert!(frames_until(&mut app2, &ctx2, Duration::from_secs(20), |a| {
        watched_requests(&server2) == 1 && !a.seen_asking.is_empty()
    }));
    app2.show_settings_modal = true;
    app2.settings_tab = 5;
    let _ = paint_frames(&mut app2, &ctx2, 2);
    assert_eq!(watched_answered(&server2), 0, "the request answered before Disconnetti");
    click_painted_text(&mut app2, &ctx2, "Disconnetti");
    assert_eq!(app2.view, View::Login);
    assert!(watched_done(&mut app2, &ctx2, &server2, 1), "answer not processed after logout");
    let _ = paint_frames(&mut app2, &ctx2, 8);
    assert!(seen_files(&dir2).is_empty(), "a seen file appeared after Disconnetti");
    assert_eq!(
        app2.seen,
        WatchedTitles::default(),
        "app.seen must stay empty after Disconnetti"
    );
    assert_eq!(watched_requests(&server2), 1);
    server.set_watched_delay(Duration::from_millis(0));
    server2.set_watched_delay(Duration::from_millis(0));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
fn normal_session_writes_a_seen_file_and_cache_clear_and_disconnect_remove_it() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    server.set_profile_watched(USER1_ID, &[MOVIE_LOGO_DARK]);
    let dir = temp_dir("watched_session_files");
    let ctx = new_ctx();
    let mut app = first_session(&server, &dir);
    assert!(watched_done(&mut app, &ctx, &server, 1));
    let owner = resume_owner(&app, USER1_ID);
    assert!(frames_until(&mut app, &ctx, Duration::from_secs(10), |_| {
        !saved_home::load_watched_in(&dir, &owner).titles.is_empty()
    }));
    assert!(!seen_files(&dir).is_empty(), "a normal session left no seen file");

    // "Svuota cache" removes it and writes no new one by itself.
    app.show_settings_modal = true;
    app.settings_tab = 6;
    let _ = paint_frames(&mut app, &ctx, 2);
    click_painted_text(&mut app, &ctx, "Svuota cache");
    assert!(seen_files(&dir).is_empty(), "Svuota cache must remove the seen file");
    let _ = paint_frames(&mut app, &ctx, 10);
    assert!(
        seen_files(&dir).is_empty(),
        "Svuota cache must not write a seen file by itself"
    );
    drop(app);

    // A new session writes it again.
    let ctx2 = new_ctx();
    let mut app2 = reopened_app(&server, &dir);
    upload_profile_textures(&mut app2, &ctx2);
    app2.connect(&ctx2);
    let _ = paint_frames(&mut app2, &ctx2, 3);
    click_painted_text(&mut app2, &ctx2, MARCO);
    let today_str = crate::tmdb_titles::today();
    let created = frames_until(&mut app2, &ctx2, Duration::from_secs(20), |a| {
        !a.is_loading()
            && a.seen.day == today_str
            && !saved_home::load_watched_in(&dir, &resume_owner(a, USER1_ID))
                .titles
                .is_empty()
    });
    assert!(created, "the new session did not write a seen file");

    // "Disconnetti" removes it.
    app2.show_settings_modal = true;
    app2.settings_tab = 5;
    let _ = paint_frames(&mut app2, &ctx2, 2);
    click_painted_text(&mut app2, &ctx2, "Disconnetti");
    assert_eq!(app2.view, View::Login);
    assert!(seen_files(&dir).is_empty(), "Disconnetti must remove the seen file");
    drop(app2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn seen_file_bytes_hold_no_secrets_address_or_film_names() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let films = catalog_items(&server, "movie", FIRST_CATALOG);
    server.set_profile_watched(USER1_ID, &[MOVIE_LOGO_DARK, films[13].id.as_str()]);
    let dir = temp_dir("watched_file_secrets");
    let ctx = new_ctx();
    let mut app = first_session(&server, &dir);
    assert!(watched_done(&mut app, &ctx, &server, 1));
    let owner = resume_owner(&app, USER1_ID);
    assert!(frames_until(&mut app, &ctx, Duration::from_secs(10), |_| {
        !saved_home::load_watched_in(&dir, &owner).titles.is_empty()
    }));
    let files = seen_files(&dir);
    assert_eq!(files.len(), 1, "one seen file expected");
    let bytes = std::fs::read(&files[0]).unwrap();
    let forbidden: Vec<(&str, String)> = vec![
        ("password", "mock-user-pass-1".into()),
        ("password uri", crate::aiostreams::percent_encode("mock-user-pass-1")),
        ("auth token", "mock-auth-token-1".into()),
        ("profile token", "mock-profile-token-1".into()),
        ("tmdb key", MOCK_TMDB_API_KEY.into()),
        ("tmdb token", MOCK_TMDB_ACCESS_TOKEN.into()),
        ("server address", server.base_url().to_string()),
        ("film name", "L'Ombra di Nottefonda".into()),
        ("other film name", films[13].name.clone()),
    ];
    for (what, secret) in &forbidden {
        assert!(!secret.is_empty(), "{what} is empty");
        assert!(
            !bytes.windows(secret.len()).any(|w| w == secret.as_bytes()),
            "seen file contains {what}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn failed_watched_request_leaves_home_and_messages_clean_with_one_request() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    server.set_profile_watched(USER1_ID, &[MOVIE_LOGO_DARK]);
    server.fail_next_watched_requests(1);
    let dir = temp_dir("watched_failure");
    let ctx = new_ctx();
    let mut app = first_session(&server, &dir);
    assert!(watched_done(&mut app, &ctx, &server, 1), "failed watched request not processed");
    let painted = paint_frames(&mut app, &ctx, 60);
    assert_eq!(watched_requests(&server), 1, "a failed day sends only one request");
    assert!(app.error_text.is_none(), "watched failure set error_text");
    assert!(app.notice.is_none(), "watched failure set notice");
    assert!(app.resume_error.is_none(), "watched failure set resume_error");
    assert!(
        painted.texts.iter().any(|t| t == "Film d'Azione"),
        "Home not painted as usual"
    );
    assert!(app.manifest.is_some() && !app.is_loading());
    let owner = resume_owner(&app, USER1_ID);
    assert!(
        !saved_home::load_watched_in(&dir, &owner).day.is_empty(),
        "the day was not saved before the request"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn film_finished_while_request_in_flight_adds_label_at_once_and_unwatched_removes_it() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let films = catalog_items(&server, "movie", FIRST_CATALOG);
    let film = films[13].clone();
    assert_eq!(film.directors, vec!["Giovanna Sartori".to_string()]);
    server.set_watched_delay(Duration::from_millis(3000));
    let dir = temp_dir("watched_finish_in_flight");
    let ctx = new_ctx();
    let mut app = super::image_timing::jellyfin_test_app(&server);
    app.catalogs_dir = Some(dir.clone());
    app.image_cache = Some(Arc::new(ImageCache::new(dir.clone())));
    app.watch_store = Some(WatchStore::open(dir.clone()));
    app.connect(&ctx);
    assert!(
        frames_until(&mut app, &ctx, Duration::from_secs(20), |a| {
            a.manifest.is_some()
                && !a.is_loading()
                && !a.home_from_disk
                && watched_requests(&server) == 1
                && !a.seen_asking.is_empty()
        }),
        "watched request did not leave"
    );
    assert!(app.items_by_id.contains_key(&film.id));
    app.active_playback_item_id = Some(film.id.clone());
    app.watch_tracker = Some(WatchTracker::new(Instant::now()));
    app.start_screen = None;
    let ended = PlayerStatus {
        state: PlaybackState::Ended,
        position_secs: 100.0,
        duration_secs: 100.0,
        ..Default::default()
    };
    app.close_playback_and_report(&ended, false, Some(&ctx));
    assert!(!app.seen_asking.is_empty(), "the watched request was no longer in flight");
    assert!(app.seen.contains(&film), "finished film not in seen");
    let owner = resume_owner(&app, USER1_ID);
    assert!(
        saved_home::load_watched_in(&dir, &owner).contains(&film),
        "finished film not saved at once"
    );

    // The label appears on the other film of that director at once.
    let painted = paint_until_label(&mut app, &ctx, "Dal regista Giovanna Sartori", MOVIE_LOGO_TALL);
    assert!(painted.is_some(), "director label not painted at once");
    assert!(!app.seen_asking.is_empty(), "the request ended before the label appeared");

    // The answer does not lose the film finished while the request was in flight.
    assert!(watched_done(&mut app, &ctx, &server, 1), "watched answer not processed");
    let _ = paint_frames(&mut app, &ctx, 4);
    assert!(app.seen.contains(&film), "the in-flight answer lost the finished film");
    assert!(
        saved_home::load_watched_in(&dir, &owner).contains(&film),
        "the answer lost the finished film on disk"
    );
    let out = frame(&mut app, &ctx, Vec::new());
    assert!(
        frame_texts(&out).iter().any(|t| t == "Dal regista Giovanna Sartori"),
        "director label lost after the answer"
    );

    // Marking it not watched takes the label away.
    app.finish_item_action(
        Some(USER1_ID.to_string()),
        film.id.clone(),
        ItemAction::Played(false),
        Ok(()),
    );
    let out = frame(&mut app, &ctx, Vec::new());
    let texts = frame_texts(&out);
    assert!(
        !texts.iter().any(|t| t == "Dal regista Giovanna Sartori"),
        "director label still painted after marking not watched"
    );
    assert!(!app.seen.contains(&film), "unwatched film still in seen");
    assert!(
        !saved_home::load_watched_in(&dir, &owner).contains(&film),
        "unwatched film still in the file"
    );
    server.set_watched_delay(Duration::from_millis(0));
    let _ = std::fs::remove_dir_all(&dir);
}
