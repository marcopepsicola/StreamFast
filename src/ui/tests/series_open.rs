use std::collections::HashMap;
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, Pos2, Rect, Vec2};

use crate::aiostreams::AioStreamsClient;
use crate::mock_jellyfin::{MockJellyfinServer, MOCK_TMDB_ACCESS_TOKEN, MOCK_TMDB_API_KEY, SERIES_WITH_LOGO};
use crate::saved_series::{self, Reached, SavedSeries};
use crate::types::{CatalogItem, Episode, EpisodeOf, NextUp, Season};
use crate::theme;

use super::image_timing::jellyfin_test_app;
use super::*;

fn sheet_size() -> Vec2 {
    Vec2::new(1240.0, 760.0)
}

fn sheet_rect(size: Vec2) -> Rect {
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let modal_w = (screen.width() - 48.0)
        .clamp(320.0, 860.0)
        .min((screen.width() - 16.0).max(200.0));
    let modal_h = (screen.height() - 40.0)
        .clamp(300.0, 820.0)
        .min((screen.height() - 16.0).max(200.0));
    Rect::from_center_size(screen.center(), Vec2::new(modal_w, modal_h))
}

fn frame_sheet(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    run_frame(ctx, size, events, |ctx| app.render_detail_modal(ctx))
}

fn settled_sheet(app: &mut StreamFastApp, ctx: &egui::Context, size: Vec2) -> egui::FullOutput {
    run_settled_frame(ctx, size, |ctx| app.render_detail_modal(ctx))
}

fn click_sheet(app: &mut StreamFastApp, ctx: &egui::Context, size: Vec2, pos: Pos2) {
    let _ = frame_sheet(app, ctx, size, vec![egui::Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        let _ = frame_sheet(
            app,
            ctx,
            size,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }],
        );
    }
}

fn find_text(out: &egui::FullOutput, wanted: &str) -> Option<Rect> {
    let (_, texts) = collect_output(out);
    texts
        .iter()
        .find(|t| t.text == wanted)
        .map(|t| t.rect)
}

fn text_pos(out: &egui::FullOutput, wanted: &str) -> Pos2 {
    find_text(out, wanted)
        .unwrap_or_else(|| panic!("text {wanted:?} not painted"))
        .center()
}

fn painted_texts_colors(out: &egui::FullOutput) -> Vec<(String, Rect, egui::Color32, Rect)> {
    fn walk(
        shape: &egui::epaint::Shape,
        clip: Rect,
        out: &mut Vec<(String, Rect, egui::Color32, Rect)>,
    ) {
        match shape {
            egui::epaint::Shape::Text(t) => {
                let raw = t
                    .galley
                    .job
                    .sections
                    .first()
                    .map(|s| s.format.color)
                    .unwrap_or(egui::Color32::PLACEHOLDER);
                let color = t.override_text_color.unwrap_or(if raw == egui::Color32::PLACEHOLDER {
                    t.fallback_color
                } else {
                    raw
                });
                let rect = Rect::from_min_size(t.pos, t.galley.size());
                out.push((t.galley.job.text.clone(), rect, color, clip));
            }
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, clip, out);
                }
            }
            _ => {}
        }
    }
    let mut painted = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, cs.clip_rect, &mut painted);
    }
    painted
}

fn series_item(id: &str, name: &str) -> CatalogItem {
    CatalogItem {
        id: id.into(),
        media_type: "series".into(),
        name: name.into(),
        description: Some("Descrizione serie.".into()),
        release_info: Some("2024".into()),
        ..Default::default()
    }
}

fn ep(id: &str, season: u32, number: u32, name: &str) -> Episode {
    test_episode(id, season, number, name)
}

fn season(id: &str, number: u32) -> Season {
    test_season(id, number)
}

fn resume_entry(id: &str, series_id: &str, season: u32, number: u32) -> CatalogItem {
    let mut item = CatalogItem {
        id: id.into(),
        media_type: "series".into(),
        name: format!("S{season:02}E{number:02}"),
        progress_percent: Some(40.0),
        resume_position_secs: Some(120.0),
        ..Default::default()
    };
    item.episode_of = Some(EpisodeOf {
        series_id: series_id.into(),
        season: Some(season),
        number: Some(number),
    });
    item
}

fn home_with_series(series: CatalogItem) -> StreamFastApp {
    let mut filler = CatalogItem {
        id: "filler".into(),
        media_type: "movie".into(),
        name: "Altro Titolo".into(),
        ..Default::default()
    };
    filler.description = Some("Un film di prova.".into());
    let mut app = make_home_app(
        vec![("cat1", "Serie TV")],
        vec![("cat1", vec![filler.clone(), series.clone()])],
    );
    app.items_by_id.insert(filler.id.clone(), filler);
    app.items_by_id.insert(series.id.clone(), series);
    app
}

fn click_series_poster(app: &mut StreamFastApp, ctx: &egui::Context, name: &str) {
    let size = Vec2::new(1000.0, 1200.0);
    for _ in 0..3 {
        let _ = browse_frame_with_events(app, ctx, size, vec![]);
    }
    let out = browse_frame_with_events(app, ctx, size, vec![]);
    let (_, texts) = collect_output(&out);
    let pos = texts
        .iter()
        .find(|t| t.text == name && t.rect.top() > 450.0)
        .or_else(|| texts.iter().find(|t| t.text == name))
        .unwrap_or_else(|| {
            panic!(
                "series name not painted on Home: {:?}",
                texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
            )
        })
        .rect
        .center();
    let _ = browse_frame_with_events(app, ctx, size, vec![egui::Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        let _ = browse_frame_with_events(
            app,
            ctx,
            size,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }],
        );
    }
    assert!(
        app.show_detail_modal,
        "clicking the series poster did not open the sheet"
    );
    assert_eq!(app.selected_item_id.as_deref(), Some("s1"));
}

#[test]
fn resume_entry_s2e3_opens_from_poster_on_season_two_episode_three() {
    let mut app = home_with_series(series_item("s1", "Serie Clessidra"));
    app.seasons_cache
        .insert("s1".into(), vec![season("sea1", 1), season("sea2", 2)]);
    app.episodes_cache.insert(
        "s1:sea1".into(),
        vec![
            ep("e11", 1, 1, "Primo della prima"),
            ep("e12", 1, 2, "Secondo della prima"),
        ],
    );
    app.episodes_cache.insert(
        "s1:sea2".into(),
        vec![
            ep("e21", 2, 1, "Primo della seconda"),
            ep("e22", 2, 2, "Secondo della seconda"),
            ep("e23", 2, 3, "Terzo della seconda"),
        ],
    );
    app.resume_items = vec![resume_entry("e23", "s1", 2, 3)];
    let ctx = egui::Context::default();
    click_series_poster(&mut app, &ctx, "Serie Clessidra");
    assert_eq!(app.series_target, Some(Target::At { season: 2, number: 3 }));

    let size = sheet_size();
    let out = settled_sheet(&mut app, &ctx, size);
    assert!(
        find_text(&out, "Stagione 2").is_some(),
        "dropdown must show season 2: {:?}",
        collect_output(&out).1.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
    );
    let out = settled_sheet(&mut app, &ctx, size);
    let title = find_text(&out, "Terzo della seconda").expect("episode 3 title painted");
    let (rects, _) = collect_output(&out);
    let selection = rects
        .iter()
        .find(|r| r.fill == theme::SELECTION && r.rect.contains(title.center()))
        .expect("highlighted row has the SELECTION fill");
    assert!(
        rect_inside_clip(title, sheet_rect(size)),
        "highlighted row must be inside the sheet clip"
    );
    let colored = painted_texts_colors(&out);
    let number = colored
        .iter()
        .find(|(text, rect, _, _)| text == "3" && selection.rect.contains(rect.center()))
        .expect("number 3 painted in the highlighted row");
    assert_eq!(number.2, theme::TEXT_PRIMARY, "highlighted number color");
    let with_clip = painted_text_with_clips(&out, "Terzo della seconda");
    assert!(
        with_clip.iter().any(|(r, clip)| r == &title && rect_inside_clip(*r, *clip)),
        "highlighted title inside its clip"
    );
    assert!(
        rects
            .iter()
            .filter(|r| r.fill == theme::SELECTION)
            .count()
            == 1,
        "only the reached row is highlighted"
    );

    // Season 1 is one pick away.
    let control = text_pos(&out, "Stagione 2");
    click_sheet(&mut app, &ctx, size, control);
    let out = settled_sheet(&mut app, &ctx, size);
    let option = find_text(&out, "Stagione 1").expect("season 1 option painted");
    click_sheet(&mut app, &ctx, size, option.center());
    let out = settled_sheet(&mut app, &ctx, size);
    assert_eq!(app.selected_season_id.as_deref(), Some("sea1"));
    assert_eq!(app.selected_season_idx, 0);
    assert!(find_text(&out, "Primo della prima").is_some());
    assert!(find_text(&out, "Stagione 1").is_some());
}

fn wheel(dy: f32) -> egui::Event {
    egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, dy),
        modifiers: egui::Modifiers::NONE,
    }
}

fn circle_centers(out: &egui::FullOutput) -> Vec<(Pos2, f32)> {
    fn walk(shape: &egui::epaint::Shape, out: &mut Vec<(Pos2, f32)>) {
        match shape {
            egui::epaint::Shape::Circle(c) => out.push((c.center, c.radius)),
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, out);
                }
            }
            _ => {}
        }
    }
    let mut circles = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, &mut circles);
    }
    circles
}

fn scroll_until_expand_visible(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
) -> Pos2 {
    let sheet = sheet_rect(size);
    let _ = frame_sheet(
        app,
        ctx,
        size,
        vec![egui::Event::PointerMoved(sheet.center())],
    );
    for _ in 0..160 {
        let mut out = frame_sheet(app, ctx, size, vec![wheel(-40.0)]);
        for _ in 0..8 {
            out = frame_sheet(app, ctx, size, vec![]);
        }
        if let Some((center, _)) = circle_centers(&out).into_iter().find(|(c, r)| {
            (r - 16.0).abs() < 0.01
                && c.x - 16.0 >= sheet.left()
                && c.x + 16.0 <= sheet.right()
                && c.y - 16.0 >= sheet.top()
                && c.y + 16.0 <= sheet.bottom()
        }) {
            return center;
        }
    }
    panic!("expand button never became visible");
}

fn pump_sheet(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    timeout: Duration,
    mut cond: impl FnMut(&StreamFastApp) -> bool,
) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        app.process_messages(ctx);
        let _ = frame_sheet(app, ctx, sheet_size(), vec![]);
        if cond(app) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn highlighted_row(out: &egui::FullOutput) -> Option<(Rect, Vec<String>)> {
    let (rects, texts) = collect_output(out);
    let fill = rects.iter().find(|r| r.fill == theme::SELECTION)?;
    let inside = texts
        .iter()
        .filter(|t| fill.rect.contains(t.rect.center()))
        .map(|t| t.text.clone())
        .collect();
    Some((fill.rect, inside))
}

#[test]
fn last_finished_s1e8_opens_on_season_two_first_episode_also_from_server_next_up() {
    // Saved point reached: finished S1E8 of 8.
    let mut app = home_with_series(series_item("s1", "Serie Otto"));
    app.seasons_cache
        .insert("s1".into(), vec![season("sea1", 1), season("sea2", 2)]);
    let s1: Vec<Episode> = (1..=8)
        .map(|i| ep(&format!("e1{i}"), 1, i, &format!("Prima {i}")))
        .collect();
    app.episodes_cache.insert("s1:sea1".into(), s1);
    app.episodes_cache.insert(
        "s1:sea2".into(),
        vec![
            ep("e21", 2, 1, "Seconda Uno"),
            ep("e22", 2, 2, "Seconda Due"),
        ],
    );
    app.reached.insert(
        "s1".into(),
        Reached {
            season: 1,
            number: 8,
            episode_id: "e18".into(),
            finished: true,
            at: 100,
        },
    );
    let ctx = egui::Context::default();
    click_series_poster(&mut app, &ctx, "Serie Otto");
    assert_eq!(app.series_target, Some(Target::After { season: 1, number: 8 }));
    let out = settled_sheet(&mut app, &ctx, sheet_size());
    assert!(find_text(&out, "Stagione 2").is_some(), "season 2 in dropdown");
    assert_eq!(app.selected_season_id.as_deref(), Some("sea2"));
    assert!(find_text(&out, "Seconda Uno").is_some());
    let (row, inside) = highlighted_row(&out).expect("first episode row highlighted");
    assert!(inside.iter().any(|t| t == "Seconda Uno"), "row texts {inside:?}");
    assert!(row.contains(find_text(&out, "Seconda Uno").unwrap().center()));

    // Server answer alone: nothing saved, not in "Continua a guardare".
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let client = AioStreamsClient::new(server.default_config());
    let seasons = client.fetch_seasons(SERIES_WITH_LOGO).expect("seasons");
    let sea2 = seasons
        .iter()
        .find(|s| s.number == 2)
        .cloned()
        .expect("season 2");
    let eps = client.fetch_episodes(SERIES_WITH_LOGO, &sea2).expect("episodes");
    let first_second = eps
        .iter()
        .min_by_key(|e| e.episode_number)
        .expect("episode")
        .id
        .clone();
    server.set_series_next_up(SERIES_WITH_LOGO, Some(&first_second));

    let mut app = jellyfin_test_app(&server);
    app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
    app.items_by_id
        .insert(SERIES_WITH_LOGO.into(), series_item(SERIES_WITH_LOGO, "Le Cronache di Vallebruna"));
    app.open_detail(SERIES_WITH_LOGO.into(), &ctx);
    let ready = pump_sheet(&mut app, &ctx, Duration::from_secs(10), |a| {
        a.selected_season_id.is_some() && !a.episodes.is_empty()
    });
    assert!(ready, "server seasons and episodes did not arrive");
    let out = settled_sheet(&mut app, &ctx, sheet_size());
    assert!(find_text(&out, "Stagione 2").is_some(), "server chose season 2");
    assert_eq!(app.selected_season_id.as_deref(), Some(sea2.id.as_str()));
    let (_, inside) = highlighted_row(&out).expect("first episode of season 2 highlighted");
    assert!(
        inside.iter().any(|t| t.starts_with("Capitolo 1 - ")),
        "highlighted row texts were {inside:?}"
    );
}

#[test]
fn never_watched_shows_first_season_without_highlight_and_skips_season_zero() {
    // In-memory list starting with season 0: season 1 is the default.
    let mut app = home_with_series(series_item("s1", "Serie Zero"));
    app.seasons_cache.insert(
        "s1".into(),
        vec![season("sea0", 0), season("sea1", 1)],
    );
    app.episodes_cache.insert(
        "s1:sea0".into(),
        vec![ep("e00", 0, 1, "Speciale")],
    );
    app.episodes_cache.insert(
        "s1:sea1".into(),
        vec![ep("e11", 1, 1, "Pilota")],
    );
    let ctx = egui::Context::default();
    app.open_detail("s1".into(), &ctx);
    let out = settled_sheet(&mut app, &ctx, sheet_size());
    assert_eq!(app.selected_season_idx, 1);
    assert_eq!(app.selected_season_id.as_deref(), Some("sea1"));
    assert!(find_text(&out, "Stagione 1").is_some());
    assert!(find_text(&out, "Pilota").is_some());
    assert!(highlighted_row(&out).is_none(), "never watched: no highlight");
    assert_eq!(app.reached_episode_id, None);

    // Server NextUp empty: first season, no highlight.
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let user = server.default_config().active_profile_id.expect("active profile");
    server.set_profile_resume(&user, &[]);
    let mut app = jellyfin_test_app(&server);
    app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
    app.items_by_id
        .insert(SERIES_WITH_LOGO.into(), series_item(SERIES_WITH_LOGO, "Le Cronache di Vallebruna"));
    app.open_detail(SERIES_WITH_LOGO.into(), &ctx);
    let ready = pump_sheet(&mut app, &ctx, Duration::from_secs(10), |a| {
        !a.episodes.is_empty()
            && server.requests().iter().any(|r| {
                r.target.contains("/Shows/NextUp") && r.answered_at.is_some()
            })
    });
    assert!(ready, "server seasons and empty next up did not settle");
    let _ = settled_sheet(&mut app, &ctx, sheet_size());
    let out = settled_sheet(&mut app, &ctx, sheet_size());
    assert!(find_text(&out, "Stagione 1").is_some());
    assert_eq!(
        app.seasons.get(app.selected_season_idx).map(|s| s.number),
        Some(1)
    );
    assert_eq!(app.reached_episode_id, None);
    assert!(highlighted_row(&out).is_none(), "empty next up: no highlight");

    // Server answering S1E1 not started: first season, no highlight.
    let client = AioStreamsClient::new(server.default_config());
    let seasons = client.fetch_seasons(SERIES_WITH_LOGO).expect("seasons");
    let sea1 = seasons
        .iter()
        .find(|s| s.number == 1)
        .cloned()
        .expect("season 1");
    let eps = client.fetch_episodes(SERIES_WITH_LOGO, &sea1).expect("episodes");
    let first = eps
        .iter()
        .min_by_key(|e| e.episode_number)
        .expect("first episode")
        .id
        .clone();
    server.set_series_next_up(SERIES_WITH_LOGO, Some(&first));
    server.set_next_up_unstarted(true);
    let mut app = jellyfin_test_app(&server);
    app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
    app.items_by_id
        .insert(SERIES_WITH_LOGO.into(), series_item(SERIES_WITH_LOGO, "Le Cronache di Vallebruna"));
    app.open_detail(SERIES_WITH_LOGO.into(), &ctx);
    let ready = pump_sheet(&mut app, &ctx, Duration::from_secs(10), |a| {
        !a.episodes.is_empty() && a.series_next_up.is_some()
    });
    assert!(ready, "S1E1 not started answer did not arrive");
    let out = settled_sheet(&mut app, &ctx, sheet_size());
    assert_eq!(app.series_next_up.as_ref().map(|n| (n.season, n.number, n.started)), Some((1, 1, false)));
    assert_eq!(
        app.seasons.get(app.selected_season_idx).map(|s| s.number),
        Some(1)
    );
    assert!(find_text(&out, "Stagione 1").is_some());
    assert_eq!(app.reached_episode_id, None);
    assert!(highlighted_row(&out).is_none(), "S1E1 not started: no highlight");
}

#[test]
fn episode_14_of_a_long_season_is_visible_expanded_and_collapsing_works() {
    let mut app = home_with_series(series_item("s1", "Serie Lunga"));
    app.seasons_cache
        .insert("s1".into(), vec![season("sea1", 1)]);
    let episodes: Vec<Episode> = (1..=20)
        .map(|i| ep(&format!("e{i:02}"), 1, i, &format!("Episodio {i:02}")))
        .collect();
    app.episodes_cache.insert("s1:sea1".into(), episodes);
    app.reached.insert(
        "s1".into(),
        Reached {
            season: 1,
            number: 14,
            episode_id: "e14".into(),
            finished: false,
            at: 100,
        },
    );
    let ctx = egui::Context::default();
    app.open_detail("s1".into(), &ctx);
    let size = sheet_size();
    let key = "s1:sea1".to_string();
    let out = settled_sheet(&mut app, &ctx, size);
    assert!(
        app.expanded_seasons.contains(&key),
        "season with the reached row beyond the visible count must expand"
    );
    assert_eq!(app.reached_episode_id.as_deref(), Some("e14"));
    assert!(find_text(&out, "Episodio 14").is_some(), "episode 14 painted");
    let with_clip = painted_text_with_clips(&out, "Episodio 14");
    assert!(
        with_clip
            .iter()
            .any(|(rect, clip)| rect_inside_clip(*rect, *clip) && sheet_rect(size).contains(rect.center())),
        "episode 14 must be entirely inside the sheet clip after the opening scroll: {with_clip:?}"
    );
    let (row, inside) = highlighted_row(&out).expect("episode 14 row highlighted");
    assert!(inside.iter().any(|t| t == "Episodio 14"), "row {inside:?}");
    assert!(sheet_rect(size).contains(row.center()));

    // Collapsing the season works.
    let center = scroll_until_expand_visible(&mut app, &ctx, size);
    click_sheet(&mut app, &ctx, size, center);
    let out = settled_sheet(&mut app, &ctx, size);
    assert!(!app.expanded_seasons.contains(&key), "collapsed");
    assert!(find_text(&out, "Episodio 14").is_none());
}

#[test]
fn late_answer_for_a_series_no_longer_open_is_cached_and_reopen_shows_it() {
    let mut app = home_with_series(series_item("sA", "Serie A"));
    app.items_by_id.insert("sB".into(), series_item("sB", "Serie B"));
    let ctx = egui::Context::default();
    app.open_detail("sA".into(), &ctx);
    app.tx
        .send(WorkerMsg::SeasonsLoaded {
            gen: app.generation,
            series_id: "sA".into(),
            res: Ok(vec![season("sA1", 1)]),
            prefetch: vec!["sA1".into()],
        })
        .unwrap();
    app.process_messages(&ctx);
    assert!(app.episodes_fetching.contains("sA:sA1"));

    app.open_detail("sB".into(), &ctx);
    app.tx
        .send(WorkerMsg::EpisodesLoaded {
            gen: app.generation,
            series_id: "sA".into(),
            season_id: "sA1".into(),
            res: Ok(vec![ep("eA", 1, 1, "Episodio A")]),
        })
        .unwrap();
    app.process_messages(&ctx);
    assert_eq!(app.episodes_cache["sA:sA1"][0].id, "eA");
    assert!(
        !app.episodes_fetching.contains("sA:sA1"),
        "late episodes answer must clear the fetching key"
    );

    app.open_detail("sA".into(), &ctx);
    let out = settled_sheet(&mut app, &ctx, sheet_size());
    assert!(!app.episodes_loading, "reopened series must not stay loading");
    assert_eq!(app.episodes[0].id, "eA");
    assert!(find_text(&out, "Episodio A").is_some());
    assert!(find_text(&out, "Caricamento episodi...").is_none());
}

#[test]
fn answers_for_another_series_still_update_caches_and_dirty_mark() {
    let mut app = home_with_series(series_item("sA", "Serie A"));
    app.seasons_series_id = Some("sOpen".into());
    let ctx = egui::Context::default();
    app.series_seasons_loaded(
        "sOther".into(),
        Ok(vec![season("sea1", 1)]),
        vec!["sea1".into()],
        &ctx,
    );
    assert!(app.seasons_cache.contains_key("sOther"));
    assert!(app.series_fresh.contains("sOther"));
    assert!(app.episodes_fetching.contains("sOther:sea1"));
    assert!(app.series_dirty.contains("sOther"));
    app.episodes_from_disk.insert("sOther:sea1".into());
    app.series_episodes_loaded(
        "sOther".into(),
        "sea1".into(),
        Ok(vec![ep("e1", 1, 1, "Ep")]),
        &ctx,
    );
    assert!(app.episodes_cache.contains_key("sOther:sea1"));
    assert!(!app.episodes_from_disk.contains("sOther:sea1"));
    assert!(!app.episodes_fetching.contains("sOther:sea1"));
    assert!(app.series_dirty.contains("sOther"));
    assert!(app.seasons.is_empty(), "view of another series stays untouched");
    assert!(app.episodes.is_empty());
}

#[test]
fn connect_empties_episodes_fetching_even_when_the_account_is_unchanged() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    server.set_hold_answers(true);
    let mut app = jellyfin_test_app(&server);
    let ctx = egui::Context::default();
    app.connect(&ctx);
    app.series_account = Some(saved_home::account_key(&app.base_url, &app.uuid));
    app.episodes_fetching.insert("s1:sea1".into());
    app.connect(&ctx);
    assert!(
        app.episodes_fetching.is_empty(),
        "every connect raises the generation and empties episodes_fetching"
    );
    server.set_hold_answers(false);
}

#[test]
fn waiting_answer_is_kept_in_caches_and_shown_when_the_sheet_reopens() {
    let mut app = home_with_series(series_item("sA", "Serie A"));
    app.seasons_cache.insert("sA".into(), vec![season("sea1", 1)]);
    app.episodes_cache
        .insert("sA:sea1".into(), vec![ep("e1", 1, 1, "Vecchio")]);
    let ctx = egui::Context::default();
    app.open_detail("sA".into(), &ctx);
    let size = sheet_size();
    let out = settled_sheet(&mut app, &ctx, size);
    let pos = find_text(&out, "Vecchio").expect("old episode painted").center();
    let _ = frame_sheet(&mut app, &ctx, size, vec![egui::Event::PointerMoved(pos)]);
    assert!(app.series_list_engaged, "pointer over the list engages it");

    app.tx
        .send(WorkerMsg::EpisodesLoaded {
            gen: app.generation,
            series_id: "sA".into(),
            season_id: "sea1".into(),
            res: Ok(vec![ep("e1b", 1, 1, "Nuovo")]),
        })
        .unwrap();
    app.process_messages(&ctx);
    assert_eq!(app.episodes_cache["sA:sea1"][0].name, "Nuovo");
    assert_eq!(
        app.episodes[0].name, "Vecchio",
        "the view waits while the pointer is on the list"
    );

    let _ = frame_sheet(
        &mut app,
        &ctx,
        size,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(!app.show_detail_modal, "Escape closes the sheet while an answer waits");
    app.open_detail("sA".into(), &ctx);
    let out = settled_sheet(&mut app, &ctx, size);
    assert_eq!(app.episodes[0].name, "Nuovo");
    assert!(find_text(&out, "Nuovo").is_some());
    assert!(find_text(&out, "Vecchio").is_none());
}

#[test]
fn episode_ref_finds_series_ids_that_contain_a_colon() {
    let mut app = home_with_series(series_item("other", "Altra Serie"));
    for (series_id, ep_id) in [("kitsu:123", "eK"), ("tmdb:45", "eT")] {
        app.seasons_cache
            .insert(series_id.into(), vec![season("sea1", 1)]);
        app.episodes_cache
            .insert(format!("{series_id}:sea1"), vec![ep(ep_id, 1, 4, "Ep")]);
        app.note_reached(ep_id, true);
        let reached = app
            .reached
            .get(series_id)
            .unwrap_or_else(|| panic!("reached must be keyed by {series_id}"));
        assert_eq!(reached.season, 1);
        assert_eq!(reached.number, 4);
        assert_eq!(reached.episode_id, ep_id);
        assert!(reached.finished);
        assert!(!app.reached.contains_key("kitsu"));
        assert!(!app.reached.contains_key("tmdb"));
    }
}

#[test]
fn load_saved_resume_without_folder_empties_the_other_profiles_points() {
    let mut app = home_with_series(series_item("s1", "Serie"));
    app.active_profile_id = Some("p1".into());
    app.reached.insert(
        "s1".into(),
        Reached {
            season: 1,
            number: 2,
            episode_id: "e2".into(),
            finished: false,
            at: 10,
        },
    );
    app.reached_now.insert("s1".into());
    app.reached_owner = Some("old-owner".into());
    app.reached_dirty = true;
    app.catalogs_dir = None;
    app.active_profile_id = Some("p2".into());
    app.load_saved_resume();
    assert!(app.reached.is_empty(), "previous profile points must leave");
    assert!(app.reached_now.is_empty());
    assert_eq!(app.reached_owner, None);
    assert!(!app.reached_dirty, "dirty points were flushed before returning");
}

#[test]
fn reached_save_without_owner_keeps_points_already_on_disk() {
    let dir = super::saved_start::temp_dir("series_reached_merge");
    let mut app = home_with_series(series_item("s1", "Serie"));
    app.base_url = "http://127.0.0.1:9".into();
    app.uuid = "uuid-merge".into();
    app.password = "pw-merge".into();
    app.active_profile_id = Some("p1".into());
    app.catalogs_dir = Some(dir.clone());
    let owner = title_index::owner_key(&app.base_url, &app.uuid, "p1");
    let mut disk = HashMap::new();
    disk.insert(
        "s1".to_string(),
        Reached {
            season: 1,
            number: 1,
            episode_id: "e1".into(),
            finished: false,
            at: 10,
        },
    );
    disk.insert(
        "s2".to_string(),
        Reached {
            season: 1,
            number: 3,
            episode_id: "e3".into(),
            finished: true,
            at: 20,
        },
    );
    saved_series::save_reached_in(&dir, &owner, &disk);

    app.reached.insert(
        "s1".into(),
        Reached {
            season: 2,
            number: 5,
            episode_id: "e5".into(),
            finished: false,
            at: 30,
        },
    );
    app.reached.insert(
        "s3".into(),
        Reached {
            season: 1,
            number: 7,
            episode_id: "e7".into(),
            finished: false,
            at: 40,
        },
    );
    app.reached_owner = None;
    app.reached_dirty = true;
    let ctx = egui::Context::default();
    app.save_reached_if_idle(&ctx);
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.reached_saver.is_some() {
        app.process_messages(&ctx);
        assert!(Instant::now() < deadline, "reached save did not end");
        thread::sleep(Duration::from_millis(5));
    }
    let saved = saved_series::load_reached_in(&dir, &owner);
    assert_eq!(saved.len(), 3, "disk entries kept plus new points: {saved:?}");
    assert_eq!(saved["s1"].season, 2, "memory wins over disk");
    assert_eq!(saved["s2"].episode_id, "e3");
    assert_eq!(saved["s3"].episode_id, "e7");

    app.reached.clear();
    app.reached.insert(
        "s4".into(),
        Reached {
            season: 1,
            number: 9,
            episode_id: "e9".into(),
            finished: false,
            at: 50,
        },
    );
    app.reached_owner = None;
    app.reached_dirty = true;
    app.flush_reached(true);
    let saved = saved_series::load_reached_in(&dir, &owner);
    assert_eq!(saved.len(), 4, "flush with no owner must merge too: {saved:?}");
    assert_eq!(saved["s2"].episode_id, "e3");
    assert_eq!(saved["s4"].episode_id, "e9");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn series_discard_deletes_only_the_series_folder_and_keeps_reached_points() {
    let dir = super::saved_start::temp_dir("series_discard_keep_reached");
    let series = SavedSeries {
        seasons: vec![season("sea1", 1)],
        episodes: HashMap::new(),
    };
    saved_series::save_series_in(&dir, "acct", "s1", &series, &[]);
    let mut reached = HashMap::new();
    reached.insert(
        "s1".to_string(),
        Reached {
            season: 1,
            number: 1,
            episode_id: "e1".into(),
            finished: false,
            at: 10,
        },
    );
    saved_series::save_reached_in(&dir, "owner", &reached);
    let series_dir = dir.join("home").join("series");
    assert!(std::fs::read_dir(&series_dir).unwrap().next().is_some());

    let mut app = home_with_series(series_item("s1", "Serie"));
    app.catalogs_dir = Some(dir.clone());
    let ctx = egui::Context::default();
    app.series_discard = true;
    app.flush_series_on_exit();
    assert!(
        !series_dir.exists(),
        "discard on exit removes the series folder"
    );
    assert!(
        saved_series::load_reached_in(&dir, "owner").contains_key("s1"),
        "discard on exit keeps the points reached"
    );

    saved_series::save_series_in(&dir, "acct", "s1", &series, &[]);
    assert!(std::fs::read_dir(&series_dir).unwrap().next().is_some());
    app.series_discard = true;
    app.on_series_saved("s1", &ctx);
    assert!(!series_dir.exists(), "discard on save removes the series folder");
    assert!(
        saved_series::load_reached_in(&dir, "owner").contains_key("s1"),
        "discard on save keeps the points reached"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hand_picked_season_stays_after_late_seasons_episodes_and_next_up() {
    let mut app = home_with_series(series_item("s1", "Serie Mano"));
    app.seasons_cache.insert(
        "s1".into(),
        vec![season("sea1", 1), season("sea2", 2)],
    );
    app.episodes_cache
        .insert("s1:sea1".into(), vec![ep("e11", 1, 1, "Prima Uno")]);
    app.episodes_cache
        .insert("s1:sea2".into(), vec![ep("e21", 2, 1, "Seconda Uno")]);
    let ctx = egui::Context::default();
    app.open_detail("s1".into(), &ctx);
    let size = sheet_size();
    let out = settled_sheet(&mut app, &ctx, size);
    let control = text_pos(&out, "Stagione 1");
    click_sheet(&mut app, &ctx, size, control);
    let out = settled_sheet(&mut app, &ctx, size);
    let option = find_text(&out, "Stagione 2").expect("season 2 option painted");
    click_sheet(&mut app, &ctx, size, option.center());
    let out = settled_sheet(&mut app, &ctx, size);
    assert_eq!(app.selected_season_id.as_deref(), Some("sea2"));
    assert_eq!(app.selected_season_idx, 1);
    assert!(find_text(&out, "Stagione 2").is_some());
    assert!(find_text(&out, "Seconda Uno").is_some());

    let send_seasons = |app: &mut StreamFastApp, seasons: Vec<Season>| {
        app.tx
            .send(WorkerMsg::SeasonsLoaded {
                gen: app.generation,
                series_id: "s1".into(),
                res: Ok(seasons),
                prefetch: Vec::new(),
            })
            .unwrap();
        app.process_messages(&ctx);
    };

    // Another order in the new seasons list.
    send_seasons(
        &mut app,
        vec![season("sea2", 2), season("sea1", 1)],
    );
    let out = settled_sheet(&mut app, &ctx, size);
    assert_eq!(app.selected_season_id.as_deref(), Some("sea2"));
    assert_eq!(
        app.seasons.get(app.selected_season_idx).map(|s| s.id.as_str()),
        Some("sea2")
    );
    assert!(find_text(&out, "Stagione 2").is_some());
    assert!(find_text(&out, "Seconda Uno").is_some());

    // The new list has one season more.
    send_seasons(
        &mut app,
        vec![
            season("sea1", 1),
            season("sea2", 2),
            season("sea3", 3),
        ],
    );
    let out = settled_sheet(&mut app, &ctx, size);
    assert_eq!(app.selected_season_id.as_deref(), Some("sea2"));
    assert_eq!(
        app.seasons.get(app.selected_season_idx).map(|s| s.id.as_str()),
        Some("sea2")
    );
    assert!(find_text(&out, "Stagione 2").is_some());
    assert!(find_text(&out, "Seconda Uno").is_some());

    // Late episodes for another season and for the picked one.
    app.tx
        .send(WorkerMsg::EpisodesLoaded {
            gen: app.generation,
            series_id: "s1".into(),
            season_id: "sea1".into(),
            res: Ok(vec![ep("e11", 1, 1, "Prima Aggiornata")]),
        })
        .unwrap();
    app.tx
        .send(WorkerMsg::EpisodesLoaded {
            gen: app.generation,
            series_id: "s1".into(),
            season_id: "sea2".into(),
            res: Ok(vec![ep("e21", 2, 1, "Seconda Aggiornata")]),
        })
        .unwrap();
    app.process_messages(&ctx);
    let out = settled_sheet(&mut app, &ctx, size);
    assert_eq!(app.selected_season_id.as_deref(), Some("sea2"));
    assert!(find_text(&out, "Stagione 2").is_some());
    assert!(find_text(&out, "Seconda Aggiornata").is_some());
    assert!(find_text(&out, "Prima Aggiornata").is_none());

    // Late next-up pointing at season 1 leaves the picked season alone.
    app.tx
        .send(WorkerMsg::NextUpLoaded {
            gen: app.generation,
            profile_id: app.active_profile_id.clone(),
            series_id: "s1".into(),
            open_id: app.open_id,
            res: Ok(Some(NextUp {
                episode_id: "e11".into(),
                season: 1,
                number: 1,
                started: false,
            })),
        })
        .unwrap();
    app.process_messages(&ctx);
    let out = settled_sheet(&mut app, &ctx, size);
    assert_eq!(app.selected_season_id.as_deref(), Some("sea2"));
    assert!(find_text(&out, "Stagione 2").is_some());
    assert!(find_text(&out, "Seconda Aggiornata").is_some());
    assert_eq!(app.series_next_up.as_ref().map(|n| n.season), Some(1));
}

#[test]
fn next_up_from_an_earlier_opening_or_another_profile_is_ignored() {
    let mut app = home_with_series(series_item("s1", "Serie NextUp"));
    app.seasons_cache.insert(
        "s1".into(),
        vec![season("sea1", 1), season("sea2", 2)],
    );
    app.episodes_cache
        .insert("s1:sea1".into(), vec![ep("e11", 1, 1, "Prima Uno")]);
    app.episodes_cache
        .insert("s1:sea2".into(), vec![ep("e21", 2, 1, "Seconda Uno")]);
    let ctx = egui::Context::default();
    app.open_detail("s1".into(), &ctx);
    let earlier_open = app.open_id;
    app.open_detail("s1".into(), &ctx);
    assert!(app.open_id > earlier_open);
    let size = sheet_size();
    let _ = settled_sheet(&mut app, &ctx, size);
    let next = NextUp {
        episode_id: "e21".into(),
        season: 2,
        number: 1,
        started: false,
    };

    app.tx
        .send(WorkerMsg::NextUpLoaded {
            gen: app.generation,
            profile_id: app.active_profile_id.clone(),
            series_id: "s1".into(),
            open_id: earlier_open,
            res: Ok(Some(next.clone())),
        })
        .unwrap();
    app.process_messages(&ctx);
    let out = settled_sheet(&mut app, &ctx, size);
    assert!(app.series_next_up.is_none(), "earlier opening answer ignored");
    assert_eq!(app.series_target, None);
    assert_eq!(app.selected_season_id.as_deref(), Some("sea1"));
    assert!(find_text(&out, "Prima Uno").is_some());

    app.tx
        .send(WorkerMsg::NextUpLoaded {
            gen: app.generation,
            profile_id: Some("other-profile".into()),
            series_id: "s1".into(),
            open_id: app.open_id,
            res: Ok(Some(next.clone())),
        })
        .unwrap();
    app.process_messages(&ctx);
    let out = settled_sheet(&mut app, &ctx, size);
    assert!(app.series_next_up.is_none(), "other profile answer ignored");
    assert_eq!(app.series_target, None);
    assert!(find_text(&out, "Prima Uno").is_some());

    app.tx
        .send(WorkerMsg::NextUpLoaded {
            gen: app.generation,
            profile_id: app.active_profile_id.clone(),
            series_id: "s1".into(),
            open_id: app.open_id,
            res: Ok(Some(next)),
        })
        .unwrap();
    app.process_messages(&ctx);
    let out = settled_sheet(&mut app, &ctx, size);
    assert_eq!(app.series_target, Some(Target::At { season: 2, number: 1 }));
    assert_eq!(app.selected_season_id.as_deref(), Some("sea2"));
    assert!(find_text(&out, "Seconda Uno").is_some());
}

fn pointer_test_app() -> StreamFastApp {
    let mut app = home_with_series(series_item("s1", "Serie Puntatore"));
    app.seasons_cache.insert("s1".into(), vec![season("sea1", 1)]);
    app.episodes_cache.insert(
        "s1:sea1".into(),
        vec![
            ep("e1", 1, 1, "Primo Vecchio"),
            ep("e2", 1, 2, "Secondo Vecchio"),
        ],
    );
    app
}

#[test]
fn pointer_over_list_waits_for_the_redraw_and_a_click_takes_the_painted_episode() {
    let mut app = pointer_test_app();
    let ctx = egui::Context::default();
    app.open_detail("s1".into(), &ctx);
    let size = sheet_size();
    let out = settled_sheet(&mut app, &ctx, size);
    let painted = find_text(&out, "Primo Vecchio")
        .expect("old first episode painted")
        .center();
    let _ = frame_sheet(&mut app, &ctx, size, vec![egui::Event::PointerMoved(painted)]);
    assert!(app.series_list_engaged, "pointer over the list engages it");

    app.tx
        .send(WorkerMsg::EpisodesLoaded {
            gen: app.generation,
            series_id: "s1".into(),
            season_id: "sea1".into(),
            res: Ok(vec![
                ep("e1n", 1, 1, "Primo Nuovo"),
                ep("e2n", 1, 2, "Secondo Nuovo"),
            ]),
        })
        .unwrap();
    app.process_messages(&ctx);
    assert_eq!(app.episodes_cache["s1:sea1"][0].id, "e1n");
    assert_eq!(
        app.episodes[0].id, "e1",
        "the view waits while the pointer is on the list"
    );

    app.tx
        .send(WorkerMsg::NextUpLoaded {
            gen: app.generation,
            profile_id: app.active_profile_id.clone(),
            series_id: "s1".into(),
            open_id: app.open_id,
            res: Ok(Some(NextUp {
                episode_id: "e2n".into(),
                season: 1,
                number: 2,
                started: false,
            })),
        })
        .unwrap();
    app.process_messages(&ctx);
    assert_eq!(
        app.series_target,
        Some(Target::At { season: 1, number: 2 }),
        "target updates on arrival while the redraw waits"
    );
    assert_eq!(app.series_next_up.as_ref().map(|n| n.episode_id.as_str()), Some("e2n"));
    app.tx
        .send(WorkerMsg::SeasonsLoaded {
            gen: app.generation,
            series_id: "s1".into(),
            res: Ok(vec![season("sea1", 1), season("sea2", 2)]),
            prefetch: Vec::new(),
        })
        .unwrap();
    app.process_messages(&ctx);
    assert_eq!(app.seasons_cache["s1"].len(), 2);
    assert_eq!(app.seasons.len(), 1, "view seasons wait too");
    assert_eq!(app.episodes[0].id, "e1");

    let out = settled_sheet(&mut app, &ctx, size);
    assert!(find_text(&out, "Primo Vecchio").is_some());
    assert!(find_text(&out, "Primo Nuovo").is_none());
    let old_pos = find_text(&out, "Primo Vecchio").unwrap().center();
    click_sheet(&mut app, &ctx, size, old_pos);
    assert_eq!(
        app.selected_episode_id.as_deref(),
        Some("e1"),
        "the click takes the episode painted there"
    );

    // Moving the pointer away applies the waiting answers once.
    let away = Pos2::new(5.0, 5.0);
    let out = frame_sheet(&mut app, &ctx, size, vec![egui::Event::PointerMoved(away)]);
    assert_eq!(app.seasons.len(), 2, "new seasons applied on leaving");
    assert_eq!(app.episodes[0].id, "e1n");
    assert_eq!(app.reached_episode_id.as_deref(), Some("e2n"));
    assert!(find_text(&out, "Primo Nuovo").is_some());
    assert!(find_text(&out, "Secondo Nuovo").is_some());
    assert!(find_text(&out, "Primo Vecchio").is_none());
}

#[test]
fn pointer_still_since_the_opening_gets_the_answer_at_once() {
    let mut app = pointer_test_app();
    let ctx = egui::Context::default();
    let size = sheet_size();
    app.open_detail("s1".into(), &ctx);
    let out = settled_sheet(&mut app, &ctx, size);
    let row_pos = find_text(&out, "Primo Vecchio")
        .expect("old first episode painted")
        .center();
    app.show_detail_modal = false;
    let _ = frame_sheet(&mut app, &ctx, size, vec![egui::Event::PointerMoved(row_pos)]);
    app.open_detail("s1".into(), &ctx);
    assert_eq!(app.series_last_pointer, Some(row_pos));
    assert!(!app.series_list_engaged);
    let out = settled_sheet(&mut app, &ctx, size);
    assert!(find_text(&out, "Primo Vecchio").is_some());

    app.tx
        .send(WorkerMsg::EpisodesLoaded {
            gen: app.generation,
            series_id: "s1".into(),
            season_id: "sea1".into(),
            res: Ok(vec![
                ep("e1n", 1, 1, "Primo Nuovo"),
                ep("e2n", 1, 2, "Secondo Nuovo"),
            ]),
        })
        .unwrap();
    app.process_messages(&ctx);
    assert_eq!(
        app.episodes[0].id, "e1n",
        "a pointer that never moved since the opening does not hold the answer"
    );
    let out = settled_sheet(&mut app, &ctx, size);
    assert!(find_text(&out, "Primo Nuovo").is_some());
    assert!(find_text(&out, "Primo Vecchio").is_none());
}

fn disk_series_app(server: &MockJellyfinServer, dir: &std::path::Path) -> StreamFastApp {
    let mut app = jellyfin_test_app(server);
    app.catalogs_dir = Some(dir.to_path_buf());
    app.image_cache = Some(Arc::new(ImageCache::new(dir.to_path_buf())));
    app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
    app.items_by_id.insert(
        SERIES_WITH_LOGO.into(),
        series_item(SERIES_WITH_LOGO, "Le Cronache di Vallebruna"),
    );
    app
}

/// Texts of the first frame where the sheet actually paints (egui's first pass can be sizing only).
fn first_painted_texts(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
) -> Vec<String> {
    for _ in 0..6 {
        let out = frame_sheet(app, ctx, size, vec![]);
        let texts: Vec<String> = collect_output(&out)
            .1
            .into_iter()
            .map(|t| t.text)
            .collect();
        if !texts.is_empty() {
            return texts;
        }
    }
    panic!("the sheet never painted");
}

#[test]
fn second_run_paints_saved_episodes_at_once_then_refreshes_and_keeps_them_when_the_server_fails() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let user = server.default_config().active_profile_id.expect("active profile");
    server.set_profile_resume(&user, &[]);
    let dir = super::saved_start::temp_dir("series_second_run");
    let account = saved_home::account_key(server.base_url(), "mock-user-uuid-1");
    let ctx = egui::Context::default();

    let mut first = disk_series_app(&server, &dir);
    first.open_detail(SERIES_WITH_LOGO.into(), &ctx);
    let saved = pump_sheet(&mut first, &ctx, Duration::from_secs(20), |a| {
        a.selected_season_id.is_some()
            && !a.episodes.is_empty()
            && a.series_savers.is_empty()
            && saved_series::load_series_in(&dir, &account, SERIES_WITH_LOGO)
                .is_some_and(|s| !s.episodes.is_empty())
    });
    assert!(saved, "first run did not save the series to disk");
    let saved = saved_series::load_series_in(&dir, &account, SERIES_WITH_LOGO).expect("saved series");
    let sea1 = saved
        .seasons
        .iter()
        .find(|s| s.number == 1)
        .expect("saved season 1");
    let old_name = saved
        .episodes
        .get(&sea1.id)
        .and_then(|eps| eps.first())
        .expect("saved first episode")
        .name
        .clone();
    drop(first);

    // Second run on the same folder with the server answering nothing.
    server.clear_requests();
    server.set_hold_answers(true);
    let ctx2 = super::saved_start::new_ctx();
    let mut second = disk_series_app(&server, &dir);
    second.open_detail(SERIES_WITH_LOGO.into(), &ctx2);
    assert!(second.show_detail_modal, "sheet open");
    assert_eq!(second.selected_item_id.as_deref(), Some(SERIES_WITH_LOGO));
    assert!(!second.episodes.is_empty(), "saved episodes loaded");
    assert_eq!(second.episodes[0].name, old_name);
    let first_texts = first_painted_texts(&mut second, &ctx2, sheet_size());
    assert!(
        first_texts.iter().any(|t| t == &old_name),
        "saved episodes must be painted in the first painted frame of the sheet: {first_texts:?}"
    );
    assert!(
        !first_texts.iter().any(|t| t == "Caricamento episodi..."),
        "no loading text with saved episodes: {first_texts:?}"
    );
    assert_eq!(second.episodes[0].name, old_name);
    assert!(!second.episodes_loading);

    // The changed name arrives and replaces the saved one.
    server.set_episodes_changed(true);
    server.set_hold_answers(false);
    let new_name = format!("{old_name} - Nuovo");
    let changed = pump_sheet(&mut second, &ctx2, Duration::from_secs(20), |a| {
        a.episodes.iter().any(|e| e.name == new_name)
            && a.series_savers.is_empty()
            && a.series_dirty.is_empty()
            && saved_series::load_series_in(&dir, &account, SERIES_WITH_LOGO)
                .is_some_and(|s| {
                    s.episodes
                        .get(&sea1.id)
                        .is_some_and(|eps| eps.iter().any(|e| e.name == new_name))
                })
    });
    assert!(changed, "changed episode name did not arrive or was not saved");
    let out = settled_sheet(&mut second, &ctx2, sheet_size());
    assert!(find_text(&out, &new_name).is_some());
    assert!(find_text(&out, &old_name).is_none());
    drop(second);

    // Server failing: the saved episodes stay and no error is painted.
    server.set_hold_answers(false);
    server.set_close_connections(false);
    let ctx3 = super::saved_start::new_ctx();
    let mut failing = disk_series_app(&server, &dir);
    let client = failing.client.as_ref().expect("client").clone();
    assert!(
        client.fetch_seasons(SERIES_WITH_LOGO).is_ok(),
        "prime the session token before the server starts failing"
    );
    server.set_close_connections(true);
    server.clear_requests();
    failing.open_detail(SERIES_WITH_LOGO.into(), &ctx3);
    let first_texts = first_painted_texts(&mut failing, &ctx3, sheet_size());
    assert!(
        first_texts.iter().any(|t| t == &new_name),
        "saved episodes painted with a failing server: {first_texts:?}"
    );
    assert!(!first_texts.iter().any(|t| t == "Caricamento episodi..."));
    let answered = pump_sheet(&mut failing, &ctx3, Duration::from_secs(10), |_| {
        server
            .requests()
            .iter()
            .any(|r| r.target.contains("/Seasons") && r.answered_at.is_some())
    });
    assert!(
        answered,
        "the failing seasons request was not attempted: {:?}",
        server
            .requests()
            .iter()
            .map(|r| (r.target.clone(), r.answered_at.is_some()))
            .collect::<Vec<_>>()
    );
    for _ in 0..20 {
        let _ = pump_sheet(&mut failing, &ctx3, Duration::from_millis(100), |_| true);
    }
    let out = settled_sheet(&mut failing, &ctx3, sheet_size());
    assert_eq!(failing.episodes[0].name, new_name);
    assert!(failing.episodes_error.is_none(), "{:?}", failing.episodes_error);
    assert!(find_text(&out, &new_name).is_some());
    assert!(
        collect_output(&out)
            .1
            .iter()
            .all(|t| !t.text.contains("Impossibile")),
        "no error text with saved episodes: {:?}",
        collect_output(&out).1.iter().map(|t| t.text.clone()).collect::<Vec<_>>()
    );
    server.set_close_connections(false);
    drop(failing);
    let _ = std::fs::remove_dir_all(&dir);
}

fn fake_series_caches(app: &mut StreamFastApp) {
    app.seasons_cache.insert("s1".into(), vec![season("sea1", 1)]);
    app.episodes_cache.insert(
        "s1:sea1".into(),
        vec![
            ep("e1", 1, 1, "Episodio Uno"),
            ep("e2", 1, 2, "Episodio Due"),
            ep("e3", 1, 3, "Episodio Tre"),
        ],
    );
}

#[test]
fn played_to_the_end_opens_on_the_next_episode_without_next_up_also_after_restart() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let dir = super::saved_start::temp_dir("series_played_end");
    let ctx = egui::Context::default();
    let cfg = server.default_config();
    let mut app = home_with_series(series_item("s1", "Serie Play"));
    app.base_url = cfg.base_url.clone();
    app.uuid = cfg.uuid.clone();
    app.password = cfg.password.clone();
    app.active_profile_id = cfg.active_profile_id.clone();
    app.catalogs_dir = Some(dir.clone());
    app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
    fake_series_caches(&mut app);
    app.open_detail("s1".into(), &ctx);
    let size = sheet_size();
    let _ = settled_sheet(&mut app, &ctx, size);
    let initial = pump_sheet(&mut app, &ctx, Duration::from_secs(5), |_| {
        server
            .requests()
            .iter()
            .any(|r| r.target.contains("/NextUp") && r.answered_at.is_some())
    });
    assert!(initial, "first opening next-up request did not end");

    // Episode 1 played to the end.
    app.active_playback_item_id = Some("e1".into());
    app.watch_tracker = Some(WatchTracker::new(Instant::now()));
    app.start_screen = None;
    let ended = PlayerStatus {
        state: PlaybackState::Ended,
        position_secs: 100.0,
        duration_secs: 100.0,
        ..Default::default()
    };
    app.save_watch_point(&ended);
    let reached = app.reached.get("s1").expect("reached after playing");
    assert_eq!(reached.episode_id, "e1");
    assert!(reached.finished);

    app.show_detail_modal = false;
    server.clear_requests();
    app.open_detail("s1".into(), &ctx);
    let out = settled_sheet(&mut app, &ctx, size);
    assert_eq!(app.reached_episode_id.as_deref(), Some("e2"));
    let (_, inside) = highlighted_row(&out).expect("next episode highlighted");
    assert!(inside.iter().any(|t| t == "Episodio Due"), "row {inside:?}");
    assert!(
        server
            .requests()
            .iter()
            .all(|r| !r.target.contains("/NextUp")),
        "no NextUp request for a series recorded in this run"
    );

    // Episode 2 played to the end through close_playback_and_report.
    app.active_playback_item_id = Some("e2".into());
    app.watch_tracker = Some(WatchTracker::new(Instant::now()));
    app.close_playback_and_report(&ended, false, Some(&ctx));
    let reached = app.reached.get("s1").expect("reached after second episode");
    assert_eq!(reached.episode_id, "e2");
    assert!(reached.finished);
    app.show_detail_modal = false;
    server.clear_requests();
    app.open_detail("s1".into(), &ctx);
    let out = settled_sheet(&mut app, &ctx, size);
    assert_eq!(app.reached_episode_id.as_deref(), Some("e3"));
    let (_, inside) = highlighted_row(&out).expect("third episode highlighted");
    assert!(inside.iter().any(|t| t == "Episodio Tre"), "row {inside:?}");
    assert!(
        server
            .requests()
            .iter()
            .all(|r| !r.target.contains("/NextUp")),
        "no NextUp request after close_playback_and_report"
    );
    app.flush_reached(true);
    drop(app);

    // Restart: the saved points are read from disk and the next episode is shown before the
    // server answers.
    server.clear_requests();
    server.set_hold_answers(true);
    let ctx2 = egui::Context::default();
    let cfg = server.default_config();
    let mut restarted = jellyfin_test_app(&server);
    restarted.base_url = cfg.base_url;
    restarted.uuid = cfg.uuid;
    restarted.password = cfg.password;
    restarted.active_profile_id = cfg.active_profile_id;
    restarted.catalogs_dir = Some(dir.clone());
    restarted.client = Some(Arc::new(AioStreamsClient::new(restarted.current_config())));
    restarted
        .items_by_id
        .insert("s1".into(), series_item("s1", "Serie Play"));
    fake_series_caches(&mut restarted);
    restarted.load_saved_resume();
    assert_eq!(
        restarted.reached.get("s1").map(|r| r.episode_id.as_str()),
        Some("e2"),
        "reached points loaded from the profile file"
    );
    restarted.open_detail("s1".into(), &ctx2);
    let out = settled_sheet(&mut restarted, &ctx2, size);
    assert_eq!(restarted.reached_episode_id.as_deref(), Some("e3"));
    assert!(restarted.series_next_up.is_none(), "server still silent");
    let (_, inside) = highlighted_row(&out).expect("third episode highlighted after restart");
    assert!(inside.iter().any(|t| t == "Episodio Tre"), "row {inside:?}");
    assert!(find_text(&out, "Caricamento episodi...").is_none());
    server.set_hold_answers(false);
    drop(restarted);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_profiles_keep_their_own_points_reached() {
    let dir = super::saved_start::temp_dir("series_two_profiles");
    let ctx = egui::Context::default();
    let mut app = home_with_series(series_item("s1", "Serie Profili"));
    app.base_url = "http://127.0.0.1:9".into();
    app.uuid = "uuid-profiles".into();
    app.password = "pw-profiles".into();
    app.active_profile_id = Some("profile-a".into());
    app.catalogs_dir = Some(dir.clone());
    fake_series_caches(&mut app);
    let profile = |id: &str, name: &str| crate::types::Profile {
        id: id.into(),
        name: name.into(),
        uuid: "uuid-profiles".into(),
        password: Some("pw-profiles".into()),
        avatar_url: None,
        avatar_rgba: None,
    };
    let owner_a = title_index::owner_key(&app.base_url, &app.uuid, "profile-a");
    let owner_b = title_index::owner_key(&app.base_url, &app.uuid, "profile-b");

    app.load_saved_resume();
    app.note_reached("e1", true);
    app.flush_reached(true);

    app.reload_for_profile(profile("profile-b", "Bea"), &ctx);
    assert_eq!(app.active_profile_id.as_deref(), Some("profile-b"));
    assert!(
        app.reached.is_empty(),
        "profile B must not see profile A's point: {:?}",
        app.reached
    );
    assert!(app.reached_now.is_empty());
    app.note_reached("e2", true);
    app.flush_reached(true);

    let saved_a = saved_series::load_reached_in(&dir, &owner_a);
    let saved_b = saved_series::load_reached_in(&dir, &owner_b);
    assert_eq!(saved_a.get("s1").map(|r| r.episode_id.as_str()), Some("e1"));
    assert_eq!(saved_b.get("s1").map(|r| r.episode_id.as_str()), Some("e2"));

    app.reload_for_profile(profile("profile-a", "Ada"), &ctx);
    assert_eq!(app.active_profile_id.as_deref(), Some("profile-a"));
    assert_eq!(
        app.reached.get("s1").map(|r| r.episode_id.as_str()),
        Some("e1"),
        "profile A finds its own point again"
    );
    assert!(app.reached_now.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

fn home_file_count(dir: &std::path::Path) -> usize {
    fn walk(p: &std::path::Path, n: &mut usize) {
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

fn blocking_series_save(app: &mut StreamFastApp, dir: &std::path::Path) -> std::sync::mpsc::Sender<()> {
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let done = app.tx.clone();
    let dir_w = dir.to_path_buf();
    let account = saved_home::account_key(&app.base_url, &app.uuid);
    let data = SavedSeries {
        seasons: vec![season("sea1", 1)],
        episodes: HashMap::new(),
    };
    let handle = thread::spawn(move || {
        let _ = release_rx.recv();
        saved_series::save_series_in(&dir_w, &account, "s-late", &data, &[]);
        let _ = done.send(WorkerMsg::SeriesSaved {
            series_id: "s-late".into(),
        });
    });
    app.series_savers.insert("s-late".into(), handle);
    release_tx
}

fn blocking_reached_save(app: &mut StreamFastApp, dir: &std::path::Path) -> std::sync::mpsc::Sender<()> {
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let done = app.tx.clone();
    let dir_w = dir.to_path_buf();
    let owner = title_index::owner_key(
        &app.base_url,
        &app.uuid,
        app.active_profile_id.as_deref().unwrap_or(""),
    );
    let mut reached = HashMap::new();
    reached.insert(
        "s-late".to_string(),
        Reached {
            season: 1,
            number: 1,
            episode_id: "late".into(),
            finished: false,
            at: 1,
        },
    );
    let handle = thread::spawn(move || {
        let _ = release_rx.recv();
        saved_series::save_reached_in(&dir_w, &owner, &reached);
        let _ = done.send(WorkerMsg::ReachedSaved);
    });
    app.reached_saver = Some(handle);
    release_tx
}

#[test]
fn clear_cache_and_logout_remove_every_file_even_with_saves_in_progress_and_no_secrets_written() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let dir = super::saved_start::temp_dir("series_clear_logout");
    let ctx = super::saved_start::new_ctx();
    let mut app = super::saved_start::first_session(&server, &dir);
    let owner = title_index::owner_key(&app.base_url, &app.uuid, "b1000000000000000000000000000001");
    app.series_seasons_loaded(
        "s-secret".into(),
        Ok(vec![season("sea1", 1)]),
        Vec::new(),
        &ctx,
    );
    app.series_episodes_loaded(
        "s-secret".into(),
        "sea1".into(),
        Ok(vec![ep("e-secret", 1, 1, "Segreto")]),
        &ctx,
    );
    app.flush_series_on_exit();
    app.note_reached("e-secret", false);
    app.flush_reached(true);
    assert!(
        std::fs::read_dir(dir.join("home").join("series"))
            .map(|mut rd| rd.next().is_some())
            .unwrap_or(false),
        "series file saved"
    );
    assert!(
        saved_series::load_reached_in(&dir, &owner).contains_key("s-secret"),
        "reached file saved"
    );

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
                        "{} contains {what}",
                        path.file_name().unwrap().to_string_lossy()
                    );
                }
            }
        }
    }
    assert!(scanned >= 4, "files scanned: {scanned}");

    // "Svuota cache" with series and reached saves in progress.
    let release_series = blocking_series_save(&mut app, &dir);
    let release_reached = blocking_reached_save(&mut app, &dir);
    app.show_settings_modal = true;
    app.settings_tab = 6;
    let _ = super::saved_start::paint_frames(&mut app, &ctx, 2);
    super::saved_start::click_painted_text(&mut app, &ctx, "Svuota cache");
    assert_eq!(home_file_count(&dir), 0, "Svuota cache clears home at once");
    assert!(app.series_discard);
    assert!(app.reached_discard);
    release_series.send(()).unwrap();
    release_reached.send(()).unwrap();
    let cleaned = super::saved_start::frames_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        a.series_savers.is_empty()
            && !a.series_discard
            && a.reached_saver.is_none()
            && !a.reached_discard
    });
    assert!(cleaned, "in-progress savers must finish");
    let _ = super::saved_start::paint_frames(&mut app, &ctx, 2);
    assert_eq!(
        home_file_count(&dir),
        0,
        "the discarded saves must not bring files back"
    );

    // Logout with saves in progress leaves nothing either.
    let release_series = blocking_series_save(&mut app, &dir);
    let release_reached = blocking_reached_save(&mut app, &dir);
    app.show_settings_modal = true;
    app.settings_tab = 5;
    let _ = super::saved_start::paint_frames(&mut app, &ctx, 2);
    super::saved_start::click_painted_text(&mut app, &ctx, "Disconnetti");
    assert_eq!(app.view, View::Login);
    assert_eq!(home_file_count(&dir), 0, "logout clears home at once");
    release_series.send(()).unwrap();
    release_reached.send(()).unwrap();
    let cleaned = super::saved_start::frames_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        a.series_savers.is_empty()
            && !a.series_discard
            && a.reached_saver.is_none()
            && !a.reached_discard
    });
    assert!(cleaned, "in-progress savers must finish after logout");
    let _ = super::saved_start::paint_frames(&mut app, &ctx, 2);
    assert_eq!(
        home_file_count(&dir),
        0,
        "the discarded saves after logout must not bring files back"
    );
    drop(app);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clicked_episode_keeps_its_season_and_versions_when_next_up_comes_late() {
    let mut app = pointer_test_app();
    app.seasons_cache
        .insert("s1".into(), vec![season("sea1", 1), season("sea2", 2)]);
    app.episodes_cache
        .insert("s1:sea2".into(), vec![ep("f1", 2, 1, "Altra Stagione")]);
    let ctx = egui::Context::default();
    let size = sheet_size();
    app.open_detail("s1".into(), &ctx);
    let out = settled_sheet(&mut app, &ctx, size);
    // A client and a fetch already in flight let the click record the item without a request.
    app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
    app.streams_fetching_id = Some("e1".into());
    let pos = text_pos(&out, "Primo Vecchio");
    click_sheet(&mut app, &ctx, size, pos);
    assert_eq!(app.versions_item_id.as_deref(), Some("e1"));

    let away = Pos2::new(5.0, 5.0);
    let _ = frame_sheet(&mut app, &ctx, size, vec![egui::Event::PointerMoved(away)]);
    app.tx
        .send(WorkerMsg::NextUpLoaded {
            gen: app.generation,
            profile_id: app.active_profile_id.clone(),
            series_id: "s1".into(),
            open_id: app.open_id,
            res: Ok(Some(NextUp {
                episode_id: "f1".into(),
                season: 2,
                number: 1,
                started: true,
            })),
        })
        .unwrap();
    app.process_messages(&ctx);
    assert_eq!(app.selected_season_id.as_deref(), Some("sea1"));
    assert_eq!(app.versions_item_id.as_deref(), Some("e1"));
    assert_eq!(app.selected_episode_id.as_deref(), Some("e1"));
}

#[test]
fn pointer_over_episodes_holds_the_scroll_when_next_up_highlights_a_row_out_of_view() {
    let mut app = home_with_series(series_item("s1", "Serie Puntatore"));
    let eps: Vec<Episode> = (1..=20)
        .map(|n| ep(&format!("e{n}"), 1, n, &format!("Episodio {n:02}")))
        .collect();
    app.seasons_cache
        .insert("s1".into(), vec![season("sea1", 1)]);
    app.episodes_cache.insert("s1:sea1".into(), eps);
    let ctx = egui::Context::default();
    let size = sheet_size();
    app.open_detail("s1".into(), &ctx);
    let out = settled_sheet(&mut app, &ctx, size);
    let first = find_text(&out, "Episodio 01").expect("first episode painted");
    assert!(
        find_text(&out, "Episodio 20").is_none(),
        "the last episode starts out of view"
    );
    let _ = frame_sheet(
        &mut app,
        &ctx,
        size,
        vec![egui::Event::PointerMoved(first.center())],
    );
    assert!(app.series_list_engaged, "pointer over the list engages it");

    app.tx
        .send(WorkerMsg::NextUpLoaded {
            gen: app.generation,
            profile_id: app.active_profile_id.clone(),
            series_id: "s1".into(),
            open_id: app.open_id,
            res: Ok(Some(NextUp {
                episode_id: "e20".into(),
                season: 1,
                number: 20,
                started: true,
            })),
        })
        .unwrap();
    app.process_messages(&ctx);
    assert_eq!(
        app.reached_episode_id.as_deref(),
        Some("e20"),
        "the highlight moves to the out-of-view row"
    );

    let out = settled_sheet(&mut app, &ctx, size);
    let after = find_text(&out, "Episodio 01").expect("first episode still painted");
    assert_eq!(after, first, "painted rows do not move under the pointer");
}
