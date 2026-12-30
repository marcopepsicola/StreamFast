use eframe::egui::{self, Pos2, Rect, Vec2};

use crate::posters::{ImageKind, Priority};
use crate::types::{CatalogItem, Episode};

use super::*;

fn sizes() -> [Vec2; 2] {
    [Vec2::new(1240.0, 760.0), Vec2::new(900.0, 560.0)]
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
                if (rect.center().y - sheet.center().y).abs() <= 40.0 {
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
