use std::collections::HashSet;
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;

use super::image_timing::{
    in_view_texture_ids, jellyfin_test_app, median_f64, median_usize, print_header, texture_kind,
    texture_name, wait_image_cache_files, window_size, TextureKind, FRAME_INTERVAL, QUIET_PERIOD,
    TIMING_DEADLINE,
};
use super::*;

#[derive(Clone)]
struct StartTiming {
    profile_ms: f64,
    banner_ms: f64,
    first_row_ms: f64,
    resume_ms: f64,
    all_pictures_ms: f64,
    picture_count: usize,
}

fn is_picture(kind: TextureKind) -> bool {
    !matches!(kind, TextureKind::Other)
}

fn measure_start(
    server: &MockJellyfinServer,
    dir: &std::path::Path,
    reopened: bool,
) -> StartTiming {
    server.clear_requests();
    let ctx = egui::Context::default();
    let mut app = jellyfin_test_app(server);
    app.catalogs_dir = Some(dir.to_path_buf());
    app.image_cache = Some(Arc::new(ImageCache::new(dir.to_path_buf())));
    app.profile_picked = false;
    app.view = View::Profiles;
    app.connect(&ctx);
    if reopened {
        app.profiles = cache::load_profiles_in(dir);
        for p in &app.profiles {
            if let Some(ref img) = p.avatar_rgba {
                let tex = texture_from_rgba(&ctx, &format!("avatar_{}", p.id), img);
                app.profile_textures.insert(p.id.clone(), tex);
            }
        }
    }

    let size = window_size();
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let started = Instant::now();
    let deadline = started + TIMING_DEADLINE;
    let mut next_frame = Instant::now();
    let mut t0: Option<Instant> = None;
    let mut arrivals: HashMap<egui::TextureId, (String, TextureKind, Instant)> = HashMap::new();
    let mut profile_at: Option<Instant> = None;
    let mut click_at: Option<Instant> = None;
    let mut click_pos = Pos2::ZERO;
    // 0 waiting for the profile tile; 1/2/3 send move/press/release; 4 clicked.
    let mut click_stage = 0u8;
    let mut banner_ms: Option<f64> = None;
    let mut first_row_ms: Option<f64> = None;
    let mut resume_ms: Option<f64> = None;
    let last_out;

    loop {
        let now = Instant::now();
        if now < next_frame {
            thread::sleep(next_frame - now);
        }
        let frame_start = Instant::now();
        let sent_stage = click_stage;
        let events = match sent_stage {
            1 => vec![egui::Event::PointerMoved(click_pos)],
            2 => vec![egui::Event::PointerButton {
                pos: click_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            3 => vec![egui::Event::PointerButton {
                pos: click_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            _ => Vec::new(),
        };
        let out = run_frame(&ctx, size, events, |ctx| app.draw_frame(ctx));
        let frame_at = Instant::now();
        next_frame = frame_start + FRAME_INTERVAL;
        if t0.is_none() {
            t0 = Some(frame_at);
        }

        for (id, _delta) in &out.textures_delta.set {
            if !arrivals.contains_key(id) {
                let name = texture_name(&ctx, *id);
                let kind = texture_kind(&name);
                arrivals.insert(*id, (name, kind, frame_at));
            }
        }

        let (_, texts) = collect_output(&out);
        let in_view: Vec<(egui::TextureId, String)> = in_view_texture_ids(&out, screen)
            .into_iter()
            .map(|id| (id, texture_name(&ctx, id)))
            .collect();

        if profile_at.is_none() {
            let active_name = app
                .active_profile_id
                .as_ref()
                .and_then(|pid| app.profiles.iter().find(|p| &p.id == pid))
                .map(|p| p.name.clone());
            let tile_center = active_name.and_then(|name| {
                texts
                    .iter()
                    .find(|t| t.text == name)
                    .map(|t| t.rect.center())
            });
            if let Some(center) = tile_center {
                profile_at = Some(frame_at);
                click_pos = center;
                click_stage = 1;
            }
        }
        match sent_stage {
            1 => click_stage = 2,
            2 => click_stage = 3,
            3 => {
                click_stage = 4;
                click_at = Some(frame_at);
            }
            _ => {}
        }

        if let Some(ca) = click_at {
            let elapsed_ms = |at: Instant| at.saturating_duration_since(ca).as_secs_f64() * 1000.0;
            if banner_ms.is_none() {
                if let Some(hero) = app.hero_item() {
                    let name_painted = texts.iter().any(|t| t.text == hero.name);
                    let logo_name = format!("logo_{}", hero.id);
                    let logo_painted = in_view.iter().any(|(_, name)| *name == logo_name);
                    if name_painted || logo_painted {
                        banner_ms = Some(elapsed_ms(frame_at));
                    }
                }
            }
            if first_row_ms.is_none() {
                if let Some(cat) = app.manifest.as_ref().and_then(|m| m.catalogs.first()) {
                    if let Some(items) = app.catalog_rows.get(&cat.id) {
                        // At 1240x760 "Continua a guardare" pushes the first catalog row below the
                        // viewport; egui still lays the row out (title and cards) but skips
                        // painting hidden shapes. A laid-out row whose first card picture has
                        // arrived is the moment; when visible, name text and in-view picture
                        // are painted with it.
                        let item_ids: HashSet<&str> =
                            items.iter().map(|it| it.id.as_str()).collect();
                        let picture_arrived = arrivals.values().any(|(name, kind, _)| {
                            *kind == TextureKind::Poster
                                && name
                                    .strip_prefix("poster_")
                                    .is_some_and(|id| item_ids.contains(id))
                        });
                        let picture_in_view = in_view.iter().any(|(_, name)| {
                            texture_kind(name) == TextureKind::Poster
                                && name
                                    .strip_prefix("poster_")
                                    .is_some_and(|id| item_ids.contains(id))
                        });
                        if !items.is_empty() && (picture_in_view || picture_arrived) {
                            first_row_ms = Some(elapsed_ms(frame_at));
                        }
                    }
                }
            }
            if resume_ms.is_none() && texts.iter().any(|t| t.text == "Continua a guardare") {
                resume_ms = Some(elapsed_ms(frame_at));
            }
        }

        let requests = server.requests();
        let unanswered = requests.iter().filter(|r| r.answered_at.is_none()).count();
        let last_received = requests.iter().map(|r| r.received_at).max();
        let quiet_for = last_received
            .map(|t| frame_at.saturating_duration_since(t))
            .unwrap_or_else(|| {
                click_at.map_or(Duration::ZERO, |c| frame_at.saturating_duration_since(c))
            });
        let moments_done =
            banner_ms.is_some() && first_row_ms.is_some() && resume_ms.is_some();
        if click_at.is_some()
            && !app.is_loading()
            && unanswered == 0
            && quiet_for >= QUIET_PERIOD
            && moments_done
        {
            last_out = out;
            break;
        }
        if frame_at >= deadline {
            let mut missing = Vec::new();
            if profile_at.is_none() {
                missing.push("profilo attivo non dipinto".to_string());
            }
            if click_at.is_none() {
                missing.push("clic sul profilo non inviato".to_string());
            }
            if banner_ms.is_none() {
                missing.push("titolo o logo del banner".to_string());
            }
            if first_row_ms.is_none() {
                let cat = app
                    .manifest
                    .as_ref()
                    .and_then(|m| m.catalogs.first())
                    .map(|c| c.name.clone());
                missing.push(format!("prima riga di catalogo con immagine ({cat:?})"));
            }
            if resume_ms.is_none() {
                missing.push("Continua a guardare".to_string());
            }
            panic!(
                "tempo scaduto (60 s): manca {}, app in caricamento={}, richieste in attesa={}, ultima richiesta {:.0} ms fa, profili={}, righe={}",
                missing.join(", "),
                app.is_loading(),
                unanswered,
                quiet_for.as_secs_f64() * 1000.0,
                app.profiles.len(),
                app.catalog_rows.len(),
            );
        }
    }

    let t0_at = t0.expect("primo frame disegnato");
    let profile_at = profile_at.expect("profilo dipinto");
    let click_at = click_at.expect("clic inviato");
    let mut seen = HashSet::new();
    let mut latest_picture = click_at;
    let mut picture_count = 0usize;
    for id in in_view_texture_ids(&last_out, screen) {
        if id == egui::TextureId::default() {
            continue;
        }
        let (name, kind, at) = match arrivals.get(&id) {
            Some((name, kind, at)) => (name.clone(), *kind, *at),
            None => {
                let name = texture_name(&ctx, id);
                (name.clone(), texture_kind(&name), t0_at)
            }
        };
        if name == "egui_font_texture" {
            continue;
        }
        if !seen.insert(id) {
            continue;
        }
        if is_picture(kind) {
            picture_count += 1;
            if at > latest_picture {
                latest_picture = at;
            }
        }
    }

    let timing = StartTiming {
        profile_ms: profile_at.saturating_duration_since(t0_at).as_secs_f64() * 1000.0,
        banner_ms: banner_ms.expect("titolo o logo del banner"),
        first_row_ms: first_row_ms.expect("prima riga di catalogo con immagine"),
        resume_ms: resume_ms.expect("Continua a guardare"),
        all_pictures_ms: latest_picture
            .saturating_duration_since(click_at)
            .as_secs_f64()
            * 1000.0,
        picture_count,
    };
    if !reopened {
        cache::save_profiles_in(dir, &app.profiles);
        wait_image_cache_files(dir);
    }
    eframe::App::on_exit(&mut app, None);
    timing
}

fn print_opening(prefix: &str, t: &StartTiming) {
    println!(
        "{prefix}: profilo {:.1} ms, titolo o logo del banner {:.1} ms, prima riga di catalogo con immagine {:.1} ms, Continua a guardare {:.1} ms, tutte le immagini in vista {:.1} ms ({} immagini)",
        t.profile_ms,
        t.banner_ms,
        t.first_row_ms,
        t.resume_ms,
        t.all_pictures_ms,
        t.picture_count,
    );
}

fn print_medians(prefix: &str, runs: &[StartTiming]) {
    println!(
        "{prefix}: profilo {:.1} ms, titolo o logo del banner {:.1} ms, prima riga di catalogo con immagine {:.1} ms, Continua a guardare {:.1} ms, tutte le immagini in vista {:.1} ms ({} immagini)",
        median_f64(runs.iter().map(|r| r.profile_ms).collect()),
        median_f64(runs.iter().map(|r| r.banner_ms).collect()),
        median_f64(runs.iter().map(|r| r.first_row_ms).collect()),
        median_f64(runs.iter().map(|r| r.resume_ms).collect()),
        median_f64(runs.iter().map(|r| r.all_pictures_ms).collect()),
        median_usize(runs.iter().map(|r| r.picture_count).collect()),
    );
}

#[test]
#[ignore = "timing: run by hand, see HOW_WE_WORK.md"]
fn start_timing() {
    print_header();
    let mut first_runs = Vec::new();
    let mut reopen_runs = Vec::new();
    for run in 1..=5 {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        server.set_image_delay(DEMO_IMAGE_DELAY);
        server.set_catalog_delay(Duration::from_millis(300));
        let dir = image_cache_test_dir("avvio");
        let first = measure_start(&server, &dir, false);
        print_opening(&format!("esecuzione {run}, prima apertura"), &first);
        let reopen = measure_start(&server, &dir, true);
        print_opening(&format!("esecuzione {run}, riapertura"), &reopen);
        first_runs.push(first);
        reopen_runs.push(reopen);
        let _ = std::fs::remove_dir_all(&dir);
    }
    print_medians("mediane prima apertura", &first_runs);
    print_medians("mediane riapertura", &reopen_runs);
}
