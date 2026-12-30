use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::mock_jellyfin::{
    MockHost, MockJellyfinServer, TmdbKeys, MOCK_TMDB_ACCESS_TOKEN, MOCK_TMDB_API_KEY,
};
use crate::tmdb::TmdbKeyState;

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

fn user_requests(server: &MockJellyfinServer) -> usize {
    server
        .requests()
        .iter()
        .filter(|r| {
            r.host == MockHost::Instance
                && r.target.split('?').next() == Some("/api/v1/user")
        })
        .count()
}

fn has_both_keys(state: &TmdbKeyState) -> bool {
    matches!(
        state,
        TmdbKeyState::Present(key)
            if key.api_key() == Some(MOCK_TMDB_API_KEY)
                && key.access_token() == Some(MOCK_TMDB_ACCESS_TOKEN)
    )
}

fn wait_tmdb_state(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    mut ready: impl FnMut(&TmdbKeyState) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.process_messages(ctx);
        if ready(&app.tmdb_key) {
            return;
        }
        assert!(Instant::now() < deadline, "tmdb key state did not arrive");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn connect_reads_tmdb_key_once_and_again_on_new_connect() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_tmdb_keys(TmdbKeys::Both);
    let ctx = egui::Context::default();
    let mut app = jellyfin_test_app(&server);

    app.connect(&ctx);
    wait_tmdb_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
    assert!(has_both_keys(&app.tmdb_key));
    assert_eq!(user_requests(&server), 1);

    app.connect(&ctx);
    assert_eq!(app.tmdb_key, TmdbKeyState::NotRead);
    wait_tmdb_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
    assert!(has_both_keys(&app.tmdb_key));
    assert_eq!(user_requests(&server), 2);
}

#[test]
fn connect_returns_without_waiting_for_tmdb_key() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_tmdb_keys(TmdbKeys::Both);
    let ctx = egui::Context::default();
    let mut app = jellyfin_test_app(&server);

    app.connect(&ctx);
    assert_eq!(app.tmdb_key, TmdbKeyState::NotRead);
    wait_tmdb_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
    assert!(has_both_keys(&app.tmdb_key));
}

#[test]
fn both_disconnect_buttons_forget_key_and_drop_stale_answer() {
    let ctx = egui::Context::default();
    let size = Vec2::new(1000.0, 700.0);

    // Profile menu "Disconnetti / Cambia istanza".
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_tmdb_keys(TmdbKeys::Both);
    let mut app = jellyfin_test_app(&server);
    app.connect(&ctx);
    wait_tmdb_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
    let old_read = app.tmdb_read;
    let stale_state = app.tmdb_key.clone();
    app.show_profile_menu = true;
    click_button_text_pos(&ctx, size, "Disconnetti / Cambia istanza", |ctx| {
        app.render_top_bar(ctx)
    });
    assert_eq!(app.tmdb_key, TmdbKeyState::NotRead);
    assert_ne!(app.tmdb_read, old_read);
    let _ = app.tx.send(WorkerMsg::TmdbKeyRead {
        read: old_read,
        state: stale_state,
    });
    app.process_messages(&ctx);
    assert_eq!(app.tmdb_key, TmdbKeyState::NotRead);

    // Settings tab 5 "Disconnetti".
    let server2 = MockJellyfinServer::start().expect("mock jellyfin");
    server2.set_tmdb_keys(TmdbKeys::Both);
    let mut app2 = jellyfin_test_app(&server2);
    app2.connect(&ctx);
    wait_tmdb_state(&mut app2, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
    let old_read2 = app2.tmdb_read;
    let stale_state2 = app2.tmdb_key.clone();
    app2.show_settings_modal = true;
    app2.settings_tab = 5;
    click_button_text_pos(&ctx, size, "Disconnetti", |ctx| {
        app2.render_settings_modal(ctx)
    });
    assert_eq!(app2.tmdb_key, TmdbKeyState::NotRead);
    let _ = app2.tx.send(WorkerMsg::TmdbKeyRead {
        read: old_read2,
        state: stale_state2,
    });
    app2.process_messages(&ctx);
    assert_eq!(app2.tmdb_key, TmdbKeyState::NotRead);
}

fn assert_no_secret(label: &str, text: &str) {
    assert!(!text.contains(MOCK_TMDB_API_KEY), "{label} leaks the TMDB API key");
    assert!(
        !text.contains(MOCK_TMDB_ACCESS_TOKEN),
        "{label} leaks the TMDB access token"
    );
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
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
fn tmdb_keys_never_leak_to_files_messages_or_debug() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_tmdb_keys(TmdbKeys::Both);
    let dir = image_cache_test_dir("tmdb_leak");
    let ctx = egui::Context::default();
    let mut app = jellyfin_test_app(&server);
    app.catalogs_dir = Some(dir.clone());
    let _ = inject_image_cache(&mut app, &dir);

    let size = Vec2::new(1000.0, 700.0);
    app.connect(&ctx);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.process_messages(&ctx);
        let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        app.process_messages(&ctx);
        if has_both_keys(&app.tmdb_key) && dir.join("catalogs.json").exists() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "login, tmdb key or catalogs save did not finish"
        );
        thread::sleep(Duration::from_millis(10));
    }

    let cfg_path = dir.join("config.json");
    crate::config::save_config_at(&cfg_path, &app.current_config()).expect("save temp config");

    let files = files_under(&dir);
    let mut saw_config = false;
    let mut saw_catalogs = false;
    let mut saw_image = false;
    for path in &files {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name == "config.json" {
            saw_config = true;
        }
        if name == "catalogs.json" {
            saw_catalogs = true;
        }
        if path.components().any(|c| c.as_os_str() == "images") {
            saw_image = true;
        }
        let bytes = std::fs::read(path).expect("read temp file");
        let text = String::from_utf8_lossy(&bytes);
        assert_no_secret(&format!("file {}", path.display()), &text);
    }
    assert!(saw_config, "config.json was not saved in the temp folder");
    assert!(saw_catalogs, "catalogs.json was not saved in the temp folder");
    assert!(saw_image, "no image was saved in the temp folder");

    if let Some(error) = &app.error_text {
        assert_no_secret("error_text", error);
    }
    assert_no_secret("status_text", &app.status_text);
    if let Some((notice, _)) = &app.notice {
        assert_no_secret("notice", notice);
    }
    if let Some(error) = &app.resume_error {
        assert_no_secret("resume_error", error);
    }
    for (id, error) in &app.catalog_errors {
        assert_no_secret("catalog_errors id", id);
        assert_no_secret("catalog_errors value", error);
    }
    assert_no_secret("tmdb_key debug", &format!("{:?}", app.tmdb_key));
    assert_no_secret("client debug", &format!("{:?}", app.client));
    assert_no_secret(
        "config debug",
        &format!("{:?}", app.current_config()),
    );

    let _ = std::fs::remove_dir_all(&dir);
}
