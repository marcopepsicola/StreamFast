use std::time::{Duration, Instant};

use eframe::egui::{self, Pos2, Rect, Vec2};

use crate::posters::{ImageKind, Priority};
use crate::types::{CatalogItem, Episode};

use super::*;

fn sizes() -> [Vec2; 2] {
    [Vec2::new(1240.0, 760.0), Vec2::new(900.0, 560.0)]
}

fn sheet_rect(size: Vec2) -> Rect {
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    Rect::from_center_size(screen.center(), theme::sheet_size(size))
}

fn base_app() -> StreamFastApp {
    let log = MockLog::default();
    let status = Arc::new(Mutex::new(PlayerStatus::default()));
    let nf = Arc::new(Mutex::new(None));
    make_test_app(Box::new(MockPlayer::new(log, status, nf)))
}

fn movie(id: &str, name: &str) -> CatalogItem {
    CatalogItem {
        id: id.into(),
        media_type: "movie".into(),
        name: name.into(),
        description: Some("Una sinossi di prova per il film.".into()),
        release_info: Some("2024".into()),
        imdb_rating: Some("8.4".into()),
        genres: vec!["Azione".into()],
        cast: vec!["Attore Uno".into()],
        ..Default::default()
    }
}

fn film_app(id: &str, name: &str) -> StreamFastApp {
    let mut app = base_app();
    app.items_by_id.insert(id.into(), movie(id, name));
    app.selected_item_id = Some(id.into());
    app.show_detail_modal = true;
    app
}

fn wheel(dy: f32) -> egui::Event {
    egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, dy),
        modifiers: egui::Modifiers::NONE,
    }
}

fn frame_sheet(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    run_frame(ctx, size, events, |ctx| app.render_detail_modal(ctx))
}

fn settled_sheet(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
) -> egui::FullOutput {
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

fn find_texts(out: &egui::FullOutput, wanted: &str) -> Vec<Rect> {
    let (_, texts) = collect_output(out);
    texts
        .iter()
        .filter(|t| t.text == wanted)
        .map(|t| t.rect)
        .collect()
}

fn text_pos(out: &egui::FullOutput, wanted: &str) -> Pos2 {
    find_text(out, wanted)
        .unwrap_or_else(|| panic!("text {wanted:?} not painted"))
        .center()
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

fn painted_rects(out: &egui::FullOutput) -> Vec<Rect> {
    let (rects, _) = collect_output(out);
    rects.into_iter().map(|r| r.rect).collect()
}

fn episode_picture_rect(out: &egui::FullOutput, title: &str) -> Rect {
    let title_rect = find_text(out, title).expect("episode title painted");
    painted_rects(out)
        .into_iter()
        .filter(|r| (r.width() - 134.0).abs() < 0.5 && (r.height() - 76.0).abs() < 0.5)
        .min_by(|a, b| {
            let da = (a.center().y - title_rect.center().y).abs();
            let db = (b.center().y - title_rect.center().y).abs();
            da.total_cmp(&db)
        })
        .expect("episode picture painted")
}

fn series_with_two_episodes() -> (StreamFastApp, egui::Context) {
    let mut app = make_series_app();
    let ctx = egui::Context::default();
    send_seasons(&mut app, &ctx, "s1", Ok(vec![test_season("sea1", 1)]));
    send_episodes(
        &mut app,
        &ctx,
        "s1",
        "sea1",
        Ok(vec![
            test_episode("ep1", 1, 1, "Primo Episodio"),
            test_episode("ep2", 1, 2, "Secondo Episodio"),
        ]),
    );
    (app, ctx)
}

#[test]
fn a_film_play_asks_versions_and_clears_episode_selection() {
    for size in sizes() {
        let mut app = film_app("m1", "Film Uno");
        app.client = Some(Arc::new(AioStreamsClient::new(app.current_config())));
        app.streams_fetching_id = Some("m1".into());
        app.selected_episode_id = Some("stale".into());
        app.selected_episode_label = Some("S01E01".into());
        let ctx = egui::Context::default();
        let out = settled_sheet(&mut app, &ctx, size);
        let pos = text_pos(&out, "Riproduci");
        click_sheet(&mut app, &ctx, size, pos);
        assert_eq!(app.selected_episode_id, None);
        assert_eq!(app.selected_episode_label, None);
        assert_eq!(app.versions_item_id.as_deref(), Some("m1"));
        assert!(app.streams_loading, "versions were not asked at {size:?}");
        assert!(app.show_versions_modal, "versions window did not open at {size:?}");
    }
}

#[test]
fn b_series_season_dropdown_picks_a_season_and_reloads_the_current_one() {
    for size in sizes() {
        let mut app = make_series_app();
        let ctx = egui::Context::default();
        app.episodes_cache.insert(
            "s1:sea1".into(),
            vec![test_episode("ep_s1", 1, 1, "Episodio Stagione 1")],
        );
        app.episodes_cache.insert(
            "s1:sea2".into(),
            vec![test_episode("ep_s2", 2, 1, "Episodio Stagione 2")],
        );
        send_seasons(
            &mut app,
            &ctx,
            "s1",
            Ok(vec![test_season("sea1", 1), test_season("sea2", 2)]),
        );
        let out = settled_sheet(&mut app, &ctx, size);
        let control = text_pos(&out, "Stagione 1");
        click_sheet(&mut app, &ctx, size, control);
        let out = settled_sheet(&mut app, &ctx, size);
        assert!(
            ctx.memory(|m| m.any_popup_open()),
            "season dropdown did not open at {size:?}"
        );
        assert_eq!(find_text(&out, "Stagione 2").is_some(), true);
        let option = text_pos(&out, "Stagione 2");
        click_sheet(&mut app, &ctx, size, option);
        let _ = settled_sheet(&mut app, &ctx, size);
        assert_eq!(app.selected_season_idx, 1, "season 2 not selected at {size:?}");
        assert_eq!(app.selected_season_id.as_deref(), Some("sea2"));
        assert_eq!(app.episodes.len(), 1);
        assert_eq!(app.episodes[0].id, "ep_s2");

        // Picking the season already shown reloads its episodes as well.
        let mut app = make_series_app();
        let ctx = egui::Context::default();
        app.episodes_cache.insert(
            "s1:sea1".into(),
            vec![test_episode("ep_s1", 1, 1, "Episodio Stagione 1")],
        );
        send_seasons(
            &mut app,
            &ctx,
            "s1",
            Ok(vec![test_season("sea1", 1), test_season("sea2", 2)]),
        );
        app.episodes
            .push(test_episode("marker", 1, 9, "Segnaposto"));
        app.selected_episode_id = Some("ep_s1".into());
        app.selected_episode_label = Some("S01E01".into());
        let out = settled_sheet(&mut app, &ctx, size);
        let control = text_pos(&out, "Stagione 1");
        click_sheet(&mut app, &ctx, size, control);
        let out = settled_sheet(&mut app, &ctx, size);
        let options: Vec<Rect> = find_texts(&out, "Stagione 1")
            .into_iter()
            .filter(|r| (r.center() - control).length() > 1.0)
            .collect();
        assert_eq!(options.len(), 1, "current season option not found at {size:?}");
        click_sheet(&mut app, &ctx, size, options[0].center());
        let _ = settled_sheet(&mut app, &ctx, size);
        assert_eq!(app.selected_season_idx, 0);
        assert_eq!(app.selected_season_id.as_deref(), Some("sea1"));
        assert!(
            app.episodes.iter().all(|e| e.id != "marker"),
            "picking the current season did not reload its episodes at {size:?}"
        );
        assert_eq!(app.episodes.len(), 1);
        assert_eq!(app.selected_episode_id, None);
        assert_eq!(app.selected_episode_label, None);
    }
}

fn scroll_text_into_view(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    sheet: Rect,
    wanted: &str,
) -> egui::FullOutput {
    let _ = frame_sheet(
        app,
        ctx,
        size,
        vec![egui::Event::PointerMoved(sheet.center())],
    );
    let inside = |out: &egui::FullOutput| -> Option<egui::FullOutput> {
        let r = find_text(out, wanted)?;
        if r.min.y >= sheet.top() + 8.0
            && r.max.y <= sheet.bottom() - 8.0
            && r.min.x >= sheet.left() + 8.0
            && r.max.x <= sheet.right() - 8.0
        {
            Some(out.clone())
        } else {
            None
        }
    };
    for _ in 0..80 {
        let out = frame_sheet(app, ctx, size, vec![]);
        if let Some(out) = inside(&out) {
            return out;
        }
        let _ = frame_sheet(app, ctx, size, vec![wheel(-40.0)]);
        for _ in 0..8 {
            let out = frame_sheet(app, ctx, size, vec![]);
            if let Some(out) = inside(&out) {
                return out;
            }
        }
    }
    panic!("text {wanted:?} never became fully visible in the sheet");
}

#[test]
fn c_clicking_any_part_of_an_episode_row_opens_that_episode() {
    for size in sizes() {
        let sheet = sheet_rect(size);
        // Title.
        let (mut app, ctx) = series_with_two_episodes();
        let out = scroll_text_into_view(&mut app, &ctx, size, sheet, "Secondo Episodio");
        let pos = text_pos(&out, "Secondo Episodio");
        click_sheet(&mut app, &ctx, size, pos);
        assert_eq!(app.selected_episode_id.as_deref(), Some("ep2"));
        assert_eq!(
            app.selected_episode_label.as_deref(),
            Some("S01E02 · Secondo Episodio")
        );

        // Number.
        let (mut app, ctx) = series_with_two_episodes();
        let out = scroll_text_into_view(&mut app, &ctx, size, sheet, "Secondo Episodio");
        let pos = text_pos(&out, "2");
        click_sheet(&mut app, &ctx, size, pos);
        assert_eq!(app.selected_episode_id.as_deref(), Some("ep2"));
        assert_eq!(
            app.selected_episode_label.as_deref(),
            Some("S01E02 · Secondo Episodio")
        );

        // Picture.
        let (mut app, ctx) = series_with_two_episodes();
        let out = scroll_text_into_view(&mut app, &ctx, size, sheet, "Secondo Episodio");
        let pic = episode_picture_rect(&out, "Secondo Episodio");
        click_sheet(&mut app, &ctx, size, pic.center());
        assert_eq!(app.selected_episode_id.as_deref(), Some("ep2"));
        assert_eq!(
            app.selected_episode_label.as_deref(),
            Some("S01E02 · Secondo Episodio")
        );

        // Empty right end of the row.
        let (mut app, ctx) = series_with_two_episodes();
        let out = scroll_text_into_view(&mut app, &ctx, size, sheet, "Secondo Episodio");
        let pic = episode_picture_rect(&out, "Secondo Episodio");
        let pos = Pos2::new(sheet.right() - 60.0, pic.center().y);
        click_sheet(&mut app, &ctx, size, pos);
        assert_eq!(app.selected_episode_id.as_deref(), Some("ep2"));
        assert_eq!(
            app.selected_episode_label.as_deref(),
            Some("S01E02 · Secondo Episodio")
        );
    }
}

fn series_with_fourteen_episodes(ctx: &egui::Context) -> StreamFastApp {
    let mut app = make_series_app();
    send_seasons(&mut app, ctx, "s1", Ok(vec![test_season("sea1", 1)]));
    let episodes: Vec<Episode> = (0..14)
        .map(|i| {
            test_episode(
                &format!("ep{i:02}"),
                1,
                i as u32 + 1,
                &format!("Episodio {i:02}"),
            )
        })
        .collect();
    send_episodes(&mut app, ctx, "s1", "sea1", Ok(episodes));
    app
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

#[test]
fn d_episode_list_expands_to_all_fourteen_and_collapses_back() {
    for size in sizes() {
        let ctx = egui::Context::default();
        let mut app = series_with_fourteen_episodes(&ctx);
        let key = "s1:sea1".to_string();
        let out = settled_sheet(&mut app, &ctx, size);
        assert!(find_text(&out, "Episodio 00").is_some());
        assert!(
            find_text(&out, "Episodio 10").is_none(),
            "more than 10 episodes shown at rest at {size:?}"
        );
        let center = scroll_until_expand_visible(&mut app, &ctx, size);
        let at_button = settled_sheet(&mut app, &ctx, size);
        for i in 10..14 {
            assert!(
                find_text(&at_button, &format!("Episodio {i:02}")).is_none(),
                "episode {i} shown before expand at {size:?}"
            );
        }
        click_sheet(&mut app, &ctx, size, center);
        let _ = settled_sheet(&mut app, &ctx, size);
        assert!(app.expanded_seasons.contains(&key), "expanded_seasons not keyed at {size:?}");

        let sheet = sheet_rect(size);
        let mut seen = [false; 14];
        let _ = frame_sheet(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(sheet.center())],
        );
        for _ in 0..80 {
            let mut out = frame_sheet(&mut app, &ctx, size, vec![wheel(-40.0)]);
            for _ in 0..8 {
                out = frame_sheet(&mut app, &ctx, size, vec![]);
            }
            for i in 0..14 {
                if find_text(&out, &format!("Episodio {i:02}")).is_some() {
                    seen[i] = true;
                }
            }
            if seen[10..14].iter().all(|&s| s) {
                break;
            }
        }
        assert!(
            seen[10..14].iter().all(|&s| s),
            "expanded list did not show episodes 10..13 at {size:?}: {seen:?}"
        );

        let center = scroll_until_expand_visible(&mut app, &ctx, size);
        click_sheet(&mut app, &ctx, size, center);
        let _ = settled_sheet(&mut app, &ctx, size);
        assert!(
            !app.expanded_seasons.contains(&key),
            "expanded_seasons not cleared at {size:?}"
        );
        let mut out = settled_sheet(&mut app, &ctx, size);
        for _ in 0..20 {
            for i in 10..14 {
                assert!(
                    find_text(&out, &format!("Episodio {i:02}")).is_none(),
                    "episode {i} still shown after collapse at {size:?}"
                );
            }
            out = frame_sheet(&mut app, &ctx, size, vec![wheel(40.0)]);
            for _ in 0..4 {
                out = frame_sheet(&mut app, &ctx, size, vec![]);
            }
        }
    }
}

#[test]
fn e_clicking_a_similar_title_switches_the_sheet() {
    for size in sizes() {
        let mut app = film_app("m0", "Film Corrente");
        app.items_by_id
            .insert("sim1".into(), movie("sim1", "Simile Uno"));
        let ctx = egui::Context::default();
        let sheet = sheet_rect(size);
        let out = scroll_text_into_view(&mut app, &ctx, size, sheet, "Simile Uno");
        let pos = text_pos(&out, "Simile Uno");
        click_sheet(&mut app, &ctx, size, pos);
        assert_eq!(app.selected_item_id.as_deref(), Some("sim1"));
        assert!(app.show_detail_modal, "sheet closed when switching at {size:?}");
    }
}

#[test]
fn f_escape_backdrop_versions_and_settings_controls_close_the_sheet() {
    for size in sizes() {
        // Escape closes a plain film sheet and clears the episode selection.
        let mut app = film_app("m1", "Film Uno");
        app.selected_episode_id = Some("e".into());
        app.selected_episode_label = Some("L".into());
        let ctx = egui::Context::default();
        let _ = settled_sheet(&mut app, &ctx, size);
        let _ = frame_sheet(&mut app, &ctx, size, vec![key_event(egui::Key::Escape)]);
        assert!(!app.show_detail_modal, "Esc did not close at {size:?}");
        assert_eq!(app.selected_episode_id, None);
        assert_eq!(app.selected_episode_label, None);

        // Outside click closes and clears the episode selection.
        let mut app = film_app("m1", "Film Uno");
        app.selected_episode_id = Some("e".into());
        app.selected_episode_label = Some("L".into());
        let _ = settled_sheet(&mut app, &ctx, size);
        click_sheet(&mut app, &ctx, size, Pos2::new(5.0, 5.0));
        assert!(!app.show_detail_modal, "outside click did not close at {size:?}");
        assert_eq!(app.selected_episode_id, None);
        assert_eq!(app.selected_episode_label, None);

        // With the versions window open neither Escape nor an outside click closes.
        let mut app = film_app("m1", "Film Uno");
        app.show_versions_modal = true;
        let _ = settled_sheet(&mut app, &ctx, size);
        let _ = frame_sheet(&mut app, &ctx, size, vec![key_event(egui::Key::Escape)]);
        assert!(app.show_detail_modal, "Esc closed under versions at {size:?}");
        click_sheet(&mut app, &ctx, size, Pos2::new(5.0, 5.0));
        assert!(app.show_detail_modal, "outside click closed under versions at {size:?}");

        // With the settings window open an outside click does not close the sheet.
        let mut app = film_app("m1", "Film Uno");
        app.show_settings_modal = true;
        let _ = settled_sheet(&mut app, &ctx, size);
        click_sheet(&mut app, &ctx, size, Pos2::new(5.0, 5.0));
        assert!(app.show_detail_modal, "outside click closed under settings at {size:?}");

        // Closing with the versions window open keeps the episode selection.
        let mut app = film_app("m1", "Film Uno");
        app.show_versions_modal = true;
        app.selected_episode_id = Some("e".into());
        app.selected_episode_label = Some("L".into());
        let out = settled_sheet(&mut app, &ctx, size);
        let close_pos = circle_centers(&out)
            .into_iter()
            .find(|(_, r)| (r - 18.0).abs() < 0.01)
            .map(|(c, _)| c)
            .unwrap_or_else(|| panic!("close disc not painted at {size:?}"));
        click_sheet(&mut app, &ctx, size, close_pos);
        assert!(!app.show_detail_modal, "close icon did not close at {size:?}");
        assert_eq!(app.selected_episode_id.as_deref(), Some("e"));
        assert_eq!(app.selected_episode_label.as_deref(), Some("L"));

        // One Escape closes the sheet even with the season list open.
        let mut app = make_series_app();
        let ctx = egui::Context::default();
        send_seasons(
            &mut app,
            &ctx,
            "s1",
            Ok(vec![test_season("sea1", 1), test_season("sea2", 2)]),
        );
        let out = settled_sheet(&mut app, &ctx, size);
        let control = text_pos(&out, "Stagione 1");
        click_sheet(&mut app, &ctx, size, control);
        let _ = settled_sheet(&mut app, &ctx, size);
        assert!(ctx.memory(|m| m.any_popup_open()), "season list not open at {size:?}");
        let _ = frame_sheet(&mut app, &ctx, size, vec![key_event(egui::Key::Escape)]);
        assert!(
            !app.show_detail_modal,
            "one Esc with the season list open must close the sheet at {size:?}"
        );
    }
}

fn sheet_with_images_frame(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    run_frame(ctx, size, events, |ctx| {
        app.render_detail_modal(ctx);
        let _ = app.images.end_frame(false);
    })
}

fn wanted_priorities(app: &StreamFastApp) -> Vec<(ImageKind, String, Priority)> {
    app.images
        .wanted()
        .iter()
        .map(|job| (job.key.kind, job.key.id.clone(), job.priority))
        .collect()
}

fn assert_wanted_priority(
    wanted: &[(ImageKind, String, Priority)],
    kind: ImageKind,
    id: &str,
    what: &str,
) {
    assert!(
        wanted
            .iter()
            .any(|(k, i, p)| *k == kind && i == id && *p == Priority::Featured),
        "{what} ({kind:?} {id}) not wanted as Featured: {wanted:?}"
    );
}

fn similar_on_screen(out: &egui::FullOutput, sheet: Rect, name: &str) -> bool {
    let name_rect = match find_text(out, name) {
        Some(r) => r,
        None => return false,
    };
    painted_rects(out)
        .into_iter()
        .filter(|r| {
            let aspect = r.width() / r.height().max(1.0);
            r.width() >= 60.0
                && r.height() >= 90.0
                && (aspect - theme::POSTER_W / theme::POSTER_H).abs() < 0.05
                && r.contains(name_rect.center())
        })
        .any(|r| r.intersects(sheet))
}

fn episode_picture_on_screen(
    out: &egui::FullOutput,
    sheet: Rect,
    name: &str,
) -> Option<(Rect, bool)> {
    let title = find_text(out, name)?;
    let rect = painted_rects(out)
        .into_iter()
        .filter(|r| (r.width() - 134.0).abs() < 0.5 && (r.height() - 76.0).abs() < 0.5)
        .min_by(|a, b| {
            let da = (a.center().y - title.center().y).abs();
            let db = (b.center().y - title.center().y).abs();
            da.total_cmp(&db)
        })?;
    Some((rect, rect.intersects(sheet)))
}

fn image_apps() -> (StreamFastApp, StreamFastApp) {
    let mut film = base_app();
    let mut film_item = movie("film1", "Film Immagini");
    film_item.backdrop = Some("http://127.0.0.1:9/bd/film1".into());
    film_item.logo = Some("http://127.0.0.1:9/logo/film1".into());
    film.items_by_id.insert("film1".into(), film_item);
    for i in 0..3 {
        let id = format!("sim{i}");
        let mut sim = movie(&id, &format!("Simile {i}"));
        sim.poster = Some(format!("http://127.0.0.1:9/p/{id}"));
        film.items_by_id.insert(id, sim);
    }
    film.selected_item_id = Some("film1".into());
    film.show_detail_modal = true;

    let mut series = make_series_app();
    if let Some(item) = series.items_by_id.get_mut("s1") {
        item.backdrop = Some("http://127.0.0.1:9/bd/s1".into());
        item.logo = Some("http://127.0.0.1:9/logo/s1".into());
        item.genres = vec!["Azione".into()];
    }
    for i in 0..3 {
        let id = format!("sim{i}");
        let mut sim = movie(&id, &format!("Simile {i}"));
        sim.media_type = "series".into();
        sim.poster = Some(format!("http://127.0.0.1:9/p/{id}"));
        series.items_by_id.insert(id, sim);
    }
    let ctx = egui::Context::default();
    send_seasons(&mut series, &ctx, "s1", Ok(vec![test_season("sea1", 1)]));
    let eps: Vec<Episode> = (0..4)
        .map(|i| {
            let mut ep = test_episode(
                &format!("s1_ep{i:02}"),
                1,
                i as u32 + 1,
                &format!("Episodio {i:02}"),
            );
            ep.image_url = Some(format!("http://127.0.0.1:9/ep/s1_ep{i:02}"));
            ep
        })
        .collect();
    send_episodes(&mut series, &ctx, "s1", "sea1", Ok(eps));
    (film, series)
}

#[test]
fn g_sheet_pictures_on_screen_are_featured_at_rest_and_after_scrolling() {
    for size in sizes() {
        let sheet = sheet_rect(size);
        let (mut film, mut series) = image_apps();

        // Film at rest: header, logo and the similar titles on screen.
        let ctx = egui::Context::default();
        let _ = sheet_with_images_frame(&mut film, &ctx, size, vec![]);
        for _ in 0..2 {
            let _ = sheet_with_images_frame(&mut film, &ctx, size, vec![]);
        }
        let out = sheet_with_images_frame(&mut film, &ctx, size, vec![]);
        let wanted = wanted_priorities(&film);
        assert_wanted_priority(&wanted, ImageKind::Backdrop, "film1", "film header");
        assert_wanted_priority(&wanted, ImageKind::Logo, "film1", "film logo");
        let _ = out;
        let mut film_similar_on_screen = 0;
        for i in 0..3 {
            let name = format!("Simile {i}");
            if similar_on_screen(&sheet_with_images_frame(&mut film, &ctx, size, vec![]), sheet, &name) {
                film_similar_on_screen += 1;
                let wanted = wanted_priorities(&film);
                assert_wanted_priority(&wanted, ImageKind::Poster, &format!("sim{i}"), &name);
            }
        }
        assert!(
            film_similar_on_screen > 0,
            "no similar title on screen at rest for film at {size:?}"
        );

        // Series at rest.
        let ctx = egui::Context::default();
        let _ = sheet_with_images_frame(&mut series, &ctx, size, vec![egui::Event::PointerMoved(sheet.center())]);
        let mut out = sheet_with_images_frame(&mut series, &ctx, size, vec![]);
        for _ in 0..2 {
            out = sheet_with_images_frame(&mut series, &ctx, size, vec![]);
        }
        let wanted = wanted_priorities(&series);
        assert_wanted_priority(&wanted, ImageKind::Backdrop, "s1", "series header");
        assert_wanted_priority(&wanted, ImageKind::Logo, "s1", "series logo");
        let mut series_episodes_on_screen = 0;
        for i in 0..4 {
            let id = format!("s1_ep{i:02}");
            let name = format!("Episodio {i:02}");
            if let Some((_, true)) = episode_picture_on_screen(&out, sheet, &name) {
                series_episodes_on_screen += 1;
                assert_wanted_priority(&wanted, ImageKind::Episode, &id, &name);
            }
        }
        assert!(
            series_episodes_on_screen > 0,
            "no episode on screen at rest at {size:?}"
        );

        // Scroll until episode 2's row is at the middle of the sheet.
        let target = "Episodio 02";
        let target_id = "s1_ep02";
        let _ = sheet_with_images_frame(
            &mut series,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(sheet.center())],
        );
        let mut reached = false;
        let mut last = out;
        for _ in 0..120 {
            let mut step_out =
                sheet_with_images_frame(&mut series, &ctx, size, vec![wheel(-40.0)]);
            for _ in 0..8 {
                step_out = sheet_with_images_frame(&mut series, &ctx, size, vec![]);
            }
            last = step_out;
            if let Some(rect) = find_text(&last, target) {
                if (rect.center().y - sheet.center().y).abs() <= 20.0 {
                    reached = true;
                    break;
                }
            }
        }
        assert!(reached, "target episode row never reached the middle at {size:?}");
        let wanted = wanted_priorities(&series);
        let _ = last;
        assert_wanted_priority(&wanted, ImageKind::Episode, target_id, "target episode");
        assert_wanted_priority(&wanted, ImageKind::Backdrop, "s1", "series header after scroll");
        assert_wanted_priority(&wanted, ImageKind::Logo, "s1", "series logo after scroll");
        let out = sheet_with_images_frame(&mut series, &ctx, size, vec![]);
        let wanted = wanted_priorities(&series);
        let mut episodes_on_screen = 0;
        for i in 0..4 {
            let id = format!("s1_ep{i:02}");
            let name = format!("Episodio {i:02}");
            if let Some((_, true)) = episode_picture_on_screen(&out, sheet, &name) {
                episodes_on_screen += 1;
                assert_wanted_priority(&wanted, ImageKind::Episode, &id, &name);
            }
        }
        assert!(
            episodes_on_screen > 0,
            "no episode on screen after scrolling at {size:?}"
        );
        let mut similar_visible = 0;
        for i in 0..3 {
            let name = format!("Simile {i}");
            if similar_on_screen(&out, sheet, &name) {
                similar_visible += 1;
                assert_wanted_priority(&wanted, ImageKind::Poster, &format!("sim{i}"), &name);
            }
        }
        assert!(
            similar_visible > 0,
            "no similar title on screen after scrolling at {size:?}"
        );
    }
}

fn rect_shape_refs(out: &egui::FullOutput) -> Vec<&egui::epaint::RectShape> {
    fn walk<'a>(shape: &'a egui::epaint::Shape, found: &mut Vec<&'a egui::epaint::RectShape>) {
        match shape {
            egui::epaint::Shape::Rect(r) => found.push(r),
            egui::epaint::Shape::Vec(inner) => {
                for s in inner {
                    walk(s, found);
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, &mut found);
    }
    found
}

fn circle_shapes(out: &egui::FullOutput) -> Vec<(Pos2, f32, egui::Color32)> {
    fn walk(shape: &egui::epaint::Shape, found: &mut Vec<(Pos2, f32, egui::Color32)>) {
        match shape {
            egui::epaint::Shape::Circle(c) => found.push((c.center, c.radius, c.fill)),
            egui::epaint::Shape::Vec(inner) => {
                for s in inner {
                    walk(s, found);
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, &mut found);
    }
    found
}

fn sheet_rect_of(out: &egui::FullOutput) -> Rect {
    let (rects, _) = collect_output(out);
    rects
        .iter()
        .filter(|r| r.fill == theme::SURFACE && r.rect.width() > 300.0)
        .map(|r| r.rect)
        .max_by(|a, b| a.height().partial_cmp(&b.height()).unwrap())
        .expect("sheet surface painted")
}

fn find_text_prefix(out: &egui::FullOutput, prefix: &str) -> Option<Rect> {
    let (_, texts) = collect_output(out);
    texts
        .iter()
        .find(|t| t.text.starts_with(prefix))
        .map(|t| t.rect)
}

fn episode_picture_opt(out: &egui::FullOutput, title: &str) -> Option<Rect> {
    let title_rect = find_text(out, title)?;
    painted_rects(out)
        .into_iter()
        .filter(|r| {
            (r.width() - theme::EPISODE_PIC_W).abs() < 0.5
                && (r.height() - theme::EPISODE_PIC_H).abs() < 0.5
        })
        .min_by(|a, b| {
            let da = (a.center().y - title_rect.center().y).abs();
            let db = (b.center().y - title_rect.center().y).abs();
            da.total_cmp(&db)
        })
}

fn row_hover_fills(out: &egui::FullOutput, sheet: Rect) -> Vec<Rect> {
    let row_w = sheet.width() - 2.0 * (theme::WINDOW_PAD - theme::ITEM_PAD);
    let (rects, _) = collect_output(out);
    rects
        .into_iter()
        .filter(|r| {
            r.fill == theme::SURFACE_HOVER
                && (r.rect.width() - row_w).abs() <= 1.0
                && r.rect.height() >= theme::EPISODE_ROW_MIN_H
        })
        .map(|r| r.rect)
        .collect()
}

fn has_play_disc_at(out: &egui::FullOutput, center: Pos2) -> bool {
    circle_shapes(out).into_iter().any(|(c, r, fill)| {
        fill == theme::PLAY_DISC
            && (r - theme::EPISODE_PLAY_RADIUS).abs() <= 0.01
            && (c - center).length() <= 0.75
    })
}

fn assert_no_visible_borders(out: &egui::FullOutput, size: Vec2, what: &str) {
    let visible = |color: egui::Color32, width: f32| width > 0.0 && color.a() > 0;
    for cs in &out.shapes {
        let mut leaves = Vec::new();
        clipped_leaves(&cs.shape, cs.clip_rect, &mut leaves);
        for (shape, _clip) in leaves {
            match shape {
                egui::epaint::Shape::Rect(r) => {
                    if r.fill == theme::SCRIM {
                        continue;
                    }
                    assert!(
                        !visible(r.stroke.color, r.stroke.width),
                        "{what} sheet rect has a visible stroke at {size:?}: {r:?}"
                    );
                }
                egui::epaint::Shape::Circle(c) => {
                    assert!(
                        !visible(c.stroke.color, c.stroke.width),
                        "{what} sheet circle has a visible stroke at {size:?}: {c:?}"
                    );
                }
                egui::epaint::Shape::LineSegment { points, .. } => {
                    let dx = (points[1].x - points[0].x).abs();
                    let dy = (points[1].y - points[0].y).abs();
                    assert!(
                        dx <= 40.0 && dy <= 40.0,
                        "{what} sheet line segment wider than 40 px at {size:?}: {points:?}"
                    );
                }
                egui::epaint::Shape::Path(_) => {
                    let b = shape.visual_bounding_rect();
                    assert!(
                        b.width() <= 40.0 && b.height() <= 40.0,
                        "{what} sheet path wider than 40 px at {size:?}: {b:?}"
                    );
                }
                _ => {}
            }
        }
    }
}

#[test]
fn h_sheet_has_no_border_at_rest() {
    for size in sizes() {
        let mut film = film_app("m1", "Film Uno");
        if let Some(item) = film.items_by_id.get_mut("m1") {
            item.genres = vec!["Azione".into()];
        }
        let ctx = egui::Context::default();
        let out = settled_sheet(&mut film, &ctx, size);
        assert_no_visible_borders(&out, size, "film");

        let (mut series, ctx) = series_with_two_episodes();
        let out = settled_sheet(&mut series, &ctx, size);
        assert_no_visible_borders(&out, size, "series");
    }
}

#[derive(Default)]
struct ScrollSheetCheck {
    samples: Vec<f32>,
    saw_scrolled: bool,
    saw_scrollbar: bool,
}

fn check_scroll_sheet_frame(
    out: &egui::FullOutput,
    sheet: Rect,
    bd_h: f32,
    tex_id: egui::TextureId,
    check: &mut ScrollSheetCheck,
) {
    for cs in &out.shapes {
        let mut leaves = Vec::new();
        clipped_leaves(&cs.shape, cs.clip_rect, &mut leaves);
        for (shape, clip) in leaves {
            if let egui::epaint::Shape::Rect(r) = shape {
                if r.fill == theme::SCRIM {
                    continue;
                }
            }
            let drawn = shape.visual_bounding_rect().intersect(clip);
            if drawn.max.x > drawn.min.x && drawn.max.y > drawn.min.y {
                assert!(
                    drawn.min.x >= sheet.min.x - 0.5
                        && drawn.max.x <= sheet.max.x + 0.5
                        && drawn.min.y >= sheet.min.y - 0.5
                        && drawn.max.y <= sheet.max.y + 0.5,
                    "shape drawn past the sheet: {drawn:?} vs {sheet:?}"
                );
            }
        }
    }

    let modal_w = sheet.width();
    let mut fill_rect: Option<Rect> = None;
    let mut pic: Option<(Rect, Rect)> = None;
    let mut fade_rect: Option<Rect> = None;
    let mut cover: Option<Rect> = None;
    let mut scroll_rects: Vec<Rect> = Vec::new();
    let check_rounding = |r: &egui::epaint::RectShape, what: &str| {
        assert!(
            (r.rounding.nw - theme::RADIUS_WINDOW).abs() <= 0.01
                && (r.rounding.ne - theme::RADIUS_WINDOW).abs() <= 0.01,
            "header {what} top corners {:?} not RADIUS_WINDOW",
            r.rounding
        );
        assert!(
            r.rounding.sw.abs() <= 0.01 && r.rounding.se.abs() <= 0.01,
            "header {what} bottom corners {:?} not square",
            r.rounding
        );
        assert!(
            r.rect.top() >= sheet.top() - 0.5,
            "header {what} starts above the sheet top: {:?} vs {:?}",
            r.rect,
            sheet
        );
    };
    for r in rect_shape_refs(out) {
        let full_w = (r.rect.width() - modal_w).abs() <= 1.0;
        let header_h = r.rect.height() <= bd_h + 1.0;
        if full_w && header_h && r.fill == theme::SURFACE_HOVER {
            check_rounding(r, "fill");
            assert!(fill_rect.is_none(), "more than one header fill");
            fill_rect = Some(r.rect);
        }
        if full_w && header_h && r.fill_texture_id == tex_id {
            check_rounding(r, "picture");
            assert!(pic.is_none(), "more than one header picture");
            pic = Some((r.rect, r.uv));
        }
        if full_w
            && header_h
            && r.fill == theme::SURFACE
            && r.fill_texture_id != egui::TextureId::default()
        {
            check_rounding(r, "fade");
            assert!(fade_rect.is_none(), "more than one header fade");
            fade_rect = Some(r.rect);
        }
        if full_w
            && r.fill == theme::SURFACE
            && r.rounding == egui::Rounding::ZERO
            && (r.rect.height() - 3.0).abs() <= 0.1
        {
            cover = Some(r.rect);
        }
        if (r.rect.right() - sheet.right()).abs() <= 1.5
            && r.rect.width() > 0.0
            && r.rect.width() <= 16.0
            && r.rect.height() > 20.0
            && r.rect.left() >= sheet.left()
        {
            scroll_rects.push(r.rect);
        }
    }
    if !scroll_rects.is_empty() {
        check.saw_scrollbar = true;
        for r in &scroll_rects {
            assert!(
                r.top() >= sheet.top() + theme::RADIUS_WINDOW - 0.5,
                "scroll bar rect {r:?} closer than RADIUS_WINDOW to sheet top {sheet:?}"
            );
            assert!(
                r.bottom() <= sheet.bottom() - theme::RADIUS_WINDOW + 0.5,
                "scroll bar rect {r:?} closer than RADIUS_WINDOW to sheet bottom {sheet:?}"
            );
        }
        assert!(
            scroll_rects.len() >= 2,
            "scroll bar background and handle not both painted: {scroll_rects:?}"
        );
    }
    match (fill_rect, pic, fade_rect, cover) {
        (Some(f), Some((p, uv)), Some(fd), Some(cv)) => {
            assert!(
                (f.top() - p.top()).abs() <= 0.6
                    && (f.height() - p.height()).abs() <= 0.6
                    && (fd.top() - p.top()).abs() <= 0.6
                    && (fd.height() - p.height()).abs() <= 0.6,
                "header fill {f:?}, picture {p:?} and fade {fd:?} do not share one rect"
            );
            assert!(
                (cv.center().y - p.bottom()).abs() <= 0.1 && (cv.width() - modal_w).abs() <= 1.0,
                "cover rect {cv:?} does not cover the header bottom {:?}",
                p.bottom()
            );
            if p.height() < bd_h - 1.0 {
                check.saw_scrolled = true;
            }
            let facts = find_text_prefix(out, "Serie TV").expect("series facts line painted");
            let point_y = facts.top() - 40.0;
            if point_y >= p.top() - 0.01 && point_y <= p.bottom() + 0.01 {
                let uv_y =
                    uv.min.y + ((point_y - p.top()) / p.height()) * (uv.max.y - uv.min.y);
                check.samples.push(uv_y);
            }
        }
        (None, None, None, None) => {}
        _ => panic!(
            "header rects partially painted: fill={fill_rect:?} pic={pic:?} fade={fade_rect:?} cover={cover:?}"
        ),
    }
}

fn scroll_series_app(ctx: &egui::Context) -> (StreamFastApp, egui::TextureId) {
    let mut app = make_series_app();
    if let Some(item) = app.items_by_id.get_mut("s1") {
        item.backdrop = Some("http://127.0.0.1:9/bd/s1".into());
    }
    send_seasons(&mut app, ctx, "s1", Ok(vec![test_season("sea1", 1)]));
    let episodes: Vec<Episode> = (0..6)
        .map(|i| test_episode(&format!("ep{i}"), 1, i + 1, &format!("Episodio {i}")))
        .collect();
    send_episodes(&mut app, ctx, "s1", "sea1", Ok(episodes));
    let tex = ctx.load_texture(
        "sheet_header_scroll",
        egui::ColorImage::new([1200, 500], egui::Color32::from_rgb(90, 130, 170)),
        egui::TextureOptions::LINEAR,
    );
    let id = tex.id();
    app.images.arrived(ImageKey::new(ImageKind::Backdrop, "s1"), tex);
    (app, id)
}

#[test]
fn i_scrolling_sheet_clips_header_and_keeps_picture_point() {
    for size in sizes() {
        let ctx = egui::Context::default();
        let (mut app, tex_id) = scroll_series_app(&ctx);
        let _ = settled_sheet(&mut app, &ctx, size);
        let out = frame_sheet(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(sheet_rect(size).center())],
        );
        let sheet = sheet_rect_of(&out);
        let bd_h = 240.0_f32;
        let mut check = ScrollSheetCheck::default();
        check_scroll_sheet_frame(&out, sheet, bd_h, tex_id, &mut check);

        let mut last_pos: Option<Pos2> = None;
        let mut still = 0;
        for _ in 0..60 {
            let wheel_out = frame_sheet(&mut app, &ctx, size, vec![wheel(-40.0)]);
            check_scroll_sheet_frame(&wheel_out, sheet, bd_h, tex_id, &mut check);
            let mut out = wheel_out;
            for _ in 0..8 {
                out = frame_sheet(&mut app, &ctx, size, vec![]);
                check_scroll_sheet_frame(&out, sheet, bd_h, tex_id, &mut check);
            }
            let pos = find_text(&out, "Episodio 5")
                .expect("last episode text painted")
                .min;
            if last_pos.is_some_and(|p| (p - pos).length() < 0.01) {
                still += 1;
                if still >= 2 {
                    break;
                }
            } else {
                still = 0;
            }
            last_pos = Some(pos);
        }
        assert!(check.saw_scrolled, "header never scrolled partly out at {size:?}");
        assert!(check.saw_scrollbar, "scroll bar never painted at {size:?}");
        assert!(
            check.samples.len() >= 3,
            "too few header picture samples at {size:?}: {:?}",
            check.samples
        );
        let first = check.samples[0];
        for (i, sample) in check.samples.iter().enumerate() {
            assert!(
                (sample - first).abs() <= 1e-3,
                "picture point slid at {size:?}: sample {i} uv {sample} != {first}"
            );
        }
    }
}

fn scroll_episode_to_middle(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    sheet: Rect,
    title: &str,
) -> egui::FullOutput {
    let _ = frame_sheet(
        app,
        ctx,
        size,
        vec![egui::Event::PointerMoved(sheet.center())],
    );
    let mut out = frame_sheet(app, ctx, size, vec![]);
    for _ in 0..40 {
        if let Some(pic) = episode_picture_opt(&out, title) {
            if (pic.center().y - sheet.center().y).abs() <= 20.0 {
                return out;
            }
        }
        let before = find_text(&out, title).map(|r| r.min);
        let _ = frame_sheet(app, ctx, size, vec![wheel(-40.0)]);
        for _ in 0..8 {
            out = frame_sheet(app, ctx, size, vec![]);
        }
        let after = find_text(&out, title).map(|r| r.min);
        let still = match (before, after) {
            (Some(a), Some(b)) => (a - b).length() < 0.01,
            _ => false,
        };
        if still {
            return out;
        }
    }
    out
}

fn other_episode_picture_centers(out: &egui::FullOutput, own: Pos2) -> Vec<Pos2> {
    painted_rects(out)
        .into_iter()
        .filter(|r| {
            (r.width() - theme::EPISODE_PIC_W).abs() < 0.5
                && (r.height() - theme::EPISODE_PIC_H).abs() < 0.5
                && (r.center() - own).length() > 1.0
        })
        .map(|r| r.center())
        .collect()
}

#[test]
fn j_episode_row_hover_fill_and_play_disc() {
    for size in sizes() {
        let (mut app, ctx) = series_with_two_episodes();
        app.selected_episode_id = Some("ep2".into());
        app.selected_episode_label = Some("S01E02 · Secondo Episodio".into());
        let sheet = sheet_rect(size);
        let out = settled_sheet(&mut app, &ctx, size);
        let (rects, _) = collect_output(&out);
        assert!(
            rects.iter().all(|r| r.fill != theme::SELECTION),
            "an episode row is highlighted as selected at {size:?}"
        );

        let out = scroll_episode_to_middle(&mut app, &ctx, size, sheet, "Secondo Episodio");
        let pic = episode_picture_opt(&out, "Secondo Episodio")
            .unwrap_or_else(|| panic!("episode picture painted at {size:?}"));
        let number = find_text(&out, "2").expect("episode number painted");

        let out = frame_sheet(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(pic.center())],
        );
        let fills = row_hover_fills(&out, sheet);
        assert_eq!(
            fills.len(),
            1,
            "expected one row fill on the picture at {size:?}: {fills:?}"
        );
        let row = fills[0];
        assert!(row.contains(pic.center()));

        let inside = [
            ("far right", Pos2::new(row.right() - 1.0, row.center().y)),
            ("number", number.center()),
            ("picture", pic.center()),
            ("top inside", Pos2::new(row.center().x, row.top() + 1.0)),
            ("bottom inside", Pos2::new(row.center().x, row.bottom() - 1.0)),
        ];
        for (what, pos) in inside {
            let out = frame_sheet(&mut app, &ctx, size, vec![egui::Event::PointerMoved(pos)]);
            let fills = row_hover_fills(&out, sheet);
            assert_eq!(
                fills.len(),
                1,
                "{what}: expected one row fill at {size:?}: {fills:?}"
            );
            assert!(
                (fills[0].min - row.min).length() <= 0.6 && (fills[0].max - row.max).length() <= 0.6,
                "{what}: row fill {:?} != row {row:?} at {size:?}",
                fills[0]
            );
            assert!(
                has_play_disc_at(&out, pic.center()),
                "{what}: play disc not painted at {size:?}"
            );
            for other in other_episode_picture_centers(&out, pic.center()) {
                assert!(
                    !has_play_disc_at(&out, other),
                    "{what}: play disc painted on another row at {other:?} at {size:?}"
                );
            }
        }

        let outside = [
            ("top outside", Pos2::new(row.center().x, row.top() - 1.0)),
            ("bottom outside", Pos2::new(row.center().x, row.bottom() + 1.0)),
        ];
        for (what, pos) in outside {
            let out = frame_sheet(&mut app, &ctx, size, vec![egui::Event::PointerMoved(pos)]);
            let fills = row_hover_fills(&out, sheet);
            assert!(
                !fills.iter().any(|f| f.contains(row.center())),
                "{what}: row fill painted at {size:?}: {fills:?}"
            );
            assert!(
                !has_play_disc_at(&out, pic.center()),
                "{what}: play disc painted at {size:?}"
            );
        }
    }
}

fn long_episode_name() -> String {
    "Un Episodio Con Un Titolo Estremamente Lungo Che Non Finisce Mai E Occupa Moltissimo Spazio Nella Riga".to_string()
}

fn long_episode_overview() -> String {
    "Una descrizione davvero molto lunga dell episodio che racconta moltissime cose importanti sulla trama, sui personaggi e sul loro lungo viaggio attraverso terre lontane e pericolose, senza mai fermarsi e senza tralasciare alcun dettaglio utile allo spettatore.".to_string()
}

fn long_episode_series() -> (StreamFastApp, egui::Context) {
    let mut app = make_series_app();
    let ctx = egui::Context::default();
    send_seasons(&mut app, &ctx, "s1", Ok(vec![test_season("sea1", 1)]));
    let mut long = test_episode("ep_long", 1, 7, &long_episode_name());
    long.runtime_minutes = Some(125);
    long.description = Some(long_episode_overview());
    let short = test_episode("ep_short", 1, 8, "Episodio Breve");
    send_episodes(&mut app, &ctx, "s1", "sea1", Ok(vec![long, short]));
    (app, ctx)
}

fn scroll_number_into_view(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    sheet: Rect,
    number: &str,
) -> egui::FullOutput {
    let _ = frame_sheet(
        app,
        ctx,
        size,
        vec![egui::Event::PointerMoved(sheet.center())],
    );
    let mut out = frame_sheet(app, ctx, size, vec![]);
    for _ in 0..60 {
        let c = find_text(&out, number)
            .unwrap_or_else(|| panic!("episode number {number} painted"))
            .center();
        if (c.y - sheet.center().y).abs() <= 20.0 {
            return out;
        }
        let before = find_text(&out, number).map(|r| r.min);
        let _ = frame_sheet(app, ctx, size, vec![wheel(-40.0)]);
        for _ in 0..8 {
            out = frame_sheet(app, ctx, size, vec![]);
        }
        let after = find_text(&out, number).map(|r| r.min);
        let still = match (before, after) {
            (Some(a), Some(b)) => (a - b).length() < 0.01,
            _ => false,
        };
        if still {
            return out;
        }
    }
    out
}

#[test]
fn k_long_episode_text_stays_inside_row_and_sheet() {
    let sizes = [Vec2::new(360.0, 640.0), Vec2::new(900.0, 560.0), Vec2::new(1240.0, 760.0)];
    for size in sizes {
        let (mut app, ctx) = long_episode_series();
        let out = settled_sheet(&mut app, &ctx, size);
        let sheet = sheet_rect_of(&out);
        let out = scroll_number_into_view(&mut app, &ctx, size, sheet, "7");
        let number7 = find_text(&out, "7").expect("number 7 painted");
        let hover_pos = Pos2::new(sheet.center().x, number7.center().y);
        let out = frame_sheet(
            &mut app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(hover_pos)],
        );
        let row1 = row_hover_fills(&out, sheet)
            .into_iter()
            .find(|r| r.contains(hover_pos))
            .unwrap_or_else(|| panic!("long episode row not highlighted at {size:?}"));
        let (_, texts) = collect_output(&out);
        let find = |what: &str, pred: &dyn Fn(&PaintedText) -> bool| -> Rect {
            texts
                .iter()
                .find(|t| pred(t))
                .map(|t| t.rect)
                .unwrap_or_else(|| panic!("{what} not painted at {size:?}"))
        };
        let name_rect = find("episode name", &|t| t.text == long_episode_name());
        let runtime_text = format_duration_minutes(125);
        let runtime_rect = find("runtime", &|t| t.text == runtime_text);
        let overview_prefix: String = long_episode_overview().chars().take(20).collect();
        let overview_rect = find("overview", &|t| t.text.starts_with(&overview_prefix));
        let number7_rect = number7;
        let row_texts = [number7_rect, name_rect, runtime_rect, overview_rect];
        for (i, rect) in row_texts.iter().enumerate() {
            assert!(
                rect.width() > 1.0 && rect.height() > 1.0,
                "episode text {i} is empty at {size:?}: {rect:?}"
            );
            assert!(
                rect.min.x >= row1.min.x - 0.5
                    && rect.max.x <= row1.max.x + 0.5
                    && rect.min.y >= row1.min.y - 0.5
                    && rect.max.y <= row1.max.y + 0.5,
                "episode text {i} {rect:?} outside row {row1:?} at {size:?}"
            );
            assert!(
                rect.min.x >= sheet.min.x - 0.5
                    && rect.max.x <= sheet.max.x + 0.5
                    && rect.min.y >= sheet.min.y - 0.5
                    && rect.max.y <= sheet.max.y + 0.5,
                "episode text {i} {rect:?} outside sheet {sheet:?} at {size:?}"
            );
        }
        for i in 0..row_texts.len() {
            for j in (i + 1)..row_texts.len() {
                let inter = row_texts[i].intersect(row_texts[j]);
                assert!(
                    !(inter.width() > 0.01 && inter.height() > 0.01),
                    "episode texts {i} {:?} and {j} {:?} overlap at {size:?}",
                    row_texts[i],
                    row_texts[j]
                );
            }
        }

        let number8 = find_text(&out, "8").expect("number 8 painted");
        let next_name = find_text(&out, "Episodio Breve").expect("next episode name painted");
        let row2_h = theme::EPISODE_ROW_MIN_H + 2.0 * theme::EPISODE_ROW_PAD_Y;
        let row2_top = number8.center().y - row2_h * 0.5;
        assert!(
            (row2_top - (row1.bottom() + theme::EPISODE_ROW_GAP)).abs() <= 1.0,
            "row gap wrong at {size:?}: row1 bottom {}, next top {row2_top}",
            row1.bottom()
        );
        for rect in row_texts {
            assert!(
                rect.max.y <= row2_top + 0.5,
                "episode text {rect:?} overlaps the next row (top {row2_top}) at {size:?}"
            );
            for other in [number8, next_name] {
                let inter = rect.intersect(other);
                assert!(
                    !(inter.width() > 0.01 && inter.height() > 0.01),
                    "episode text {rect:?} overlaps next row text {other:?} at {size:?}"
                );
            }
        }
    }
}

#[test]
fn l_number_column_matches_episodi_and_missing_art_is_not_surface() {
    for size in sizes() {
        let (mut app, ctx) = series_with_two_episodes();
        let out = settled_sheet(&mut app, &ctx, size);
        let episodi = find_text(&out, "Episodi").expect("Episodi heading painted");
        let number = find_text(&out, "1").expect("episode number painted");
        let column_start = number.center().x - theme::EPISODE_NUM_W * 0.5;
        assert!(
            (column_start - episodi.left()).abs() <= 0.5,
            "number column starts at {column_start}, Episodi at {} at {size:?}",
            episodi.left()
        );

        let (rects, _) = collect_output(&out);
        let title = find_text(&out, "Primo Episodio").expect("episode title painted");
        let episode_pic = rects
            .iter()
            .filter(|r| {
                (r.rect.width() - theme::EPISODE_PIC_W).abs() < 0.5
                    && (r.rect.height() - theme::EPISODE_PIC_H).abs() < 0.5
            })
            .min_by(|a, b| {
                let da = (a.rect.center().y - title.center().y).abs();
                let db = (b.rect.center().y - title.center().y).abs();
                da.total_cmp(&db)
            })
            .expect("episode picture rect painted");
        assert_ne!(
            episode_pic.fill,
            theme::SURFACE,
            "missing episode picture is SURFACE at {size:?}"
        );

        let mut film = film_app("m0", "Film Corrente");
        let sim = movie("sim1", "Simile Senza");
        film.items_by_id.insert("sim1".into(), sim);
        let ctx = egui::Context::default();
        let sheet = sheet_rect(size);
        let out = scroll_text_into_view(&mut film, &ctx, size, sheet, "Simile Senza");
        let sim_text = find_text(&out, "Simile Senza").expect("similar title painted");
        let (rects, _) = collect_output(&out);
        let poster = rects
            .iter()
            .find(|r| {
                let aspect = r.rect.width() / r.rect.height().max(1.0);
                r.rect.width() >= 60.0
                    && r.rect.height() >= 90.0
                    && (aspect - theme::POSTER_W / theme::POSTER_H).abs() < 0.05
                    && r.rect.contains(sim_text.center())
            })
            .expect("missing similar poster painted");
        assert_ne!(
            poster.fill,
            theme::SURFACE,
            "missing similar poster is SURFACE at {size:?}"
        );
    }
}

#[test]
fn series_shows_episodi_without_seasons_while_episodes_load() {
    for size in sizes() {
        let mut app = make_series_app();
        app.seasons.clear();
        app.episodes_loading = true;
        let ctx = egui::Context::default();
        let out = settled_sheet(&mut app, &ctx, size);
        assert!(
            find_text(&out, "Episodi").is_some(),
            "Episodi not painted without seasons at {size:?}"
        );
        assert!(
            find_text(&out, "Caricamento episodi...").is_some(),
            "loading line not painted at {size:?}"
        );
        let (rects, texts) = collect_output(&out);
        let select = rects.iter().any(|r| {
            (r.rect.width() - theme::SHEET_SEASON_SELECT_W).abs() <= 0.5
                && (r.rect.height() - theme::FIELD_HEIGHT).abs() <= 0.5
        });
        assert!(
            !select,
            "season drop-down painted without seasons at {size:?}"
        );
        assert!(
            texts.iter().all(|t| t.text != "Stagione"),
            "season drop-down text painted without seasons at {size:?}"
        );
    }
}

#[test]
fn header_content_follows_title_block_in_every_logo_state_and_name_size() {
    let names = [
        "Titolo Breve".to_string(),
        "Un Titolo Molto Lungo Che Non Entra In Una Riga Della Scheda Del Film".to_string(),
    ];
    let logo_url = "http://127.0.0.1:9/logo/state";
    for size in sizes() {
        for series in [false, true] {
            let mut heights = Vec::new();
            let mut facts_tops = Vec::new();
            for name in &names {
                let mut app = if series {
                    let mut a = make_series_app();
                    if let Some(item) = a.items_by_id.get_mut("s1") {
                        item.name = name.clone();
                        item.logo = Some(logo_url.into());
                    }
                    a
                } else {
                    let mut a = film_app("m1", name);
                    if let Some(item) = a.items_by_id.get_mut("m1") {
                        item.logo = Some(logo_url.into());
                    }
                    a
                };
                let id = if series { "s1" } else { "m1" };
                let ctx = egui::Context::default();
                let _ = settled_sheet(&mut app, &ctx, size);
                let out_wait = frame_sheet(&mut app, &ctx, size, vec![]);
                app.title_logos
                    .set_waiting_since(id, Instant::now() - Duration::from_secs(2));
                let out_name = frame_sheet(&mut app, &ctx, size, vec![]);
                let tex = ctx.load_texture(
                    format!("sheet_state_logo_{series}"),
                    egui::ColorImage::new([200, 60], egui::Color32::from_rgb(210, 120, 60)),
                    egui::TextureOptions::LINEAR,
                );
                app.images.arrived(ImageKey::new(ImageKind::Logo, id), tex);
                let out_logo = frame_sheet(&mut app, &ctx, size, vec![]);

                let name_rect = find_text(&out_name, name)
                    .unwrap_or_else(|| panic!("written name not painted for {name:?} at {size:?}"));
                let name_h = name_rect.height();
                let header_bottom = |out: &egui::FullOutput| -> f32 {
                    rect_shape_refs(out)
                        .into_iter()
                        .filter(|r| {
                            r.fill == theme::SURFACE_HOVER
                                && r.rect.width() > 300.0
                                && r.rect.height() > 100.0
                        })
                        .map(|r| r.rect)
                        .max_by(|a, b| a.width().partial_cmp(&b.width()).unwrap())
                        .expect("header painted")
                        .bottom()
                };
                let facts_prefix = if series { "Serie TV" } else { "Film" };
                let mut state_facts = Vec::new();
                for (state, out) in [
                    ("waiting", &out_wait),
                    ("name", &out_name),
                    ("logo", &out_logo),
                ] {
                    let facts = find_text_prefix(out, facts_prefix).unwrap_or_else(|| {
                        panic!(
                            "facts line not painted in {state} for {name:?} at {size:?}"
                        )
                    });
                    let expected = if series {
                        header_bottom(out) - theme::SHEET_TITLE_TOP_SERIES + name_h
                    } else {
                        collect_output(out)
                            .0
                            .into_iter()
                            .find(|r| {
                                r.fill == theme::BUTTON_LIGHT
                                    && (r.rect.height() - theme::BUTTON_HEIGHT).abs() <= 0.5
                            })
                            .unwrap_or_else(|| {
                                panic!("Riproduci button not painted in {state} at {size:?}")
                            })
                            .rect
                            .bottom()
                    };
                    assert!(
                        (facts.top() - (expected + theme::SHEET_HEADER_GAP)).abs() <= 0.5,
                        "{state} {name:?} at {size:?}: facts top {} != title block bottom {expected} + gap",
                        facts.top()
                    );
                    state_facts.push(facts.top() - sheet_rect_of(out).top());
                }
                for w in state_facts.windows(2) {
                    assert!(
                        (w[0] - w[1]).abs() <= 0.01,
                        "facts moved between logo states for {name:?} at {size:?}: {state_facts:?}"
                    );
                }
                facts_tops.push(state_facts[0]);
                heights.push(name_h);
            }
            assert!(
                heights[0] > heights[1] + 1.0,
                "both name sizes not exercised at {size:?} (series={series}): {heights:?}"
            );
            assert!(
                ((facts_tops[0] - facts_tops[1]) - (heights[0] - heights[1])).abs() <= 0.5,
                "facts do not follow the name height at {size:?} (series={series}): tops {facts_tops:?} heights {heights:?}"
            );
        }
    }
}

fn sheet_close_disc_center(out: &egui::FullOutput, sheet: Rect) -> Pos2 {
    let corner = sheet.right_top();
    circle_shapes(out)
        .into_iter()
        .filter(|(_, r, fill)| {
            (r - theme::SHEET_CLOSE_RADIUS).abs() <= 0.01 && *fill == theme::PLAY_DISC
        })
        .map(|(c, _, _)| c)
        .min_by(|a, b| (*a - corner).length().total_cmp(&(*b - corner).length()))
        .expect("close disc painted")
}

fn episode_pictures(out: &egui::FullOutput) -> Vec<Rect> {
    painted_rects(out)
        .into_iter()
        .filter(|r| {
            (r.width() - theme::EPISODE_PIC_W).abs() < 0.5
                && (r.height() - theme::EPISODE_PIC_H).abs() < 0.5
        })
        .collect()
}

#[test]
fn m_close_button_stays_at_the_sheet_top_right_over_scrolled_episodes() {
    let size = Vec2::new(900.0, 560.0);
    let sheet = sheet_rect(size);
    let mut app = make_series_app();
    let ctx = egui::Context::default();
    send_seasons(&mut app, &ctx, "s1", Ok(vec![test_season("sea1", 1)]));
    let episodes: Vec<Episode> = (0..10)
        .map(|i| test_episode(&format!("ep{i}"), 1, i + 1, &format!("Episodio {i}")))
        .collect();
    send_episodes(&mut app, &ctx, "s1", "sea1", Ok(episodes));
    let _ = settled_sheet(&mut app, &ctx, size);

    let close_center = Pos2::new(
        sheet.right() - theme::SHEET_CLOSE_INSET,
        sheet.top() + theme::SHEET_CLOSE_INSET,
    );
    let close_square = Rect::from_center_size(close_center, Vec2::splat(theme::MIN_HIT));
    let row_under = |out: &egui::FullOutput| -> Option<Rect> {
        row_hover_fills(out, sheet).into_iter().find(|row| {
            row.contains(close_center)
                && close_center.y - row.top() >= 8.0
                && row.bottom() - close_center.y >= 8.0
        })
    };
    let scroll_to_row_under = |app: &mut StreamFastApp| -> egui::FullOutput {
        let _ = frame_sheet(
            app,
            &ctx,
            size,
            vec![egui::Event::PointerMoved(sheet.center())],
        );
        for _ in 0..60 {
            let _ = frame_sheet(app, &ctx, size, vec![wheel(-40.0)]);
            for _ in 0..8 {
                let _ = frame_sheet(app, &ctx, size, vec![]);
            }
            let out = frame_sheet(
                app,
                &ctx,
                size,
                vec![egui::Event::PointerMoved(close_center)],
            );
            if row_under(&out).is_some() {
                return out;
            }
            let _ = frame_sheet(
                app,
                &ctx,
                size,
                vec![egui::Event::PointerMoved(sheet.center())],
            );
        }
        panic!("no episode row scrolled under the close button at {size:?}");
    };

    let out = scroll_to_row_under(&mut app);
    let sheet_now = sheet_rect_of(&out);
    assert!(
        (sheet_now.height() - sheet_rect(size).height()).abs() <= 0.5,
        "sheet height {} moved at {size:?}",
        sheet_now.height()
    );
    let disc = sheet_close_disc_center(&out, sheet_now);
    assert!(
        (disc - close_center).length() <= 0.5,
        "close disc at {disc:?} != sheet top right {close_center:?} at {size:?}"
    );
    assert!(
        close_square.min.x >= sheet_now.min.x
            && close_square.min.y >= sheet_now.min.y
            && close_square.max.x <= sheet_now.max.x
            && close_square.max.y <= sheet_now.max.y,
        "close square {close_square:?} outside sheet {sheet_now:?} at {size:?}"
    );

    // The wheel over the fixed button still scrolls the episode list under it.
    let before = episode_pictures(&out);
    let mut out_wheel = frame_sheet(&mut app, &ctx, size, vec![wheel(-40.0)]);
    for _ in 0..8 {
        out_wheel = frame_sheet(&mut app, &ctx, size, vec![]);
    }
    let after = episode_pictures(&out_wheel);
    let moved: Vec<f32> = before
        .iter()
        .filter(|b| after.iter().any(|a| (a.top() - (b.top() - 40.0)).abs() <= 2.0))
        .map(|b| b.top())
        .collect();
    assert!(
        !moved.is_empty(),
        "wheel over the close button did not scroll the list at {size:?}: before {before:?} after {after:?}"
    );

    // A click on the close button closes the sheet and never opens the row under it.
    let out = scroll_to_row_under(&mut app);
    assert!(
        row_under(&out).is_some(),
        "no episode row under the close button before the click at {size:?}"
    );
    assert_eq!(app.selected_episode_id, None);
    click_sheet(&mut app, &ctx, size, close_center);
    assert!(
        !app.show_detail_modal,
        "close button did not close the scrolled sheet at {size:?}"
    );
    assert_eq!(
        app.selected_episode_id, None,
        "click on the close button opened the episode row under it at {size:?}"
    );
    assert_eq!(app.selected_episode_label, None);
}

#[test]
fn n_close_button_at_rest_sits_sheet_close_inset_from_top_and_right() {
    for size in sizes() {
        let expected = |out: &egui::FullOutput| -> (Rect, Pos2) {
            let sheet = sheet_rect_of(out);
            let center = Pos2::new(
                sheet.right() - theme::SHEET_CLOSE_INSET,
                sheet.top() + theme::SHEET_CLOSE_INSET,
            );
            (sheet, center)
        };
        let assert_disc = |out: &egui::FullOutput, what: &str| -> Rect {
            let (sheet, center) = expected(out);
            let disc = sheet_close_disc_center(out, sheet);
            assert!(
                (disc - center).length() <= 0.5,
                "{what} close disc at {disc:?} != {center:?} at {size:?}"
            );
            let square = Rect::from_center_size(disc, Vec2::splat(theme::MIN_HIT));
            assert!(
                square.min.x >= sheet.min.x
                    && square.min.y >= sheet.min.y
                    && square.max.x <= sheet.max.x
                    && square.max.y <= sheet.max.y,
                "{what} close square {square:?} outside sheet {sheet:?} at {size:?}"
            );
            sheet
        };

        let mut film = film_app("m1", "Film Uno");
        let ctx = egui::Context::default();
        let out = settled_sheet(&mut film, &ctx, size);
        let _ = assert_disc(&out, "film");

        let (mut series, sctx) = series_with_two_episodes();
        let out = settled_sheet(&mut series, &sctx, size);
        let sheet = assert_disc(&out, "series");
        if (sheet.height() - sheet_rect(size).height()).abs() <= 0.5 {
            assert!(
                (sheet.height() - sheet_rect(size).height()).abs() <= 0.5,
                "scrolling sheet height changed at {size:?}"
            );
        } else {
            // A short sheet ends right after its last row: the fixed button takes no height.
            let last_bottom = episode_pictures(&out)
                .into_iter()
                .map(|p| p.bottom())
                .fold(f32::NEG_INFINITY, f32::max);
            let expected_bottom = last_bottom
                + theme::EPISODE_ROW_PAD_Y
                + theme::EPISODE_ROW_GAP
                + theme::WINDOW_PAD;
            assert!(
                (sheet.bottom() - expected_bottom).abs() <= 0.5,
                "short sheet bottom {} != last row + gaps ({expected_bottom}) at {size:?}",
                sheet.bottom()
            );
        }
    }
}

fn sheet_header_rect(out: &egui::FullOutput) -> Rect {
    let (rects, _) = collect_output(out);
    rects
        .iter()
        .filter(|r| r.fill == theme::SURFACE_HOVER && r.rect.width() > 300.0)
        .map(|r| r.rect)
        .max_by(|a, b| a.width().partial_cmp(&b.width()).unwrap())
        .expect("sheet header painted")
}

#[test]
fn sheet_size_follows_the_window_and_stays_centred() {
    for size in [
        Vec2::new(900.0, 560.0),
        Vec2::new(1920.0, 1080.0),
        Vec2::new(2560.0, 1440.0),
    ] {
        let want = theme::sheet_size(size);
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        for series in [false, true] {
            let ctx = egui::Context::default();
            let out = if series {
                let mut app = make_series_app();
                if let Some(item) = app.items_by_id.get_mut("s1") {
                    item.description = Some("la ".repeat(1000));
                    item.cast = vec!["Attrice Uno".into()];
                    item.genres = vec!["Azione".into()];
                }
                send_seasons(&mut app, &ctx, "s1", Ok(vec![test_season("sea1", 1)]));
                let eps: Vec<Episode> = (0..12)
                    .map(|i| test_episode(&format!("ep{i}"), 1, i + 1, &format!("Episodio {i}")))
                    .collect();
                send_episodes(&mut app, &ctx, "s1", "sea1", Ok(eps));
                settled_sheet(&mut app, &ctx, size)
            } else {
                let mut app = film_app("m1", "Film Che Cresce");
                if let Some(item) = app.items_by_id.get_mut("m1") {
                    item.description = Some("la ".repeat(1000));
                }
                for i in 0..8 {
                    let id = format!("sim{i}");
                    app.items_by_id
                        .insert(id.clone(), movie(&id, &format!("Simile {i}")));
                }
                settled_sheet(&mut app, &ctx, size)
            };
            let sheet = sheet_rect_of(&out);
            assert!(
                (sheet.width() - want.x).abs() <= 0.5 && (sheet.height() - want.y).abs() <= 0.5,
                "sheet {:?} != sheet_size {:?} at {size:?} (series={series})",
                sheet.size(),
                want
            );
            assert!(
                (sheet.center() - screen.center()).length() <= 0.5,
                "sheet centre {:?} != screen centre {:?} at {size:?} (series={series})",
                sheet.center(),
                screen.center()
            );
            assert!(
                screen.contains(sheet.min) && screen.contains(sheet.max),
                "sheet {sheet:?} leaves the screen {screen:?} at {size:?} (series={series})"
            );
        }
    }
}

#[test]
fn sheet_contents_grow_with_the_window() {
    let size = Vec2::new(2560.0, 1440.0);
    let sheet = sheet_rect(size);
    assert_eq!(sheet.size(), theme::sheet_size(size));
    let scale = theme::sheet_scale(sheet.width());
    let inner_w = sheet.width() - 2.0 * theme::WINDOW_PAD;
    let long_desc = "la ".repeat(1000);

    // Film: taller header, wider overview column, four similar posters across the inner width.
    let mut film = film_app("m1", "Film Che Cresce");
    if let Some(item) = film.items_by_id.get_mut("m1") {
        item.description = Some(long_desc.clone());
    }
    for i in 0..4 {
        let id = format!("sim{i}");
        film.items_by_id
            .insert(id.clone(), movie(&id, &format!("Simile {i}")));
    }
    let ctx = egui::Context::default();
    let out = settled_sheet(&mut film, &ctx, size);
    let header = sheet_header_rect(&out);
    let film_bd_h = (sheet.height() * 0.42).clamp(210.0, 320.0 * scale);
    assert!(
        (header.height() - film_bd_h).abs() <= 0.5,
        "film header height {} != bd_h {film_bd_h}",
        header.height()
    );
    assert!(
        header.height() > 218.4 + 1.0,
        "film header picture did not grow: {}",
        header.height()
    );
    let (rects, texts) = collect_output(&out);
    let overview = texts
        .iter()
        .find(|t| t.text.starts_with("la la la"))
        .expect("film overview painted");
    assert!(
        overview.rect.width() <= theme::SHEET_TEXT_W + 0.5,
        "film overview width {} wider than SHEET_TEXT_W {}",
        overview.rect.width(),
        theme::SHEET_TEXT_W
    );
    assert!(
        overview.rect.width() > 760.0,
        "film overview did not use the wider column: {}",
        overview.rect.width()
    );
    assert!(
        (overview.rect.left() - (sheet.left() + theme::WINDOW_PAD)).abs() <= 0.5,
        "film overview left {} not at the padded left {}",
        overview.rect.left(),
        sheet.left() + theme::WINDOW_PAD
    );

    let gap = theme::POSTER_GAP_DESKTOP;
    let cols = theme::SHEET_SIMILAR_MAX_COLS;
    let sim_w = ((inner_w - gap * (cols - 1.0)) / cols).floor();
    let sim_h = (sim_w / (theme::POSTER_W / theme::POSTER_H)).round();
    let mut posters: Vec<Rect> = rects
        .iter()
        .filter(|r| {
            r.fill == theme::CONTROL
                && (r.rect.width() - sim_w).abs() <= 0.5
                && (r.rect.height() - sim_h).abs() <= 0.5
        })
        .map(|r| r.rect)
        .collect();
    assert_eq!(posters.len(), 4, "four similar posters painted: {posters:?}");
    posters.sort_by(|a, b| a.left().partial_cmp(&b.left()).unwrap());
    for pair in posters.windows(2) {
        assert!(
            ((pair[1].left() - pair[0].right()) - gap).abs() <= 0.5,
            "similar poster gap {} != {gap}: {posters:?}",
            pair[1].left() - pair[0].right()
        );
    }
    assert!(
        (posters[0].left() - (sheet.left() + theme::WINDOW_PAD)).abs() <= 0.5,
        "first similar poster left {} != inner left {}",
        posters[0].left(),
        sheet.left() + theme::WINDOW_PAD
    );
    assert!(
        ((sheet.right() - theme::WINDOW_PAD) - posters[3].right()).abs() <= 2.5,
        "last similar poster right {} does not fill inner right {}",
        posters[3].right(),
        sheet.right() - theme::WINDOW_PAD
    );

    // Series: taller header, scaled episode picture, wider overview column.
    let mut series = make_series_app();
    let ctx = egui::Context::default();
    if let Some(item) = series.items_by_id.get_mut("s1") {
        item.description = Some(long_desc.clone());
        item.cast = vec!["Attrice Uno".into()];
        item.genres = vec!["Azione".into()];
    }
    send_seasons(&mut series, &ctx, "s1", Ok(vec![test_season("sea1", 1)]));
    send_episodes(
        &mut series,
        &ctx,
        "s1",
        "sea1",
        Ok(vec![
            test_episode("ep1", 1, 1, "Primo Episodio"),
            test_episode("ep2", 1, 2, "Secondo Episodio"),
        ]),
    );
    let out = settled_sheet(&mut series, &ctx, size);
    let header = sheet_header_rect(&out);
    let series_bd_h = (240.0 * scale).round();
    assert!(
        (header.height() - series_bd_h).abs() <= 0.5,
        "series header height {} != bd_h {series_bd_h}",
        header.height()
    );
    assert!(
        header.height() > 240.5,
        "series header picture did not grow: {}",
        header.height()
    );
    let (rects, texts) = collect_output(&out);
    let overview = texts
        .iter()
        .find(|t| t.text.starts_with("la la la"))
        .expect("series overview painted");
    assert!(
        overview.rect.width() <= theme::SHEET_TEXT_W + 0.5,
        "series overview width {} wider than SHEET_TEXT_W {}",
        overview.rect.width(),
        theme::SHEET_TEXT_W
    );
    assert!(
        overview.rect.width() > 760.0,
        "series overview did not use the wider column: {}",
        overview.rect.width()
    );
    let pic_w = (theme::EPISODE_PIC_W * scale).round();
    let pic_h = (theme::EPISODE_PIC_H * scale).round();
    assert_eq!(pic_w, (134.0_f32 * 1408.0 / 860.0).round());
    assert!(
        rects.iter().any(|r| {
            r.fill == theme::CONTROL
                && (r.rect.width() - pic_w).abs() <= 0.5
                && (r.rect.height() - pic_h).abs() <= 0.5
        }),
        "no episode picture of {pic_w}x{pic_h} painted"
    );
}
