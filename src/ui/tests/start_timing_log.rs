use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Vec2};

use crate::aiostreams::AioStreamsClient;
use crate::start_timing::StartTiming;
use crate::types::PlayerStatus;

use super::prepare_ahead::{pump_for, pump_until, PrepServer};
use super::*;

static LOG_SEQ: AtomicUsize = AtomicUsize::new(0);

fn log_dir(tag: &str) -> PathBuf {
    let n = LOG_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "streamfast_t20c2_log_{tag}_{}_{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

fn read_log(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn wait_log_where(path: &Path, mut cond: impl FnMut(&str) -> bool) -> String {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let text = read_log(path);
        if cond(&text) {
            return text;
        }
        if Instant::now() >= deadline {
            panic!("timeout waiting for log condition; content:\n{text}");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn complete_line_with(text: &str, needle: &str) -> bool {
    text.lines()
        .any(|line| line.contains(needle) && line.ends_with(" ms"))
}

fn line_ends_with(text: &str, suffix: &str) -> bool {
    text.lines().any(|line| line.ends_with(suffix))
}

fn messages(content: &str) -> Vec<&str> {
    content
        .lines()
        .skip(1)
        .map(|line| line.split_once(" ms  ").map_or(line, |(_, rest)| rest))
        .collect()
}

struct TimedApp {
    app: StreamFastApp,
    log: MockLog,
}

fn timed_app(base_url: &str, fail_open: bool) -> TimedApp {
    let log = MockLog::default();
    let status = Arc::new(Mutex::new(PlayerStatus::default()));
    let frames = Arc::new(Mutex::new(None));
    let mut player = MockPlayer::new(log.clone(), status, frames);
    player.fail_open = fail_open;
    let mut app = make_test_app(Box::new(player));
    app.base_url = base_url.to_string();
    app.uuid = "u-token-xyz".into();
    app.password = "p-secret-xyz".into();
    app.active_profile_id = Some("p1".into());
    app.auto_play_first_stream = false;
    app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
    TimedApp { app, log }
}

fn attach(t: &mut TimedApp, path: &Path, prepare_ahead: bool) {
    t.app.prepare_ahead = prepare_ahead;
    t.app.start_timing = StartTiming::to_file(path, prepare_ahead);
}

#[test]
fn sheet_to_first_picture_logs_lines_in_order_with_preparata_si() {
    let dir = log_dir("flow");
    let log_path = dir.join("tempi-avvio.log");
    let server = PrepServer::start(true, "http://127.0.0.1:1");
    let mut t = timed_app(&server.base_url, false);
    attach(&mut t, &log_path, true);
    t.app
        .items_by_id
        .insert("m1".into(), make_resume_card_item("m1", "movie", "Titolo Riservato"));
    let ctx = egui::Context::default();
    t.app.open_detail("m1".into(), &ctx);
    let status = PlayerStatus::default();
    let prepared = pump_until(&mut t.app, &ctx, &status, Duration::from_secs(7), |_| {
        complete_line_with(&read_log(&log_path), "preparazione finita: pronta")
    });
    assert!(prepared, "preparation did not finish:\n{}", read_log(&log_path));
    pump_for(&mut t.app, &ctx, &status, Duration::from_millis(80));

    click_text(&ctx, Vec2::new(1000.0, 900.0), "Riproduci", |ctx| {
        t.app.render_detail_modal(ctx)
    });
    assert!(t.app.show_versions_modal);
    click_text(&ctx, Vec2::new(1000.0, 900.0), "Versione m1", |ctx| {
        t.app.render_versions_modal(ctx)
    });
    assert_eq!(t.app.view, View::Player);
    let _ = t.app.poll_player(&ctx);
    *t.log.frame_shown.lock().unwrap() = true;
    let _ = t.app.poll_player(&ctx);

    let content = wait_log_where(&log_path, |text| {
        complete_line_with(text, "prima immagine dopo ")
    });
    let lines = messages(&content);
    assert_eq!(lines.len(), 11, "log:\n{content}");
    assert_eq!(lines[0], "scheda aperta");
    let pos = |needle: &str| {
        lines
            .iter()
            .position(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("missing {needle:?} in {lines:?}"))
    };
    let sheet = pos("scheda aperta");
    let asked = pos("versioni chieste (in anticipo)");
    let arrived = pos("versioni arrivate: 1, attesa ");
    let choice = pos("da preparare: versione 1, pronta per il server: non detto, segnata nel titolo: sì, indirizzo: riproduzione AIOStreams");
    let waiting = pos("non preparata: in attesa (pausa iniziale o limiti)");
    let started = pos("preparazione iniziata");
    let ready = pos("preparazione finita: pronta, durata ");
    let pressed = pos("Riproduci premuto: versioni già arrivate");
    let video = pos("video avviato: versione 1, indirizzo: riproduzione AIOStreams, preparata: sì, ripresa da metà: no");
    let opened = pos("file aperto dopo ");
    let picture = pos("prima immagine dopo ");
    assert!(sheet < asked, "log:\n{content}");
    assert!(asked < arrived, "log:\n{content}");
    assert!(arrived < choice, "log:\n{content}");
    assert!(choice < waiting, "log:\n{content}");
    assert!(waiting < started, "log:\n{content}");
    assert!(started < ready, "log:\n{content}");
    assert!(ready < pressed, "log:\n{content}");
    assert!(pressed < video, "log:\n{content}");
    assert!(video < opened, "log:\n{content}");
    assert!(opened < picture, "log:\n{content}");
    assert_eq!(content.matches("già chiesta poco fa").count(), 0);
    assert_eq!(
        content.matches("non preparata: in attesa (pausa iniziale o limiti)").count(),
        1
    );
    assert!(content.lines().next().unwrap().starts_with("--- StreamFast "));
    assert!(content.lines().next().unwrap().ends_with(", preparazione accesa ---"));

    for needle in [
        "http",
        "://",
        "127.0.0.1",
        "m1",
        "Titolo Riservato",
        "Versione m1",
        "Prep m1",
        "⚡",
        "u-token-xyz",
        "p-secret-xyz",
        "playback/",
    ] {
        assert!(!content.contains(needle), "log contains {needle:?}:\n{content}");
    }
    drop(t);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_version_not_ready_logs_choice_then_not_prepared() {
    let dir = log_dir("not_ready");
    let log_path = dir.join("tempi-avvio.log");
    let server = PrepServer::start(false, "http://127.0.0.1:1");
    let mut t = timed_app(&server.base_url, false);
    attach(&mut t, &log_path, true);
    t.app
        .items_by_id
        .insert("m1".into(), make_resume_card_item("m1", "movie", "Titolo Riservato"));
    let ctx = egui::Context::default();
    t.app.open_detail("m1".into(), &ctx);
    let status = PlayerStatus::default();
    let logged = pump_until(&mut t.app, &ctx, &status, Duration::from_secs(5), |_| {
        line_ends_with(&read_log(&log_path), "non preparata: non segnata pronta")
    });
    assert!(logged, "not-ready lines missing:\n{}", read_log(&log_path));
    pump_for(&mut t.app, &ctx, &status, Duration::from_millis(80));
    let content = read_log(&log_path);
    let lines = messages(&content);
    let choice = lines
        .iter()
        .position(|line| {
            line.contains(
                "da preparare: versione 1, pronta per il server: non detto, segnata nel titolo: no, indirizzo: riproduzione AIOStreams",
            )
        })
        .unwrap_or_else(|| panic!("missing choice line in {lines:?}"));
    let not_ready = lines
        .iter()
        .position(|line| line.contains("non preparata: non segnata pronta"))
        .unwrap_or_else(|| panic!("missing not-ready line in {lines:?}"));
    assert!(choice < not_ready, "log:\n{content}");
    assert_eq!(content.matches("da preparare:").count(), 1);
    assert_eq!(content.matches("non preparata: non segnata pronta").count(), 1);
    assert!(!content.contains("preparazione iniziata"), "log:\n{content}");
    drop(t);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn reopened_sheet_after_finished_preparation_logs_already_asked_then_preparata_si() {
    let dir = log_dir("reopen");
    let log_path = dir.join("tempi-avvio.log");
    let server = PrepServer::start(true, "http://127.0.0.1:1");
    let mut t = timed_app(&server.base_url, false);
    attach(&mut t, &log_path, true);
    t.app
        .items_by_id
        .insert("m1".into(), make_resume_card_item("m1", "movie", "Titolo Riservato"));
    let ctx = egui::Context::default();
    t.app.open_detail("m1".into(), &ctx);
    let status = PlayerStatus::default();
    let prepared = pump_until(&mut t.app, &ctx, &status, Duration::from_secs(7), |_| {
        complete_line_with(&read_log(&log_path), "preparazione finita: pronta")
    });
    assert!(prepared, "preparation did not finish:\n{}", read_log(&log_path));
    pump_for(&mut t.app, &ctx, &status, Duration::from_millis(80));

    t.app.show_detail_modal = false;
    pump_for(&mut t.app, &ctx, &status, Duration::from_millis(20));
    t.app.open_detail("m1".into(), &ctx);
    let reopened = pump_until(&mut t.app, &ctx, &status, Duration::from_secs(3), |_| {
        line_ends_with(&read_log(&log_path), "non preparata: già chiesta poco fa")
    });
    assert!(reopened, "reopen line missing:\n{}", read_log(&log_path));
    pump_for(&mut t.app, &ctx, &status, Duration::from_millis(80));
    let content = read_log(&log_path);
    assert_eq!(content.matches("non preparata: già chiesta poco fa").count(), 1);

    click_text(&ctx, Vec2::new(1000.0, 900.0), "Riproduci", |ctx| {
        t.app.render_detail_modal(ctx)
    });
    assert!(t.app.show_versions_modal);
    click_text(&ctx, Vec2::new(1000.0, 900.0), "Versione m1", |ctx| {
        t.app.render_versions_modal(ctx)
    });
    assert_eq!(t.app.view, View::Player);
    let content = wait_log_where(&log_path, |text| {
        line_ends_with(
            text,
            "video avviato: versione 1, indirizzo: riproduzione AIOStreams, preparata: sì, ripresa da metà: no",
        )
    });
    let lines = messages(&content);
    let already = lines
        .iter()
        .position(|line| line.contains("non preparata: già chiesta poco fa"))
        .unwrap_or_else(|| panic!("missing already-asked line in {lines:?}"));
    let video = lines
        .iter()
        .position(|line| {
            line.contains(
                "video avviato: versione 1, indirizzo: riproduzione AIOStreams, preparata: sì, ripresa da metà: no",
            )
        })
        .unwrap_or_else(|| panic!("missing video line in {lines:?}"));
    assert!(already < video, "log:\n{content}");
    assert_eq!(content.matches("non preparata: già chiesta poco fa").count(), 1);
    drop(t);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn another_version_logs_preparata_no() {
    let dir = log_dir("other_version");
    let log_path = dir.join("tempi-avvio.log");
    let server = PrepServer::start(true, "http://127.0.0.1:1");
    let mut t = timed_app(&server.base_url, false);
    attach(&mut t, &log_path, true);
    let first_url = format!(
        "{}/api/v1/debrid/playback/a/b/c/d/one.mkv",
        server.base_url
    );
    let second_url = format!(
        "{}/api/v1/debrid/playback/a/b/c/d/two.mkv",
        server.base_url
    );
    let first = crate::aiostreams::parse_stream_metadata("⚡ v1", "Versione Uno", &first_url);
    let second = crate::aiostreams::parse_stream_metadata("⚡ v2", "Versione Due", &second_url);
    t.app
        .streams_cache
        .insert("m1".into(), vec![first, second]);
    t.app
        .items_by_id
        .insert("m1".into(), make_resume_card_item("m1", "movie", "Titolo Riservato"));
    let ctx = egui::Context::default();
    t.app.open_detail("m1".into(), &ctx);
    let status = PlayerStatus::default();
    let prepared = pump_until(&mut t.app, &ctx, &status, Duration::from_secs(7), |_| {
        complete_line_with(&read_log(&log_path), "preparazione finita: pronta")
    });
    assert!(prepared, "preparation did not finish:\n{}", read_log(&log_path));

    click_text(&ctx, Vec2::new(1000.0, 900.0), "Riproduci", |ctx| {
        t.app.render_detail_modal(ctx)
    });
    assert!(t.app.show_versions_modal);
    click_text(&ctx, Vec2::new(1000.0, 900.0), "Versione Due", |ctx| {
        t.app.render_versions_modal(ctx)
    });
    assert_eq!(t.app.view, View::Player);
    let content = wait_log_where(&log_path, |text| {
        line_ends_with(
            text,
            "video avviato: versione 2, indirizzo: riproduzione AIOStreams, preparata: no, ripresa da metà: no",
        )
    });
    assert!(
        content.contains(
            "video avviato: versione 2, indirizzo: riproduzione AIOStreams, preparata: no, ripresa da metà: no"
        ),
        "log:\n{content}"
    );
    drop(t);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn setting_off_logs_preparata_spenta() {
    let dir = log_dir("off");
    let log_path = dir.join("tempi-avvio.log");
    let server = PrepServer::start(true, "http://127.0.0.1:1");
    let mut t = timed_app(&server.base_url, false);
    attach(&mut t, &log_path, false);
    t.app
        .items_by_id
        .insert("m1".into(), make_resume_card_item("m1", "movie", "Titolo Riservato"));
    let ctx = egui::Context::default();
    t.app.open_detail("m1".into(), &ctx);
    click_text(&ctx, Vec2::new(1000.0, 900.0), "Riproduci", |ctx| {
        t.app.render_detail_modal(ctx)
    });
    let status = PlayerStatus::default();
    let arrived = pump_until(&mut t.app, &ctx, &status, Duration::from_secs(5), |app| {
        !app.streams.is_empty()
    });
    assert!(arrived, "list did not arrive:\n{}", read_log(&log_path));
    click_text(&ctx, Vec2::new(1000.0, 900.0), "Versione m1", |ctx| {
        t.app.render_versions_modal(ctx)
    });
    assert_eq!(t.app.view, View::Player);
    let content = wait_log_where(&log_path, |text| {
        line_ends_with(
            text,
            "video avviato: versione 1, indirizzo: riproduzione AIOStreams, preparata: spenta, ripresa da metà: no",
        )
    });
    assert!(
        content.contains(
            "video avviato: versione 1, indirizzo: riproduzione AIOStreams, preparata: spenta, ripresa da metà: no"
        ),
        "log:\n{content}"
    );
    assert!(content
        .lines()
        .next()
        .unwrap()
        .ends_with(", preparazione spenta ---"));
    let lines = messages(&content);
    assert!(lines.contains(&"Riproduci premuto: versioni da chiedere"), "{lines:?}");
    assert!(lines.contains(&"versioni chieste (da Riproduci)"), "{lines:?}");
    assert!(
        lines.iter().any(|line| line.starts_with("versioni arrivate: 1, attesa ")),
        "{lines:?}"
    );
    drop(t);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn list_error_logs_versioni_non_arrivate_errore() {
    let dir = log_dir("list_error");
    let log_path = dir.join("tempi-avvio.log");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let mut t = timed_app(&format!("http://{addr}"), false);
    attach(&mut t, &log_path, false);
    t.app
        .items_by_id
        .insert("m1".into(), make_resume_card_item("m1", "movie", "Titolo Riservato"));
    let ctx = egui::Context::default();
    t.app.open_detail("m1".into(), &ctx);
    click_text(&ctx, Vec2::new(1000.0, 900.0), "Riproduci", |ctx| {
        t.app.render_detail_modal(ctx)
    });
    let status = PlayerStatus::default();
    let failed = pump_until(&mut t.app, &ctx, &status, Duration::from_secs(8), |_| {
        complete_line_with(&read_log(&log_path), "versioni non arrivate: errore, attesa ")
    });
    assert!(failed, "list error not logged:\n{}", read_log(&log_path));
    let content = read_log(&log_path);
    assert!(
        content
            .lines()
            .any(|line| line.contains("versioni non arrivate: errore, attesa ")
                && line.ends_with(" ms")),
        "log:\n{content}"
    );
    assert!(content.contains("Riproduci premuto: versioni da chiedere"), "log:\n{content}");
    assert!(content.contains("versioni chieste (da Riproduci)"), "log:\n{content}");
    drop(t);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn player_error_logs_errore_del_player() {
    let dir = log_dir("player_error");
    let log_path = dir.join("tempi-avvio.log");
    let server = PrepServer::start(true, "http://127.0.0.1:1");
    let mut t = timed_app(&server.base_url, true);
    attach(&mut t, &log_path, false);
    t.app
        .items_by_id
        .insert("m1".into(), make_resume_card_item("m1", "movie", "Titolo Riservato"));
    let ctx = egui::Context::default();
    t.app.open_detail("m1".into(), &ctx);
    click_text(&ctx, Vec2::new(1000.0, 900.0), "Riproduci", |ctx| {
        t.app.render_detail_modal(ctx)
    });
    let status = PlayerStatus::default();
    let arrived = pump_until(&mut t.app, &ctx, &status, Duration::from_secs(5), |app| {
        !app.streams.is_empty()
    });
    assert!(arrived, "list did not arrive:\n{}", read_log(&log_path));
    click_text(&ctx, Vec2::new(1000.0, 900.0), "Versione m1", |ctx| {
        t.app.render_versions_modal(ctx)
    });
    assert_eq!(t.app.view, View::Player);
    assert!(t.app.player_error.is_some());
    let _ = t.app.poll_player(&ctx);
    let content = wait_log_where(&log_path, |text| {
        complete_line_with(text, "errore del player dopo ")
    });
    assert!(
        content
            .lines()
            .any(|line| line.contains("errore del player dopo ") && line.ends_with(" ms")),
        "log:\n{content}"
    );
    assert!(
        content.contains("video avviato: versione 1, indirizzo: riproduzione AIOStreams, preparata: spenta, ripresa da metà: no"),
        "log:\n{content}"
    );
    drop(t);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn default_test_app_has_no_recorder() {
    let log = MockLog::default();
    let status = Arc::new(Mutex::new(PlayerStatus::default()));
    let frames = Arc::new(Mutex::new(None));
    let app = make_test_app(Box::new(MockPlayer::new(log, status, frames)));
    assert!(app.start_timing.is_off());
}

#[cfg(not(feature = "timing-log"))]
#[test]
fn normal_build_without_feature_has_no_recorder() {
    assert!(build_start_timing(AppMode::Normal, true).is_off());
    assert!(build_start_timing(AppMode::Normal, false).is_off());
}
