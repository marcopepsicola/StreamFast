use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::mock_jellyfin::{
    MockJellyfinServer, EPISODE_WITH_IMAGE, MOVIE_LOGO_WIDE, MOVIE_NO_IMAGES, MOVIE_WITH_THUMB,
    MOCK_TMDB_ACCESS_TOKEN, MOCK_TMDB_API_KEY,
};
use super::image_timing::{
    in_view_texture_ids, jellyfin_test_app, texture_kind, texture_name, wait_image_cache_files,
    TextureKind, FRAME_INTERVAL,
};
use super::*;

const USER1_ID: &str = "b1000000000000000000000000000001";
const USER2_ID: &str = "b1000000000000000000000000000002";
const MARCO: &str = "Marco";
const GIULIA: &str = "Giulia";
const FIRST_CATALOG: &str = "catalogo-film-01";
const FIRST_CATALOG_NAME: &str = "Film d'Azione";

pub(super) fn new_ctx() -> egui::Context {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    ctx
}

pub(super) fn temp_dir(name: &str) -> PathBuf {
    image_cache_test_dir(name)
}

pub(super) fn account_of(app: &StreamFastApp) -> String {
    saved_home::account_key(&app.base_url, &app.uuid)
}

pub(super) fn resume_owner(app: &StreamFastApp, profile_id: &str) -> String {
    title_index::owner_key(&app.base_url, &app.uuid, profile_id)
}

/// Tall enough that the banner, "Continua a guardare" and the first catalog row are in view.
pub(super) fn screen_size() -> Vec2 {
    Vec2::new(1240.0, 1500.0)
}

pub(super) fn frame(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    run_frame(ctx, screen_size(), events, |ctx| app.draw_frame(ctx))
}

pub(super) fn frames_until(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    timeout: Duration,
    mut cond: impl FnMut(&StreamFastApp) -> bool,
) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        let _ = frame(app, ctx, Vec::new());
        if cond(app) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(FRAME_INTERVAL);
    }
}

pub(super) fn painted_texts(out: &egui::FullOutput) -> Vec<String> {
    let (_, texts) = collect_output(out);
    texts.into_iter().map(|t| t.text).collect()
}

pub(super) fn delta_texture_names(ctx: &egui::Context, out: &egui::FullOutput) -> Vec<String> {
    out.textures_delta
        .set
        .iter()
        .map(|(id, _)| texture_name(ctx, *id))
        .collect()
}

/// All text painted and all textures uploaded over `frames` frames.
pub(super) struct Painted {
    pub(super) texts: Vec<String>,
    pub(super) textures: Vec<String>,
    pub(super) in_view_textures: Vec<String>,
}

pub(super) fn paint_frames(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    frames: usize,
) -> Painted {
    let mut painted = Painted {
        texts: Vec::new(),
        textures: Vec::new(),
        in_view_textures: Vec::new(),
    };
    let screen = Rect::from_min_size(Pos2::ZERO, screen_size());
    for _ in 0..frames {
        let out = frame(app, ctx, Vec::new());
        painted.texts.extend(painted_texts(&out));
        painted.textures.extend(delta_texture_names(ctx, &out));
        for id in in_view_texture_ids(&out, screen) {
            let name = texture_name(ctx, id);
            if name != "egui_font_texture" && !painted.in_view_textures.contains(&name) {
                painted.in_view_textures.push(name);
            }
        }
        thread::sleep(FRAME_INTERVAL);
    }
    painted
}

/// Moves to the text, presses and releases: a real click on the next three frames.
pub(super) fn click_painted_text(app: &mut StreamFastApp, ctx: &egui::Context, label: &str) {
    let out = frame(app, ctx, Vec::new());
    let (_, texts) = collect_output(&out);
    // Skip the top bar (it can paint the same profile name as a tile).
    let pos = texts
        .iter()
        .find(|t| t.text == label && t.rect.min.y >= theme::TOP_BAR_HEIGHT)
        .unwrap_or_else(|| panic!("testo {label:?} non dipinto nella pagina"))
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
    let _ = frame(
        app,
        ctx,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
}

/// An app reopened on `dir`: profiles and saved Home come from disk, like `build` does.
pub(super) fn reopened_app(server: &MockJellyfinServer, dir: &Path) -> StreamFastApp {
    let mut app = jellyfin_test_app(server);
    app.profile_picked = false;
    app.view = View::Profiles;
    app.catalogs_dir = Some(dir.to_path_buf());
    app.image_cache = Some(Arc::new(ImageCache::new(dir.to_path_buf())));
    app.watch_store = Some(WatchStore::open(dir.to_path_buf()));
    app.profiles = cache::load_profiles_in(dir);
    app.profiles_from_disk = !app.profiles.is_empty();
    app.profiles_account = Some(account_of(&app));
    app
}

pub(super) fn upload_profile_textures(app: &mut StreamFastApp, ctx: &egui::Context) {
    for p in &app.profiles {
        if let Some(ref img) = p.avatar_rgba {
            let tex = texture_from_rgba(ctx, &format!("avatar_{}", p.id), img);
            app.profile_textures.insert(p.id.clone(), tex);
        }
    }
}

pub(super) fn has_picture(app: &StreamFastApp, item_id: &str) -> bool {
    app.images.get(ImageKind::Poster, item_id).is_some()
        || app.images.get(ImageKind::Logo, item_id).is_some()
}

/// First opening: loads Home, resume and images, and waits for the saved files.
pub(super) fn first_session(server: &MockJellyfinServer, dir: &Path) -> StreamFastApp {
    let ctx = new_ctx();
    let mut app = jellyfin_test_app(server);
    app.catalogs_dir = Some(dir.to_path_buf());
    app.image_cache = Some(Arc::new(ImageCache::new(dir.to_path_buf())));
    app.watch_store = Some(WatchStore::open(dir.to_path_buf()));
    app.connect(&ctx);
    let account = account_of(&app);
    let owner = resume_owner(&app, USER1_ID);
    let saved = frames_until(&mut app, &ctx, Duration::from_secs(20), |a| {
        a.manifest.is_some()
            && !a.is_loading()
            && !a.resume_items.is_empty()
            && a.catalogs_saver.is_none()
            && saved_home::load_catalogs_in(dir, &account).is_some()
            && !saved_home::load_resume_in(dir, &owner).is_empty()
    });
    assert!(
        saved,
        "prima sessione non salvata entro 20 s ({}): manifest={} loading={} resume={} saver={} cat={} res={} home={:?} err={:?}",
        dir.display(),
        app.manifest.is_some(),
        app.is_loading(),
        app.resume_items.len(),
        app.catalogs_saver.is_some(),
        saved_home::load_catalogs_in(dir, &account).is_some(),
        !saved_home::load_resume_in(dir, &owner).is_empty(),
        std::fs::read_dir(dir.join("home")).map(|d| d.flatten().map(|e| e.file_name()).collect::<Vec<_>>()),
        app.error_text,
    );
    // Let the images in the Home download into the disk cache.
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(1200) {
        let _ = frame(&mut app, &ctx, Vec::new());
        thread::sleep(FRAME_INTERVAL);
    }
    wait_image_cache_files(dir);
    assert!(app.catalogs_saver.is_none());
    app
}

#[test]
fn saved_home_paints_from_disk_then_changed_catalog_arrives_and_is_saved() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let dir = temp_dir("saved_hold");
    let first = first_session(&server, &dir);
    let first_hero_first = first
        .catalog_rows
        .get(FIRST_CATALOG)
        .and_then(|r| r.first())
        .map(|it| (it.id.clone(), it.name.clone()))
        .expect("first catalog row");
    let first_hero_id = first_hero_first.0;
    let first_hero_name = first_hero_first.1;
    drop(first);

    // Second app on the same folder; the server answers nothing until released.
    server.clear_requests();
    server.set_hold_answers(true);
    let ctx = new_ctx();
    let mut app = reopened_app(&server, &dir);
    upload_profile_textures(&mut app, &ctx);
    app.connect(&ctx);

    let first_frames = paint_frames(&mut app, &ctx, 4);
    assert!(
        first_frames.texts.iter().any(|t| t == MARCO),
        "profilo dal disco non dipinto nei primi frame: {:?}",
        first_frames.texts
    );
    assert!(app.home_from_disk, "la Home salvata deve essere in memoria");

    click_painted_text(&mut app, &ctx, MARCO);
    assert_eq!(app.view, View::Browse, "il clic sul profilo apre la Home");

    let mut painted = paint_frames(&mut app, &ctx, 12);
    // The disk images arrive from worker threads; keep painting a little.
    for _ in 0..40 {
        let more = paint_frames(&mut app, &ctx, 1);
        painted.texts.extend(more.texts);
        painted.textures.extend(more.textures);
        for name in more.in_view_textures {
            if !painted.in_view_textures.contains(&name) {
                painted.in_view_textures.push(name);
            }
        }
        let has_poster = painted
            .in_view_textures
            .iter()
            .any(|n| texture_kind(n) == TextureKind::Poster);
        if has_poster && painted.texts.iter().any(|t| t == "Continua a guardare") {
            break;
        }
        thread::sleep(FRAME_INTERVAL);
    }

    let requests = server.requests();
    assert!(!requests.is_empty(), "richieste partite verso il server");
    assert!(
        requests.iter().all(|r| r.answered_at.is_none()),
        "il server non deve aver risposto a nulla"
    );

    let hero = app.hero_item().expect("hero dalla Home salvata");
    let logo_name = format!("logo_{}", hero.id);
    assert!(
        painted.texts.iter().any(|t| t == &hero.name)
            || painted.textures.iter().any(|n| n == &logo_name),
        "né il titolo né il logo del banner dipinti: {:?}",
        painted.textures
    );
    assert!(
        painted.texts.iter().any(|t| t == "Continua a guardare"),
        "Continua a guardare non dipinto dal disco"
    );
    assert!(
        painted
            .texts
            .iter()
            .chain(painted.in_view_textures.iter())
            .any(|t| t == FIRST_CATALOG_NAME),
        "nome della prima riga non dipinto: {:?}",
        painted.texts
    );
    assert!(
        painted
            .in_view_textures
            .iter()
            .any(|n| texture_kind(n) == TextureKind::Poster)
            || painted
                .textures
                .iter()
                .any(|n| texture_kind(n) == TextureKind::Poster),
        "nessuna texture di poster dal disco: in vista {:?}, caricate {:?}",
        painted.in_view_textures,
        painted.textures
    );

    // The answers arrive with a changed catalog.
    server.set_catalog_changed(true);
    server.set_hold_answers(false);
    let account = account_of(&app);
    let changed = frames_until(&mut app, &ctx, Duration::from_secs(20), |a| {
        a.saved_rows.is_empty()
            && !a.is_loading()
            && a.catalogs_saver.is_none()
            && saved_home::load_catalogs_in(&dir, &account).is_some_and(|s| {
                s.rows
                    .get(FIRST_CATALOG)
                    .and_then(|r| r.first())
                    .is_some_and(|it| it.name == format!("{first_hero_name} 1"))
            })
    });
    assert!(changed, "riga cambiata non arrivata o non salvata");
    let new_id = format!("{first_hero_id}-copy1");
    let new_name = format!("{first_hero_name} 1");
    assert_eq!(
        app.catalog_rows[FIRST_CATALOG][0].name, new_name,
        "la riga in memoria deve avere i nuovi titoli"
    );
    let new_picture = frames_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        has_picture(a, &new_id)
    });
    assert!(new_picture, "la riga non carica le immagini dei nuovi titoli");

    // The next opening finds them on disk.
    server.set_hold_answers(true);
    let ctx2 = new_ctx();
    let mut app2 = reopened_app(&server, &dir);
    upload_profile_textures(&mut app2, &ctx2);
    app2.connect(&ctx2);
    let shown = paint_frames(&mut app2, &ctx2, 3);
    assert!(shown.texts.iter().any(|t| t == MARCO));
    click_painted_text(&mut app2, &ctx2, MARCO);
    assert_eq!(
        app2.catalog_rows[FIRST_CATALOG][0].name, new_name,
        "la riapertura non trova i nuovi titoli sul disco"
    );
    let disk_picture = frames_until(&mut app2, &ctx2, Duration::from_secs(10), |a| {
        has_picture(a, &new_id)
    });
    assert!(
        disk_picture,
        "le immagini dei nuovi titoli non vengono dal disco"
    );
    server.set_hold_answers(false);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_profiles_see_only_their_own_continue_watching() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    server.set_profile_resume(USER1_ID, &[MOVIE_WITH_THUMB]);
    server.set_profile_resume(USER2_ID, &[EPISODE_WITH_IMAGE]);
    let dir = temp_dir("two_profiles");
    let first = first_session(&server, &dir);
    drop(first);
    let owner_marco = title_index::owner_key(
        &server.base_url().to_string(),
        "mock-user-uuid-1",
        USER1_ID,
    );

    // Giulia has no saved list yet: with the server silent nothing is shown.
    server.clear_requests();
    server.set_hold_answers(true);
    let ctx = new_ctx();
    let mut app = reopened_app(&server, &dir);
    upload_profile_textures(&mut app, &ctx);
    app.connect(&ctx);
    let _ = paint_frames(&mut app, &ctx, 3);
    click_painted_text(&mut app, &ctx, GIULIA);
    let quiet = paint_frames(&mut app, &ctx, 8);
    assert_eq!(app.active_profile_id.as_deref(), Some(USER2_ID));
    assert!(app.home_from_disk, "la Home viene ancora dal disco");
    assert!(
        app.resume_items.is_empty(),
        "Giulia non aveva una lista salvata: {:?}",
        app.resume_items.iter().map(|i| i.id.clone()).collect::<Vec<_>>()
    );
    assert!(
        !quiet.texts.iter().any(|t| t == "Continua a guardare"),
        "senza lista salvata e senza risposta non deve comparire Continua a guardare"
    );
    assert!(
        server.requests().iter().all(|r| r.answered_at.is_none()),
        "il server non deve aver risposto a nulla"
    );

    // Once the server answers, Giulia's list arrives and is saved.
    server.set_hold_answers(false);
    let owner_giulia = title_index::owner_key(
        &server.base_url().to_string(),
        "mock-user-uuid-1",
        USER2_ID,
    );
    let arrived = frames_until(&mut app, &ctx, Duration::from_secs(20), |a| {
        a.resume_items.len() == 1
            && a.resume_items[0].id == EPISODE_WITH_IMAGE
            && a.catalogs_saver.is_none()
            && saved_home::load_resume_in(&dir, &owner_giulia)
                .iter()
                .any(|it| it.id == EPISODE_WITH_IMAGE)
    });
    assert!(
        arrived,
        "la lista di Giulia non è arrivata o non è stata salvata"
    );
    let shown = paint_frames(&mut app, &ctx, 4);
    assert!(shown.texts.iter().any(|t| t == "Continua a guardare"));
    assert!(app.images.get(ImageKind::Landscape, EPISODE_WITH_IMAGE).is_some());
    assert!(app.images.get(ImageKind::Landscape, MOVIE_WITH_THUMB).is_none());
    drop(app);

    // At reopening, each profile sees only its own saved list.
    server.clear_requests();
    server.set_hold_answers(true);
    let ctx_marco = new_ctx();
    let mut marco = reopened_app(&server, &dir);
    upload_profile_textures(&mut marco, &ctx_marco);
    marco.connect(&ctx_marco);
    let _ = paint_frames(&mut marco, &ctx_marco, 3);
    click_painted_text(&mut marco, &ctx_marco, MARCO);
    let painted_marco = paint_frames(&mut marco, &ctx_marco, 8);
    let marco_ids: Vec<String> = marco.resume_items.iter().map(|i| i.id.clone()).collect();
    assert_eq!(marco_ids, vec![MOVIE_WITH_THUMB.to_string()]);
    assert!(painted_marco
        .texts
        .iter()
        .any(|t| t == "Continua a guardare"));
    assert!(
        marco.images.get(ImageKind::Landscape, MOVIE_WITH_THUMB).is_some(),
        "la carta di Marco non è dipinta"
    );
    assert!(
        marco.images.get(ImageKind::Landscape, EPISODE_WITH_IMAGE).is_none(),
        "la carta di Giulia è dipinta nella Home di Marco"
    );
    assert!(
        saved_home::load_resume_in(&dir, &owner_marco)
            .iter()
            .any(|it| it.id == MOVIE_WITH_THUMB)
    );
    assert!(
        server.requests().iter().all(|r| r.answered_at.is_none()),
        "il server non deve aver risposto a nulla"
    );
    drop(marco);

    let ctx_giulia = new_ctx();
    let mut giulia = reopened_app(&server, &dir);
    upload_profile_textures(&mut giulia, &ctx_giulia);
    giulia.connect(&ctx_giulia);
    let _ = paint_frames(&mut giulia, &ctx_giulia, 3);
    click_painted_text(&mut giulia, &ctx_giulia, GIULIA);
    let painted_giulia = paint_frames(&mut giulia, &ctx_giulia, 8);
    let giulia_ids: Vec<String> = giulia.resume_items.iter().map(|i| i.id.clone()).collect();
    assert_eq!(giulia_ids, vec![EPISODE_WITH_IMAGE.to_string()]);
    assert!(painted_giulia
        .texts
        .iter()
        .any(|t| t == "Continua a guardare"));
    assert!(
        giulia.images.get(ImageKind::Landscape, EPISODE_WITH_IMAGE).is_some(),
        "la carta di Giulia non è dipinta"
    );
    assert!(
        giulia.images.get(ImageKind::Landscape, MOVIE_WITH_THUMB).is_none(),
        "la carta di Marco è dipinta nella Home di Giulia"
    );
    server.set_hold_answers(false);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_accounts_never_see_each_others_rows() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    server.set_profile_resume(USER1_ID, &[MOVIE_WITH_THUMB]);
    server.set_profile_resume(USER2_ID, &[MOVIE_NO_IMAGES]);
    let dir = temp_dir("two_accounts");
    let first = first_session(&server, &dir);
    drop(first);

    // Another account (other uuid) opens the same folder while the server answers nothing.
    server.clear_requests();
    server.set_hold_answers(true);
    let ctx = new_ctx();
    let mut app = jellyfin_test_app(&server);
    app.uuid = "mock-user-uuid-2".into();
    app.password = "mock-user-pass-2".into();
    app.active_profile_id = Some(USER2_ID.into());
    app.view = View::Browse;
    app.profile_picked = true;
    app.catalogs_dir = Some(dir.clone());
    app.image_cache = Some(Arc::new(ImageCache::new(dir.clone())));
    app.watch_store = Some(WatchStore::open(dir.clone()));
    app.profiles = cache::load_profiles_in(&dir);
    app.profiles_account = Some(account_of(&app));
    app.connect(&ctx);
    let quiet = paint_frames(&mut app, &ctx, 8);
    assert!(app.manifest.is_none(), "nessuna Home salvata per quest'altro account");
    assert!(app.catalog_rows.is_empty());
    assert!(app.resume_items.is_empty());
    assert!(!app.home_from_disk);
    assert!(!quiet.texts.iter().any(|t| t == FIRST_CATALOG_NAME));
    assert!(!quiet.texts.iter().any(|t| t == "Continua a guardare"));
    assert!(server.requests().iter().all(|r| r.answered_at.is_none()));

    // With the answers, this account gets its own rows from the server.
    server.set_hold_answers(false);
    let loaded = frames_until(&mut app, &ctx, Duration::from_secs(20), |a| {
        a.manifest.is_some()
            && !a.is_loading()
            && a.resume_items.len() == 1
            && a.resume_items[0].id == MOVIE_NO_IMAGES
    });
    assert!(loaded, "Home del secondo account non caricata dal server");
    let first_item = &app.catalog_rows[FIRST_CATALOG][0];
    assert_eq!(first_item.name, "L'Orizzonte di Valdoro");
    assert!(
        !first_item.id.contains("-copy"),
        "righe dell'altro account trovate: {}",
        first_item.id
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn broken_saved_files_load_like_an_empty_folder() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    server.set_profile_resume(USER1_ID, &[MOVIE_WITH_THUMB]);
    let dir = temp_dir("broken");
    let first = first_session(&server, &dir);
    let first_rows: Vec<String> = first.catalog_rows[FIRST_CATALOG]
        .iter()
        .map(|it| it.id.clone())
        .collect();
    drop(first);
    let mut corrupted = 0;
    for entry in std::fs::read_dir(dir.join("home")).unwrap().flatten() {
        std::fs::write(entry.path(), b"{ not json").unwrap();
        corrupted += 1;
    }
    assert!(
        corrupted >= 2,
        "catalogo e resume attesi sul disco: {corrupted} file"
    );
    std::fs::write(dir.join("profiles.json"), b"{ not json").unwrap();
    std::fs::write(dir.join("catalogs.json"), b"{ not json").unwrap();

    let ctx = new_ctx();
    let mut app = reopened_app(&server, &dir);
    upload_profile_textures(&mut app, &ctx);
    app.connect(&ctx);
    let ready = frames_until(&mut app, &ctx, Duration::from_secs(20), |a| {
        a.manifest.is_some() && !a.is_loading() && !a.profiles.is_empty()
    });
    assert!(ready, "caricamento normale non riuscito con file rotti");
    assert!(!app.home_from_disk, "nessuna Home rotta mostrata come salvata");
    assert!(!app.profiles_from_disk);
    assert_eq!(app.view, View::Profiles);
    let names: Vec<String> = app.profiles.iter().map(|p| p.name.clone()).collect();
    assert_eq!(names, vec![MARCO.to_string(), GIULIA.to_string()]);
    click_painted_text(&mut app, &ctx, MARCO);
    assert_eq!(app.view, View::Browse);
    // Catalog rows and the resume list arrive in separate server messages.
    let loaded = frames_until(&mut app, &ctx, Duration::from_secs(20), |a| {
        a.catalog_rows
            .get(FIRST_CATALOG)
            .is_some_and(|r| !r.is_empty())
            && a.resume_items.iter().any(|it| it.id == MOVIE_WITH_THUMB)
    });
    assert!(loaded, "righe o lista resume dal server non caricate");
    assert!(app.resume_items.iter().any(|it| it.id == MOVIE_WITH_THUMB));

    // The same server on an empty folder gives the same result.
    let empty = temp_dir("broken_empty");
    let ctx2 = new_ctx();
    let mut control = reopened_app(&server, &empty);
    control.connect(&ctx2);
    let ready2 = frames_until(&mut control, &ctx2, Duration::from_secs(20), |a| {
        a.manifest.is_some() && !a.is_loading() && !a.profiles.is_empty()
    });
    assert!(ready2);
    click_painted_text(&mut control, &ctx2, MARCO);
    let loaded2 = frames_until(&mut control, &ctx2, Duration::from_secs(20), |a| {
        a.catalog_rows
            .get(FIRST_CATALOG)
            .is_some_and(|r| !r.is_empty())
            && a.resume_items.iter().any(|it| it.id == MOVIE_WITH_THUMB)
    });
    assert!(loaded2);
    let ids = |a: &StreamFastApp| -> Vec<String> {
        a.resume_items.iter().map(|i| i.id.clone()).collect()
    };
    assert_eq!(ids(&app), ids(&control));
    assert_eq!(
        app.catalog_rows[FIRST_CATALOG]
            .iter()
            .map(|i| i.id.clone())
            .collect::<Vec<_>>(),
        first_rows
    );

    // Fresh saves replace the broken files.
    let account = account_of(&app);
    let saved = frames_until(&mut app, &ctx, Duration::from_secs(20), |a| {
        a.catalogs_saver.is_none() && saved_home::load_catalogs_in(&dir, &account).is_some()
    });
    assert!(saved, "i file rotti non sono stati riscritti");
    assert_eq!(cache::load_profiles_in(&dir).len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&empty);
}

#[test]
fn login_shows_nothing_saved_and_a_refused_reopening_leaves_no_saved_home() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let dir = temp_dir("login_view");
    let first = first_session(&server, &dir);
    drop(first);

    // From Login, even with a saved Home for the same account, nothing saved is shown.
    server.clear_requests();
    server.set_hold_answers(true);
    let ctx = new_ctx();
    let mut app = jellyfin_test_app(&server);
    app.view = View::Login;
    app.profile_picked = false;
    app.catalogs_dir = Some(dir.clone());
    app.image_cache = Some(Arc::new(ImageCache::new(dir.clone())));
    app.watch_store = Some(WatchStore::open(dir.clone()));
    app.connect(&ctx);
    let quiet = paint_frames(&mut app, &ctx, 8);
    assert_eq!(app.view, View::Login);
    assert!(!app.home_from_disk);
    assert!(app.manifest.is_none());
    assert!(app.catalog_rows.is_empty());
    assert!(app.resume_items.is_empty());
    assert!(quiet.texts.iter().any(|t| t == "Connetti"));
    assert!(!quiet.texts.iter().any(|t| t == FIRST_CATALOG_NAME));
    assert!(!quiet.texts.iter().any(|t| t == "Continua a guardare"));
    assert!(!quiet.texts.iter().any(|t| t == MARCO));
    let account = saved_home::account_key(&server.base_url(), "mock-user-uuid-1");
    assert!(
        saved_home::load_catalogs_in(&dir, &account).is_some(),
        "il disco non è stato toccato dal Login"
    );
    server.set_hold_answers(false);
    drop(app);

    // A refused reopening goes to Login and drops the saved Home in memory.
    let dir2 = temp_dir("refused");
    let first = first_session(&server, &dir2);
    drop(first);
    server.set_refuse_unauthorized(true);
    let ctx2 = new_ctx();
    let mut refused = reopened_app(&server, &dir2);
    upload_profile_textures(&mut refused, &ctx2);
    refused.connect(&ctx2);
    let to_login = frames_until(&mut refused, &ctx2, Duration::from_secs(20), |a| {
        a.view == View::Login
    });
    assert!(to_login, "la riapertura rifiutata deve andare al Login");
    assert!(!refused.home_from_disk);
    assert!(refused.manifest.is_none());
    assert!(refused.catalog_rows.is_empty());
    assert!(refused.resume_items.is_empty());
    assert!(refused.saved_rows.is_empty());
    assert!(!refused.profiles_from_disk);
    assert!(refused.pending_profile_choice.is_none());
    let painted = paint_frames(&mut refused, &ctx2, 4);
    assert!(painted.texts.iter().any(|t| t == "Connetti"));
    assert!(!painted.texts.iter().any(|t| t == FIRST_CATALOG_NAME));
    assert!(!painted.texts.iter().any(|t| t == "Continua a guardare"));
    drop(refused);

    // A refused profiles answer when the profiles list was empty on disk
    // (profiles_from_disk false) still drops the saved Home when it goes to Login.
    server.clear_requests();
    server.set_refuse_unauthorized(false);
    let dir3 = temp_dir("refused_empty_profiles");
    let first = first_session(&server, &dir3);
    drop(first);
    std::fs::remove_file(dir3.join("profiles.json")).unwrap();
    server.clear_requests();
    server.set_hold_answers(true);
    let ctx3 = new_ctx();
    let mut refused3 = reopened_app(&server, &dir3);
    assert!(refused3.profiles.is_empty() && !refused3.profiles_from_disk);
    refused3.connect(&ctx3);
    assert!(refused3.home_from_disk, "la Home salvata era in memoria");
    assert!(!refused3.profiles_from_disk);
    let gen = refused3.generation;
    refused3
        .tx
        .send(WorkerMsg::ProfilesLoaded {
            gen,
            res: Err(
                "Accesso rifiutato dal server (codice 401). Controlla UUID e password."
                    .to_string(),
            ),
        })
        .unwrap();
    let _ = frame(&mut refused3, &ctx3, Vec::new());
    assert_eq!(refused3.view, View::Login);
    assert!(!refused3.home_from_disk, "la Home salvata deve uscire di memoria");
    assert!(refused3.manifest.is_none());
    assert!(refused3.catalog_rows.is_empty());
    assert!(refused3.resume_items.is_empty());
    assert!(refused3.saved_rows.is_empty());
    server.set_hold_answers(false);
    server.set_refuse_unauthorized(false);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
    let _ = std::fs::remove_dir_all(&dir3);
}

#[test]
fn unreachable_server_keeps_saved_home_and_retry_refreshes() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let dir = temp_dir("unreachable");
    let first = first_session(&server, &dir);
    let first_hero_id = first.catalog_rows[FIRST_CATALOG][0].id.clone();
    drop(first);

    server.clear_requests();
    server.set_close_connections(true);
    let ctx = new_ctx();
    let mut app = reopened_app(&server, &dir);
    upload_profile_textures(&mut app, &ctx);
    app.connect(&ctx);
    let _ = paint_frames(&mut app, &ctx, 3);
    click_painted_text(&mut app, &ctx, MARCO);
    let failed = frames_until(&mut app, &ctx, Duration::from_secs(20), |a| {
        a.notice.is_some() && a.server_retry_at.is_some() && !a.manifest_loading
    });
    assert!(failed, "l'errore del server non è arrivato");
    let mut painted = paint_frames(&mut app, &ctx, 6);
    let last = frame(&mut app, &ctx, Vec::new());
    painted.texts.extend(painted_texts(&last));
    assert_eq!(app.view, View::Browse, "la Home salvata deve restare");
    assert!(app.home_from_disk);
    assert!(app.manifest.is_some());
    assert!(!app.catalog_rows.is_empty());
    assert!(app.resume_error.is_some(), "l'errore della lista va ricordato");
    assert!(painted.texts.iter().any(|t| t == "Continua a guardare"));
    assert!(painted.texts.iter().any(|t| t == FIRST_CATALOG_NAME));
    let last_texts = painted_texts(&last);
    let notices = last_texts
        .iter()
        .filter(|t| t.starts_with("Errore connessione"))
        .count();
    assert_eq!(notices, 1, "un solo avviso: {:?}", last_texts);
    assert!(
        !painted
            .texts
            .iter()
            .any(|t| t.starts_with("Impossibile caricare Continua a guardare")),
        "l'errore della lista non va disegnato mentre la Home viene dal disco"
    );

    // The retry after moving the time back refreshes the Home.
    server.set_close_connections(false);
    server.set_catalog_changed(true);
    app.server_retry_at = Some(Instant::now() - Duration::from_secs(1));
    let new_id = format!("{first_hero_id}-copy1");
    let refreshed = frames_until(&mut app, &ctx, Duration::from_secs(20), |a| {
        !a.home_from_disk
            && a.server_retry_at.is_none()
            && a.saved_rows.is_empty()
            && a.resume_error.is_none()
            && a.catalog_rows
                .get(FIRST_CATALOG)
                .and_then(|r| r.first())
                .is_some_and(|it| it.id == new_id)
    });
    // Says what blocked it: this failed on the macOS runner and the cause is not known.
    assert!(
        refreshed,
        "il nuovo tentativo non aggiorna la Home: home_from_disk={} retry_at={:?} saved_rows={:?} resume_error={:?} prima={:?} attesa={new_id} manifest_loading={} held_manifest={} held_rows={:?} held_resume={} puntatore={:?} view={:?} notice={:?} richieste senza risposta={:?}",
        app.home_from_disk,
        app.server_retry_at,
        app.saved_rows,
        app.resume_error,
        app.catalog_rows.get(FIRST_CATALOG).and_then(|r| r.first()).map(|it| &it.id),
        app.manifest_loading,
        app.held_manifest.is_some(),
        app.held_rows.keys().collect::<Vec<_>>(),
        app.held_resume.is_some(),
        app.home_hover_now(&ctx),
        app.view,
        app.notice.as_ref().map(|n| &n.0),
        server.requests().iter().filter(|r| r.answered_at.is_none()).map(|r| r.target.clone()).collect::<Vec<_>>(),
    );
    assert_eq!(app.view, View::Browse, "il nuovo tentativo non sposta la vista");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn profiles_only_retry_keeps_the_view_and_refused_manifest_clears_home() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let dir = temp_dir("profiles_retry");
    let first = first_session(&server, &dir);
    drop(first);

    let ctx = new_ctx();
    server.set_hold_answers(true);
    let mut app = reopened_app(&server, &dir);
    upload_profile_textures(&mut app, &ctx);
    app.connect(&ctx);
    assert!(app.home_from_disk);
    let gen = app.generation;
    let saved_manifest = app.manifest.clone().expect("manifest dal disco");
    let late_row = app.catalog_rows[FIRST_CATALOG].clone();
    assert!(!late_row.is_empty());

    // A manifest already in memory: Ok never changes the view.
    app.tx
        .send(WorkerMsg::ManifestLoaded {
            gen,
            res: Ok(saved_manifest),
        })
        .unwrap();
    let _ = frame(&mut app, &ctx, Vec::new());
    assert!(!app.home_from_disk, "il manifest è confermato");
    assert_eq!(
        app.view,
        View::Profiles,
        "un ManifestLoaded Ok con manifest in memoria non muove la vista"
    );

    // The user had picked a profile already (as after "Cambia profilo").
    app.profile_picked = true;
    app.view = View::Profiles;
    app.tx
        .send(WorkerMsg::ProfilesLoaded {
            gen,
            res: Err(
                "Il server non risponde. Controlla l'indirizzo, la connessione e che il server sia acceso."
                    .to_string(),
            ),
        })
        .unwrap();
    let _ = frame(&mut app, &ctx, Vec::new());
    assert_eq!(app.view, View::Profiles);
    assert!(app.server_retry_at.is_some(), "il nuovo tentativo è programmato");
    assert!(app.profiles_from_disk);

    // Move the retry back; the server answers normally now.
    server.clear_requests();
    server.set_hold_answers(false);
    app.server_retry_at = Some(Instant::now() - Duration::from_secs(1));
    let retried = frames_until(&mut app, &ctx, Duration::from_secs(20), |a| {
        a.server_retry_at.is_none() && !a.profiles_from_disk && !a.manifest_loading
    });
    assert!(retried, "il nuovo tentativo non è concluso");
    assert_eq!(
        app.view,
        View::Profiles,
        "un nuovo tentativo con manifest in memoria non deve spostare la vista"
    );

    // Non-refused manifest error with a manifest in memory: notice and retry, same view.
    app.notice = None;
    app.server_retry_at = None;
    app.tx
        .send(WorkerMsg::ManifestLoaded {
            gen,
            res: Err(
                "Il server non risponde. Controlla l'indirizzo, la connessione e che il server sia acceso."
                    .to_string(),
            ),
        })
        .unwrap();
    let _ = frame(&mut app, &ctx, Vec::new());
    assert_eq!(app.view, View::Profiles);
    assert!(app.manifest.is_some());
    assert!(app.notice.is_some());
    assert!(app.server_retry_at.is_some());

    // Refused manifest error with a manifest in memory: Login and no saved Home.
    app.notice = None;
    app.server_retry_at = None;
    app.tx
        .send(WorkerMsg::ManifestLoaded {
            gen,
            res: Err(
                "Accesso rifiutato dal server (codice 401). Controlla UUID e password."
                    .to_string(),
            ),
        })
        .unwrap();
    let _ = frame(&mut app, &ctx, Vec::new());
    assert_eq!(app.view, View::Login);
    assert!(!app.home_from_disk);
    assert!(app.manifest.is_none());
    assert!(
        app.catalog_rows.is_empty(),
        "righe rimaste dopo il rifiuto: {:?} (generazione {gen} -> {})",
        app.catalog_rows.keys().collect::<Vec<_>>(),
        app.generation,
    );
    assert!(app.saved_rows.is_empty());
    assert!(app.resume_items.is_empty());

    // A list asked before the refusal and answered after it must not refill the Home.
    app.tx
        .send(WorkerMsg::CatalogLoaded {
            gen,
            catalog_id: FIRST_CATALOG.to_string(),
            res: Ok(late_row),
        })
        .unwrap();
    let _ = frame(&mut app, &ctx, Vec::new());
    assert!(app.catalog_rows.is_empty(), "una risposta tardiva ha rimesso titoli nella Home");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn picture_missing_from_cache_is_downloaded_after_server_answers() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let dir = temp_dir("missing_picture");
    let first = first_session(&server, &dir);
    let target = first.catalog_rows[FIRST_CATALOG][0].id.clone();
    drop(first);

    let images_dir = dir.join("images");
    let mut removed = 0;
    for entry in std::fs::read_dir(&images_dir).unwrap().flatten() {
        if entry.path().is_file() {
            std::fs::remove_file(entry.path()).unwrap();
            removed += 1;
        }
    }
    assert!(removed > 0, "la prima sessione deve aver riempito la cache immagini");

    server.clear_requests();
    server.set_hold_answers(true);
    let ctx = new_ctx();
    let mut app = reopened_app(&server, &dir);
    upload_profile_textures(&mut app, &ctx);
    app.connect(&ctx);
    let _ = paint_frames(&mut app, &ctx, 3);
    click_painted_text(&mut app, &ctx, MARCO);
    assert_eq!(app.view, View::Browse);
    let _ = paint_frames(&mut app, &ctx, 12);
    assert!(app.home_from_disk);
    assert!(
        app.images.get(ImageKind::Poster, &target).is_none(),
        "nessuna immagine deve arrivare senza cache e senza risposta"
    );
    assert!(app.images.get(ImageKind::Logo, &target).is_none());
    assert!(server.requests().iter().all(|r| r.answered_at.is_none()));
    server.set_hold_answers(false);
    let downloaded = frames_until(&mut app, &ctx, Duration::from_secs(20), |a| {
        !a.home_from_disk && a.images.get(ImageKind::Poster, &target).is_some()
    });

    assert!(
        downloaded,
        "l'immagine mancante non è stata scaricata dopo la risposta del server"
    );
    let logo = frames_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        a.images.get(ImageKind::Logo, &target).is_some()
    });
    assert!(logo, "anche il logo mancante va scaricato");
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(800) {
        let _ = frame(&mut app, &ctx, Vec::new());
        thread::sleep(FRAME_INTERVAL);
    }
    wait_image_cache_files(&dir);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn profile_with_another_uuid_from_disk_waits_for_fresh_list_and_takes_its_password() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let dir = temp_dir("other_uuid_profile");
    let first = first_session(&server, &dir);
    drop(first);

    // The saved list carries a profile whose uuid is not the configured account.
    let mut disk_profiles = cache::load_profiles_in(&dir);
    assert!(!disk_profiles.is_empty());
    for p in &mut disk_profiles {
        if p.id == USER1_ID {
            p.uuid = "another-uuid-9".into();
            p.password = Some("old-disk-pass".into());
        }
    }
    cache::save_profiles_in(&dir, &disk_profiles);

    server.clear_requests();
    server.set_hold_answers(true);
    let ctx = new_ctx();
    let mut app = reopened_app(&server, &dir);
    upload_profile_textures(&mut app, &ctx);
    app.connect(&ctx);
    let _ = paint_frames(&mut app, &ctx, 3);
    click_painted_text(&mut app, &ctx, MARCO);
    let waiting = paint_frames(&mut app, &ctx, 6);
    assert_eq!(
        app.pending_profile_choice.as_deref(),
        Some(USER1_ID),
        "la scelta deve aspettare la lista fresca"
    );
    assert_eq!(app.view, View::Profiles, "resta sui profili in attesa");
    assert!(!app.profile_picked);
    assert_eq!(app.uuid, "mock-user-uuid-1", "uuid di configurazione invariato");
    assert_ne!(app.password, "old-disk-pass");
    assert!(waiting
        .texts
        .iter()
        .any(|t| t == "Caricamento profili..."));
    assert!(server.requests().iter().all(|r| r.answered_at.is_none()));

    // The fresh list arrives (sent by hand with its own password).
    let fresh: Vec<Profile> = app
        .profiles
        .iter()
        .map(|p| {
            let mut p = p.clone();
            if p.id == USER1_ID {
                p.uuid = "mock-user-uuid-1".into();
                p.password = Some("fresh-list-pass".into());
            }
            p
        })
        .collect();
    let gen = app.generation;
    app.tx
        .send(WorkerMsg::ProfilesLoaded { gen, res: Ok(fresh) })
        .unwrap();
    let _ = frame(&mut app, &ctx, Vec::new());
    assert_eq!(app.view, View::Browse, "dopo la lista fresca si apre la Home");
    assert!(app.profile_picked);
    assert!(app.pending_profile_choice.is_none());
    assert_eq!(
        app.password, "fresh-list-pass",
        "deve usare la password della lista fresca, non quella del disco"
    );
    assert_eq!(app.active_profile_id.as_deref(), Some(USER1_ID));
    server.set_hold_answers(false);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saved_files_never_contain_password_token_tmdb_key_or_stream_address() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let dir = temp_dir("no_secrets");
    let ctx = new_ctx();
    let mut app = first_session(&server, &dir);
    app.load_streams("movie", MOVIE_LOGO_WIDE, "L'Orizzonte di Valdoro", "2000", &ctx);
    let opened = frames_until(&mut app, &ctx, Duration::from_secs(20), |a| {
        !a.streams_loading
            && a.versions_item_id.as_deref() == Some(MOVIE_LOGO_WIDE)
            && !a.streams.is_empty()
    });
    assert!(opened, "versioni non aperte: {:?}", app.streams_error);
    let stream_url = app.streams[0].url.clone();
    assert!(
        stream_url.contains("sample.mp4"),
        "url dello stream inatteso: {stream_url}"
    );
    assert!(app.show_versions_modal);
    eframe::App::on_exit(&mut app, None);
    drop(app);
    wait_image_cache_files(&dir);

    let secrets: Vec<(&str, String)> = vec![
        ("password", "mock-user-pass-1".into()),
        (
            "password uri",
            crate::aiostreams::percent_encode("mock-user-pass-1"),
        ),
        ("auth token", "mock-auth-token-1".into()),
        ("profile token", "mock-profile-token-1".into()),
        ("tmdb key", MOCK_TMDB_API_KEY.into()),
        ("tmdb token", MOCK_TMDB_ACCESS_TOKEN.into()),
        ("stream url", stream_url),
        ("stream path", "sample.mp4".into()),
    ];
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
            for (what, secret) in &secrets {
                if !secret.is_empty()
                    && bytes.windows(secret.len()).any(|w| w == secret.as_bytes())
                {
                    panic!(
                        "{} contiene {}",
                        path.file_name().unwrap().to_string_lossy(),
                        what
                    );
                }
            }
        }
    }
    assert!(scanned >= 4, "file esaminati: {scanned}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn home_file_count(dir: &Path) -> usize {
    fn walk(p: &Path, n: &mut usize) {
        if let Ok(rd) = std::fs::read_dir(p) {
            for entry in rd.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, n);
                } else {
                    *n += 1;
                }
            }
        }
    }
    let mut n = 0;
    walk(&dir.join("home"), &mut n);
    n
}

/// A save that stays in progress until the returned sender is used; it writes the home files.
fn blocking_home_save(app: &mut StreamFastApp, dir: &Path) -> std::sync::mpsc::Sender<()> {
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let tx_done = app.tx.clone();
    let dir_w = dir.to_path_buf();
    let account = account_of(app);
    let manifest = app.manifest.clone().expect("manifest per il salvataggio");
    let rows = app.catalog_rows.clone();
    let owner = resume_owner(app, USER1_ID);
    let resume = app.resume_items.clone();
    app.catalogs_saver = Some(thread::spawn(move || {
        let _ = release_rx.recv();
        saved_home::save_catalogs_in(&dir_w, &account, &manifest, &rows, &[]);
        saved_home::save_resume_in(&dir_w, &owner, &resume, &[]);
        let _ = tx_done.send(WorkerMsg::CatalogsSaved);
    }));
    release_tx
}

#[test]
fn clear_cache_and_disconnect_leave_no_home_and_no_old_title_is_painted() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let dir = temp_dir("clear_and_disconnect");
    let first = first_session(&server, &dir);
    drop(first);
    assert!(home_file_count(&dir) >= 2, "la prima sessione ha lasciato file in home");

    // Reopen from disk, then let the server answer too so the Home is fully in memory.
    let ctx = new_ctx();
    let mut app = reopened_app(&server, &dir);
    upload_profile_textures(&mut app, &ctx);
    app.connect(&ctx);
    let _ = paint_frames(&mut app, &ctx, 3);
    click_painted_text(&mut app, &ctx, MARCO);
    let ready = frames_until(&mut app, &ctx, Duration::from_secs(20), |a| {
        !a.home_from_disk
            && a.manifest.is_some()
            && !a.catalog_rows.is_empty()
            && !a.is_loading()
            && a.catalogs_saver.is_none()
    });
    assert!(ready, "Home non pronta");

    // "Svuota cache" with a save running leaves nothing in home.
    let release = blocking_home_save(&mut app, &dir);
    app.show_settings_modal = true;
    app.settings_tab = 6;
    let _ = paint_frames(&mut app, &ctx, 2);
    click_painted_text(&mut app, &ctx, "Svuota cache");
    assert_eq!(home_file_count(&dir), 0, "Svuota cache deve svuotare home subito");
    assert!(app.catalogs_discard, "il salvataggio in corso va annullato");
    release.send(()).unwrap();
    let saved = frames_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        a.catalogs_saver.is_none()
    });
    assert!(saved);
    assert_eq!(
        home_file_count(&dir),
        0,
        "il salvataggio che finisce non deve riportare file in home"
    );
    assert!(!app.catalogs_discard);

    // Disconnect from settings with a save running clears everything and paints no old title.
    let release = blocking_home_save(&mut app, &dir);
    app.show_settings_modal = true;
    app.settings_tab = 5;
    let _ = paint_frames(&mut app, &ctx, 2);
    click_painted_text(&mut app, &ctx, "Disconnetti");
    assert_eq!(app.view, View::Login);
    assert_eq!(home_file_count(&dir), 0, "Disconnetti deve svuotare home subito");
    assert!(app.manifest.is_none());
    assert!(app.catalog_rows.is_empty());
    assert!(app.resume_items.is_empty());
    assert!(app.saved_rows.is_empty());
    assert!(app.profiles.is_empty());
    assert!(app.profile_textures.is_empty());
    assert!(app.profiles_account.is_none());
    assert!(!app.home_from_disk);
    release.send(()).unwrap();
    let saved = frames_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        a.catalogs_saver.is_none()
    });
    assert!(saved);
    assert_eq!(
        home_file_count(&dir),
        0,
        "il salvataggio che finisce non deve riportare file in home dopo Disconnetti"
    );
    let login = paint_frames(&mut app, &ctx, 6);
    assert!(login.texts.iter().any(|t| t == "Connetti"));
    assert!(!login.texts.iter().any(|t| t == FIRST_CATALOG_NAME));
    assert!(!login.texts.iter().any(|t| t == "Continua a guardare"));
    assert!(!login.texts.iter().any(|t| t == "L'Orizzonte di Valdoro"));
    assert!(!login.texts.iter().any(|t| t == MARCO));
    assert!(!login.texts.iter().any(|t| t == GIULIA));
    drop(app);
    let _ = std::fs::remove_dir_all(&dir);

    // The profile-menu logout does the same, with a save running.
    let dir2 = temp_dir("menu_logout");
    let first = first_session(&server, &dir2);
    drop(first);
    server.clear_requests();
    server.set_hold_answers(true);
    let ctx2 = new_ctx();
    let mut app2 = reopened_app(&server, &dir2);
    upload_profile_textures(&mut app2, &ctx2);
    app2.connect(&ctx2);
    let _ = paint_frames(&mut app2, &ctx2, 3);
    click_painted_text(&mut app2, &ctx2, MARCO);
    let shown = paint_frames(&mut app2, &ctx2, 6);
    assert_eq!(app2.view, View::Browse);
    assert!(shown.texts.iter().any(|t| t == "Continua a guardare"));
    let release = blocking_home_save(&mut app2, &dir2);
    app2.show_profile_menu = true;
    let _ = paint_frames(&mut app2, &ctx2, 2);
    click_painted_text(&mut app2, &ctx2, "Disconnetti / Cambia istanza");
    assert_eq!(app2.view, View::Login);
    assert_eq!(home_file_count(&dir2), 0, "il menu deve svuotare home subito");
    assert!(app2.manifest.is_none());
    assert!(app2.catalog_rows.is_empty());
    assert!(app2.profiles.is_empty());
    assert!(app2.profile_textures.is_empty());
    assert!(app2.profiles_account.is_none());
    release.send(()).unwrap();
    let saved = frames_until(&mut app2, &ctx2, Duration::from_secs(10), |a| {
        a.catalogs_saver.is_none()
    });
    assert!(saved);
    assert_eq!(home_file_count(&dir2), 0);
    let login2 = paint_frames(&mut app2, &ctx2, 6);
    assert!(login2.texts.iter().any(|t| t == "Connetti"));
    assert!(!login2.texts.iter().any(|t| t == FIRST_CATALOG_NAME));
    assert!(!login2.texts.iter().any(|t| t == "Continua a guardare"));
    assert!(!login2.texts.iter().any(|t| t == MARCO));
    server.set_hold_answers(false);
    let _ = std::fs::remove_dir_all(&dir2);
}
