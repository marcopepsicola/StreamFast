use std::sync::atomic::AtomicBool;
use std::sync::{mpsc, Condvar};

use eframe::egui;

use crate::title_index::owner_key;
use crate::types::{CatalogItem, CatalogRef, Profile};

use super::*;

fn doc_item(id: &str, name: &str) -> CatalogItem {
    CatalogItem {
        id: id.into(),
        media_type: "movie".into(),
        name: name.into(),
        ..Default::default()
    }
}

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
    fn ok(metas: &[(&str, &str)]) -> Reply {
        let list: Vec<String> = metas
            .iter()
            .map(|(id, name)| {
                format!(r#"{{"id":"{id}","type":"movie","name":"{name}"}}"#)
            })
            .collect();
        Reply {
            status: 200,
            body: format!(r#"{{"metas":[{}]}}"#, list.join(",")),
            gate: None,
        }
    }

    fn error(status: u16) -> Reply {
        Reply {
            status,
            body: String::new(),
            gate: None,
        }
    }

    fn gated(mut self, gate: Arc<Gate>) -> Reply {
        self.gate = Some(gate);
        self
    }
}

struct SearchServer {
    base_url: String,
    paths: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl SearchServer {
    fn start(responder: Arc<dyn Fn(&str) -> Reply + Send + Sync>) -> Self {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let paths = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let paths_c = Arc::clone(&paths);
        let stop_c = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !stop_c.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut conn, _)) => {
                        let _ = conn.set_nonblocking(false);
                        let paths = Arc::clone(&paths_c);
                        let responder = Arc::clone(&responder);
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
                            paths.lock().unwrap().push(path.clone());
                            let reply = responder(&path);
                            if let Some(gate) = reply.gate {
                                gate.wait();
                            }
                            let reason = if reply.status == 200 { "OK" } else { "Error" };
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
            paths,
            stop,
            handle: Some(handle),
        }
    }

    fn recorded(&self) -> Vec<String> {
        self.paths.lock().unwrap().clone()
    }

    fn search_requests(&self) -> usize {
        self.recorded()
            .iter()
            .filter(|p| p.contains("/search="))
            .count()
    }
}

impl Drop for SearchServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn attach_client(app: &mut StreamFastApp, server: &SearchServer, catalogs: &[&str]) {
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

fn focus_search(app: &mut StreamFastApp, ctx: &egui::Context, size: Vec2) {
    click_text(ctx, size, "Cerca film o serie...", |ctx| app.draw_frame(ctx));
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

fn titles_path(dir: &std::path::Path, owner: &str) -> PathBuf {
    dir.join("titles")
        .join(format!("{}.json", crate::cache::hash_key(owner)))
}

#[test]
fn search_typing_a_letter_paints_prefix_titles_before_contains_in_the_same_frame() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let size = Vec2::new(1000.0, 1400.0);
    let mut app = make_home_app(vec![], vec![]);
    app.title_index.add(&[
        doc_item("c1", "Palma"),
        doc_item("p1", "Alba"),
        doc_item("c2", "Sala"),
        doc_item("p2", "Alps"),
    ]);
    focus_search(&mut app, &ctx, size);
    let out = run_frame(&ctx, size, vec![egui::Event::Text("a".to_owned())], |ctx| {
        app.draw_frame(ctx)
    });
    assert_eq!(app.search_query, "a");
    let (_, texts) = collect_output(&out);
    let painted: Vec<String> = texts.iter().map(|t| t.text.clone()).collect();
    let pos = |wanted: &str| -> (f32, f32) {
        let t = texts
            .iter()
            .find(|t| t.text == wanted)
            .unwrap_or_else(|| panic!("{wanted:?} not painted: {painted:?}"));
        (t.rect.top(), t.rect.left())
    };
    for prefix in ["Alba", "Alps"] {
        for contains in ["Palma", "Sala"] {
            let (py, px) = pos(prefix);
            let (cy, cx) = pos(contains);
            assert!(
                py < cy || (py == cy && px < cx),
                "{prefix} must be painted before {contains}: {:?} vs {:?}",
                pos(prefix),
                pos(contains)
            );
        }
    }
}

#[test]
fn search_local_results_stay_painted_while_the_instance_is_slow() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let size = Vec2::new(1000.0, 1000.0);
    let gate = Gate::new();
    let gate_c = Arc::clone(&gate);
    let server = SearchServer::start(Arc::new(move |_path| {
        Reply::ok(&[("r1", "Remoto")]).gated(Arc::clone(&gate_c))
    }));
    let mut app = make_home_app(vec![], vec![]);
    app.title_index.add(&[doc_item("l1", "Alfa Locale")]);
    attach_client(&mut app, &server, &["cat"]);
    app.search_query = "al".into();
    app.trigger_search(&ctx, true);
    assert!(app.search_loading);
    for frame in 0..6 {
        app.process_messages(&ctx);
        let painted = frame_texts(&mut app, &ctx, size, vec![]);
        assert!(
            painted.iter().any(|t| t == "Alfa Locale"),
            "frame {frame} lost the local title: {painted:?}"
        );
        assert!(
            !painted.iter().any(|t| t == "Ricerca su AIOStreams..."),
            "frame {frame} flashed the loading message: {painted:?}"
        );
    }
    gate.release();
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        !a.search_loading
    }));
}

#[test]
fn search_fast_catalog_titles_show_before_the_slow_one_and_keep_their_place() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let size = Vec2::new(1000.0, 1200.0);
    let gate = Gate::new();
    let gate_c = Arc::clone(&gate);
    let server = SearchServer::start(Arc::new(move |path| {
        if path.contains("/cat_fast/") {
            Reply::ok(&[("f1", "Veloce Uno"), ("f2", "Veloce Due")])
        } else {
            Reply::ok(&[("s1", "Lento Uno"), ("s2", "Lento Due")]).gated(Arc::clone(&gate_c))
        }
    }));
    let mut app = make_home_app(vec![], vec![]);
    attach_client(&mut app, &server, &["cat_fast", "cat_slow"]);
    app.search_query = "qq".into();
    app.trigger_search(&ctx, true);
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        a.search_results.iter().any(|it| it.id == "f1")
            && a.search_results.iter().any(|it| it.id == "f2")
    }));
    assert!(app.search_loading, "slow catalog must still be pending");
    let before: Vec<String> = app.search_results.iter().map(|it| it.id.clone()).collect();
    assert_eq!(before, ["f1", "f2"]);
    let painted = frame_texts(&mut app, &ctx, size, vec![]);
    assert!(painted.iter().any(|t| t == "Veloce Uno"), "painted: {painted:?}");
    assert!(!painted.iter().any(|t| t == "Lento Uno"), "slow title early");
    assert!(!painted.iter().any(|t| t == "Ricerca su AIOStreams..."));
    gate.release();
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        !a.search_loading
    }));
    let after: Vec<String> = app.search_results.iter().map(|it| it.id.clone()).collect();
    assert_eq!(after, ["f1", "f2", "s1", "s2"]);
    for id in ["f1", "f2"] {
        assert_eq!(
            after.iter().position(|x| x == id),
            before.iter().position(|x| x == id)
        );
    }
}

#[test]
fn search_failure_keeps_the_results_and_shows_the_error() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let size = Vec2::new(1000.0, 1200.0);
    let server = SearchServer::start(Arc::new(|_path| Reply::error(500)));
    let mut app = make_home_app(vec![], vec![]);
    app.title_index.add(&[doc_item("l1", "Alfa Locale")]);
    attach_client(&mut app, &server, &["cat"]);
    app.search_query = "al".into();
    app.trigger_search(&ctx, true);
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        !a.search_loading
    }));
    assert!(app.search_error.is_some());
    assert_eq!(app.search_results.len(), 1);
    assert_eq!(app.search_results[0].id, "l1");
    let painted = frame_texts(&mut app, &ctx, size, vec![]);
    assert!(painted.iter().any(|t| t == "Alfa Locale"), "results dropped: {painted:?}");
    assert!(
        painted.iter().any(|t| t.contains("Errore ricerca 'al'")),
        "error not painted: {painted:?}"
    );
}

#[test]
fn search_answer_to_the_previous_text_stays_out_of_the_page_but_reaches_the_index() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let size = Vec2::new(1000.0, 1200.0);
    let gate = Gate::new();
    let gate_c = Arc::clone(&gate);
    let server = SearchServer::start(Arc::new(move |_path| {
        Reply::ok(&[("old1", "Alberto Storia")]).gated(Arc::clone(&gate_c))
    }));
    let mut app = make_home_app(vec![], vec![]);
    attach_client(&mut app, &server, &["cat"]);
    focus_search(&mut app, &ctx, size);
    let _ = frame_texts(&mut app, &ctx, size, vec![egui::Event::Text("al".into())]);
    assert_eq!(app.search_query, "al");
    thread::sleep(Duration::from_millis(200));
    let _ = frame_texts(&mut app, &ctx, size, vec![]);
    assert!(app.search_loading, "pause must start the search");
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |_| {
        server.recorded().iter().any(|p| p.ends_with("/search=al.json"))
    }));
    let _ = frame_texts(&mut app, &ctx, size, vec![egui::Event::Text("p".into())]);
    assert_eq!(app.search_query, "alp");
    gate.release();
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        a.title_index
            .matches("al", 10)
            .iter()
            .any(|it| it.id == "old1")
    }));
    assert!(
        app.search_results.iter().all(|it| it.id != "old1"),
        "old answer entered the page: {:?}",
        app.search_results
    );
    let painted = frame_texts(&mut app, &ctx, size, vec![key_event(egui::Key::Backspace)]);
    assert_eq!(app.search_query, "al");
    assert!(
        painted.iter().any(|t| t == "Alberto Storia"),
        "title not found afterwards: {painted:?}"
    );
    assert!(app.search_results.iter().any(|it| it.id == "old1"));
}

#[test]
fn search_repeated_shows_past_titles_at_once_and_asks_nothing_but_enter_asks_again() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let size = Vec2::new(1000.0, 1200.0);
    let server = SearchServer::start(Arc::new(|path| {
        if path.ends_with("/search=al.json") {
            Reply::ok(&[("st2", "Storia")])
        } else {
            Reply::ok(&[])
        }
    }));
    let mut app = make_home_app(vec![], vec![]);
    app.title_index.add(&[doc_item("al1", "Alfa")]);
    attach_client(&mut app, &server, &["cat"]);
    focus_search(&mut app, &ctx, size);
    let _ = frame_texts(&mut app, &ctx, size, vec![egui::Event::Text("al".into())]);
    thread::sleep(Duration::from_millis(200));
    let _ = frame_texts(&mut app, &ctx, size, vec![]);
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        !a.search_loading && a.search_results.iter().any(|it| it.id == "st2")
    }));
    let requests_after_first = server.search_requests();
    assert_eq!(requests_after_first, 1);

    // Type and delete a letter: the repeated text shows the past answer's title at once.
    let _ = frame_texts(&mut app, &ctx, size, vec![egui::Event::Text("x".into())]);
    let painted = frame_texts(&mut app, &ctx, size, vec![key_event(egui::Key::Backspace)]);
    assert_eq!(app.search_query, "al");
    assert!(painted.iter().any(|t| t == "Alfa"), "painted: {painted:?}");
    assert!(painted.iter().any(|t| t == "Storia"), "painted: {painted:?}");
    assert!(app.search_last_change.is_some());

    // After the 180 ms pause the remembered search asks nothing.
    thread::sleep(Duration::from_millis(200));
    let painted = frame_texts(&mut app, &ctx, size, vec![]);
    assert!(!app.search_loading);
    assert_eq!(server.search_requests(), requests_after_first);
    assert!(painted.iter().any(|t| t == "Storia"), "painted: {painted:?}");

    // Enter forces a new request.
    let _ = frame_texts(&mut app, &ctx, size, vec![key_event(egui::Key::Enter)]);
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |_| {
        server.search_requests() > requests_after_first
    }));
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        !a.search_loading
    }));
}

#[test]
fn search_closing_saves_the_index_and_reopening_finds_the_title_without_a_client() {
    let dir = catalogs_temp_dir("instant_reopen");
    let mut app = make_home_app(vec![], vec![]);
    app.catalogs_dir = Some(dir.clone());
    app.base_url = "https://base.example".into();
    app.uuid = "u1".into();
    app.active_profile_id = Some("p1".into());
    app.open_title_index();
    app.title_index.add(&[doc_item("m1", "Film Ritrovato")]);
    assert!(app.client.is_none());
    <StreamFastApp as eframe::App>::on_exit(&mut app, None);
    let owner = owner_key("https://base.example", "u1", "p1");
    let path = titles_path(&dir, &owner);
    assert!(path.exists(), "on_exit did not write the title index");

    let mut again = make_home_app(vec![], vec![]);
    again.catalogs_dir = Some(dir.clone());
    again.base_url = "https://base.example".into();
    again.uuid = "u1".into();
    again.active_profile_id = Some("p1".into());
    assert!(again.client.is_none());
    again.open_title_index();
    again.show_local_results("ritrovato");
    assert_eq!(again.search_results.len(), 1);
    assert_eq!(again.search_results[0].id, "m1");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn search_profile_change_hides_the_first_profiles_titles_and_resets_the_search() {
    let dir = catalogs_temp_dir("instant_profiles");
    let ctx = egui::Context::default();
    let mut app = make_home_app(vec![], vec![]);
    app.catalogs_dir = Some(dir.clone());
    app.base_url = "https://base.example".into();
    app.uuid = "u1".into();
    app.active_profile_id = Some("p1".into());
    app.open_title_index();
    app.title_index.add(&[doc_item("p1m", "Film Del Primo")]);

    app.search_query = "film".into();
    app.show_local_results("film");
    assert_eq!(app.search_results.len(), 1);
    app.search_error = Some("vecchio".into());
    app.search_loading = true;
    app.search_last_change = Some(Instant::now());
    let gen_before = app.search_gen;
    let latest_before = app.latest_search.load(Ordering::Relaxed);

    let p2 = Profile {
        id: "p2".into(),
        name: "Secondo".into(),
        uuid: "u1".into(),
        password: None,
        avatar_url: None,
        avatar_rgba: None,
    };
    app.reload_for_profile(p2, &ctx);
    assert_eq!(app.active_profile_id.as_deref(), Some("p2"));
    assert!(app.catalog_rows.is_empty());
    assert!(app.search_query.is_empty());
    assert!(app.search_submitted.is_empty());
    assert!(app.search_results.is_empty());
    assert!(app.search_error.is_none());
    assert!(app.search_last_change.is_none());
    assert!(!app.search_loading);
    assert_eq!(app.search_gen, gen_before + 1);
    assert!(app.latest_search.load(Ordering::Relaxed) > latest_before);
    assert_eq!(app.latest_search.load(Ordering::Relaxed), app.search_gen);

    app.show_local_results("film");
    assert!(
        app.search_results.is_empty(),
        "second profile saw first profile's title: {:?}",
        app.search_results
    );

    let p1 = Profile {
        id: "p1".into(),
        name: "Primo".into(),
        uuid: "u1".into(),
        password: None,
        avatar_url: None,
        avatar_rgba: None,
    };
    app.reload_for_profile(p1, &ctx);
    app.show_local_results("film");
    assert_eq!(app.search_results.len(), 1);
    assert_eq!(app.search_results[0].id, "p1m");
    let _ = std::fs::remove_dir_all(&dir);
}

fn app_with_running_title_save(
    dir: &std::path::Path,
    owner: &str,
) -> (StreamFastApp, mpsc::Sender<()>, PathBuf) {
    let mut app = make_home_app(vec![], vec![]);
    app.catalogs_dir = Some(dir.to_path_buf());
    app.base_url = "https://base.example".into();
    app.uuid = "u1".into();
    app.active_profile_id = Some("p1".into());
    app.profiles = vec![Profile {
        id: "p1".into(),
        name: "Profilo".into(),
        uuid: "u1".into(),
        password: None,
        avatar_url: None,
        avatar_rgba: None,
    }];
    app.open_title_index();
    app.title_index.add(&[doc_item("d1", "Titolo Sporco")]);
    let path = titles_path(dir, owner);
    let existing = app.title_index.snapshot();
    existing.save_in(dir, owner);
    assert!(path.exists());
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let tx_done = app.tx.clone();
    let dir_w = dir.to_path_buf();
    let owner_w = owner.to_string();
    let snapshot = app.title_index.snapshot();
    app.titles_saver = Some(thread::spawn(move || {
        let _ = release_rx.recv();
        snapshot.save_in(&dir_w, &owner_w);
        let _ = tx_done.send(WorkerMsg::TitlesSaved);
    }));
    app.titles_saved_at = Some(Instant::now());
    (app, release_tx, path)
}

#[test]
fn search_clear_cache_and_disconnect_leave_no_titles_file_even_with_a_save_running() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let owner = owner_key("https://base.example", "u1", "p1");

    // "Svuota cache" in settings tab 6.
    let dir = catalogs_temp_dir("instant_svuota");
    let mut app = make_home_app(
        vec![("cat", "Film")],
        vec![("cat", vec![doc_item("k1", "Film In Catalogo")])],
    );
    app.catalogs_dir = Some(dir.clone());
    app.base_url = "https://base.example".into();
    app.uuid = "u1".into();
    app.active_profile_id = Some("p1".into());
    app.open_title_index();
    let path = titles_path(&dir, &owner);
    let existing = app.title_index.snapshot();
    existing.save_in(&dir, &owner);
    assert!(path.exists());
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let tx_done = app.tx.clone();
    let dir_w = dir.clone();
    let owner_w = owner.clone();
    let snapshot = app.title_index.snapshot();
    app.titles_saver = Some(thread::spawn(move || {
        let _ = release_rx.recv();
        snapshot.save_in(&dir_w, &owner_w);
        let _ = tx_done.send(WorkerMsg::TitlesSaved);
    }));
    app.titles_saved_at = Some(Instant::now());
    app.title_index.add(&[doc_item("d1", "Titolo Sporco")]);
    app.show_settings_modal = true;
    app.settings_tab = 6;
    click_button_text_pos(&ctx, Vec2::new(1000.0, 700.0), "Svuota cache", |ctx| {
        app.render_settings_modal(ctx)
    });
    assert!(!path.exists(), "Svuota cache must delete the file at once");
    assert!(app.titles_discard);
    app.show_local_results("catalogo");
    assert_eq!(app.search_results.len(), 1, "catalog titles must be findable again");
    assert_eq!(app.search_results[0].id, "k1");
    release_tx.send(()).unwrap();
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        a.titles_saver.is_none()
    }));
    assert!(!app.titles_discard);
    assert!(!path.exists(), "the save that ended must not bring the file back");
    let _ = frame_texts(&mut app, &ctx, Vec2::new(1000.0, 700.0), vec![]);
    assert!(!path.exists(), "no new save may start within five seconds");
    let _ = std::fs::remove_dir_all(&dir);

    // The two disconnect paths:
    let dir_menu = catalogs_temp_dir("instant_menu_logout");
    let (mut app, release_tx, path) =
        app_with_running_title_save(&dir_menu, &owner);
    app.show_profile_menu = true;
    click_button_text_pos(
        &ctx,
        Vec2::new(1000.0, 700.0),
        "Disconnetti / Cambia istanza",
        |ctx| app.render_top_bar(ctx),
    );
    assert!(!path.exists(), "menu disconnect must delete the file at once");
    assert!(app.title_owner.is_none());
    assert!(app.title_index.is_empty());
    assert!(app.titles_discard);
    release_tx.send(()).unwrap();
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        a.titles_saver.is_none()
    }));
    assert!(!path.exists(), "menu disconnect left a titles file");
    let _ = std::fs::remove_dir_all(&dir_menu);

    let dir_settings = catalogs_temp_dir("instant_settings_logout");
    let (mut app, release_tx, path) =
        app_with_running_title_save(&dir_settings, &owner);
    app.show_settings_modal = true;
    app.settings_tab = 5;
    click_button_text_pos(&ctx, Vec2::new(1000.0, 700.0), "Disconnetti", |ctx| {
        app.render_settings_modal(ctx)
    });
    assert!(!path.exists(), "settings disconnect must delete the file at once");
    assert!(app.title_owner.is_none());
    assert!(app.title_index.is_empty());
    assert!(app.titles_discard);
    release_tx.send(()).unwrap();
    assert!(pump_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        a.titles_saver.is_none()
    }));
    assert!(!path.exists(), "settings disconnect left a titles file");
    let _ = std::fs::remove_dir_all(&dir_settings);
}
