use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, Pos2, Rect, Vec2};

use crate::aiostreams::AioStreamsClient;
use crate::mock_jellyfin::{MockJellyfinServer, SERIES_WITH_LOGO};
use crate::saved_series::Reached;
use crate::types::{CatalogItem, Episode, EpisodeOf, Season};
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
