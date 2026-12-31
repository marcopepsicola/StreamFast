use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::mock_jellyfin::{
    MockHost, MockJellyfinServer, DEMO_IMAGE_DELAY, EPISODE_WITH_IMAGE, EPISODE_WITHOUT_IMAGE,
    MOVIE_LOGO_WIDE, MOVIE_NO_IMAGES, MOVIE_ONLY_BACKDROP, MOVIE_WITH_THUMB, SERIES_WITH_LOGO,
};

use super::*;

const WINDOW_W: f32 = 1240.0;
const WINDOW_H: f32 = 760.0;
pub(super) const FRAME_INTERVAL: Duration = Duration::from_millis(16);
pub(super) const QUIET_PERIOD: Duration = Duration::from_millis(700);
const HOME_DEADLINE: Duration = Duration::from_secs(20);
pub(super) const TIMING_DEADLINE: Duration = Duration::from_secs(60);

pub(super) fn window_size() -> Vec2 {
    Vec2::new(WINDOW_W, WINDOW_H)
}

pub(super) fn jellyfin_test_app(server: &MockJellyfinServer) -> StreamFastApp {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TextureKind {
    Poster,
    Backdrop,
    Logo,
    Avatar,
    Episode,
    Landscape,
    Other,
}

pub(super) fn texture_kind(name: &str) -> TextureKind {
    if name.starts_with("poster_") {
        TextureKind::Poster
    } else if name.starts_with("bd_") {
        TextureKind::Backdrop
    } else if name.starts_with("logo_") {
        TextureKind::Logo
    } else if name.starts_with("avatar_") {
        TextureKind::Avatar
    } else if name.starts_with("ep_") {
        TextureKind::Episode
    } else if name.starts_with("land_") {
        TextureKind::Landscape
    } else {
        TextureKind::Other
    }
}

struct TextureArrival {
    name: String,
    kind: TextureKind,
    at: Instant,
}

struct HomeImageTiming {
    hero_id: String,
    titles_ms: f64,
    backdrop_ms: f64,
    logo_ms: Option<f64>,
    all_in_view_ms: f64,
    in_view_count: usize,
    in_view_names: Vec<String>,
    in_view_kinds: Vec<TextureKind>,
    image_requests: usize,
    image_requests_by_type: BTreeMap<String, usize>,
    file_requests: usize,
    max_open_image_requests: usize,
}

/// Splits `/jellyfin/Items/<id>/Images/<type>[/<index>]?...` into `(id, type)`.
fn item_image_parts(target: &str) -> Option<(&str, &str)> {
    let path = target.split('?').next().unwrap_or(target);
    let (_, rest) = path.split_once("/Items/")?;
    let mut segs = rest.split('/');
    let item_id = segs.next()?;
    if segs.next()? != "Images" {
        return None;
    }
    let kind = segs.next()?;
    if item_id.is_empty() || kind.is_empty() {
        return None;
    }
    Some((item_id, kind))
}

pub(super) fn texture_name(ctx: &egui::Context, id: egui::TextureId) -> String {
    let mgr = ctx.tex_manager();
    let guard = mgr.read();
    guard.meta(id).map(|m| m.name.clone()).unwrap_or_default()
}

pub(super) fn in_view_texture_ids(out: &egui::FullOutput, screen: Rect) -> Vec<egui::TextureId> {
    fn push(
        bounds: Rect,
        clip: Rect,
        screen: Rect,
        id: egui::TextureId,
        out: &mut Vec<egui::TextureId>,
    ) {
        let visible = bounds.intersect(clip).intersect(screen);
        if visible.width() > 0.0 && visible.height() > 0.0 {
            out.push(id);
        }
    }
    fn walk(
        shape: &egui::epaint::Shape,
        clip: Rect,
        screen: Rect,
        out: &mut Vec<egui::TextureId>,
    ) {
        match shape {
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, clip, screen, out);
                }
            }
            egui::epaint::Shape::Mesh(m) => {
                push(m.calc_bounds(), clip, screen, m.texture_id, out);
            }
            egui::epaint::Shape::Rect(r) => {
                if r.fill_texture_id != egui::TextureId::default() && r.uv.is_positive() {
                    push(r.rect, clip, screen, r.fill_texture_id, out);
                }
            }
            _ => {}
        }
    }
    let mut ids = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, cs.clip_rect, screen, &mut ids);
    }
    ids
}

fn measure_home_image_timing(server: &MockJellyfinServer) -> HomeImageTiming {
    measure_home_image_timing_with_cache(server, None)
}

fn measure_home_image_timing_with_cache(
    server: &MockJellyfinServer,
    image_cache: Option<Arc<ImageCache>>,
) -> HomeImageTiming {
    let ctx = egui::Context::default();
    let mut app = jellyfin_test_app(server);
    app.image_cache = image_cache;
    app.connect(&ctx);
    measure_home_image_timing_app(&ctx, &mut app, server)
}

fn measure_home_image_timing_app(
    ctx: &egui::Context,
    app: &mut StreamFastApp,
    server: &MockJellyfinServer,
) -> HomeImageTiming {
    let size = window_size();
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let started = Instant::now();
    let deadline = started + TIMING_DEADLINE;
    let mut next_frame = Instant::now();
    let mut t0: Option<Instant> = None;
    let mut arrivals: HashMap<egui::TextureId, TextureArrival> = HashMap::new();
    let mut name_times: HashMap<String, Instant> = HashMap::new();
    let mut title_times: HashMap<String, Instant> = HashMap::new();
    let last_out;

    loop {
        let now = Instant::now();
        if now < next_frame {
            thread::sleep(next_frame - now);
        }
        let frame_start = Instant::now();
        let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        let frame_at = Instant::now();
        next_frame = frame_start + FRAME_INTERVAL;
        if t0.is_none() {
            t0 = Some(frame_at);
        }

        for (id, _delta) in &out.textures_delta.set {
            if !arrivals.contains_key(id) {
                let name = texture_name(&ctx, *id);
                let kind = texture_kind(&name);
                arrivals.insert(
                    *id,
                    TextureArrival {
                        name: name.clone(),
                        kind,
                        at: frame_at,
                    },
                );
                name_times.entry(name).or_insert(frame_at);
            }
        }

        if let Some(hero) = app.hero_item() {
            let (_, texts) = collect_output(&out);
            let name_painted = texts.iter().any(|t| t.text == hero.name);
            let logo_name = format!("logo_{}", hero.id);
            let logo_painted = in_view_texture_ids(&out, screen)
                .into_iter()
                .any(|id| texture_name(&ctx, id) == logo_name);
            if name_painted || logo_painted {
                title_times.entry(hero.name).or_insert(frame_at);
            }
        }

        let hero = app.hero_item();
        let backdrop_name = hero.as_ref().map(|h| format!("bd_{}", h.id));
        let backdrop_arrived = backdrop_name
            .as_ref()
            .is_some_and(|name| name_times.contains_key(name));
        let requests = server.requests();
        let unanswered = requests.iter().filter(|r| r.answered_at.is_none()).count();
        let last_received = requests.iter().map(|r| r.received_at).max();
        let quiet_for = last_received
            .map(|t| frame_at.saturating_duration_since(t))
            .unwrap_or_else(|| frame_at.saturating_duration_since(started));
        let quiet_ok = unanswered == 0 && quiet_for >= QUIET_PERIOD;
        if !app.is_loading() && backdrop_arrived && quiet_ok {
            last_out = out;
            break;
        }
        if frame_at >= deadline {
            panic!(
                "tempo scaduto (60 s): app in caricamento={}, sfondo del banner arrivato={} ({:?}), richieste in attesa={}, ultima richiesta {:.0} ms fa, richieste={}, hero={:?}",
                app.is_loading(),
                backdrop_arrived,
                backdrop_name,
                unanswered,
                quiet_for.as_secs_f64() * 1000.0,
                requests.len(),
                hero.as_ref().map(|h| h.id.clone()),
            );
        }
    }

    let t0 = t0.expect("primo frame disegnato");
    let hero = app
        .hero_item()
        .expect("l'hero della home deve esistere alla fine");
    let hero_id = hero.id;
    let hero_name = hero.name;
    let elapsed_ms = |at: Instant| at.saturating_duration_since(t0).as_secs_f64() * 1000.0;

    let titles_at = *title_times
        .get(&hero_name)
        .expect("il titolo del banner non e' stato dipinto");
    let backdrop_at = *name_times
        .get(&format!("bd_{hero_id}"))
        .expect("lo sfondo del banner non e' arrivato");

    let mut seen = HashSet::new();
    let mut in_view_names = Vec::new();
    let mut in_view_kinds = Vec::new();
    let mut latest_in_view = t0;
    for id in in_view_texture_ids(&last_out, screen) {
        if id == egui::TextureId::default() {
            continue;
        }
        let (name, kind, at) = match arrivals.get(&id) {
            Some(a) => (a.name.clone(), a.kind, a.at),
            None => {
                let name = texture_name(&ctx, id);
                (name.clone(), texture_kind(&name), t0)
            }
        };
        if name == "egui_font_texture" {
            continue;
        }
        if !seen.insert(id) {
            continue;
        }
        if at > latest_in_view {
            latest_in_view = at;
        }
        in_view_names.push(name);
        in_view_kinds.push(kind);
    }

    let requests = server.requests();
    let logo_request = requests
        .iter()
        .find(|r| r.host == MockHost::Instance && item_image_parts(&r.target) == Some((hero_id.as_str(), "Logo")));
    let logo_ms = logo_request.map(|logo_req| {
        let prefix = format!("logo_{hero_id}");
        let texture_at = name_times
            .iter()
            .filter(|(name, _)| name.starts_with(&prefix))
            .map(|(_, &at)| at)
            .min();
        match texture_at {
            Some(at) => elapsed_ms(at),
            None => {
                let chain_reply = requests
                    .iter()
                    .filter(|r| {
                        r.host == MockHost::Images
                            && r.received_at >= logo_req.received_at
                            && r.target
                                .split('?')
                                .next()
                                .unwrap_or(&r.target)
                                .rsplit('/')
                                .next()
                                .is_some_and(|file| file.starts_with("logo_"))
                    })
                    .filter_map(|r| r.answered_at)
                    .max();
                let at = chain_reply.or(logo_req.answered_at).unwrap_or(t0);
                elapsed_ms(at)
            }
        }
    });

    let mut by_type: BTreeMap<String, usize> = BTreeMap::new();
    let mut image_requests = 0usize;
    let mut file_requests = 0usize;
    for r in &requests {
        match r.host {
            MockHost::Instance => {
                if let Some((_, kind)) = item_image_parts(&r.target) {
                    image_requests += 1;
                    *by_type.entry(kind.to_string()).or_insert(0) += 1;
                }
            }
            MockHost::Images => file_requests += 1,
        }
    }

    HomeImageTiming {
        hero_id,
        titles_ms: elapsed_ms(titles_at),
        backdrop_ms: elapsed_ms(backdrop_at),
        logo_ms,
        all_in_view_ms: elapsed_ms(latest_in_view),
        in_view_count: in_view_names.len(),
        in_view_names,
        in_view_kinds,
        image_requests,
        image_requests_by_type: by_type,
        file_requests,
        max_open_image_requests: server.max_open_image_requests(),
    }
}

pub(super) fn median_f64(mut values: Vec<f64>) -> f64 {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    values[values.len() / 2]
}

pub(super) fn median_usize(mut values: Vec<usize>) -> usize {
    values.sort_unstable();
    values[values.len() / 2]
}

fn median_option_f64(values: Vec<Option<f64>>) -> Option<f64> {
    let present: Vec<f64> = values.into_iter().flatten().collect();
    if present.is_empty() {
        None
    } else {
        Some(median_f64(present))
    }
}

fn format_logo(ms: Option<f64>) -> String {
    match ms {
        Some(ms) => format!("{ms:.1} ms"),
        None => "non richiesto".to_string(),
    }
}

fn format_by_type(map: &BTreeMap<String, usize>) -> String {
    if map.is_empty() {
        "nessun tipo".to_string()
    } else {
        map.iter()
            .map(|(kind, n)| format!("{kind} {n}"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

pub(super) fn print_header() {
    println!(
        "ritardo per salto {} ms, finestra {:.0}x{:.0}, build {}",
        DEMO_IMAGE_DELAY.as_millis(),
        WINDOW_W,
        WINDOW_H,
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
}

fn print_timing(prefix: &str, timing: &HomeImageTiming) {
    println!(
        "{prefix}: titoli visibili {:.1} ms, sfondo del banner {:.1} ms, logo del banner {}, tutte le immagini in vista {:.1} ms ({} immagini), richieste di immagini {} ({}), richieste file {}, massimo contemporaneo {}",
        timing.titles_ms,
        timing.backdrop_ms,
        format_logo(timing.logo_ms),
        timing.all_in_view_ms,
        timing.in_view_count,
        timing.image_requests,
        format_by_type(&timing.image_requests_by_type),
        timing.file_requests,
        timing.max_open_image_requests,
    );
    println!("  in vista: {}", timing.in_view_names.join(", "));
}

struct TimingMedians {
    titles_ms: f64,
    backdrop_ms: f64,
    logo_ms: Option<f64>,
    all_in_view_ms: f64,
    in_view_count: usize,
    image_requests: usize,
    image_requests_by_type: BTreeMap<String, usize>,
    file_requests: usize,
    max_open_image_requests: usize,
}

fn timing_medians(runs: &[HomeImageTiming]) -> TimingMedians {
    let mut kinds = BTreeSet::new();
    for r in runs {
        kinds.extend(r.image_requests_by_type.keys().cloned());
    }
    let mut by_type = BTreeMap::new();
    for kind in kinds {
        let values: Vec<usize> = runs
            .iter()
            .map(|r| r.image_requests_by_type.get(&kind).copied().unwrap_or(0))
            .collect();
        by_type.insert(kind, median_usize(values));
    }
    TimingMedians {
        titles_ms: median_f64(runs.iter().map(|r| r.titles_ms).collect()),
        backdrop_ms: median_f64(runs.iter().map(|r| r.backdrop_ms).collect()),
        logo_ms: median_option_f64(runs.iter().map(|r| r.logo_ms).collect()),
        all_in_view_ms: median_f64(runs.iter().map(|r| r.all_in_view_ms).collect()),
        in_view_count: median_usize(runs.iter().map(|r| r.in_view_count).collect()),
        image_requests: median_usize(runs.iter().map(|r| r.image_requests).collect()),
        image_requests_by_type: by_type,
        file_requests: median_usize(runs.iter().map(|r| r.file_requests).collect()),
        max_open_image_requests: median_usize(
            runs.iter()
                .map(|r| r.max_open_image_requests)
                .collect(),
        ),
    }
}

fn print_medians(prefix: &str, m: &TimingMedians) {
    println!(
        "{prefix}: titoli visibili {:.1} ms, sfondo del banner {:.1} ms, logo del banner {}, tutte le immagini in vista {:.1} ms ({} immagini), richieste di immagini {} ({}), richieste file {}, massimo contemporaneo {}",
        m.titles_ms,
        m.backdrop_ms,
        format_logo(m.logo_ms),
        m.all_in_view_ms,
        m.in_view_count,
        m.image_requests,
        format_by_type(&m.image_requests_by_type),
        m.file_requests,
        m.max_open_image_requests,
    );
}

pub(super) fn wait_image_cache_files(dir: &std::path::Path) {
    let images = dir.join("images");
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut last_count = 0usize;
    let mut stable_since = Instant::now();
    loop {
        let mut img_count = 0usize;
        let mut tmp_count = 0usize;
        if let Ok(entries) = std::fs::read_dir(&images) {
            for entry in entries.flatten() {
                match entry.path().extension().and_then(|e| e.to_str()) {
                    Some("img") => img_count += 1,
                    Some("tmp") => tmp_count += 1,
                    _ => {}
                }
            }
        }
        if img_count > 0 && img_count != last_count {
            last_count = img_count;
            stable_since = Instant::now();
        }
        if img_count > 0 && tmp_count == 0 && stable_since.elapsed() >= Duration::from_millis(500)
        {
            return;
        }
        if Instant::now() >= deadline {
            panic!(
                "cache immagini non popolata entro 10 s: {} file .img, {} .tmp in {}",
                img_count,
                tmp_count,
                images.display()
            );
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn test_jellyfin_demo_shows_home_resume_sheet_seasons_and_episodes() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let ctx = egui::Context::default();
    let mut app = jellyfin_test_app(&server);
    app.connect(&ctx);
    let size = window_size();
    let deadline = Instant::now() + HOME_DEADLINE;

    loop {
        let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        let hero_ok = app.hero_item().is_some_and(|h| h.id == MOVIE_LOGO_WIDE);
        if hero_ok && !app.resume_items.is_empty() && !app.is_loading() {
            break;
        }
        if Instant::now() >= deadline {
            panic!(
                "home non pronta entro 20 s: hero={:?}, resume={}, loading={}",
                app.hero_item().map(|h| h.id),
                app.resume_items.len(),
                app.is_loading()
            );
        }
        thread::sleep(FRAME_INTERVAL);
    }

    assert_eq!(
        app.hero_item().expect("hero").id,
        MOVIE_LOGO_WIDE,
        "l'hero deve essere il film wide"
    );
    let resume_ids: Vec<&str> = app.resume_items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(
        resume_ids,
        vec![
            EPISODE_WITH_IMAGE,
            MOVIE_WITH_THUMB,
            EPISODE_WITHOUT_IMAGE,
            MOVIE_ONLY_BACKDROP,
            MOVIE_NO_IMAGES
        ],
        "Continua a guardare deve avere gli elementi di resume del server"
    );
    // New-look cards paint their title only while visible: a wider window shows all resume cards.
    let wide_size = Vec2::new(size.x + 600.0, size.y);
    let wide_out = run_frame(&ctx, wide_size, vec![], |ctx| app.draw_frame(ctx));
    let (_, texts) = collect_output(&wide_out);
    let painted: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
    assert!(
        painted.contains(&"Continua a guardare"),
        "manca la riga Continua a guardare: {painted:?}"
    );
    for item in &app.resume_items {
        let title = crate::home_view::continue_texts(item).0;
        assert!(
            painted.iter().any(|t| *t == title),
            "manca la scheda {:?} in Continua a guardare: {painted:?}",
            title
        );
    }

    app.open_detail(SERIES_WITH_LOGO.to_string(), &ctx);
    let deadline = Instant::now() + HOME_DEADLINE;
    let mut out;
    loop {
        out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        if app.seasons.len() == 2 && app.episodes.len() == 8 && !app.episodes_loading {
            break;
        }
        if Instant::now() >= deadline {
            panic!(
                "dettaglio serie non pronto entro 20 s: stagioni={}, episodi={}, loading={}, errore={:?}",
                app.seasons.len(),
                app.episodes.len(),
                app.episodes_loading,
                app.episodes_error
            );
        }
        thread::sleep(FRAME_INTERVAL);
    }
    assert_eq!(app.seasons.len(), 2, "la serie deve avere 2 stagioni");
    assert_eq!(app.episodes.len(), 8, "la stagione 1 deve avere 8 episodi");
    let episode_name = app
        .episodes
        .iter()
        .find(|ep| ep.id == EPISODE_WITH_IMAGE)
        .expect("EPISODE_WITH_IMAGE deve essere tra gli episodi")
        .name
        .clone();
    let series_logo = format!("logo_{SERIES_WITH_LOGO}");
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let logo_deadline = Instant::now() + HOME_DEADLINE;
    loop {
        let logo_painted = in_view_texture_ids(&out, screen)
            .into_iter()
            .any(|id| texture_name(&ctx, id) == series_logo);
        if logo_painted {
            break;
        }
        assert!(
            Instant::now() < logo_deadline,
            "logo della serie {series_logo:?} non dipinto"
        );
        out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        thread::sleep(FRAME_INTERVAL);
    }
    let (_, texts) = collect_output(&out);
    let painted: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
    assert!(
        painted.iter().any(|t| *t == episode_name),
        "titolo dell'episodio con immagine non dipinto: {episode_name:?} in {painted:?}"
    );

    app.open_detail(MOVIE_LOGO_WIDE.to_string(), &ctx);
    let deadline = Instant::now() + HOME_DEADLINE;
    loop {
        let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        if app.streams.len() == 6 {
            break;
        }
        if Instant::now() >= deadline {
            panic!(
                "versioni del film non pronte entro 20 s: streams={}, loading={}, errore={:?}",
                app.streams.len(),
                app.streams_loading,
                app.streams_error
            );
        }
        drop(out);
        thread::sleep(FRAME_INTERVAL);
    }
    assert_eq!(app.streams.len(), 6, "il film deve avere sei versioni");

    let instance_authority = server.origin().trim_start_matches("http://").to_string();
    let images_authority = server
        .images_origin()
        .trim_start_matches("http://")
        .to_string();
    let requests = server.requests();
    assert!(!requests.is_empty(), "nessuna richiesta registrata");
    for req in &requests {
        let host = req.header("Host").unwrap_or("");
        assert!(
            host == instance_authority || host == images_authority,
            "richiesta verso un indirizzo non locale: host={host:?} target={:?}",
            req.target
        );
    }
}

#[test]
fn test_item_image_parts_counts_backdrops_with_an_index() {
    assert_eq!(
        item_image_parts("/jellyfin/Items/a1/Images/Backdrop/0?tag=t"),
        Some(("a1", "Backdrop"))
    );
    assert_eq!(
        item_image_parts("/jellyfin/Items/a1/Images/Primary"),
        Some(("a1", "Primary"))
    );
    assert_eq!(item_image_parts("/jellyfin/Items/a1/PlaybackInfo"), None);
}

#[test]
#[ignore = "timing: run by hand, see HOW_WE_WORK.md"]
fn image_timing_home() {
    print_header();
    let mut runs = Vec::new();
    for run in 1..=5 {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        server.set_image_delay(DEMO_IMAGE_DELAY);
        let timing = measure_home_image_timing(&server);
        assert!(
            timing
                .in_view_kinds
                .iter()
                .any(|k| matches!(k, TextureKind::Poster | TextureKind::Landscape)),
            "esecuzione {run}: nessun poster o immagine landscape in vista ({:?})",
            timing.in_view_names
        );
        let backdrop = format!("bd_{}", timing.hero_id);
        assert!(
            timing.in_view_names.iter().any(|name| *name == backdrop),
            "esecuzione {run}: sfondo del banner {backdrop:?} non in vista ({:?})",
            timing.in_view_names
        );
        print_timing(&format!("esecuzione {run}"), &timing);
        runs.push(timing);
    }

    assert_eq!(runs.len(), 5);
    print_medians("mediane", &timing_medians(&runs));
}

#[test]
#[ignore = "timing: run by hand, see HOW_WE_WORK.md"]
fn image_timing_reopen() {
    print_header();
    let mut first_runs = Vec::new();
    let mut reopen_runs = Vec::new();
    for run in 1..=5 {
        let server = MockJellyfinServer::start().expect("start mock jellyfin");
        server.set_image_delay(DEMO_IMAGE_DELAY);
        server.set_rotate_tokens(true);
        let dir = image_cache_test_dir("riapertura");
        let cache = Arc::new(ImageCache::new(dir.clone()));
        let first = measure_home_image_timing_with_cache(&server, Some(cache));
        assert!(
            first.image_requests > 0,
            "esecuzione {run}: la prima apertura non ha fatto richieste di immagini"
        );
        wait_image_cache_files(&dir);
        server.clear_requests();
        let cache = Arc::new(ImageCache::new(dir.clone()));
        let reopen = measure_home_image_timing_with_cache(&server, Some(cache));
        let asked_again: Vec<String> = server
            .requests()
            .into_iter()
            .filter(|r| r.host == MockHost::Images)
            .map(|r| {
                format!(
                    "{} {} token={:?}",
                    r.method,
                    r.target,
                    r.header("X-Emby-Token")
                )
            })
            .collect();
        assert!(
            reopen.file_requests == 0,
            "esecuzione {run}: riapertura con {} richieste file alle immagini: {:?}",
            reopen.file_requests,
            asked_again
        );
        print_timing(&format!("esecuzione {run}, prima apertura"), &first);
        print_timing(&format!("esecuzione {run}, riapertura"), &reopen);
        first_runs.push(first);
        reopen_runs.push(reopen);
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert_eq!(first_runs.len(), 5);
    assert_eq!(reopen_runs.len(), 5);
    print_medians("mediane prima apertura", &timing_medians(&first_runs));
    print_medians("mediane riapertura", &timing_medians(&reopen_runs));
}
