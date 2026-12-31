use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Vec2};

use crate::aiostreams::AioStreamsClient;
use crate::saved_home;
use crate::saved_series::{self, Reached, SavedSeries};
use crate::types::{EpisodeOf, LastVersion, PlaybackState, PlayerStatus};

use super::*;

static SEQ: AtomicUsize = AtomicUsize::new(0);

fn temp_prep_dir(tag: &str) -> PathBuf {
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "streamfast_t14c2_{tag}_{}_{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Local server: Stremio streams, a 307 playback path, and series meta.
pub(super) struct PrepServer {
    pub(super) base_url: String,
    requests: Arc<Mutex<Vec<String>>>,
    release_streams: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

const META_VIDEOS: &str = r#"{"meta":{"videos":[
{"id":"e11","season":1,"episode":1,"title":"Episodio 1"},
{"id":"e12","season":1,"episode":2,"title":"Episodio 2"},
{"id":"e21","season":2,"episode":1,"title":"Stagione 2 Uno"},
{"id":"e22","season":2,"episode":2,"title":"Stagione 2 Due"}
]}}"#;

impl PrepServer {
    pub(super) fn start(ready: bool, redirect_base: &str) -> Self {
        Self::start_with(ready, redirect_base, false)
    }

    pub(super) fn start_external(ready: bool, redirect_base: &str) -> Self {
        Self::start_with(ready, redirect_base, true)
    }

    fn start_with(ready: bool, redirect_base: &str, external: bool) -> Self {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://{}", addr);
        let requests = Arc::new(Mutex::new(Vec::new()));
        let release_streams = Arc::new(AtomicBool::new(true));
        let stop = Arc::new(AtomicBool::new(false));
        let base_c = base_url.clone();
        let redirect = redirect_base.to_string();
        let req_c = Arc::clone(&requests);
        let rel_c = Arc::clone(&release_streams);
        let stop_c = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !stop_c.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut conn, _)) => {
                        let _ = conn.set_nonblocking(false);
                        let base = base_c.clone();
                        let redirect = redirect.clone();
                        let req = Arc::clone(&req_c);
                        let rel = Arc::clone(&rel_c);
                        thread::spawn(move || {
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
                            let path = request_line
                                .split_whitespace()
                                .nth(1)
                                .unwrap_or("")
                                .to_string();
                            req.lock().unwrap().push(path.clone());
                            if path.contains("/stream/") && !rel.load(Ordering::Relaxed) {
                                let deadline = Instant::now() + Duration::from_secs(10);
                                while !rel.load(Ordering::Relaxed) && Instant::now() < deadline {
                                    thread::sleep(Duration::from_millis(5));
                                }
                            }
                            let (status, extra, body) = if let Some((_, rest)) =
                                path.split_once("/stream/")
                            {
                                let rest = rest.strip_suffix(".json").unwrap_or(rest);
                                let (_media_type, item_id) =
                                    rest.split_once('/').unwrap_or(("movie", rest));
                                let url = if external {
                                    format!("{}/external/video/{}.mkv", base, item_id)
                                } else {
                                    format!(
                                        "{}/api/v1/debrid/playback/a/b/c/d/{}.mkv",
                                        base, item_id
                                    )
                                };
                                let name = if ready {
                                    format!("⚡ Prep {item_id}")
                                } else {
                                    format!("Prep {item_id}")
                                };
                                let body = format!(
                                    "{{\"streams\":[{{\"name\":\"{}\",\"title\":\"Versione {}\",\"url\":\"{}\"}}]}}",
                                    name, item_id, url
                                );
                                ("200 OK", String::new(), body)
                            } else if path.contains("/api/v1/debrid/playback/") {
                                (
                                    "307 Temporary Redirect",
                                    format!("Location: {}/video.mkv\r\n", redirect),
                                    String::new(),
                                )
                            } else if path.contains("/external/") {
                                (
                                    "307 Temporary Redirect",
                                    format!("Location: {}/video.mkv\r\n", redirect),
                                    String::new(),
                                )
                            } else if path.contains("/meta/series/") {
                                ("200 OK", String::new(), META_VIDEOS.to_string())
                            } else {
                                ("404 Not Found", String::new(), String::new())
                            };
                            let response = format!(
                                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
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
            base_url,
            requests,
            release_streams,
            stop,
            handle: Some(handle),
        }
    }

    fn hold_streams(&self) {
        self.release_streams.store(false, Ordering::Relaxed);
    }

    fn release_streams(&self) {
        self.release_streams.store(true, Ordering::Relaxed);
    }

    pub(super) fn paths(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    pub(super) fn stream_paths(&self) -> Vec<String> {
        self.paths()
            .into_iter()
            .filter(|p| p.contains("/stream/"))
            .collect()
    }

    pub(super) fn playback_paths(&self) -> Vec<String> {
        self.paths()
            .into_iter()
            .filter(|p| p.contains("/api/v1/debrid/playback/"))
            .collect()
    }

    fn external_paths(&self) -> Vec<String> {
        self.paths()
            .into_iter()
            .filter(|p| p.contains("/external/"))
            .collect()
    }
}

impl Drop for PrepServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// Second listener behind the playback redirect: counts connections, never should get one.
struct CountServer {
    base_url: String,
    connections: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl CountServer {
    fn start() -> Self {
        use std::io::Read;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let connections = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let conn_c = Arc::clone(&connections);
        let stop_c = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !stop_c.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut conn, _)) => {
                        conn_c.fetch_add(1, Ordering::Relaxed);
                        let _ = conn.set_nonblocking(false);
                        let _ = conn.set_read_timeout(Some(Duration::from_millis(200)));
                        let mut buf = [0u8; 256];
                        let _ = conn.read(&mut buf);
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
            connections,
            stop,
            handle: Some(handle),
        }
    }

    fn count(&self) -> usize {
        self.connections.load(Ordering::Relaxed)
    }
}

impl Drop for CountServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn prep_app(server: &PrepServer, auto_play: bool) -> StreamFastApp {
    let log = MockLog::default();
    let status = Arc::new(Mutex::new(PlayerStatus::default()));
    let nf = Arc::new(Mutex::new(None));
    let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
    app.base_url = server.base_url.clone();
    app.uuid = "u1".into();
    app.password = "p1".into();
    app.active_profile_id = Some("p1".into());
    app.auto_play_first_stream = auto_play;
    app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
    app
}

fn near_end() -> PlayerStatus {
    let mut status = PlayerStatus::default();
    status.state = PlaybackState::Playing;
    status.duration_secs = 1000.0;
    status.position_secs = 950.0;
    status
}

pub(super) fn pump_until(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    status: &PlayerStatus,
    timeout: Duration,
    mut cond: impl FnMut(&StreamFastApp) -> bool,
) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        app.step_prepare(status, ctx);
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

pub(super) fn pump_for(app: &mut StreamFastApp, ctx: &egui::Context, status: &PlayerStatus, span: Duration) {
    let deadline = Instant::now() + span;
    loop {
        app.step_prepare(status, ctx);
        app.process_messages(ctx);
        if Instant::now() >= deadline {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_film_sheet_asks_list_at_once_prepares_one_and_keeps_the_original_url() {
    let count = CountServer::start();
    let server = PrepServer::start(true, &count.base_url);
    let ctx = egui::Context::default();
    let mut app = prep_app(&server, true);
    app.items_by_id
        .insert("m1".into(), make_resume_card_item("m1", "movie", "Film Uno"));
    app.open_detail("m1".into(), &ctx);
    let status = PlayerStatus::default();
    let ready = pump_until(&mut app, &ctx, &status, Duration::from_secs(5), |_| {
        !server.playback_paths().is_empty()
    });
    assert!(ready, "playback not prepared: {:?}", server.paths());
    pump_for(&mut app, &ctx, &status, Duration::from_millis(150));
    let streams = server.stream_paths();
    assert_eq!(streams.len(), 1, "lists asked: {:?}", streams);
    assert!(streams[0].contains("/stream/movie/m1.json"));
    assert_eq!(server.playback_paths().len(), 1);
    assert!(server.playback_paths()[0].contains("/api/v1/debrid/playback/a/b/c/d/m1.mkv"));
    assert_eq!(server.paths().len(), 2, "extra requests: {:?}", server.paths());
    assert_eq!(count.count(), 0, "redirect target must not be contacted");

    let original = format!("{}/api/v1/debrid/playback/a/b/c/d/m1.mkv", server.base_url);
    click_text(&ctx, Vec2::new(1000.0, 900.0), "Riproduci", |ctx| {
        app.render_detail_modal(ctx)
    });
    assert_eq!(app.view, View::Player);
    assert_eq!(app.active_stream_url.as_deref(), Some(original.as_str()));
    assert_eq!(server.playback_paths().len(), 1);
    assert_eq!(count.count(), 0);
}

#[test]
fn b_series_sheet_asks_versions_for_the_reached_episode_only() {
    let count = CountServer::start();
    let server = PrepServer::start(true, &count.base_url);
    let ctx = egui::Context::default();
    let mut app = prep_app(&server, false);
    app.items_by_id
        .insert("s1".into(), make_resume_card_item("s1", "series", "Serie Uno"));
    app.seasons_cache
        .insert("s1".into(), vec![test_season("sea1", 1)]);
    app.episodes_cache.insert(
        "s1:sea1".into(),
        vec![
            test_episode("e1", 1, 1, "Primo"),
            test_episode("e2", 1, 2, "Secondo"),
        ],
    );
    app.reached.insert(
        "s1".into(),
        Reached {
            season: 1,
            number: 2,
            episode_id: "e2".into(),
            finished: false,
            at: 100,
        },
    );
    app.reached_now.insert("s1".into());
    app.series_fresh.insert("s1".into());
    app.open_detail("s1".into(), &ctx);
    assert_eq!(app.reached_episode_id.as_deref(), Some("e2"));
    let status = PlayerStatus::default();
    let asked = pump_until(&mut app, &ctx, &status, Duration::from_secs(3), |_| {
        !server.stream_paths().is_empty()
    });
    assert!(asked, "no list requested");
    pump_for(&mut app, &ctx, &status, Duration::from_millis(150));
    let streams = server.stream_paths();
    assert_eq!(streams.len(), 1, "lists asked: {:?}", streams);
    assert!(
        streams[0].contains("/stream/series/e2.json"),
        "asked {:?}",
        streams
    );
    let all = server.paths();
    assert!(!all.iter().any(|p| p.contains("/stream/series/s1.json")));
    assert!(!all.iter().any(|p| p.contains("/stream/series/e1.json")));
    assert_eq!(count.count(), 0);
}

#[test]
fn c_ten_sheets_in_a_moment_ask_few_lists_and_prepare_none_left() {
    let count = CountServer::start();
    let server = PrepServer::start(true, &count.base_url);
    let ctx = egui::Context::default();
    let mut app = prep_app(&server, false);
    for i in 0..10 {
        let id = format!("m{i}");
        app.items_by_id
            .insert(id.clone(), make_resume_card_item(&id, "movie", &format!("Film {i}")));
    }
    let status = PlayerStatus::default();
    for i in 0..10 {
        app.open_detail(format!("m{i}"), &ctx);
        for _ in 0..3 {
            app.step_prepare(&status, &ctx);
            app.process_messages(&ctx);
        }
        thread::sleep(Duration::from_millis(20));
    }
    let listed = server.stream_paths().len();
    assert!(listed <= 4, "lists asked: {:?}", server.stream_paths());

    // Back to the first sheet: its cached list can prepare it, nothing else is prepared.
    app.open_detail("m0".into(), &ctx);
    let prepared = pump_until(&mut app, &ctx, &status, Duration::from_secs(4), |_| {
        !server.playback_paths().is_empty()
    });
    assert!(prepared, "m0 not prepared: {:?}", server.paths());
    pump_for(&mut app, &ctx, &status, Duration::from_millis(150));
    let streams = server.stream_paths();
    assert!(streams.len() >= 1 && streams.len() <= 4, "lists asked: {:?}", streams);
    let played = server.playback_paths();
    assert_eq!(played.len(), 1, "playbacks: {:?}", played);
    assert!(played[0].contains("/m0.mkv"), "prepared a left sheet: {:?}", played);
    assert_eq!(count.count(), 0);
}

#[test]
fn d_setting_off_starts_no_request_at_all() {
    let count = CountServer::start();
    let server = PrepServer::start(true, &count.base_url);
    let ctx = egui::Context::default();
    let mut app = prep_app(&server, false);
    app.prepare_ahead = false;
    app.items_by_id
        .insert("m1".into(), make_resume_card_item("m1", "movie", "Film"));
    app.open_detail("m1".into(), &ctx);
    let idle = PlayerStatus::default();
    pump_for(&mut app, &ctx, &idle, Duration::from_millis(300));

    app.view = View::Browse;
    app.show_detail_modal = true;
    app.selected_item_id = Some("s1".into());
    app.items_by_id
        .insert("s1".into(), make_resume_card_item("s1", "series", "Serie"));
    app.reached_episode_id = Some("e2".into());
    pump_for(&mut app, &ctx, &idle, Duration::from_millis(300));

    app.view = View::Player;
    app.active_playback_item_id = Some("e11".into());
    let mut ep = make_resume_card_item("e11", "episode", "Episodio");
    ep.episode_of = Some(EpisodeOf {
        series_id: "s1".into(),
        season: Some(1),
        number: Some(1),
    });
    app.items_by_id.insert("e11".into(), ep);
    app.seasons_cache
        .insert("s1".into(), vec![test_season("sea1", 1)]);
    app.episodes_cache.insert(
        "s1:sea1".into(),
        vec![
            test_episode("e11", 1, 1, "Uno"),
            test_episode("e12", 1, 2, "Due"),
        ],
    );
    let near = near_end();
    pump_for(&mut app, &ctx, &near, Duration::from_millis(1700));
    assert!(server.paths().is_empty(), "requests with setting off: {:?}", server.paths());
    assert_eq!(count.count(), 0);
}

#[test]
fn e_version_not_ready_asks_list_but_never_opens_playback() {
    let count = CountServer::start();
    let server = PrepServer::start(false, &count.base_url);
    let ctx = egui::Context::default();
    let mut app = prep_app(&server, false);
    app.items_by_id
        .insert("m1".into(), make_resume_card_item("m1", "movie", "Film"));
    app.open_detail("m1".into(), &ctx);
    let status = PlayerStatus::default();
    let listed = pump_until(&mut app, &ctx, &status, Duration::from_secs(3), |_| {
        !server.stream_paths().is_empty()
    });
    assert!(listed);
    pump_for(&mut app, &ctx, &status, Duration::from_millis(1900));
    assert_eq!(server.stream_paths().len(), 1);
    assert!(
        server.playback_paths().is_empty(),
        "not ready must not open: {:?}",
        server.playback_paths()
    );
    assert_eq!(count.count(), 0);
}

#[test]
fn f_remembered_version_is_prepared_instead_of_the_first() {
    let count = CountServer::start();
    let server = PrepServer::start(true, &count.base_url);
    let ctx = egui::Context::default();
    let mut app = prep_app(&server, false);
    let v1 = format!("{}/api/v1/debrid/playback/a/b/c/d/m1-v1.mkv", server.base_url);
    let v2 = format!("{}/api/v1/debrid/playback/a/b/c/d/m1-v2.mkv", server.base_url);
    let mut first = crate::aiostreams::parse_stream_metadata("⚡ v1", "Prima", &v1);
    first.version_id = Some("v1".into());
    first.release = Some("r1".into());
    let mut second = crate::aiostreams::parse_stream_metadata("⚡ v2", "Seconda", &v2);
    second.version_id = Some("v2".into());
    second.release = Some("r2".into());
    app.streams_cache.insert("m1".into(), vec![first, second]);
    app.last_versions.entry("p1".into()).or_default().insert(
        "m1".into(),
        LastVersion {
            version_id: Some("v2".into()),
            release: Some("r2".into()),
        },
    );
    app.items_by_id
        .insert("m1".into(), make_resume_card_item("m1", "movie", "Film"));
    app.open_detail("m1".into(), &ctx);
    let status = PlayerStatus::default();
    let opened = pump_until(&mut app, &ctx, &status, Duration::from_secs(4), |_| {
        !server.playback_paths().is_empty()
    });
    assert!(opened, "playback not prepared: {:?}", server.paths());
    pump_for(&mut app, &ctx, &status, Duration::from_millis(150));
    let played = server.playback_paths();
    assert_eq!(played.len(), 1, "playbacks: {:?}", played);
    assert!(
        played[0].contains("m1-v2.mkv"),
        "expected remembered version, got {:?}",
        played
    );
    assert!(server.stream_paths().is_empty());
    assert_eq!(count.count(), 0);
}

#[test]
fn g_near_the_end_prepares_the_next_episode_and_keeps_the_player_unchanged() {
    let count = CountServer::start();
    let server = PrepServer::start(true, &count.base_url);
    let ctx = egui::Context::default();
    let mut app = prep_app(&server, false);
    app.view = View::Player;
    app.seasons_cache.insert(
        "s1".into(),
        vec![
            test_season("sea0", 0),
            test_season("sea1", 1),
            test_season("sea2", 2),
        ],
    );
    app.episodes_cache
        .insert("s1:sea0".into(), vec![test_episode("e01", 0, 1, "Speciale")]);
    // List order is not episode order on purpose.
    app.episodes_cache.insert(
        "s1:sea1".into(),
        vec![
            test_episode("e12", 1, 2, "Due"),
            test_episode("e11", 1, 1, "Uno"),
        ],
    );
    app.episodes_cache.insert(
        "s1:sea2".into(),
        vec![
            test_episode("e22", 2, 2, "Quattro"),
            test_episode("e21", 2, 1, "Tre"),
        ],
    );
    let current = crate::aiostreams::parse_stream_metadata(
        "⚡ cur",
        "Corrente",
        "https://example.com/cur.mkv",
    );
    app.streams = vec![current];
    app.versions_item_id = Some("e11".into());
    app.active_stream_idx = Some(0);
    app.status_text = "In riproduzione".into();

    app.active_playback_item_id = Some("e11".into());
    let near = near_end();
    let ready = pump_until(&mut app, &ctx, &near, Duration::from_secs(5), |_| {
        !server.playback_paths().is_empty()
    });
    assert!(ready, "next episode not prepared: {:?}", server.paths());
    assert_eq!(app.prep_next, Some(("e11".into(), "e12".into())));
    assert!(app.streams_cache.contains_key("e12"));
    assert_eq!(app.streams.len(), 1);
    assert_eq!(app.versions_item_id.as_deref(), Some("e11"));
    assert_eq!(app.active_stream_idx, Some(0));
    assert_eq!(app.status_text, "In riproduzione");
    assert!(app.streams_error.is_none());
    assert!(!app.streams_loading);

    // Last of the season: first episode of the next season by number.
    app.active_playback_item_id = Some("e12".into());
    app.step_prepare(&near, &ctx);
    app.process_messages(&ctx);
    assert_eq!(app.prep_next, Some(("e12".into(), "e21".into())));

    // Last of the series: nothing.
    app.active_playback_item_id = Some("e22".into());
    app.step_prepare(&near, &ctx);
    app.process_messages(&ctx);
    assert_eq!(app.prep_next, None);

    // After a special (season 0) there is no next.
    app.active_playback_item_id = Some("e01".into());
    app.step_prepare(&near, &ctx);
    app.process_messages(&ctx);
    assert_eq!(app.prep_next, None);

    // Paused: nothing, even near the end.
    app.active_playback_item_id = Some("e11".into());
    let mut paused = near_end();
    paused.state = PlaybackState::Paused;
    app.step_prepare(&paused, &ctx);
    app.process_messages(&ctx);
    assert_eq!(app.prep_next, None);

    // Far from the end: nothing.
    let mut far = near_end();
    far.position_secs = 100.0;
    app.step_prepare(&far, &ctx);
    app.process_messages(&ctx);
    assert_eq!(app.prep_next, None);
    assert_eq!(count.count(), 0);
}

#[test]
fn h_empty_caches_find_the_next_episode_without_touching_the_sheet() {
    let count = CountServer::start();
    let server = PrepServer::start(true, &count.base_url);
    let ctx = egui::Context::default();
    let mut app = prep_app(&server, false);
    app.view = View::Player;
    app.active_playback_item_id = Some("e11".into());
    let mut ep = make_resume_card_item("e11", "episode", "Episodio 1");
    ep.episode_of = Some(EpisodeOf {
        series_id: "s1".into(),
        season: Some(1),
        number: Some(1),
    });
    app.items_by_id.insert("e11".into(), ep);
    // Sheet state of another series must stay as it is.
    app.seasons = vec![test_season("sX", 5)];
    app.seasons_series_id = Some("sX".into());
    app.selected_season_idx = 3;
    app.selected_season_id = Some("sX".into());
    app.episodes = vec![test_episode("ex", 5, 1, "Altro")];
    app.selected_episode_id = Some("ex".into());
    app.selected_episode_label = Some("S05E01".into());
    app.reached_episode_id = Some("ex".into());
    let sheet_before = (
        app.seasons.clone(),
        app.seasons_series_id.clone(),
        app.selected_season_idx,
        app.selected_season_id.clone(),
        app.episodes.clone(),
        app.selected_episode_id.clone(),
        app.selected_episode_label.clone(),
        app.reached_episode_id.clone(),
    );
    let near = near_end();
    let found = pump_until(&mut app, &ctx, &near, Duration::from_secs(6), |a| {
        a.prep_next.as_ref().map_or(false, |(_, n)| n == "e12")
    });
    assert!(
        found,
        "next episode not found: prep_next={:?} paths={:?}",
        app.prep_next,
        server.paths()
    );
    assert_eq!(app.prep_next, Some(("e11".into(), "e12".into())));
    assert!(app.seasons_cache.contains_key("s1"));
    assert!(app.episodes_cache.contains_key("s1:season:1"));
    let sheet_after = (
        app.seasons.clone(),
        app.seasons_series_id.clone(),
        app.selected_season_idx,
        app.selected_season_id.clone(),
        app.episodes.clone(),
        app.selected_episode_id.clone(),
        app.selected_episode_label.clone(),
        app.reached_episode_id.clone(),
    );
    assert_eq!(sheet_before, sheet_after, "sheet state changed");

    // Disk path: the saved series is enough, no series meta requested.
    let dir = temp_prep_dir("disk");
    let server2 = PrepServer::start(true, &count.base_url);
    let mut app2 = prep_app(&server2, false);
    app2.catalogs_dir = Some(dir.clone());
    app2.view = View::Player;
    app2.active_playback_item_id = Some("e11".into());
    let mut ep2 = make_resume_card_item("e11", "episode", "Episodio 1");
    ep2.episode_of = Some(EpisodeOf {
        series_id: "s1".into(),
        season: Some(1),
        number: Some(1),
    });
    app2.items_by_id.insert("e11".into(), ep2);
    let account = saved_home::account_key(&app2.base_url, &app2.uuid);
    let mut eps = HashMap::new();
    eps.insert(
        "sea1".to_string(),
        vec![
            test_episode("e11", 1, 1, "Uno"),
            test_episode("e12", 1, 2, "Due"),
        ],
    );
    saved_series::save_series_in(
        &dir,
        &account,
        "s1",
        &SavedSeries {
            seasons: vec![test_season("sea1", 1)],
            episodes: eps,
        },
        &[],
    );
    let found_disk = pump_until(&mut app2, &ctx, &near, Duration::from_secs(3), |a| {
        a.prep_next.as_ref().map_or(false, |(_, n)| n == "e12")
    });
    assert!(
        found_disk,
        "next episode not found from disk: {:?}",
        server2.paths()
    );
    assert!(
        !server2.paths().iter().any(|p| p.contains("/meta/series/")),
        "disk data should be enough: {:?}",
        server2.paths()
    );
    assert!(app2.seasons.is_empty() && app2.seasons_series_id.is_none());
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(count.count(), 0);
}

#[test]
fn i_riproduci_while_automatic_list_in_flight_asks_once_and_opens_the_list() {
    let count = CountServer::start();
    let server = PrepServer::start(true, &count.base_url);
    server.hold_streams();
    let ctx = egui::Context::default();
    let mut app = prep_app(&server, false);
    app.items_by_id
        .insert("m1".into(), make_resume_card_item("m1", "movie", "Film Uno"));
    app.open_detail("m1".into(), &ctx);
    let status = PlayerStatus::default();
    let asked = pump_until(&mut app, &ctx, &status, Duration::from_secs(3), |_| {
        !server.stream_paths().is_empty()
    });
    assert!(asked, "automatic list not started");
    let size = Vec2::new(1000.0, 900.0);
    click_text(&ctx, size, "Riproduci", |ctx| app.render_detail_modal(ctx));
    assert_eq!(app.versions_item_id.as_deref(), Some("m1"));
    assert!(app.streams_loading);
    assert!(app.show_versions_modal);
    pump_for(&mut app, &ctx, &status, Duration::from_millis(150));
    assert_eq!(
        server.stream_paths().len(),
        1,
        "duplicate list asked: {:?}",
        server.stream_paths()
    );
    server.release_streams();
    let loaded = pump_until(&mut app, &ctx, &status, Duration::from_secs(3), |a| {
        !a.streams_loading && !a.streams.is_empty()
    });
    assert!(
        loaded,
        "list did not open: loading={} streams={}",
        app.streams_loading,
        app.streams.len()
    );
    assert_eq!(server.stream_paths().len(), 1);
    assert!(app.show_versions_modal);
    assert_eq!(app.versions_item_id.as_deref(), Some("m1"));
    assert_eq!(app.streams.len(), 1);
    assert_eq!(count.count(), 0);
}

#[test]
fn j_preparing_writes_no_playback_address_anywhere() {
    let count = CountServer::start();
    let server = PrepServer::start(true, &count.base_url);
    let dir = temp_prep_dir("nowrite");
    let ctx = egui::Context::default();
    let mut app = prep_app(&server, false);
    app.catalogs_dir = Some(dir.clone());
    app.items_by_id
        .insert("m1".into(), make_resume_card_item("m1", "movie", "Film Uno"));
    app.open_detail("m1".into(), &ctx);
    let status = PlayerStatus::default();
    let ready = pump_until(&mut app, &ctx, &status, Duration::from_secs(5), |_| {
        !server.playback_paths().is_empty()
    });
    assert!(ready, "playback not prepared: {:?}", server.paths());
    assert!(app
        .streams_cache
        .values()
        .flatten()
        .any(|s| s.url.contains("/debrid/playback/")));
    // Make on_exit write a saved file so the scan sees real output.
    app.resume_items
        .push(make_resume_card_item("m1", "movie", "Film Uno"));
    app.resume_dirty = true;
    eframe::App::on_exit(&mut app, None);
    let needle = b"/debrid/playback/";
    let mut scanned = 0;
    let mut stack = vec![dir.clone()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            scanned += 1;
            assert!(
                !bytes.windows(needle.len()).any(|w| w == needle),
                "{} contains a playback address",
                path.display()
            );
        }
    }
    assert!(scanned >= 1, "on_exit wrote nothing");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(count.count(), 0);
}

#[test]
fn k_ready_external_address_is_prepared_once_and_not_ready_is_never_opened() {
    let count = CountServer::start();
    let server = PrepServer::start_external(true, &count.base_url);
    let ctx = egui::Context::default();
    let mut app = prep_app(&server, false);
    app.items_by_id
        .insert("m1".into(), make_resume_card_item("m1", "movie", "Film Uno"));
    app.open_detail("m1".into(), &ctx);
    let status = PlayerStatus::default();
    let ready = pump_until(&mut app, &ctx, &status, Duration::from_secs(5), |_| {
        !server.external_paths().is_empty()
    });
    assert!(ready, "external address not prepared: {:?}", server.paths());
    pump_for(&mut app, &ctx, &status, Duration::from_millis(150));
    let external = server.external_paths();
    assert_eq!(external.len(), 1, "external addresses: {:?}", external);
    assert!(external[0].contains("/external/video/m1.mkv"));
    assert_eq!(server.stream_paths().len(), 1);
    assert!(server.playback_paths().is_empty());
    assert_eq!(server.paths().len(), 2, "extra requests: {:?}", server.paths());
    assert_eq!(count.count(), 0, "external redirect target must not be contacted");

    // Not ready: the outside address is listed but never opened.
    let server2 = PrepServer::start_external(false, &count.base_url);
    let mut app2 = prep_app(&server2, false);
    app2.items_by_id
        .insert("m1".into(), make_resume_card_item("m1", "movie", "Film"));
    app2.open_detail("m1".into(), &ctx);
    let listed = pump_until(&mut app2, &ctx, &status, Duration::from_secs(3), |_| {
        !server2.stream_paths().is_empty()
    });
    assert!(listed);
    pump_for(&mut app2, &ctx, &status, Duration::from_millis(1900));
    assert_eq!(server2.stream_paths().len(), 1);
    assert!(
        server2.external_paths().is_empty(),
        "not ready must not open: {:?}",
        server2.external_paths()
    );
    assert_eq!(count.count(), 0);
}
