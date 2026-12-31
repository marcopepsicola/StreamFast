use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::mock_jellyfin::MockJellyfinServer;
use crate::theme;
use crate::tmdb::TmdbKeyState;

use super::label_facts::is_facts_path;
use super::tmdb_fallback::{api_requests, fake_hosts, request_path, wait_key_state};

use super::*;

const WINDOW_W: f32 = 1240.0;
const WINDOW_H: f32 = 760.0;
const FRAME_INTERVAL: Duration = Duration::from_millis(16);
const QUIET_PERIOD: Duration = Duration::from_millis(700);
const IMAGE_DELAY: Duration = Duration::from_millis(150);
const IMAGE_BANDWIDTH: u64 = 4_000_000;
const POSTER_SEGMENT: &str = "w1000_and_h1500_face";
const CATALOG_DELAY: Duration = Duration::from_millis(800);
const CATALOG_SIZE: usize = 200;
const SCROLL_SPEED_PX_PER_S: f32 = 900.0;
const SCROLL_SPEED_FAST_PX_PER_S: f32 = 2500.0;
const FILM_SCROLL_SECS: f32 = 15.0;
const FILM_FAST_SCROLL_SECS: f32 = 6.0;
const LONG_PAGE_TITLES: usize = 6000;
const LONG_PAGE_FRAMES: usize = 300;
const END_QUIET: Duration = Duration::from_secs(2);
const END_PAGE_LIMIT: Duration = Duration::from_secs(60);
const SETTLE_TIMEOUT: Duration = Duration::from_secs(60);
const PICTURES_WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const POINTER_POS: Pos2 = Pos2::new(620.0, 380.0);

fn window_size() -> Vec2 {
    Vec2::new(WINDOW_W, WINDOW_H)
}

fn speed_test_app(server: &MockJellyfinServer) -> StreamFastApp {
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

fn configure_speed_server(server: &MockJellyfinServer) {
    server.set_catalog_size(CATALOG_SIZE);
    server.set_catalog_delay(CATALOG_DELAY);
    server.set_image_delay(IMAGE_DELAY);
    server.set_image_bandwidth(IMAGE_BANDWIDTH);
    server.set_poster_segment(POSTER_SEGMENT);
}

fn texture_name(ctx: &egui::Context, id: egui::TextureId) -> String {
    let mgr = ctx.tex_manager();
    let guard = mgr.read();
    guard.meta(id).map(|m| m.name.clone()).unwrap_or_default()
}

fn walk_shape<'a>(
    shape: &'a egui::epaint::Shape,
    clip: Rect,
    f: &mut impl FnMut(&'a egui::epaint::Shape, Rect),
) {
    match shape {
        egui::epaint::Shape::Vec(v) => {
            for inner in v {
                walk_shape(inner, clip, f);
            }
        }
        other => f(other, clip),
    }
}

fn walk_shapes<'a>(
    out: &'a egui::FullOutput,
    f: &mut impl FnMut(&'a egui::epaint::Shape, Rect),
) {
    for cs in &out.shapes {
        walk_shape(&cs.shape, cs.clip_rect, f);
    }
}

fn visible_on_screen(rect: Rect, clip: Rect, screen: Rect) -> bool {
    let r = rect.intersect(clip).intersect(screen);
    r.width() > 0.0 && r.height() > 0.0
}

fn is_poster_card_rect(rect: Rect) -> bool {
    let w = rect.width();
    let h = rect.height();
    if !(130.0..=270.0).contains(&w) || h <= 0.0 {
        return false;
    }
    (h / w - theme::POSTER_H / theme::POSTER_W).abs() < 0.02
}

fn is_card_rounding(r: Rounding) -> bool {
    let want = theme::RADIUS_CARD;
    (r.nw - want).abs() < 0.01
        && (r.ne - want).abs() < 0.01
        && (r.sw - want).abs() < 0.01
        && (r.se - want).abs() < 0.01
}

struct PosterCard {
    rect: Rect,
    poster_id: Option<String>,
}

/// Poster cards painted in view: either a poster texture (picture arrived) or a card-sized
/// SURFACE rectangle (loading or missing picture).
fn poster_cards_in_view(
    ctx: &egui::Context,
    out: &egui::FullOutput,
    screen: Rect,
) -> Vec<PosterCard> {
    let mut cards = Vec::new();
    walk_shapes(out, &mut |shape, clip| {
        let egui::epaint::Shape::Rect(rs) = shape else {
            return;
        };
        if !visible_on_screen(rs.rect, clip, screen) || !is_poster_card_rect(rs.rect) {
            return;
        }
        let textured = rs.fill_texture_id != egui::TextureId::default() && rs.uv.is_positive();
        if textured {
            let name = texture_name(ctx, rs.fill_texture_id);
            if let Some(id) = name.strip_prefix("poster_") {
                cards.push(PosterCard {
                    rect: rs.rect,
                    poster_id: Some(id.to_string()),
                });
            }
        } else if (rs.fill == theme::SURFACE || rs.fill == theme::SURFACE_HOVER)
            && is_card_rounding(rs.rounding)
        {
            cards.push(PosterCard {
                rect: rs.rect,
                poster_id: None,
            });
        }
    });
    cards
}

fn text_shapes(out: &egui::FullOutput) -> Vec<(String, Rect)> {
    let mut texts = Vec::new();
    walk_shapes(out, &mut |shape, _clip| {
        if let egui::epaint::Shape::Text(t) = shape {
            let rect = Rect::from_min_size(t.pos, t.galley.size());
            texts.push((t.galley.job.text.clone(), rect));
        }
    });
    texts
}

fn mean(values: &[f32]) -> Option<f32> {
    if values.is_empty() {
        None
    } else {
        Some(values.iter().sum::<f32>() / values.len() as f32)
    }
}

fn all_wanted_settled(app: &StreamFastApp) -> bool {
    app.images.wanted().iter().all(|job| {
        app.images.get(job.key.kind, &job.key.id).is_some()
            || app.images.has_failed(job.key.kind, &job.key.id)
    })
}

fn wait_at_rest(
    ctx: &egui::Context,
    app: &mut StreamFastApp,
    server: &MockJellyfinServer,
    nav: NavFilter,
) -> egui::FullOutput {
    let size = window_size();
    let started = Instant::now();
    let deadline = started + SETTLE_TIMEOUT;
    let mut next_frame = Instant::now();
    loop {
        let now = Instant::now();
        if now < next_frame {
            thread::sleep(next_frame - now);
        }
        let frame_start = Instant::now();
        let out = run_frame(ctx, size, vec![], |ctx| app.draw_frame(ctx));
        next_frame = frame_start + FRAME_INTERVAL;
        let requests = server.requests();
        let unanswered = requests
            .iter()
            .filter(|r| r.answered_at.is_none())
            .count();
        let last_received = requests.iter().map(|r| r.received_at).max();
        let now = Instant::now();
        let quiet_for = last_received
            .map(|t| now.saturating_duration_since(t))
            .unwrap_or_else(|| now.saturating_duration_since(started));
        let page_ready = match nav {
            NavFilter::Home => app
                .hero_item()
                .is_some_and(|h| app.images.get(ImageKind::Backdrop, &h.id).is_some()),
            NavFilter::Movies => !app.page_titles.titles(false).is_empty(),
            NavFilter::Series => !app.page_titles.titles(true).is_empty(),
        };
        if app.manifest.is_some()
            && !app.is_loading()
            && page_ready
            && unanswered == 0
            && app.images.in_flight() == 0
            && all_wanted_settled(app)
            && quiet_for >= QUIET_PERIOD
        {
            return out;
        }
        if now >= deadline {
            panic!(
                "pagina {nav:?} non pronta entro 60 s: manifest={}, loading={}, pronta={}, unanswered={}, in_flight={}, wanted={}, quiet={:.0} ms",
                app.manifest.is_some(),
                app.is_loading(),
                page_ready,
                unanswered,
                app.images.in_flight(),
                all_wanted_settled(app),
                quiet_for.as_secs_f64() * 1000.0,
            );
        }
    }
}

struct HomeCatalogs {
    ids: Vec<String>,
    names: Vec<String>,
}

fn home_catalogs(app: &StreamFastApp) -> HomeCatalogs {
    let catalogs = app
        .manifest
        .as_ref()
        .map(|m| m.catalogs.clone())
        .unwrap_or_default();
    HomeCatalogs {
        ids: catalogs.iter().map(|c| c.id.clone()).collect(),
        names: catalogs.iter().map(|c| c.name.clone()).collect(),
    }
}

fn home_row_anchor(out: &egui::FullOutput, catalogs: &HomeCatalogs) -> Option<f32> {
    let texts = text_shapes(out);
    let pitch = crate::home_view::catalog_row_h(window_size()) + theme::SECTION_GAP;
    let mut anchor = None;
    for (text, rect) in &texts {
        if let Some(k) = catalogs.names.iter().position(|n| n == text) {
            let row_top = rect.center().y - theme::MIN_HIT * 0.5;
            let estimate = row_top - k as f32 * pitch;
            if anchor.is_none() {
                anchor = Some(estimate);
            }
        }
    }
    anchor
}

#[derive(Default)]
struct PictureStats {
    pairs_total: u64,
    pairs_missing: u64,
    any_picture: bool,
}

impl PictureStats {
    fn observe(&mut self, cards: &[PosterCard]) {
        let with_picture = cards.iter().filter(|c| c.poster_id.is_some()).count();
        if with_picture > 0 {
            self.any_picture = true;
        }
        self.pairs_total += cards.len() as u64;
        self.pairs_missing += (cards.len() - with_picture) as u64;
    }

    fn share_without_picture(&self) -> f64 {
        if self.pairs_total == 0 {
            0.0
        } else {
            100.0 * self.pairs_missing as f64 / self.pairs_total as f64
        }
    }
}

struct HomeStats {
    seen_rows: HashSet<usize>,
    seen_placeholder_rows: HashSet<usize>,
    row_placeholder_ms: Vec<f64>,
    ms_with_any_placeholder: f64,
    pictures: PictureStats,
}

impl HomeStats {
    fn new(rows: usize) -> Self {
        Self {
            seen_rows: HashSet::new(),
            seen_placeholder_rows: HashSet::new(),
            row_placeholder_ms: vec![0.0; rows],
            ms_with_any_placeholder: 0.0,
            pictures: PictureStats::default(),
        }
    }

    fn observe(
        &mut self,
        span_ms: f64,
        cards: &[PosterCard],
        anchor: Option<f32>,
        catalogs: &HomeCatalogs,
        app: &StreamFastApp,
    ) {
        self.pictures.observe(cards);
        let Some(anchor) = anchor else {
            return;
        };
        let row_h = crate::home_view::catalog_row_h(window_size());
        let pitch = row_h + theme::SECTION_GAP;
        let mut any_placeholder = false;
        for k in 0..catalogs.ids.len() {
            let top = anchor + k as f32 * pitch;
            if top + row_h <= theme::TOP_BAR_HEIGHT || top >= WINDOW_H {
                continue;
            }
            self.seen_rows.insert(k);
            let placeholder = !app.catalog_rows.contains_key(&catalogs.ids[k])
                && !app.catalog_errors.contains_key(&catalogs.ids[k]);
            if placeholder {
                any_placeholder = true;
                self.seen_placeholder_rows.insert(k);
                self.row_placeholder_ms[k] += span_ms;
            }
        }
        if any_placeholder {
            self.ms_with_any_placeholder += span_ms;
        }
    }

    fn longest_row_ms(&self) -> f64 {
        self.row_placeholder_ms
            .iter()
            .copied()
            .fold(0.0, f64::max)
    }
}

struct HomeReport {
    placeholder_rows: usize,
    ms_with_any_placeholder: f64,
    longest_row_ms: f64,
    share_without_picture: f64,
    pairs_missing: u64,
    pairs_total: u64,
    ms_after_stop: f64,
    facts_requests: usize,
}

fn facts_request_count(server: &MockJellyfinServer) -> usize {
    api_requests(server)
        .into_iter()
        .filter(|r| is_facts_path(request_path(&r.target)))
        .count()
}

fn run_home_scroll(speed: f32, labels_on: bool, with_tmdb: bool) -> HomeReport {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    configure_speed_server(&server);
    let ctx = egui::Context::default();
    let mut app = speed_test_app(&server);
    app.poster_labels_enabled = labels_on;
    if with_tmdb {
        app.tmdb_hosts = Some(fake_hosts(&server));
    }
    app.connect(&ctx);
    if with_tmdb {
        wait_key_state(&mut app, &ctx, |s| matches!(s, TmdbKeyState::Present(_)));
    }
    let size = window_size();
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    wait_at_rest(&ctx, &mut app, &server, NavFilter::Home);
    let _ = run_frame(
        &ctx,
        size,
        vec![egui::Event::PointerMoved(POINTER_POS)],
        |ctx| app.draw_frame(ctx),
    );
    let catalogs = home_catalogs(&app);
    assert!(!catalogs.ids.is_empty(), "manifest without catalogs");
    let mut stats = HomeStats::new(catalogs.ids.len());

    let mut next_frame = Instant::now();
    let mut prev_start: Option<Instant> = None;
    let mut prev_sample = Instant::now();
    let mut prev_anchor: Option<f32> = None;
    let mut no_move = 0u32;
    let stop_time: Instant;
    let last_cards: Vec<PosterCard>;
    let scroll_deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if Instant::now() >= scroll_deadline {
            panic!("Home scroll did not reach the bottom within 60 s");
        }
        let now = Instant::now();
        if now < next_frame {
            thread::sleep(next_frame - now);
        }
        let frame_start = Instant::now();
        let dt = prev_start
            .map(|t| frame_start.saturating_duration_since(t))
            .unwrap_or(FRAME_INTERVAL)
            .min(Duration::from_millis(100));
        prev_start = Some(frame_start);
        let delta_y = -speed * dt.as_secs_f32();
        let out = run_frame(
            &ctx,
            size,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, delta_y),
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.draw_frame(ctx),
        );
        let frame_at = Instant::now();
        next_frame = frame_start + FRAME_INTERVAL;
        let span_ms = frame_at.saturating_duration_since(prev_sample).as_secs_f64() * 1000.0;
        prev_sample = frame_at;

        let cards = poster_cards_in_view(&ctx, &out, screen);
        let anchor = home_row_anchor(&out, &catalogs);
        stats.observe(span_ms, &cards, anchor, &catalogs, &app);

        match (prev_anchor, anchor) {
            (Some(prev), Some(now)) if (prev - now).abs() < 0.02 => no_move += 1,
            (_, Some(_)) => no_move = 0,
            _ => no_move = 0,
        }
        prev_anchor = anchor;
        if no_move >= 2 {
            stop_time = frame_at;
            last_cards = cards;
            break;
        }
    }

    let mut ms_after_stop = 0.0;
    let already_done =
        !last_cards.is_empty() && last_cards.iter().all(|c| c.poster_id.is_some());
    if !already_done {
        let deadline = Instant::now() + PICTURES_WAIT_TIMEOUT;
        let mut done = false;
        loop {
            let now = Instant::now();
            if now < next_frame {
                thread::sleep(next_frame - now);
            }
            let frame_start = Instant::now();
            let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
            let frame_at = Instant::now();
            next_frame = frame_start + FRAME_INTERVAL;
            let span_ms =
                frame_at.saturating_duration_since(prev_sample).as_secs_f64() * 1000.0;
            prev_sample = frame_at;
            let cards = poster_cards_in_view(&ctx, &out, screen);
            let anchor = home_row_anchor(&out, &catalogs);
            stats.observe(span_ms, &cards, anchor, &catalogs, &app);
            if !cards.is_empty() && cards.iter().all(|c| c.poster_id.is_some()) {
                ms_after_stop = frame_at.saturating_duration_since(stop_time).as_secs_f64() * 1000.0;
                done = true;
                break;
            }
            if frame_at >= deadline {
                break;
            }
        }
        assert!(
            done,
            "pictures in view did not all arrive within 60 s: missing {} of {}",
            stats.pictures.pairs_missing,
            stats.pictures.pairs_total
        );
    }

    assert!(!stats.seen_rows.is_empty(), "no catalog row seen in view");
    assert!(
        stats.pictures.pairs_total > 0 && stats.pictures.any_picture,
        "no poster picture arrived in view"
    );
    if with_tmdb {
        // After the stop keep drawing for 2 s so the posters left in view can ask.
        let draw_until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < draw_until {
            let now = Instant::now();
            if now < next_frame {
                thread::sleep(next_frame - now);
            }
            let frame_start = Instant::now();
            let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
            next_frame = frame_start + FRAME_INTERVAL;
        }
    }
    let facts_requests = facts_request_count(&server);
    HomeReport {
        placeholder_rows: stats.seen_placeholder_rows.len(),
        ms_with_any_placeholder: stats.ms_with_any_placeholder,
        longest_row_ms: stats.longest_row_ms(),
        share_without_picture: stats.pictures.share_without_picture(),
        pairs_missing: stats.pictures.pairs_missing,
        pairs_total: stats.pictures.pairs_total,
        ms_after_stop,
        facts_requests,
    }
}

fn print_home_line(label: &str, r: &HomeReport) {
    println!(
        "SPEED home_scroll {label}: righe segnaposto in vista {}, ms con una riga segnaposto in vista {:.1}, attesa massima di una riga {:.1} ms, schede senza immagine {:.1}% ({}/{}), ms dopo lo stop per tutte le immagini in vista {:.1}, richieste facts {}",
        r.placeholder_rows,
        r.ms_with_any_placeholder,
        r.longest_row_ms,
        r.share_without_picture,
        r.pairs_missing,
        r.pairs_total,
        r.ms_after_stop,
        r.facts_requests,
    );
}

#[test]
#[ignore = "timing: run by hand, see HOW_WE_WORK.md"]
fn speed_home_scroll() {
    for (speed, label) in [
        (SCROLL_SPEED_PX_PER_S, "900 px/s"),
        (SCROLL_SPEED_FAST_PX_PER_S, "2500 px/s"),
    ] {
        let mut runs = Vec::new();
        for run in 1..=3 {
            let report = run_home_scroll(speed, true, false);
            print_home_line(&format!("{label} corsa {run}"), &report);
            runs.push(report);
        }
        let median = median_home_report(&runs);
        print_home_line(&format!("{label} mediana"), &median);
    }
}

fn median_home_report(runs: &[HomeReport]) -> HomeReport {
    HomeReport {
        placeholder_rows: median_usize(runs.iter().map(|r| r.placeholder_rows).collect()),
        ms_with_any_placeholder: median_f64(
            runs.iter().map(|r| r.ms_with_any_placeholder).collect(),
        ),
        longest_row_ms: median_f64(runs.iter().map(|r| r.longest_row_ms).collect()),
        share_without_picture: median_f64(runs.iter().map(|r| r.share_without_picture).collect()),
        pairs_missing: median_u64(runs.iter().map(|r| r.pairs_missing).collect()),
        pairs_total: median_u64(runs.iter().map(|r| r.pairs_total).collect()),
        ms_after_stop: median_f64(runs.iter().map(|r| r.ms_after_stop).collect()),
        facts_requests: median_usize(runs.iter().map(|r| r.facts_requests).collect()),
    }
}

#[test]
#[ignore = "timing: run by hand, see HOW_WE_WORK.md"]
fn speed_home_labels_tmdb() {
    let label = "2500 px/s";
    let mut off_runs = Vec::new();
    let mut on_runs = Vec::new();
    for run in 1..=3 {
        for (labels_on, tag) in [(false, "etichette spente"), (true, "etichette accese")] {
            let report =
                run_home_scroll(SCROLL_SPEED_FAST_PX_PER_S, labels_on, true);
            if labels_on {
                assert!(
                    report.facts_requests > 0,
                    "labels on asked no facts (run {run})"
                );
            } else {
                assert_eq!(
                    report.facts_requests, 0,
                    "labels off asked facts (run {run})"
                );
            }
            print_home_line(&format!("{label} {tag} corsa {run}"), &report);
            if labels_on {
                on_runs.push(report);
            } else {
                off_runs.push(report);
            }
        }
    }
    for (tag, runs) in [
        ("etichette spente", &off_runs),
        ("etichette accese", &on_runs),
    ] {
        let median = median_home_report(runs);
        print_home_line(&format!("{label} {tag} mediana"), &median);
    }
}

fn grid_cols_for_window() -> usize {
    let gap = theme::POSTER_GAP_DESKTOP;
    let pad = theme::page_padding(WINDOW_W);
    let avail = (WINDOW_W - pad * 2.0).max(240.0);
    let poster = theme::poster_size(window_size());
    ((avail + gap) / (poster.x + gap)).floor().max(2.0) as usize
}

struct FilmGrid {
    top: f32,
    cols: usize,
    pitch: f32,
}

fn film_grid_info(
    out: &egui::FullOutput,
    cards: &[PosterCard],
    titles: &[CatalogItem],
) -> Option<FilmGrid> {
    if titles.is_empty() || cards.is_empty() {
        return None;
    }
    let poster_h = cards[0].rect.height();
    let pitch = poster_h + theme::POSTER_GAP_DESKTOP;
    let mut per_top: HashMap<i32, usize> = HashMap::new();
    for card in cards {
        *per_top
            .entry((card.rect.top() * 2.0).round() as i32)
            .or_insert(0) += 1;
    }
    let cols = per_top
        .values()
        .copied()
        .max()
        .filter(|&n| n >= 2)
        .unwrap_or_else(grid_cols_for_window);
    let id_index: HashMap<&str, usize> = titles
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id.as_str(), i))
        .collect();
    let mut anchors = Vec::new();
    for card in cards {
        if let Some(id) = &card.poster_id {
            if let Some(&idx) = id_index.get(id.as_str()) {
                let line = (idx / cols) as f32;
                anchors.push(card.rect.top() - line * pitch);
            }
        }
    }
    if anchors.is_empty() {
        let name_index: HashMap<&str, usize> = titles
            .iter()
            .enumerate()
            .map(|(i, t)| (t.name.as_str(), i))
            .collect();
        for (text, rect) in text_shapes(out) {
            if let Some(&idx) = name_index.get(text.as_str()) {
                let card_top = rect.center().y - poster_h * 0.5;
                let line = (idx / cols) as f32;
                anchors.push(card_top - line * pitch);
            }
        }
    }
    let top = mean(&anchors)?;
    Some(FilmGrid { top, cols, pitch })
}

fn film_end_in_view(out: &egui::FullOutput, cards: &[PosterCard], titles: &[CatalogItem]) -> bool {
    if titles.is_empty() {
        return true;
    }
    let Some(grid) = film_grid_info(out, cards, titles) else {
        return false;
    };
    let lines = (titles.len() + grid.cols - 1) / grid.cols;
    let bottom = grid.top + lines as f32 * grid.pitch + 24.0;
    bottom <= WINDOW_H + 0.5
}

struct FilmScrollReport {
    share_without_picture: f64,
    pairs_missing: u64,
    pairs_total: u64,
    end_in_view_ms: f64,
    ms_after_stop: f64,
}

fn run_film_scroll(speed: f32, secs: f32) -> FilmScrollReport {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    configure_speed_server(&server);
    let ctx = egui::Context::default();
    let mut app = speed_test_app(&server);
    app.connect(&ctx);
    app.nav = NavFilter::Movies;
    let size = window_size();
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    wait_at_rest(&ctx, &mut app, &server, NavFilter::Movies);
    let _ = run_frame(
        &ctx,
        size,
        vec![egui::Event::PointerMoved(POINTER_POS)],
        |ctx| app.draw_frame(ctx),
    );

    let mut stats = PictureStats::default();
    let mut end_in_view_ms = 0.0;
    let mut next_frame = Instant::now();
    let mut prev_start: Option<Instant> = None;
    let mut prev_sample = Instant::now();
    let scroll_start = Instant::now();
    let scroll_end = scroll_start + Duration::from_secs_f32(secs);
    let mut last_all = false;
    while Instant::now() < scroll_end {
        let now = Instant::now();
        if now < next_frame {
            thread::sleep(next_frame - now);
        }
        let frame_start = Instant::now();
        let dt = prev_start
            .map(|t| frame_start.saturating_duration_since(t))
            .unwrap_or(FRAME_INTERVAL)
            .min(Duration::from_millis(100));
        prev_start = Some(frame_start);
        let delta_y = -speed * dt.as_secs_f32();
        let out = run_frame(
            &ctx,
            size,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, delta_y),
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.draw_frame(ctx),
        );
        let frame_at = Instant::now();
        next_frame = frame_start + FRAME_INTERVAL;
        let span_ms = frame_at.saturating_duration_since(prev_sample).as_secs_f64() * 1000.0;
        prev_sample = frame_at;
        let cards = poster_cards_in_view(&ctx, &out, screen);
        stats.observe(&cards);
        let titles = app.page_titles.titles(false);
        if film_end_in_view(&out, &cards, titles) {
            end_in_view_ms += span_ms;
        }
        last_all = !cards.is_empty() && cards.iter().all(|c| c.poster_id.is_some());
    }
    let stop_time = Instant::now();

    let mut ms_after_stop = 0.0;
    if !last_all {
        let deadline = Instant::now() + PICTURES_WAIT_TIMEOUT;
        let mut done = false;
        loop {
            let now = Instant::now();
            if now < next_frame {
                thread::sleep(next_frame - now);
            }
            let frame_start = Instant::now();
            let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
            let frame_at = Instant::now();
            next_frame = frame_start + FRAME_INTERVAL;
            let cards = poster_cards_in_view(&ctx, &out, screen);
            stats.observe(&cards);
            if !cards.is_empty() && cards.iter().all(|c| c.poster_id.is_some()) {
                ms_after_stop = frame_at.saturating_duration_since(stop_time).as_secs_f64() * 1000.0;
                done = true;
                break;
            }
            if frame_at >= deadline {
                break;
            }
        }
        assert!(
            done,
            "Film pictures in view did not all arrive within 60 s: missing {} of {}",
            stats.pairs_missing, stats.pairs_total
        );
    }

    assert!(stats.pairs_total > 0, "no poster card seen in view on Film");
    assert!(stats.any_picture, "no poster picture arrived in view on Film");
    FilmScrollReport {
        share_without_picture: stats.share_without_picture(),
        pairs_missing: stats.pairs_missing,
        pairs_total: stats.pairs_total,
        end_in_view_ms,
        ms_after_stop,
    }
}

fn print_film_scroll_line(label: &str, r: &FilmScrollReport) {
    println!(
        "SPEED film_scroll {label}: schede senza immagine {:.1}% ({}/{}), ms con la fine della lista in vista {:.1}, ms dopo lo stop per tutte le immagini in vista {:.1}",
        r.share_without_picture,
        r.pairs_missing,
        r.pairs_total,
        r.end_in_view_ms,
        r.ms_after_stop,
    );
}

#[test]
#[ignore = "timing: run by hand, see HOW_WE_WORK.md"]
fn speed_film_scroll() {
    for (speed, secs, label) in [
        (SCROLL_SPEED_PX_PER_S, FILM_SCROLL_SECS, "900 px/s"),
        (SCROLL_SPEED_FAST_PX_PER_S, FILM_FAST_SCROLL_SECS, "2500 px/s"),
    ] {
        let mut runs = Vec::new();
        for run in 1..=3 {
            let report = run_film_scroll(speed, secs);
            print_film_scroll_line(&format!("{label} corsa {run}"), &report);
            runs.push(report);
        }
        let median = FilmScrollReport {
            share_without_picture: median_f64(
                runs.iter().map(|r| r.share_without_picture).collect(),
            ),
            pairs_missing: median_u64(runs.iter().map(|r| r.pairs_missing).collect()),
            pairs_total: median_u64(runs.iter().map(|r| r.pairs_total).collect()),
            end_in_view_ms: median_f64(runs.iter().map(|r| r.end_in_view_ms).collect()),
            ms_after_stop: median_f64(runs.iter().map(|r| r.ms_after_stop).collect()),
        };
        print_film_scroll_line(&format!("{label} mediana"), &median);
    }
}

/// Film page with 6000 titles put straight into `page_titles`, no server; scrolls to the
/// middle and prints the median and longest ms spent in `draw_frame` over 300 frames.
#[test]
#[ignore = "timing: run by hand, see HOW_WE_WORK.md"]
fn speed_long_page() {
    let log = MockLog::default();
    let status = Arc::new(Mutex::new(PlayerStatus::default()));
    let nf = Arc::new(Mutex::new(None));
    let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
    app.nav = NavFilter::Movies;
    let items: Vec<CatalogItem> = (0..LONG_PAGE_TITLES)
        .map(|i| {
            let id = format!("lp{i:05}");
            poster_test_item(
                &id,
                "movie",
                &format!("Lungo {i:05}"),
                &format!("/p/{id}.png"),
            )
        })
        .collect();
    app.page_titles.add(&items);
    let ctx = egui::Context::default();
    let size = window_size();
    let gap = theme::POSTER_GAP_DESKTOP;
    let pad = theme::page_padding(WINDOW_W);
    let avail = (WINDOW_W - pad * 2.0).max(240.0);
    let poster = theme::poster_size(size);
    let cols = ((avail + gap) / (poster.x + gap)).floor().max(2.0) as usize;
    let card_w = ((avail - gap * (cols.saturating_sub(1) as f32)) / cols as f32)
        .floor()
        .max(140.0);
    let poster_h = (card_w * poster.y / poster.x).round();
    let lines = (LONG_PAGE_TITLES + cols - 1) / cols;
    let half = (lines as f32 * (poster_h + gap) * 0.5).round();
    let _ = run_frame(&ctx, size, vec![egui::Event::PointerMoved(POINTER_POS)], |ctx| {
        app.draw_frame(ctx)
    });
    let _ = run_frame(
        &ctx,
        size,
        vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, -half),
            modifiers: egui::Modifiers::NONE,
        }],
        |ctx| app.draw_frame(ctx),
    );
    let mut probe = None;
    for _ in 0..2 {
        probe = Some(run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx)));
    }
    let painted: Vec<usize> = probe
        .as_ref()
        .map(|out| {
            text_shapes(out)
                .into_iter()
                .filter_map(|(text, _)| {
                    text.strip_prefix("Lungo ")
                        .and_then(|rest| rest.parse::<usize>().ok())
                })
                .collect()
        })
        .unwrap_or_default();
    assert!(
        !painted.is_empty() && painted.iter().min().copied().unwrap_or(0) > 500,
        "long page did not scroll to the middle: painted {painted:?}"
    );
    let mut times = Vec::with_capacity(LONG_PAGE_FRAMES);
    for _ in 0..LONG_PAGE_FRAMES {
        let mut ms = 0.0;
        let _ = run_frame(&ctx, size, vec![], |ctx| {
            let start = Instant::now();
            app.draw_frame(ctx);
            ms = start.elapsed().as_secs_f64() * 1000.0;
        });
        times.push(ms);
    }
    let longest = times.iter().copied().fold(0.0, f64::max);
    let median = median_f64(times);
    println!(
        "SPEED long_page: ms in draw_frame mediana {:.2}, massima {:.2} ({} frame, {} titoli)",
        median, longest, LONG_PAGE_FRAMES, LONG_PAGE_TITLES
    );
}

fn run_film_end(nav: NavFilter, fail: bool) -> (usize, usize, usize) {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    configure_speed_server(&server);
    server.set_catalog_delay(Duration::from_millis(20));
    server.set_image_delay(Duration::ZERO);
    server.set_image_bandwidth(0);
    let ctx = egui::Context::default();
    let mut app = speed_test_app(&server);
    app.connect(&ctx);
    app.nav = nav;
    let size = window_size();
    wait_at_rest(&ctx, &mut app, &server, nav);
    let _ = run_frame(
        &ctx,
        size,
        vec![egui::Event::PointerMoved(POINTER_POS)],
        |ctx| app.draw_frame(ctx),
    );
    let want_series = matches!(nav, NavFilter::Series);
    let page_catalogs = app
        .manifest
        .as_ref()
        .map(|m| {
            m.catalogs
                .iter()
                .filter(|c| {
                    if want_series {
                        is_series(&c.media_type)
                    } else {
                        !is_series(&c.media_type)
                    }
                })
                .count()
        })
        .unwrap_or(0);
    let server_titles = page_catalogs * CATALOG_SIZE;

    server.clear_requests();
    if fail {
        server.fail_next_catalog_requests(2);
    }
    let scroll_start = Instant::now();
    let deadline = scroll_start + END_PAGE_LIMIT;
    let mut next_frame = Instant::now();
    let mut last_count = app.page_titles.titles(want_series).len();
    let mut last_new = scroll_start;
    loop {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        if now < next_frame {
            thread::sleep(next_frame - now);
        }
        let frame_start = Instant::now();
        let out = run_frame(
            &ctx,
            size,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -100_000.0),
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.draw_frame(ctx),
        );
        let _ = out;
        next_frame = frame_start + FRAME_INTERVAL;
        let count = app.page_titles.titles(want_series).len();
        if count > last_count {
            last_count = count;
            last_new = Instant::now();
        }
        if last_new.elapsed() >= END_QUIET {
            let pending = server
                .requests()
                .iter()
                .any(|r| r.target.contains("ParentId=") && r.answered_at.is_none());
            if !pending {
                break;
            }
        }
    }
    let titles = app.page_titles.titles(want_series).len();
    let requests = server
        .requests()
        .iter()
        .filter(|r| r.target.contains("ParentId="))
        .count();
    assert!(titles > 0, "no title reached on {nav:?}");
    assert!(requests > 0, "no catalog request made on {nav:?}");
    (titles, server_titles, requests)
}

#[test]
#[ignore = "timing: run by hand, see HOW_WE_WORK.md"]
fn speed_film_end() {
    for (nav, label, want_series) in [
        (NavFilter::Movies, "Film", false),
        (NavFilter::Series, "Serie", true),
    ] {
        for fail in [false, true] {
            let (titles, server_titles, requests) = run_film_end(nav, fail);
            let what = if want_series { "serie" } else { "film" };
            let suffix = if fail { "con 2 errori" } else { "senza errori" };
            println!(
                "SPEED film_end {label} {suffix}: titoli distinti raggiunti {titles}, {what} sul server {server_titles}, richieste di catalogo {requests}"
            );
        }
    }
}

fn median_f64(mut values: Vec<f64>) -> f64 {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    values[values.len() / 2]
}

fn median_u64(mut values: Vec<u64>) -> u64 {
    values.sort_unstable();
    values[values.len() / 2]
}

fn median_usize(mut values: Vec<usize>) -> usize {
    values.sort_unstable();
    values[values.len() / 2]
}
