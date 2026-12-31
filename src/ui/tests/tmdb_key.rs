use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::mock_jellyfin::{
    MockHost, MockJellyfinServer, TmdbKeys, MOCK_TMDB_ACCESS_TOKEN, MOCK_TMDB_API_KEY,
    MOVIE_IMAGES_404, MOVIE_LOGO_WIDE, MOVIE_NO_IMAGES, MOVIE_NO_LOGO, MOVIE_WITH_THUMB,
};
use crate::posters::ImageKind;
use crate::tmdb::TmdbKeyState;
use crate::theme;
use crate::types::{CatalogItem, CatalogRef};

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
    let account = crate::saved_home::account_key(&app.base_url, &app.uuid);
    app.connect(&ctx);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.process_messages(&ctx);
        let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        app.process_messages(&ctx);
        if has_both_keys(&app.tmdb_key)
            && crate::saved_home::load_catalogs_in(&dir, &account).is_some()
        {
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

    // Image workers write their cache files before sending the answer: wait until every
    // started download has answered so the folder is not listed while a file is renamed.
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.process_messages(&ctx);
        if app.images.in_flight() == 0 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "image downloads did not finish before listing the folder"
        );
        thread::sleep(Duration::from_millis(10));
    }

    let files = files_under(&dir);
    let mut saw_config = false;
    let mut saw_catalogs = false;
    let mut saw_image = false;
    for path in &files {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name == "config.json" {
            saw_config = true;
        }
        if name.starts_with("cat-") && name.ends_with(".json") {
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
    assert!(saw_catalogs, "saved home was not written in the temp folder");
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

fn present_state() -> TmdbKeyState {
    let body = serde_json::json!({
        "success": true,
        "data": {"userData": {
            "tmdbApiKey": MOCK_TMDB_API_KEY,
            "tmdbAccessToken": MOCK_TMDB_ACCESS_TOKEN,
        }}
    })
    .to_string();
    let state = crate::tmdb::from_user_answer(body.as_bytes());
    assert!(matches!(state, TmdbKeyState::Present(_)), "fixture must be Present");
    state
}

fn poster_url(base: &str, id: &str) -> String {
    format!("{base}/Items/{id}/Images/Primary?maxWidth=500&quality=78")
}

fn backdrop_url(base: &str, id: &str) -> String {
    format!("{base}/Items/{id}/Images/Backdrop/0?maxWidth=960&quality=85")
}

fn thumb_url(base: &str, id: &str) -> String {
    format!("{base}/Items/{id}/Images/Thumb?maxWidth=560&quality=85")
}

fn logo_url(base: &str, id: &str) -> String {
    format!("{base}/Items/{id}/Images/Logo?maxWidth=500&quality=90")
}

fn home_app(
    server: &MockJellyfinServer,
    catalogs: Vec<(&str, &str)>,
    rows: Vec<(&str, Vec<CatalogItem>)>,
) -> StreamFastApp {
    let mut app = make_home_app(catalogs, rows);
    app.client = Some(Arc::new(AioStreamsClient::new(server.default_config())));
    app
}

fn banner_without_logo(base: &str) -> CatalogItem {
    let mut item = poster_test_item(
        "hero_no_logo",
        "movie",
        "Film Senza Logo",
        &poster_url(base, MOVIE_NO_LOGO),
    );
    item.backdrop = Some(backdrop_url(base, MOVIE_NO_LOGO));
    item.logo = None;
    item
}

fn texture_name(ctx: &egui::Context, id: egui::TextureId) -> String {
    let mgr = ctx.tex_manager();
    let guard = mgr.read();
    guard.meta(id).map(|m| m.name.clone()).unwrap_or_default()
}

struct PaintedMeshInfo {
    name: String,
    rect: Rect,
    uv: Rect,
    colors: Vec<Color32>,
}

fn painted_mesh_infos(full: &egui::FullOutput, ctx: &egui::Context) -> Vec<PaintedMeshInfo> {
    fn walk(
        shape: &egui::epaint::Shape,
        ctx: &egui::Context,
        out: &mut Vec<PaintedMeshInfo>,
    ) {
        match shape {
            egui::epaint::Shape::Mesh(m) => {
                let mut uv = Rect::from_min_max(
                    Pos2::new(f32::INFINITY, f32::INFINITY),
                    Pos2::new(f32::NEG_INFINITY, f32::NEG_INFINITY),
                );
                for v in &m.vertices {
                    uv.min.x = uv.min.x.min(v.uv.x);
                    uv.min.y = uv.min.y.min(v.uv.y);
                    uv.max.x = uv.max.x.max(v.uv.x);
                    uv.max.y = uv.max.y.max(v.uv.y);
                }
                out.push(PaintedMeshInfo {
                    name: texture_name(ctx, m.texture_id),
                    rect: m.calc_bounds(),
                    uv,
                    colors: m.vertices.iter().map(|v| v.color).collect(),
                });
            }
            egui::epaint::Shape::Rect(r)
                if r.fill_texture_id != egui::TextureId::default() =>
            {
                out.push(PaintedMeshInfo {
                    name: texture_name(ctx, r.fill_texture_id),
                    rect: r.rect,
                    uv: r.uv,
                    colors: vec![r.fill],
                });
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
    for cs in &full.shapes {
        walk(&cs.shape, ctx, &mut meshes);
    }
    meshes
}

fn painted_text_colors(full: &egui::FullOutput) -> Vec<(String, Color32)> {
    fn walk(shape: &egui::epaint::Shape, out: &mut Vec<(String, Color32)>) {
        match shape {
            egui::epaint::Shape::Text(t) => {
                let raw = t
                    .galley
                    .job
                    .sections
                    .first()
                    .map(|s| s.format.color)
                    .unwrap_or(Color32::PLACEHOLDER);
                let color = t.override_text_color.unwrap_or(if raw == Color32::PLACEHOLDER {
                    t.fallback_color
                } else {
                    raw
                });
                out.push((t.galley.job.text.clone(), color));
            }
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in &full.shapes {
        walk(&cs.shape, &mut out);
    }
    out
}

fn painted_rect_strokes(full: &egui::FullOutput) -> Vec<(Rect, Color32)> {
    fn walk(shape: &egui::epaint::Shape, out: &mut Vec<(Rect, Color32)>) {
        match shape {
            egui::epaint::Shape::Rect(r) => {
                if r.stroke.width > 0.0 {
                    out.push((r.rect, r.stroke.color));
                }
            }
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in &full.shapes {
        walk(&cs.shape, &mut out);
    }
    out
}

fn scroll_to_last_line(
    ctx: &egui::Context,
    app: &mut StreamFastApp,
    size: Vec2,
) -> egui::FullOutput {
    let center = Pos2::new(size.x * 0.5, 150.0);
    let mut out = run_frame(
        ctx,
        size,
        vec![egui::Event::PointerMoved(center)],
        |ctx| app.render_settings_modal(ctx),
    );
    let pad = theme::page_padding(size.x);
    let compact = theme::is_compact(size.x);
    let sidebar_w = if compact {
        theme::SETTINGS_SIDEBAR_W_COMPACT
    } else {
        theme::SETTINGS_SIDEBAR_W
    };
    let gap = if compact {
        theme::SETTINGS_GAP_COMPACT
    } else {
        theme::SETTINGS_GAP
    };
    let content_left = pad + sidebar_w + gap;
    let content_w = theme::SETTINGS_TEXT_W.min((size.x - pad - content_left).max(0.0));
    let (_, header_texts) = collect_output(&out);
    let section = header_texts
        .iter()
        .find(|t| t.text == "Informazioni" && t.rect.min.x >= content_left - 0.5)
        .expect("Informazioni section header must be painted");
    let visible = Rect::from_min_max(
        Pos2::new(content_left, section.rect.max.y + theme::WINDOW_TITLE_GAP),
        Pos2::new(content_left + content_w, size.y),
    );
    let mut last_seen = None;
    for _ in 0..120 {
        let (_, texts) = collect_output(&out);
        if let Some(last) = texts
            .iter()
            .find(|t| t.text == crate::tmdb::ATTRIBUTION_IT)
        {
            last_seen = Some(last.rect);
            if last.rect.min.x >= visible.left()
                && last.rect.max.x <= visible.right()
                && last.rect.min.y >= visible.top()
                && last.rect.max.y <= visible.bottom()
            {
                return out;
            }
        }
        out = run_frame(
            ctx,
            size,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -60.0),
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_settings_modal(ctx),
        );
    }
    panic!(
        "last line of Informazioni could not be brought into view: last={last_seen:?} visible={visible:?}"
    );
}

#[test]
fn test_settings_info_tab_shows_each_state_texts_logo_and_is_reachable() {
    let size = Vec2::new(900.0, 560.0);
    let all_states = [
        "Chiave TMDB: non ancora letta dalla tua istanza.",
        "Chiave TMDB: trovata nella tua istanza.",
        "Chiave TMDB: manca nella tua istanza.",
        "Chiave TMDB: non si è potuta leggere dalla tua istanza, quindi non si sa se c'è. StreamFast riprova al prossimo collegamento.",
    ];
    let states = [
        (TmdbKeyState::NotRead, all_states[0]),
        (present_state(), all_states[1]),
        (TmdbKeyState::Missing, all_states[2]),
        (TmdbKeyState::Unreadable, all_states[3]),
    ];
    for (state, expected) in states {
        let ctx = egui::Context::default();
        let mut app = make_home_app(vec![], vec![]);
        app.show_settings_modal = true;
        app.settings_tab = 7;
        app.tmdb_key = state;
        assert!(app.tmdb_logo.is_none(), "logo decoded before the tab was drawn");
        let _ = run_frame(&ctx, size, vec![], |ctx| app.render_settings_modal(ctx));
        let first_id = app
            .tmdb_logo
            .as_ref()
            .expect("logo not decoded on the first draw of Informazioni")
            .id();
        let out = run_settled_frame(&ctx, size, |ctx| app.render_settings_modal(ctx));
        let tex = app.tmdb_logo.as_ref().expect("logo texture missing").clone();
        assert_eq!(tex.id(), first_id, "logo was decoded more than once");
        let top_texts = painted_texts(&out);
        assert!(
            top_texts.iter().any(|t| t == expected),
            "state sentence {expected:?} not painted: {top_texts:?}"
        );
        for other in all_states {
            if other != expected {
                assert!(
                    !top_texts.iter().any(|t| t == other),
                    "state sentence {other:?} painted while state is {expected:?}"
                );
            }
        }
        let colored = painted_text_colors(&out);
        let state_color = colored
            .iter()
            .find(|(t, _)| t == expected)
            .map(|(_, c)| *c)
            .expect("state sentence has no colour");
        assert_eq!(
            state_color,
            theme::TEXT_PRIMARY,
            "state sentence colour changed"
        );
        for (text, color) in &colored {
            if all_states.contains(&text.as_str()) {
                assert_ne!(
                    *color,
                    Color32::from_rgb(255, 120, 120),
                    "state sentence painted red"
                );
                assert_ne!(*color, crate::theme::ACCENT, "state sentence painted accent red");
            }
        }

        let bottom_out = scroll_to_last_line(&ctx, &mut app, size);
        let bottom_texts = painted_texts(&bottom_out);
        for other in all_states {
            if other != expected {
                assert!(
                    !bottom_texts.iter().any(|t| t == other),
                    "state sentence {other:?} painted while state is {expected:?}"
                );
            }
        }
        let mut seen = top_texts.clone();
        seen.extend(bottom_texts.iter().cloned());
        for required in [
            crate::tmdb::KEY_PURPOSE,
            crate::tmdb::KEY_WHERE,
            crate::tmdb::KEY_MEMORY,
            crate::tmdb::ATTRIBUTION,
            crate::tmdb::ATTRIBUTION_IT,
        ] {
            assert!(
                seen.iter().any(|t| t == required),
                "required Informazioni text missing: {required:?}; texts={seen:?}"
            );
        }
        let bottom_colored = painted_text_colors(&bottom_out);
        let muted_color = bottom_colored
            .iter()
            .find(|(t, _)| t == crate::tmdb::ATTRIBUTION_IT)
            .map(|(_, c)| *c)
            .expect("italian attribution has no colour");
        assert_eq!(
            muted_color,
            theme::TEXT_MUTED,
            "italian attribution not muted"
        );

        let meshes = painted_mesh_infos(&bottom_out, &ctx);
        let logos: Vec<&PaintedMeshInfo> =
            meshes.iter().filter(|m| m.name == "tmdb_logo").collect();
        assert_eq!(logos.len(), 1, "logo texture painted {} times", logos.len());
        let logo = logos[0];
        assert!(
            (logo.rect.width() - 108.0).abs() < 0.5,
            "logo width {} is not 108 points",
            logo.rect.width()
        );
        let ratio = logo.rect.height() / logo.rect.width();
        assert!(
            (ratio / (80.0_f32 / 616.0) - 1.0).abs() < 0.01,
            "logo ratio {ratio} differs from 616x80"
        );
        assert!(
            logo.rect.height() < 22.0,
            "logo height {} is not less prominent than the 22-point title",
            logo.rect.height()
        );
        assert!(
            logo.uv.min.x.abs() < 1e-3
                && logo.uv.min.y.abs() < 1e-3
                && (logo.uv.max.x - 1.0).abs() < 1e-3
                && (logo.uv.max.y - 1.0).abs() < 1e-3,
            "logo uv is not the whole texture: {:?}",
            logo.uv
        );
        assert!(
            logo.colors.iter().all(|c| *c == Color32::WHITE),
            "logo tint changed: {:?}",
            logo.colors
        );
        let meta_size = {
            let mgr = ctx.tex_manager();
            let guard = mgr.read();
            guard.meta(tex.id()).map(|m| m.size)
        };
        assert_eq!(meta_size, Some([616, 80]), "decoded logo size changed");
    }
}

fn settle_frames(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    timeout: Duration,
) -> egui::FullOutput {
    let deadline = Instant::now() + timeout;
    let mut quiet = 0;
    loop {
        let out = run_frame(ctx, size, vec![], |ctx| app.draw_frame(ctx));
        let all_done = {
            let wanted = app.images.wanted();
            wanted.iter().all(|job| {
                app.images.get(job.key.kind, &job.key.id).is_some()
                    || app.images.has_failed(job.key.kind, &job.key.id)
            })
        };
        let in_flight = app.images.in_flight();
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
            "images did not settle: in_flight={in_flight}"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn check_missing_notice_comes(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    label: &str,
) {
    let out = settle_frames(app, ctx, size, Duration::from_secs(20));
    assert!(app.images.had_gap(), "{label}: gap was not noted");
    let info = app
        .info_notice
        .as_ref()
        .unwrap_or_else(|| panic!("{label}: neutral notice was not set"));
    assert_eq!(
        info.0,
        crate::tmdb::MISSING_NOTICE,
        "{label}: wrong neutral notice text"
    );
    assert!(info.1 > Instant::now(), "{label}: notice expires right away");
    assert!(app.tmdb_notice_shown, "{label}: shown flag not set");
    assert!(
        painted_texts(&out)
            .iter()
            .any(|t| t == crate::tmdb::MISSING_NOTICE),
        "{label}: neutral notice was not painted"
    );
}

#[test]
fn test_tmdb_missing_notice_comes_for_banner_sheet_and_resume_gaps() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let base = server.base_url().to_string();
    let size = Vec2::new(1000.0, 760.0);

    // Banner without logo, with backdrop and poster present.
    {
        let mut app = home_app(
            &server,
            vec![("c0", "Film")],
            vec![("c0", vec![banner_without_logo(&base)])],
        );
        app.tmdb_key = TmdbKeyState::Missing;
        check_missing_notice_comes(&mut app, &ctx, size, "banner without logo");
        let item = app.catalog_rows.get("c0").unwrap()[0].clone();
        assert!(
            app.images.get(ImageKind::Backdrop, &item.id).is_some(),
            "banner backdrop should be present"
        );
        assert!(app.images.cannot_come(ImageKind::Logo, &item.id, &[]));
    }

    // Open detail sheet without logo, with backdrop and landscape addresses present.
    {
        let item = CatalogItem {
            id: "sheet_no_logo".into(),
            media_type: "movie".into(),
            name: "Film Scheda".into(),
            poster: Some(poster_url(&base, MOVIE_LOGO_WIDE)),
            backdrop: Some(backdrop_url(&base, MOVIE_LOGO_WIDE)),
            landscape: vec![thumb_url(&base, MOVIE_WITH_THUMB)],
            logo: None,
            ..Default::default()
        };
        let mut app = home_app(&server, vec![], vec![]);
        app.items_by_id.insert(item.id.clone(), item.clone());
        app.selected_item_id = Some(item.id.clone());
        app.show_detail_modal = true;
        app.tmdb_key = TmdbKeyState::Missing;
        check_missing_notice_comes(&mut app, &ctx, size, "sheet without logo");
        assert!(
            app.images.get(ImageKind::Backdrop, &item.id).is_some(),
            "sheet backdrop should be present"
        );
        assert!(!app.images.cannot_come(
            ImageKind::Backdrop,
            &item.id,
            item.backdrop.as_slice()
        ));
        assert!(!app.images.cannot_come(
            ImageKind::Landscape,
            &item.id,
            item.landscape.as_slice()
        ));
        assert!(app.images.cannot_come(
            ImageKind::Logo,
            &item.id,
            item.logo.as_slice()
        ));
    }

    // Resume card without landscape (MOVIE_NO_IMAGES), with another card's landscape present.
    {
        let no_land = CatalogItem {
            id: MOVIE_NO_IMAGES.into(),
            media_type: "movie".into(),
            name: "Senza Paesaggio".into(),
            ..Default::default()
        };
        let with_land = CatalogItem {
            id: "with_landscape".into(),
            media_type: "movie".into(),
            name: "Con Paesaggio".into(),
            landscape: vec![thumb_url(&base, MOVIE_WITH_THUMB)],
            ..Default::default()
        };
        let mut app = home_app(&server, vec![], vec![]);
        app.resume_items = vec![no_land.clone(), with_land.clone()];
        app.tmdb_key = TmdbKeyState::Missing;
        check_missing_notice_comes(&mut app, &ctx, size, "resume without landscape");
        assert!(
            app.images
                .get(ImageKind::Landscape, &with_land.id)
                .is_some(),
            "other resume card landscape should be present"
        );
        assert!(app.images.cannot_come(
            ImageKind::Landscape,
            &no_land.id,
            no_land.landscape.as_slice()
        ));
    }
}

#[test]
fn test_missing_notice_absent_when_pictures_present_or_only_poster_or_near_gap() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let base = server.base_url().to_string();

    // Everything in view is present.
    {
        let hero = CatalogItem {
            id: "all_present".into(),
            media_type: "movie".into(),
            name: "Tutto Presente".into(),
            poster: Some(poster_url(&base, MOVIE_LOGO_WIDE)),
            backdrop: Some(backdrop_url(&base, MOVIE_LOGO_WIDE)),
            logo: Some(logo_url(&base, MOVIE_LOGO_WIDE)),
            landscape: vec![thumb_url(&base, MOVIE_WITH_THUMB)],
            ..Default::default()
        };
        let resume = CatalogItem {
            id: "resume_present".into(),
            media_type: "movie".into(),
            name: "Continua Presente".into(),
            landscape: vec![thumb_url(&base, MOVIE_WITH_THUMB)],
            ..Default::default()
        };
        let mut app = home_app(
            &server,
            vec![("c0", "Film")],
            vec![("c0", vec![hero.clone()])],
        );
        app.resume_items = vec![resume.clone()];
        app.tmdb_key = TmdbKeyState::Missing;
        let out = settle_frames(&mut app, &ctx, Vec2::new(1000.0, 760.0), Duration::from_secs(20));
        assert!(app.images.get(ImageKind::Backdrop, &hero.id).is_some());
        assert!(app.images.get(ImageKind::Logo, &hero.id).is_some());
        assert!(
            app.images.get(ImageKind::Landscape, &resume.id).is_some(),
            "resume landscape not loaded"
        );
        assert!(!app.images.had_gap(), "gap noted with all pictures present");
        assert!(app.info_notice.is_none());
        assert!(!app.tmdb_notice_shown);
        assert!(!painted_texts(&out)
            .iter()
            .any(|t| t == crate::tmdb::MISSING_NOTICE));
    }

    // Only a poster in a catalog row is missing.
    {
        let row_hero = CatalogItem {
            id: "row_hero".into(),
            media_type: "movie".into(),
            name: "Eroe Riga".into(),
            poster: Some(poster_url(&base, MOVIE_LOGO_WIDE)),
            backdrop: Some(backdrop_url(&base, MOVIE_LOGO_WIDE)),
            logo: Some(logo_url(&base, MOVIE_LOGO_WIDE)),
            ..Default::default()
        };
        let missing_poster = CatalogItem {
            id: "row_missing_poster".into(),
            media_type: "movie".into(),
            name: "Senza Poster".into(),
            ..Default::default()
        };
        let mut app = home_app(
            &server,
            vec![("c0", "Film")],
            vec![("c0", vec![row_hero, missing_poster.clone()])],
        );
        app.tmdb_key = TmdbKeyState::Missing;
        let out = settle_frames(&mut app, &ctx, Vec2::new(1000.0, 1200.0), Duration::from_secs(20));
        assert!(
            app.images
                .cannot_come(ImageKind::Poster, &missing_poster.id, &[]),
            "row poster should be the missing picture"
        );
        assert!(
            painted_texts(&out).iter().any(|t| t == "Senza Poster"),
            "poster row card was not painted"
        );
        assert!(!app.images.had_gap(), "poster row gap must not be noted");
        assert!(app.info_notice.is_none());
        assert!(!app.tmdb_notice_shown);
    }

    // The gap is only in the near area of the resume row.
    {
        let missing_url = backdrop_url(&base, MOVIE_IMAGES_404);
        let present_url = thumb_url(&base, MOVIE_WITH_THUMB);
        let items: Vec<CatalogItem> = (0..5)
            .map(|i| CatalogItem {
                id: if i == 4 {
                    "near_missing".into()
                } else {
                    format!("near_present_{i}")
                },
                media_type: "movie".into(),
                name: format!("Vicino {i}"),
                landscape: vec![if i == 4 {
                    missing_url.clone()
                } else {
                    present_url.clone()
                }],
                ..Default::default()
            })
            .collect();
        let mut app = home_app(&server, vec![], vec![]);
        app.resume_items = items;
        app.tmdb_key = TmdbKeyState::Missing;
        let out = settle_frames(&mut app, &ctx, Vec2::new(900.0, 560.0), Duration::from_secs(20));
        assert!(
            app.images.has_failed(ImageKind::Landscape, "near_missing"),
            "near card picture was not attempted and failed"
        );
        assert!(app.images.cannot_come(
            ImageKind::Landscape,
            "near_missing",
            &[missing_url]
        ));
        assert!(!app.images.had_gap(), "gap noted from a near card only");
        assert!(app.info_notice.is_none());
        assert!(!painted_texts(&out)
            .iter()
            .any(|t| t == crate::tmdb::MISSING_NOTICE));
    }
}

#[test]
fn test_missing_notice_absent_with_start_screen_or_non_missing_states() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let ctx = egui::Context::default();
    let base = server.base_url().to_string();

    // Start screen up: no notice, even when a gap is recorded underneath.
    {
        let size = Vec2::new(1000.0, 760.0);
        let mut app = home_app(&server, vec![], vec![]);
        let item = CatalogItem {
            id: "start_item".into(),
            media_type: "movie".into(),
            name: "Avvio".into(),
            ..Default::default()
        };
        app.items_by_id.insert(item.id.clone(), item);
        app.resume_items = vec![CatalogItem {
            id: MOVIE_NO_IMAGES.into(),
            media_type: "movie".into(),
            name: "Senza Immagini".into(),
            ..Default::default()
        }];
        app.start_screen = Some(StartScreen::new("start_item".into(), "Avvio".into()));
        app.tmdb_key = TmdbKeyState::Missing;
        let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        assert!(app.start_screen.is_some(), "start screen should be up");
        // The start screen's wide picture notes its gap, but no notice is shown while it is up.
        assert!(app.images.had_gap());
        assert!(app.info_notice.is_none());
        assert!(!painted_texts(&out)
            .iter()
            .any(|t| t == crate::tmdb::MISSING_NOTICE));

        app.images.note_missing(ImageKind::Landscape, "start_item", &[]);
        let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        assert!(app.start_screen.is_some(), "start screen should still be up");
        assert!(app.images.had_gap(), "recorded gap was not finished");
        assert!(
            app.info_notice.is_none(),
            "notice shown while the start screen is up"
        );
        assert!(!painted_texts(&out)
            .iter()
            .any(|t| t == crate::tmdb::MISSING_NOTICE));
    }

    // NotRead, Unreadable and Present never raise the notice.
    for (state, label) in [
        (TmdbKeyState::NotRead, "NotRead"),
        (TmdbKeyState::Unreadable, "Unreadable"),
        (present_state(), "Present"),
    ] {
        let mut app = home_app(
            &server,
            vec![("c0", "Film")],
            vec![("c0", vec![banner_without_logo(&base)])],
        );
        app.tmdb_key = state;
        let out = settle_frames(&mut app, &ctx, Vec2::new(1000.0, 760.0), Duration::from_secs(20));
        assert!(app.images.had_gap(), "{label}: gap was not noted");
        assert!(app.info_notice.is_none(), "{label}: notice shown");
        assert!(!app.tmdb_notice_shown, "{label}: shown flag set");
        assert!(!painted_texts(&out)
            .iter()
            .any(|t| t == crate::tmdb::MISSING_NOTICE));
    }

    // A gap already there when the key turns out Missing still raises the notice
    // on the frame that processes the answer.
    {
        let size = Vec2::new(1000.0, 760.0);
        let mut app = home_app(
            &server,
            vec![("c0", "Film")],
            vec![("c0", vec![banner_without_logo(&base)])],
        );
        app.tmdb_key = TmdbKeyState::NotRead;
        let _ = settle_frames(&mut app, &ctx, size, Duration::from_secs(20));
        assert!(app.images.had_gap(), "gap should already be there");
        assert!(app.info_notice.is_none());
        app.tmdb_key = TmdbKeyState::Missing;
        let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        assert!(
            app.info_notice.is_some(),
            "notice did not come when Missing arrived after the gap"
        );
        let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        assert!(painted_texts(&out)
            .iter()
            .any(|t| t == crate::tmdb::MISSING_NOTICE));
    }
}

fn wait_login_ready(app: &mut StreamFastApp, ctx: &egui::Context) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        app.process_messages(ctx);
        if app.manifest.is_some()
            && !app.is_loading()
            && !app.profiles.is_empty()
            && (!app.resume_items.is_empty() || app.resume_error.is_some())
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "login did not finish: manifest={} loading={} profiles={} resume={}",
            app.manifest.is_some(),
            app.is_loading(),
            app.profiles.len(),
            app.resume_items.len()
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn set_home_item(app: &mut StreamFastApp, item: CatalogItem) {
    app.catalog_rows.clear();
    app.page_titles = PageTitles::default();
    app.items_by_id.clear();
    app.resume_items.clear();
    app.resume_error = None;
    let items = vec![item.clone()];
    app.page_titles.add(&items);
    app.items_by_id.insert(item.id.clone(), item.clone());
    app.catalog_rows.insert("c0".into(), items);
    app.manifest = Some(Manifest {
        id: "m".into(),
        name: "AIO".into(),
        version: "1.0".into(),
        description: None,
        logo: None,
        types: vec!["movie".into()],
        catalogs: vec![CatalogRef {
            media_type: "movie".into(),
            id: "c0".into(),
            name: "Film".into(),
        }],
        search_catalogs: Vec::new(),
    });
    app.manifest_loading = false;
    app.nav = NavFilter::Home;
    app.view = View::Browse;
    app.show_detail_modal = false;
    app.selected_item_id = None;
}

#[test]
fn test_missing_notice_once_per_app_start() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_tmdb_keys(TmdbKeys::None);
    let ctx = egui::Context::default();
    let base = server.base_url().to_string();
    let size = Vec2::new(1000.0, 760.0);
    let mut app = jellyfin_test_app(&server);
    app.connect(&ctx);
    wait_login_ready(&mut app, &ctx);
    wait_tmdb_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Missing));
    set_home_item(&mut app, banner_without_logo(&base));
    let out = settle_frames(&mut app, &ctx, size, Duration::from_secs(20));
    assert!(app.info_notice.is_some(), "notice was not shown the first time");
    assert!(app.tmdb_notice_shown);
    assert!(painted_texts(&out)
        .iter()
        .any(|t| t == crate::tmdb::MISSING_NOTICE));

    // Expire it without sleeping: the gap is still there, but it does not return.
    app.info_notice.as_mut().unwrap().1 = Instant::now();
    for _ in 0..3 {
        let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        assert!(app.images.had_gap(), "gap should still be there");
        assert!(app.info_notice.is_none(), "notice came back");
        assert!(!painted_texts(&out)
            .iter()
            .any(|t| t == crate::tmdb::MISSING_NOTICE));
    }

    // A new connect does not reset the once-per-start flag.
    app.connect(&ctx);
    wait_login_ready(&mut app, &ctx);
    wait_tmdb_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Missing));
    set_home_item(&mut app, banner_without_logo(&base));
    let _ = settle_frames(&mut app, &ctx, size, Duration::from_secs(20));
    assert!(app.tmdb_notice_shown, "flag reset by connect");
    assert!(app.images.had_gap(), "gap should be there after connect");
    assert!(app.info_notice.is_none(), "notice returned after connect");

    // Disconnetti and log in again: still no second notice.
    app.show_settings_modal = true;
    app.settings_tab = 5;
    click_button_text_pos(&ctx, size, "Disconnetti", |ctx| {
        app.render_settings_modal(ctx)
    });
    assert_eq!(app.tmdb_key, TmdbKeyState::NotRead);
    assert!(app.info_notice.is_none());
    assert_eq!(app.view, View::Login);
    app.connect(&ctx);
    wait_login_ready(&mut app, &ctx);
    wait_tmdb_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Missing));
    assert!(app.tmdb_notice_shown, "flag reset by Disconnetti and login");
    set_home_item(&mut app, banner_without_logo(&base));
    let _ = settle_frames(&mut app, &ctx, size, Duration::from_secs(20));
    assert!(app.images.had_gap(), "gap should be there after login");
    assert!(app.info_notice.is_none(), "notice returned after Disconnetti and login");
}

#[test]
fn test_neutral_notice_border_and_failed_notice_priority() {
    let ctx = egui::Context::default();
    let size = Vec2::new(1000.0, 700.0);
    let mut app = make_home_app(vec![], vec![]);
    let error = crate::theme::ERROR;
    let now = Instant::now();
    app.info_notice = Some((
        crate::tmdb::MISSING_NOTICE.to_string(),
        now + Duration::from_secs(10),
    ));
    app.notice = Some(("Errore di prova".to_string(), now + Duration::from_secs(10)));

    // With a failed-action notice up, only that one is drawn, with the error border.
    let _ = run_frame(&ctx, size, vec![], |ctx| app.render_notice(ctx));
    let out = run_frame(&ctx, size, vec![], |ctx| app.render_notice(ctx));
    let texts = painted_texts(&out);
    assert!(texts.iter().any(|t| t == "Errore di prova"));
    assert!(!texts
        .iter()
        .any(|t| t == crate::tmdb::MISSING_NOTICE));
    let strokes = painted_rect_strokes(&out);
    assert!(
        strokes.iter().any(|(_, c)| *c == error),
        "failed-action notice border is not ERROR: {strokes:?}"
    );
    assert!(!strokes.iter().any(|(_, c)| *c == theme::TEXT_MUTED));

    // After it ends, the neutral one comes with no border.
    app.notice.as_mut().unwrap().1 = Instant::now();
    let _ = run_frame(&ctx, size, vec![], |ctx| app.render_notice(ctx));
    let out = run_frame(&ctx, size, vec![], |ctx| app.render_notice(ctx));
    let texts = painted_texts(&out);
    assert!(texts
        .iter()
        .any(|t| t == crate::tmdb::MISSING_NOTICE));
    assert!(!texts.iter().any(|t| t == "Errore di prova"));
    let strokes = painted_rect_strokes(&out);
    assert!(
        strokes.is_empty(),
        "neutral notice must have no border: {strokes:?}"
    );
}

#[test]
fn test_informazioni_tab_with_present_state_never_paints_secrets() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    server.set_tmdb_keys(TmdbKeys::Both);
    let ctx = egui::Context::default();
    let mut app = jellyfin_test_app(&server);
    app.connect(&ctx);
    wait_tmdb_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
    app.show_settings_modal = true;
    app.settings_tab = 7;
    let out = run_settled_frame(&ctx, Vec2::new(900.0, 560.0), |ctx| {
        app.render_settings_modal(ctx)
    });
    let texts = painted_texts(&out);
    assert!(texts
        .iter()
        .any(|t| t == crate::tmdb::state_text(&app.tmdb_key)));
    for text in &texts {
        assert!(
            !text.contains(MOCK_TMDB_API_KEY),
            "painted text leaks the TMDB API key: {text:?}"
        );
        assert!(
            !text.contains(MOCK_TMDB_ACCESS_TOKEN),
            "painted text leaks the TMDB access token: {text:?}"
        );
    }
}
