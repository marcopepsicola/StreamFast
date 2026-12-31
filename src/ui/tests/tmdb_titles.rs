use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Condvar;

use eframe::egui;
use serde_json::json;

use crate::aiostreams::AioStreamsClient;
use crate::mock_jellyfin::MockJellyfinServer;
use crate::title_index::owner_key;
use crate::tmdb::{from_user_answer, TmdbKeyState};
use crate::tmdb_search::{TmdbClient, TmdbHosts};
use crate::tmdb_titles::title_id;
use crate::types::{CatalogItem, CatalogRef};

use super::*;

struct Gate {
    open: Mutex<bool>,
    cv: Condvar,
}

impl Gate {
    fn new() -> Arc<Gate> {
        Arc::new(Gate {
            open: Mutex::new(false),
            cv: Condvar::new(),
        })
    }

    fn release(&self) {
        *self.open.lock().unwrap() = true;
        self.cv.notify_all();
    }

    fn wait(&self) {
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.cv.wait(open).unwrap();
        }
    }
}

struct Reply {
    status: u16,
    body: String,
    gate: Option<Arc<Gate>>,
}

impl Reply {
    fn ok(body: impl Into<String>) -> Reply {
        Reply {
            status: 200,
            body: body.into(),
            gate: None,
        }
    }

    fn status(status: u16, body: impl Into<String>) -> Reply {
        Reply {
            status,
            body: body.into(),
            gate: None,
        }
    }

    fn gated(mut self, gate: Arc<Gate>) -> Reply {
        self.gate = Some(gate);
        self
    }
}

struct TestServer {
    base_url: String,
    requests: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl TestServer {
    fn start(responder: Arc<dyn Fn(&str) -> Reply + Send + Sync>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let requests_c = Arc::clone(&requests);
        let stop_c = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !stop_c.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut conn, _)) => {
                        let _ = conn.set_nonblocking(false);
                        let requests = Arc::clone(&requests_c);
                        let responder = Arc::clone(&responder);
                        thread::spawn(move || {
                            let _ = conn.set_read_timeout(Some(Duration::from_secs(5)));
                            let mut buf = Vec::new();
                            let mut chunk = [0u8; 1024];
                            loop {
                                match conn.read(&mut chunk) {
                                    Ok(0) | Err(_) => break,
                                    Ok(n) => {
                                        buf.extend_from_slice(&chunk[..n]);
                                        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                                            break;
                                        }
                                    }
                                }
                            }
                            let request = String::from_utf8_lossy(&buf);
                            let request_line = request.lines().next().unwrap_or("");
                            let target = request_line
                                .split_whitespace()
                                .nth(1)
                                .unwrap_or("")
                                .to_string();
                            requests.lock().unwrap().push(target.clone());
                            let reply = responder(&target);
                            if let Some(gate) = reply.gate {
                                gate.wait();
                            }
                            let reason = match reply.status {
                                200 => "OK",
                                401 => "Unauthorized",
                                404 => "Not Found",
                                429 => "Too Many Requests",
                                _ => "Error",
                            };
                            let response = format!(
                                "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                reply.status,
                                reason,
                                reply.body.len(),
                                reply.body
                            );
                            let _ = conn.write_all(response.as_bytes());
                            let _ = conn.flush();
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            base_url: format!("http://{}", addr),
            requests,
            stop,
            handle: Some(handle),
        }
    }

    fn recorded(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    fn tmdb_search_requests(&self) -> usize {
        self.recorded()
            .iter()
            .filter(|p| p.contains("/3/search/multi"))
            .count()
    }

    fn tmdb_detail_requests(&self) -> usize {
        self.recorded()
            .iter()
            .filter(|p| p.starts_with("/3/movie/") || p.starts_with("/3/tv/"))
            .count()
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn path_of(target: &str) -> &str {
    target.split('?').next().unwrap_or(target)
}

fn metas(entries: &[(&str, &str)]) -> String {
    let list: Vec<String> = entries
        .iter()
        .map(|(id, name)| format!(r#"{{"id":"{id}","type":"movie","name":"{name}"}}"#))
        .collect();
    format!(r#"{{"metas":[{}]}}"#, list.join(","))
}

fn movie_result(id: u64, title: &str, lang: &str, votes: i64, popularity: f64, date: &str) -> serde_json::Value {
    json!({
        "id": id,
        "media_type": "movie",
        "title": title,
        "original_language": lang,
        "vote_count": votes,
        "popularity": popularity,
        "release_date": date,
        "overview": "Una trama"
    })
}

fn tv_result(id: u64, name: &str, date: &str) -> serde_json::Value {
    json!({
        "id": id,
        "media_type": "tv",
        "name": name,
        "original_language": "en",
        "vote_count": 100,
        "popularity": 10.0,
        "first_air_date": date,
        "overview": "Una serie"
    })
}

fn search_body(results: Vec<serde_json::Value>) -> String {
    json!({ "results": results }).to_string()
}

fn movie_details(imdb: &str, lang: &str, italy: bool) -> String {
    let region = if italy { "IT" } else { "US" };
    json!({
        "imdb_id": imdb,
        "external_ids": { "imdb_id": imdb },
        "original_language": lang,
        "release_dates": { "results": [ { "iso_3166_1": region } ] }
    })
    .to_string()
}

fn series_details(imdb: &str) -> String {
    json!({ "external_ids": { "imdb_id": imdb } }).to_string()
}

fn key_state(api: &str, token: &str) -> TmdbKeyState {
    let body = json!({
        "success": true,
        "data": {
            "userData": {
                "tmdbApiKey": api,
                "tmdbAccessToken": token,
            }
        }
    })
    .to_string();
    let state = from_user_answer(body.as_bytes());
    assert!(
        matches!(state, TmdbKeyState::Present(_)),
        "fixture must be Present"
    );
    state
}

fn tmdb_client_for(server: &TestServer, state: &TmdbKeyState) -> Arc<TmdbClient> {
    let TmdbKeyState::Present(key) = state else {
        panic!("fixture must be Present");
    };
    Arc::new(TmdbClient::new(
        TmdbHosts {
            api: server.base_url.clone(),
            images: server.base_url.clone(),
        },
        key.clone(),
    ))
}

fn attach_tmdb(app: &mut StreamFastApp, server: &TestServer) {
    let state = key_state("test-tmdb-key", "test-tmdb-token");
    app.tmdb_client = Some(tmdb_client_for(server, &state));
    app.tmdb_key = state;
}

fn doc_item(id: &str, name: &str) -> CatalogItem {
    CatalogItem {
        id: id.into(),
        media_type: "movie".into(),
        name: name.into(),
        ..Default::default()
    }
}

fn attach_client(app: &mut StreamFastApp, server: &TestServer, catalogs: &[&str]) {
    app.base_url = server.base_url.clone();
    app.uuid = "u1".into();
    app.password = "p1".into();
    app.manifest.as_mut().unwrap().search_catalogs = catalogs
        .iter()
        .map(|id| CatalogRef {
            media_type: "movie".into(),
            id: (*id).into(),
            name: (*id).into(),
        })
        .collect();
    app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
}

fn frame_texts(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    events: Vec<egui::Event>,
) -> Vec<String> {
    let out = run_frame(ctx, size, events, |ctx| app.draw_frame(ctx));
    let (_, texts) = collect_output(&out);
    texts.into_iter().map(|t| t.text).collect()
}

fn focus_search(app: &mut StreamFastApp, ctx: &egui::Context, size: Vec2) {
    click_text(ctx, size, "Cerca film o serie...", |ctx| app.draw_frame(ctx));
}

fn pump_frames_until(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    timeout: Duration,
    mut cond: impl FnMut(&StreamFastApp) -> bool,
) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        app.process_messages(ctx);
        if cond(app) {
            return true;
        }
        let _ = run_frame(ctx, size, vec![], |ctx| app.draw_frame(ctx));
        app.process_messages(ctx);
        if cond(app) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn pump_sheet_until(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    timeout: Duration,
    mut cond: impl FnMut(&StreamFastApp) -> bool,
) -> bool {
    let size = Vec2::new(1240.0, 760.0);
    let deadline = Instant::now() + timeout;
    loop {
        app.process_messages(ctx);
        let _ = run_frame(ctx, size, vec![], |ctx| app.draw_frame(ctx));
        if cond(app) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn tmdb_titles_join_while_the_instance_is_pending_and_keep_local_positions() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let size = Vec2::new(1000.0, 1400.0);
    let gate = Gate::new();
    let gate_c = Arc::clone(&gate);
    let server = TestServer::start(Arc::new(move |target| {
        let path = path_of(target);
        if target.contains("/search=") {
            Reply::ok(metas(&[("i1", "Film Istanza")])).gated(Arc::clone(&gate_c))
        } else if path == "/3/search/multi" {
            Reply::ok(search_body(vec![movie_result(
                500,
                "Film TMDB",
                "en",
                100,
                10.0,
                "2020-01-01",
            )]))
        } else if path == "/3/movie/500" {
            Reply::ok(movie_details("tt0133093", "en", true))
        } else {
            Reply::status(404, "{}")
        }
    }));
    let mut app = make_home_app(vec![], vec![]);
    app.title_index.add(&[doc_item("l1", "Film Locale")]);
    attach_client(&mut app, &server, &["cat"]);
    attach_tmdb(&mut app, &server);
    app.search_query = "film".into();
    app.trigger_search(&ctx, true);
    let tmdb_id = title_id(false, false, "tt0133093").unwrap();
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        a.search_results.iter().any(|it| it.id == tmdb_id)
    }));
    assert!(app.search_loading, "instance must still be pending");
    let ids: Vec<String> = app.search_results.iter().map(|it| it.id.clone()).collect();
    assert_eq!(ids, vec!["l1".to_string(), tmdb_id.clone()]);
    let painted = frame_texts(&mut app, &ctx, size, vec![]);
    assert!(painted.iter().any(|t| t == "Film Locale"), "painted: {painted:?}");
    assert!(painted.iter().any(|t| t == "Film TMDB"), "painted: {painted:?}");
    assert!(
        !painted.iter().any(|t| t == "Ricerca in corso..."),
        "loading text with results: {painted:?}"
    );
    assert!(
        !painted.iter().any(|t| t == "Nessun risultato trovato."),
        "empty text with results: {painted:?}"
    );
    gate.release();
    let _ = pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        !a.search_loading
    });
}

#[test]
fn instance_answer_under_another_id_replaces_the_tmdb_card_in_place() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let server = TestServer::start(Arc::new(|target| {
        let path = path_of(target);
        if target.contains("/search=") {
            Reply::ok(metas(&[]))
        } else if path == "/3/search/multi" {
            Reply::ok(search_body(vec![movie_result(
                500,
                "Matrix",
                "en",
                100,
                10.0,
                "1999-03-31",
            )]))
        } else if path == "/3/movie/500" {
            Reply::ok(movie_details("tt0133093", "en", true))
        } else {
            Reply::status(404, "{}")
        }
    }));
    let mut app = make_home_app(vec![], vec![]);
    app.title_index.add(&[doc_item("l1", "Matrix Locale")]);
    attach_client(&mut app, &server, &["cat"]);
    attach_tmdb(&mut app, &server);
    app.search_query = "matrix".into();
    app.trigger_search(&ctx, true);
    let tmdb_id = title_id(false, false, "tt0133093").unwrap();
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        a.search_results.iter().any(|it| it.id == tmdb_id)
    }));
    let before: Vec<String> = app.search_results.iter().map(|it| it.id.clone()).collect();
    assert_eq!(before, vec!["l1".to_string(), tmdb_id.clone()]);
    let instance = CatalogItem {
        id: "inst-1".into(),
        media_type: "movie".into(),
        name: "Matrix Istanza".into(),
        imdb_id: Some("tt0133093".into()),
        tmdb_id: Some("500".into()),
        ..Default::default()
    };
    app.tx
        .send(WorkerMsg::SearchPart {
            conn: app.generation,
            gen: app.search_gen,
            owner: app.title_owner.clone(),
            items: vec![instance],
        })
        .unwrap();
    app.process_messages(&ctx);
    let after: Vec<String> = app.search_results.iter().map(|it| it.id.clone()).collect();
    assert_eq!(after, vec!["l1".to_string(), "inst-1".to_string()]);
    assert_eq!(app.search_results[1].name, "Matrix Istanza");
    assert!(app.items_by_id.contains_key("inst-1"));
}

#[test]
fn instance_answer_before_tmdb_keeps_a_single_card() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let gate = Gate::new();
    let gate_c = Arc::clone(&gate);
    let server = TestServer::start(Arc::new(move |target| {
        let path = path_of(target);
        if target.contains("/search=") {
            Reply::ok(metas(&[]))
        } else if path == "/3/search/multi" {
            Reply::ok(search_body(vec![movie_result(
                500,
                "Film",
                "en",
                100,
                10.0,
                "2020-01-01",
            )]))
            .gated(Arc::clone(&gate_c))
        } else if path == "/3/movie/500" {
            Reply::ok(movie_details("tt0133093", "en", true))
        } else {
            Reply::status(404, "{}")
        }
    }));
    let mut app = make_home_app(vec![], vec![]);
    attach_client(&mut app, &server, &["cat"]);
    attach_tmdb(&mut app, &server);
    app.search_query = "film".into();
    app.trigger_search(&ctx, true);
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |_| {
        server.tmdb_search_requests() >= 1
    }));
    let instance = CatalogItem {
        id: "inst-1".into(),
        media_type: "movie".into(),
        name: "Film Istanza".into(),
        imdb_id: Some("tt0133093".into()),
        tmdb_id: Some("500".into()),
        ..Default::default()
    };
    app.tx
        .send(WorkerMsg::SearchPart {
            conn: app.generation,
            gen: app.search_gen,
            owner: app.title_owner.clone(),
            items: vec![instance],
        })
        .unwrap();
    app.process_messages(&ctx);
    assert_eq!(app.search_results.len(), 1);
    assert_eq!(app.search_results[0].id, "inst-1");
    gate.release();
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        a.tmdb_index.len() >= 1 && !a.tmdb_searching
    }));
    assert_eq!(app.search_results.len(), 1, "duplicate card added: {:?}", app.search_results);
    assert_eq!(app.search_results[0].id, "inst-1");
}

#[test]
fn new_letter_drops_a_held_tmdb_answer_and_never_asks_details() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let size = Vec2::new(1000.0, 1400.0);
    let gate = Gate::new();
    let gate_c = Arc::clone(&gate);
    let server = TestServer::start(Arc::new(move |target| {
        let path = path_of(target);
        if target.contains("/search=") {
            Reply::ok(metas(&[]))
        } else if path == "/3/search/multi" {
            Reply::ok(search_body(vec![movie_result(
                500,
                "Vecchio Titolo",
                "en",
                100,
                10.0,
                "2020-01-01",
            )]))
            .gated(Arc::clone(&gate_c))
        } else if path == "/3/movie/500" {
            Reply::ok(movie_details("tt0133093", "en", true))
        } else {
            Reply::status(404, "{}")
        }
    }));
    let mut app = make_home_app(vec![], vec![]);
    attach_client(&mut app, &server, &["cat"]);
    attach_tmdb(&mut app, &server);
    focus_search(&mut app, &ctx, size);
    let _ = frame_texts(&mut app, &ctx, size, vec![egui::Event::Text("ab".into())]);
    assert_eq!(app.search_query, "ab");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        thread::sleep(Duration::from_millis(200));
        let _ = frame_texts(&mut app, &ctx, size, vec![]);
        app.process_messages(&ctx);
        if server.tmdb_search_requests() >= 1 {
            break;
        }
        assert!(Instant::now() < deadline, "TMDB search never started");
    }
    let _ = frame_texts(&mut app, &ctx, size, vec![egui::Event::Text("c".into())]);
    assert_eq!(app.search_query, "abc");
    gate.release();
    let deadline = Instant::now() + Duration::from_millis(400);
    while Instant::now() < deadline {
        app.process_messages(&ctx);
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        app.search_results.iter().all(|it| it.name != "Vecchio Titolo"),
        "old title entered the page: {:?}",
        app.search_results
    );
    assert_eq!(server.tmdb_detail_requests(), 0, "details asked for the old text");
}

#[test]
fn repeated_text_keeps_known_tmdb_titles_without_new_requests() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let size = Vec2::new(1000.0, 1400.0);
    let server = TestServer::start(Arc::new(|target| {
        let path = path_of(target);
        if target.contains("/search=") {
            Reply::ok(metas(&[]))
        } else if path == "/3/search/multi" {
            Reply::ok(search_body(vec![movie_result(
                500,
                "Matrix",
                "en",
                100,
                10.0,
                "1999-03-31",
            )]))
        } else if path == "/3/movie/500" {
            Reply::ok(movie_details("tt0133093", "en", true))
        } else {
            Reply::status(404, "{}")
        }
    }));
    let mut app = make_home_app(vec![], vec![]);
    attach_client(&mut app, &server, &["cat"]);
    attach_tmdb(&mut app, &server);
    focus_search(&mut app, &ctx, size);
    let _ = frame_texts(&mut app, &ctx, size, vec![egui::Event::Text("ma".into())]);
    assert_eq!(app.search_query, "ma");
    assert!(pump_frames_until(
        &mut app,
        &ctx,
        size,
        Duration::from_secs(10),
        |a| a.search_results.iter().any(|it| it.name == "Matrix")
            && !a.search_loading
            && !a.tmdb_searching
    ));
    assert_eq!(server.tmdb_search_requests(), 1);
    let _ = frame_texts(&mut app, &ctx, size, vec![egui::Event::Text("x".into())]);
    let painted = frame_texts(
        &mut app,
        &ctx,
        size,
        vec![key_event(egui::Key::Backspace)],
    );
    assert_eq!(app.search_query, "ma");
    assert!(
        painted.iter().any(|t| t == "Matrix"),
        "known TMDB title not painted in the same frame: {painted:?}"
    );
    assert_eq!(server.tmdb_search_requests(), 1);
    thread::sleep(Duration::from_millis(220));
    let _ = frame_texts(&mut app, &ctx, size, vec![]);
    assert_eq!(
        server.tmdb_search_requests(),
        1,
        "repeated text asked TMDB again"
    );
    let painted = frame_texts(&mut app, &ctx, size, vec![egui::Event::Text("t".into())]);
    assert_eq!(app.search_query, "mat");
    assert!(
        painted.iter().any(|t| t == "Matrix"),
        "known TMDB title not painted on the next letter: {painted:?}"
    );
    assert_eq!(server.tmdb_search_requests(), 1);
}

#[test]
fn without_a_key_only_instance_results_and_no_tmdb_request() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let server = TestServer::start(Arc::new(|target| {
        if target.contains("/search=") {
            Reply::ok(metas(&[("r1", "Remoto Uno")]))
        } else {
            Reply::status(404, "{}")
        }
    }));
    let mut app = make_home_app(vec![], vec![]);
    attach_client(&mut app, &server, &["cat"]);
    app.search_query = "remoto".into();
    app.trigger_search(&ctx, true);
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        !a.search_loading && !a.tmdb_searching
    }));
    assert_eq!(server.tmdb_search_requests(), 0);
    assert!(server.recorded().iter().all(|p| p.contains("/search=")));
    let ids: Vec<String> = app.search_results.iter().map(|it| it.id.clone()).collect();
    assert_eq!(ids, vec!["r1".to_string()]);
    assert!(app.tmdb_index.is_empty());
}

#[test]
fn jellyfin_needs_a_packed_id_known_and_then_opens_tmdb_cards() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let tmdb = TestServer::start(Arc::new(|target| {
        let path = path_of(target);
        if path == "/3/search/multi" {
            Reply::ok(search_body(vec![
                movie_result(500, "Film Packed", "en", 100, 10.0, "2020-01-01"),
                tv_result(600, "Serie Packed", "2020-01-01"),
            ]))
        } else if path == "/3/movie/500" {
            Reply::ok(movie_details("tt0133093", "en", true))
        } else if path == "/3/tv/600" {
            Reply::ok(series_details("tt0944947"))
        } else {
            Reply::status(404, "{}")
        }
    }));
    let jf = MockJellyfinServer::start().expect("mock jellyfin");
    let mut app = make_home_app(vec![], vec![]);
    let cfg = jf.default_config();
    app.base_url = cfg.base_url.clone();
    app.uuid = cfg.uuid.clone();
    app.password = cfg.password.clone();
    app.active_profile_id = cfg.active_profile_id.clone();
    app.client = Some(Arc::new(AioStreamsClient::new(cfg)));
    attach_tmdb(&mut app, &tmdb);
    app.search_query = "packed".into();
    app.trigger_search(&ctx, true);
    assert_eq!(tmdb.tmdb_search_requests(), 0, "no packed id known yet");
    assert!(!app.tmdb_searching);
    let known_packed = title_id(true, false, "tt0000001").unwrap();
    app.title_index.add(&[CatalogItem {
        id: known_packed,
        media_type: "movie".into(),
        name: "Titolo Noto".into(),
        ..Default::default()
    }]);
    app.trigger_search(&ctx, true);
    let movie_id = title_id(true, false, "tt0133093").unwrap();
    let series_id = title_id(true, true, "tt0944947").unwrap();
    let size = Vec2::new(1000.0, 1400.0);
    assert!(
        pump_frames_until(&mut app, &ctx, size, Duration::from_secs(10), |a| {
            a.search_results.iter().any(|it| it.id == movie_id)
                && a.search_results.iter().any(|it| it.id == series_id)
        }),
        "TMDB titles did not arrive: {:?}",
        app.search_results
    );
    assert!(tmdb.tmdb_search_requests() >= 1);
    app.open_detail(movie_id.clone(), &ctx);
    let playback = format!("/Items/{movie_id}/PlaybackInfo");
    assert!(
        pump_sheet_until(&mut app, &ctx, Duration::from_secs(10), |_| {
            jf.requests().iter().any(|r| r.target.contains(&playback))
        }),
        "movie sheet did not ask PlaybackInfo: {:?}",
        jf.requests().iter().map(|r| r.target.clone()).collect::<Vec<_>>()
    );
    app.open_detail(series_id.clone(), &ctx);
    let seasons = format!("/Shows/{series_id}/Seasons");
    assert!(
        pump_sheet_until(&mut app, &ctx, Duration::from_secs(10), |_| {
            jf.requests().iter().any(|r| r.target.contains(&seasons))
        }),
        "series sheet did not ask Seasons: {:?}",
        jf.requests().iter().map(|r| r.target.clone()).collect::<Vec<_>>()
    );
}

fn filter_server() -> TestServer {
    TestServer::start(Arc::new(|target| {
        let path = path_of(target);
        if target.contains("/search=") {
            Reply::ok(metas(&[]))
        } else if path == "/3/search/multi" {
            Reply::ok(search_body(vec![
                movie_result(501, "Hindi Film", "hi", 100, 10.0, "2020-01-01"),
                movie_result(502, "Poco Noto", "en", 0, 0.0, "2020-01-01"),
                movie_result(503, "Non Uscito", "en", 100, 10.0, "2099-01-01"),
                movie_result(504, "Mai In Italia", "en", 100, 10.0, "2020-01-01"),
            ]))
        } else if path == "/3/movie/501" {
            Reply::ok(movie_details("tt0000001", "hi", true))
        } else if path == "/3/movie/502" {
            Reply::ok(movie_details("tt0000002", "en", true))
        } else if path == "/3/movie/503" {
            Reply::ok(movie_details("tt0000003", "en", true))
        } else if path == "/3/movie/504" {
            Reply::ok(movie_details("tt0000004", "en", false))
        } else {
            Reply::status(404, "{}")
        }
    }))
}

#[test]
fn filter_checkboxes_work_on_an_open_search_and_survive_save_and_load() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let server = filter_server();
    let mut app = make_home_app(vec![], vec![]);
    attach_client(&mut app, &server, &["cat"]);
    attach_tmdb(&mut app, &server);
    app.search_query = "film".into();
    app.trigger_search(&ctx, true);
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        !a.search_loading && !a.tmdb_searching
    }));
    assert!(app.search_results.is_empty());
    app.show_settings_modal = true;
    app.settings_tab = 4;
    let size = Vec2::new(1200.0, 1400.0);
    let cases = [
        ("Nascondi film e serie in lingue indiane", "tt0000001", "Hindi Film"),
        ("Nascondi i titoli poco conosciuti", "tt0000002", "Poco Noto"),
        ("Nascondi i titoli non ancora usciti", "tt0000003", "Non Uscito"),
        ("Nascondi i film mai usciti in Italia", "tt0000004", "Mai In Italia"),
    ];
    for (label, id, name) in cases {
        click_text(&ctx, size, label, |ctx| app.render_settings_modal(ctx));
        assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.search_results.iter().any(|it| it.id == id)
                && !a.search_loading
                && !a.tmdb_searching
        }), "{label}: title {id} did not appear with the filter off");
        let painted = frame_texts(&mut app, &ctx, Vec2::new(1000.0, 1400.0), vec![]);
        assert!(painted.iter().any(|t| t == name), "title {name} not painted: {painted:?}");
        click_text(&ctx, size, label, |ctx| app.render_settings_modal(ctx));
        assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
            a.search_results.iter().all(|it| it.id != id)
                && !a.search_loading
                && !a.tmdb_searching
        }), "{label}: title {id} stayed with the filter on");
    }
    // Leave one filter off to check the saved config.
    click_text(
        &ctx,
        size,
        "Nascondi film e serie in lingue indiane",
        |ctx| app.render_settings_modal(ctx),
    );
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        a.search_results.iter().any(|it| it.id == "tt0000001")
            && !a.search_loading
            && !a.tmdb_searching
    }));
    assert!(app.tmdb_filters.excluded_languages.is_empty());
    assert_eq!(app.tmdb_filters.min_votes, 20);
    assert_eq!(app.tmdb_filters.min_popularity, 3);
    let dir = temp_dir("tmdb_filters");
    let path = dir.join("config.json");
    crate::config::save_config_at(&path, &app.current_config()).expect("save config");
    let loaded = crate::config::load_config_at(&path).expect("load config");
    assert_eq!(loaded.tmdb_filters, app.tmdb_filters);
    assert!(loaded.tmdb_filters.excluded_languages.is_empty());
    assert_eq!(loaded.tmdb_filters.min_votes, 20);
    assert_eq!(loaded.tmdb_filters.min_popularity, 3);
    assert!(loaded.tmdb_filters.unreleased);
    assert!(loaded.tmdb_filters.never_in_italy);
    let _ = std::fs::remove_dir_all(&dir);
}

fn temp_dir(name: &str) -> PathBuf {
    use std::sync::atomic::AtomicU64;
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!(
        "sf_tmdb_titles_{name}_{}_{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn loading_text_while_instance_is_empty_and_tmdb_runs_then_empty_text() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let size = Vec2::new(1000.0, 1400.0);
    let gate = Gate::new();
    let gate_c = Arc::clone(&gate);
    let server = TestServer::start(Arc::new(move |target| {
        let path = path_of(target);
        if target.contains("/search=") {
            Reply::ok(metas(&[]))
        } else if path == "/3/search/multi" {
            Reply::ok(search_body(vec![])).gated(Arc::clone(&gate_c))
        } else {
            Reply::status(404, "{}")
        }
    }));
    let mut app = make_home_app(vec![], vec![]);
    attach_client(&mut app, &server, &["cat"]);
    attach_tmdb(&mut app, &server);
    app.search_query = "zz".into();
    app.trigger_search(&ctx, true);
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        !a.search_loading && a.tmdb_searching && server.tmdb_search_requests() >= 1
    }));
    let painted = frame_texts(&mut app, &ctx, size, vec![]);
    assert!(
        painted.iter().any(|t| t == "Ricerca in corso..."),
        "loading text missing: {painted:?}"
    );
    assert!(
        !painted.iter().any(|t| t == "Nessun risultato trovato."),
        "empty text flashed: {painted:?}"
    );
    gate.release();
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        !a.tmdb_searching
    }));
    let painted = frame_texts(&mut app, &ctx, size, vec![]);
    assert!(
        painted.iter().any(|t| t == "Nessun risultato trovato."),
        "empty text missing: {painted:?}"
    );
    assert!(!painted.iter().any(|t| t == "Ricerca in corso..."));
}

#[test]
fn tmdb_429_pauses_and_401_rejects_without_an_error_on_screen() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let size = Vec2::new(1000.0, 1400.0);
    let limited = TestServer::start(Arc::new(|target| {
        if target.contains("/search=") {
            Reply::ok(metas(&[]))
        } else if target.contains("/3/search/multi") {
            Reply::status(429, json!({"status_message": "Troppe richieste"}).to_string())
        } else {
            Reply::status(404, "{}")
        }
    }));
    let mut app = make_home_app(vec![], vec![]);
    attach_client(&mut app, &limited, &["cat"]);
    attach_tmdb(&mut app, &limited);
    app.search_query = "qq".into();
    app.trigger_search(&ctx, true);
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        !a.tmdb_searching && limited.tmdb_search_requests() >= 1
    }));
    assert!(app.tmdb_searches.paused_for(Instant::now()).is_some());
    assert!(app.search_error.is_none());
    let painted = frame_texts(&mut app, &ctx, size, vec![]);
    assert!(
        painted.iter().all(|t| !t.to_lowercase().contains("errore")),
        "error painted on 429: {painted:?}"
    );
    assert!(painted.iter().any(|t| t == "Nessun risultato trovato."));
    let before = limited.tmdb_search_requests();
    app.search_query = "altra".into();
    app.trigger_search(&ctx, true);
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        !a.search_loading && !a.tmdb_searching
    }));
    assert_eq!(
        limited.tmdb_search_requests(),
        before,
        "a paused TMDB was asked again"
    );

    let rejected = TestServer::start(Arc::new(|target| {
        if target.contains("/search=") {
            Reply::ok(metas(&[]))
        } else if target.contains("/3/search/multi") {
            Reply::status(401, json!({"status_message": "Chiave rifiutata"}).to_string())
        } else {
            Reply::status(404, "{}")
        }
    }));
    let mut app = make_home_app(vec![], vec![]);
    attach_client(&mut app, &rejected, &["cat"]);
    attach_tmdb(&mut app, &rejected);
    app.search_query = "qq".into();
    app.trigger_search(&ctx, true);
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        !a.tmdb_searching && a.tmdb_key == TmdbKeyState::Rejected
    }));
    assert!(app.tmdb_client.is_none());
    assert!(app.search_error.is_none());
    let painted = frame_texts(&mut app, &ctx, size, vec![]);
    assert!(
        painted.iter().all(|t| !t.to_lowercase().contains("errore")),
        "error painted on 401: {painted:?}"
    );
    assert!(!painted.iter().any(|t| t.contains("Chiave rifiutata")));
}

fn files_under(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        for entry in std::fs::read_dir(&current).expect("read temp dir") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                stack.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files
}

#[test]
fn tmdb_search_secrets_stay_out_of_files_and_painted_texts() {
    const KEY: &str = "invented-secret-tmdb-key-42";
    const TOKEN: &str = "invented-secret-tmdb-token-77";
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let size = Vec2::new(1000.0, 1400.0);
    let server = TestServer::start(Arc::new(|target| {
        let path = path_of(target);
        if target.contains("/search=") {
            Reply::ok(metas(&[]))
        } else if path == "/3/search/multi" {
            Reply::ok(search_body(vec![movie_result(
                500,
                "Titolo Solo TMDB",
                "en",
                100,
                10.0,
                "2020-01-01",
            )]))
        } else if path == "/3/movie/500" {
            Reply::ok(movie_details("tt0133093", "en", true))
        } else {
            Reply::status(404, "{}")
        }
    }));
    let dir = temp_dir("secrets");
    let mut app = make_home_app(
        vec![("cat", "Film")],
        vec![("cat", vec![doc_item("l1", "Segreto Locale")])],
    );
    app.catalogs_dir = Some(dir.clone());
    app.title_index.add(&[doc_item("l1", "Segreto Locale")]);
    attach_client(&mut app, &server, &["cat"]);
    let state = key_state(KEY, TOKEN);
    app.tmdb_client = Some(tmdb_client_for(&server, &state));
    app.tmdb_key = state;
    app.search_query = "segreto".into();
    app.trigger_search(&ctx, true);
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        a.search_results.iter().any(|it| it.name == "Titolo Solo TMDB")
            && !a.search_loading
            && !a.tmdb_searching
    }));
    let painted = frame_texts(&mut app, &ctx, size, vec![]);
    assert!(painted.iter().any(|t| t == "Titolo Solo TMDB"), "painted: {painted:?}");
    for text in &painted {
        assert!(!text.contains(KEY), "painted text leaks the API key: {text:?}");
        assert!(!text.contains(TOKEN), "painted text leaks the token: {text:?}");
    }
    app.active_profile_id = Some("p1".into());
    let owner = owner_key(&app.base_url, &app.uuid, "p1");
    let snapshot = app.title_index.snapshot();
    snapshot.save_in(&dir, &owner);
    crate::config::save_config_at(&dir.join("config.json"), &app.current_config())
        .expect("save temp config");
    crate::saved_home::save_catalogs_in(
        &dir,
        "p1",
        app.manifest.as_ref().unwrap(),
        &app.catalog_rows,
        &[],
    );
    let titles_path = dir
        .join("titles")
        .join(format!("{}.json", crate::cache::hash_key(&owner)));
    assert!(titles_path.exists(), "title index was not saved");
    let files = files_under(&dir);
    assert!(files.len() >= 3, "expected config, titles and catalogs: {:?}", files);
    let mut saw_config = false;
    let mut saw_catalogs = false;
    for path in &files {
        let bytes = std::fs::read(path).expect("read file");
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains(KEY), "{} leaks the API key", path.display());
        assert!(!text.contains(TOKEN), "{} leaks the token", path.display());
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name == "config.json" {
            saw_config = true;
        }
        if name.starts_with("cat-") && name.ends_with(".json") {
            saw_catalogs = true;
        }
        if *path == titles_path {
            assert!(
                !text.contains("Titolo Solo TMDB"),
                "TMDB-only title was saved into the titles file"
            );
        }
    }
    assert!(saw_config);
    assert!(saw_catalogs);
    let titles_text = std::fs::read_to_string(&titles_path).unwrap();
    assert!(!titles_text.contains("Titolo Solo TMDB"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn profile_change_empties_the_tmdb_titles() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let server = TestServer::start(Arc::new(|target| {
        let path = path_of(target);
        if target.contains("/search=") {
            Reply::ok(metas(&[]))
        } else if path == "/3/search/multi" {
            Reply::ok(search_body(vec![movie_result(
                500,
                "Film Profilo",
                "en",
                100,
                10.0,
                "2020-01-01",
            )]))
        } else if path == "/3/movie/500" {
            Reply::ok(movie_details("tt0133093", "en", true))
        } else {
            Reply::status(404, "{}")
        }
    }));
    let mut app = make_home_app(vec![], vec![]);
    attach_client(&mut app, &server, &["cat"]);
    attach_tmdb(&mut app, &server);
    app.active_profile_id = Some("p1".into());
    app.open_title_index();
    assert!(app.title_owner.is_some());
    app.search_query = "film".into();
    app.trigger_search(&ctx, true);
    let tmdb_id = title_id(false, false, "tt0133093").unwrap();
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        a.search_results.iter().any(|it| it.id == tmdb_id)
    }));
    assert!(!app.tmdb_index.is_empty());
    let p2 = Profile {
        id: "p2".into(),
        name: "Secondo".into(),
        uuid: "u1".into(),
        password: None,
        avatar_url: None,
        avatar_rgba: None,
    };
    app.reload_for_profile(p2, &ctx);
    assert!(app.tmdb_index.is_empty(), "TMDB titles survived the profile change");
    assert!(app.search_results.is_empty());
    app.show_local_results("film");
    assert!(app.search_results.iter().all(|it| it.id != tmdb_id));
}

#[test]
#[ignore = "speed: run by hand, see HOW_WE_WORK.md"]
fn speed_tmdb_titles() {
    let server = TestServer::start(Arc::new(|target| {
        let path = path_of(target);
        if target.contains("/search=") {
            thread::sleep(Duration::from_millis(1500));
            let items: Vec<(String, String)> = (1..=12)
                .map(|i| (format!("tt{:07}", i), format!("Titolo {i}")))
                .collect();
            let refs: Vec<(&str, &str)> = items
                .iter()
                .map(|(id, name)| (id.as_str(), name.as_str()))
                .collect();
            Reply::ok(metas(&refs))
        } else if path == "/3/search/multi" {
            thread::sleep(Duration::from_millis(120));
            let results: Vec<serde_json::Value> = (1..=12)
                .map(|i| {
                    movie_result(
                        7000 + i as u64,
                        &format!("Titolo {i}"),
                        "en",
                        100,
                        10.0,
                        "2020-01-01",
                    )
                })
                .collect();
            Reply::ok(search_body(results))
        } else if let Some(id) = path.strip_prefix("/3/movie/") {
            thread::sleep(Duration::from_millis(120));
            let n: u64 = id.parse().unwrap_or(7001) - 7000;
            Reply::ok(movie_details(&format!("tt{n:07}"), "en", true))
        } else {
            Reply::status(404, "{}")
        }
    }));
    let measure = |with_key: bool| -> (u128, u128) {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let mut app = make_home_app(vec![], vec![]);
        attach_client(&mut app, &server, &["cat"]);
        if with_key {
            attach_tmdb(&mut app, &server);
        }
        app.search_query = "speed".into();
        let started = Instant::now();
        app.trigger_search(&ctx, true);
        let mut first = None;
        let last;
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            app.process_messages(&ctx);
            let count = app.search_results.len();
            if first.is_none() && count >= 1 {
                first = Some(started.elapsed().as_millis());
            }
            if count >= 12 {
                last = started.elapsed().as_millis();
                break;
            }
            assert!(Instant::now() < deadline, "speed run timed out");
            thread::sleep(Duration::from_millis(1));
        }
        (first.unwrap(), last)
    };
    for run in 1..=3 {
        let (first, last) = measure(false);
        println!("prima {run}: {first} ms {last} ms");
    }
    for run in 1..=3 {
        let (first, last) = measure(true);
        println!("dopo {run}: {first} ms {last} ms");
    }
}

#[test]
fn tmdb_answers_asked_with_other_filters_do_not_enter_the_page_or_the_memory() {
    let ctx = egui::Context::default();
    let mut app = make_home_app(vec![], vec![]);
    app.search_submitted = "alfa".into();
    let old = app.tmdb_filters.clone();
    let send = |app: &StreamFastApp, filters: crate::types::TmdbFilters| {
        app.tx
            .send(WorkerMsg::TmdbTitle {
                conn: app.generation,
                gen: app.search_gen,
                owner: app.title_owner.clone(),
                read: app.tmdb_read,
                filters,
                item: CatalogItem {
                    id: "tt0000001".into(),
                    media_type: "movie".into(),
                    name: "Alfa".into(),
                    ..Default::default()
                },
            })
            .unwrap();
    };
    app.tmdb_filters.unreleased = !old.unreleased;
    send(&app, old);
    app.process_messages(&ctx);
    assert!(app.search_results.is_empty());
    assert!(app.tmdb_index.is_empty());
    let current = app.tmdb_filters.clone();
    send(&app, current);
    app.process_messages(&ctx);
    assert_eq!(app.search_results.len(), 1);
    assert_eq!(app.tmdb_index.len(), 1);
}
