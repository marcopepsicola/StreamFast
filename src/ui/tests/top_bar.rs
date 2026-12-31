use eframe::egui;

use super::*;

fn top_bar_app() -> StreamFastApp {
    let mut app = make_home_app(vec![], vec![]);
    app.profiles = vec![Profile {
        id: "p1".into(),
        name: "Alessandro Massimiliano".into(),
        uuid: "u1".into(),
        password: None,
        avatar_url: None,
        avatar_rgba: None,
    }];
    app.active_profile_id = Some("p1".into());
    app
}

fn click_pos(
    ctx: &egui::Context,
    size: Vec2,
    pos: Pos2,
    mut render: impl FnMut(&egui::Context),
) {
    let _ = run_frame(ctx, size, vec![egui::Event::PointerMoved(pos)], &mut render);
    let _ = run_frame(
        ctx,
        size,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
        &mut render,
    );
    let _ = run_frame(
        ctx,
        size,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
        &mut render,
    );
}

fn circle_knobs(out: &egui::FullOutput) -> Vec<Pos2> {
    fn walk(shape: &egui::epaint::Shape, out: &mut Vec<Pos2>) {
        match shape {
            egui::epaint::Shape::Circle(c)
                if c.fill == crate::theme::TEXT_MUTED
                    && c.stroke.width == 0.0
                    && c.radius < 4.0 =>
            {
                out.push(c.center);
            }
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, out);
                }
            }
            _ => {}
        }
    }
    let mut knobs = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, &mut knobs);
    }
    knobs
}

fn settings_pos(ctx: &egui::Context, size: Vec2, mut render: impl FnMut(&egui::Context)) -> Pos2 {
    let out = run_settled_frame(ctx, size, &mut render);
    let knobs = circle_knobs(&out);
    assert_eq!(knobs.len(), 2, "settings icon knobs: {knobs:?}");
    Pos2::new(
        (knobs[0].x + knobs[1].x) * 0.5,
        (knobs[0].y + knobs[1].y) * 0.5,
    )
}

fn rect_stroke_colors(out: &egui::FullOutput) -> Vec<Color32> {
    fn walk(shape: &egui::epaint::Shape, out: &mut Vec<Color32>) {
        match shape {
            egui::epaint::Shape::Rect(r) if r.stroke.width > 0.0 => out.push(r.stroke.color),
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, out);
                }
            }
            _ => {}
        }
    }
    let mut colors = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, &mut colors);
    }
    colors
}

fn notice_close_pos(notice_rect: Rect, rows: usize) -> Pos2 {
    let y = if rows > 1 {
        notice_rect.top() + crate::theme::MIN_HIT * 0.5
    } else {
        notice_rect.center().y
    };
    Pos2::new(
        notice_rect.right() - crate::theme::MIN_HIT * 0.5,
        y,
    )
}

#[test]
fn test_top_bar_paints_every_part_inside_the_screen_without_overlap() {
    let size = Vec2::new(900.0, 560.0);
    for (search_text, update_running, loading) in [
        (None, false, false),
        (None, true, true),
        (Some("film"), false, false),
    ] {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let mut app = top_bar_app();
        app.available_update = Some(UpdateInfo {
            version: "1.10.10".into(),
            download_url: "https://example.com/app.exe".into(),
            asset_name: "app.exe".into(),
            digest: None,
        });
        app.update_in_progress = update_running;
        app.manifest_loading = loading;
        if let Some(q) = search_text {
            app.search_query = q.into();
        }
        let out = run_settled_frame(&ctx, size, |ctx| app.render_top_bar(ctx));
        let (_, texts) = collect_output(&out);
        let painted: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
        let update_label = if update_running {
            "Aggiornamento..."
        } else {
            "Aggiorna v1.10.10"
        };
        let mut labels = vec!["StreamFast", "Home", "Film", "Serie", update_label];
        match search_text {
            Some(q) => labels.push(q),
            None => labels.push("Cerca film o serie..."),
        }
        let mut rects: Vec<(String, Rect)> = Vec::new();
        for label in labels {
            let t = texts
                .iter()
                .find(|t| t.text == label)
                .unwrap_or_else(|| panic!("{label:?} not painted: {painted:?}"));
            rects.push((label.to_string(), t.rect));
        }
        let profile = texts
            .iter()
            .find(|t| t.text == "Alessandro Massimiliano")
            .unwrap_or_else(|| panic!("profile name not painted: {painted:?}"));
        rects.push(("Alessandro Massimiliano".into(), profile.rect));
        for (name, r) in &rects {
            assert!(
                r.left() >= 0.0 && r.right() <= size.x,
                "{name} outside 0..900: {r:?}"
            );
        }
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                assert!(
                    !rects[i].1.intersects(rects[j].1),
                    "{} overlaps {}: {:?} {:?}",
                    rects[i].0,
                    rects[j].0,
                    rects[i].1,
                    rects[j].1
                );
            }
        }
    }
}

#[test]
fn test_top_bar_clicks_change_navigation_search_profile_settings_and_connect() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let size = Vec2::new(900.0, 560.0);

    // Film sets nav Movies and clears the search.
    let mut app = top_bar_app();
    app.search_query = "film".into();
    app.search_submitted = "film".into();
    app.search_results.push(CatalogItem::default());
    app.show_detail_modal = true;
    click_text(&ctx, size, "Film", |ctx| app.render_top_bar(ctx));
    assert_eq!(app.nav, NavFilter::Movies);
    assert!(app.search_query.is_empty());
    assert!(app.search_submitted.is_empty());
    assert!(app.search_results.is_empty());
    assert!(!app.show_detail_modal);
    assert_eq!(app.view, View::Browse);

    // Brand goes back to Home from a search.
    let mut app = top_bar_app();
    app.search_query = "film".into();
    app.search_submitted = "film".into();
    app.nav = NavFilter::Series;
    app.show_detail_modal = true;
    app.show_versions_modal = true;
    click_text(&ctx, size, "StreamFast", |ctx| {
        app.render_top_bar(ctx)
    });
    assert!(app.search_query.is_empty());
    assert!(app.search_submitted.is_empty());
    assert_eq!(app.nav, NavFilter::Home);
    assert_eq!(app.view, View::Browse);
    assert!(!app.show_detail_modal);
    assert!(!app.show_versions_modal);

    // Profile name toggles the profile menu.
    let mut app = top_bar_app();
    assert!(!app.show_profile_menu);
    click_text(&ctx, size, "Alessandro Massimiliano", |ctx| {
        app.render_top_bar(ctx)
    });
    assert!(app.show_profile_menu);
    click_text(&ctx, size, "Alessandro Massimiliano", |ctx| {
        app.render_top_bar(ctx)
    });
    assert!(!app.show_profile_menu);

    // Settings icon opens the settings modal and closes the sheet and versions.
    let mut app = top_bar_app();
    app.show_detail_modal = true;
    app.show_versions_modal = true;
    let settings = settings_pos(&ctx, size, |ctx| app.render_top_bar(ctx));
    click_pos(&ctx, size, settings, |ctx| app.render_top_bar(ctx));
    assert!(app.show_settings_modal);
    assert!(!app.show_detail_modal);
    assert!(!app.show_versions_modal);

    // Connetti goes to View::Login.
    let mut app = make_home_app(vec![], vec![]);
    app.profiles.clear();
    app.active_profile_id = None;
    click_text(&ctx, size, "Connetti", |ctx| app.render_top_bar(ctx));
    assert_eq!(app.view, View::Login);
}

#[test]
fn test_typing_search_filters_at_once_and_enter_submits() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let size = Vec2::new(900.0, 560.0);
    let mut app = make_home_app(vec![], vec![]);
    app.title_index.add(&[
        CatalogItem {
            id: "i1".into(),
            name: "Film Alpha".into(),
            ..Default::default()
        },
        CatalogItem {
            id: "i2".into(),
            name: "Serie Beta".into(),
            ..Default::default()
        },
    ]);
    app.view = View::Login;

    // Focus the search field by clicking its hint.
    click_text(&ctx, size, "Cerca film o serie...", |ctx| {
        app.render_top_bar(ctx)
    });
    let _ = run_frame(
        &ctx,
        size,
        vec![egui::Event::Text("film".to_owned())],
        |ctx| app.render_top_bar(ctx),
    );
    assert_eq!(app.search_query, "film");
    assert_eq!(app.search_results.len(), 1, "local filter at once");
    assert_eq!(app.search_results[0].id, "i1");
    assert_eq!(app.view, View::Browse);
    assert!(app.search_last_change.is_some());

    let _ = run_frame(
        &ctx,
        size,
        vec![key_event(egui::Key::Enter)],
        |ctx| app.render_top_bar(ctx),
    );
    assert!(
        app.search_last_change.is_none(),
        "Enter must start the search at once"
    );
}

#[test]
fn test_login_and_profiles_hide_bar_controls() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let size = Vec2::new(900.0, 560.0);

    // On Login without a manifest: no settings, nav, search or Connetti.
    let mut app = make_home_app(vec![], vec![]);
    app.profiles.clear();
    app.active_profile_id = None;
    app.manifest = None;
    app.view = View::Login;
    let out = run_settled_frame(&ctx, size, |ctx| app.render_top_bar(ctx));
    let (_, texts) = collect_output(&out);
    let painted: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
    for hidden in [
        "Home",
        "Film",
        "Serie",
        "Cerca film o serie...",
        "Connetti",
    ] {
        assert!(
            !painted.iter().any(|t| *t == hidden),
            "{hidden:?} painted on Login: {painted:?}"
        );
    }
    assert!(
        circle_knobs(&out).is_empty(),
        "settings icon painted on Login"
    );
    assert!(painted.iter().any(|t| *t == "StreamFast"));

    // On Profiles: no nav and no search.
    let mut app = make_home_app(vec![], vec![]);
    app.view = View::Profiles;
    let out = run_settled_frame(&ctx, size, |ctx| app.render_top_bar(ctx));
    let (_, texts) = collect_output(&out);
    let painted: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
    for hidden in ["Home", "Film", "Serie", "Cerca film o serie..."] {
        assert!(
            !painted.iter().any(|t| *t == hidden),
            "{hidden:?} painted on Profiles: {painted:?}"
        );
    }
    assert!(painted.iter().any(|t| *t == "StreamFast"));
}

#[test]
fn test_top_bar_spinner_hidden_on_profiles() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let size = Vec2::new(900.0, 560.0);
    for flag in ["manifest", "search"] {
        for view in [View::Profiles, View::Browse] {
            let mut app = top_bar_app();
            app.view = view.clone();
            if flag == "manifest" {
                app.manifest_loading = true;
            } else {
                app.search_loading = true;
            }
            let out = run_settled_frame(&ctx, size, |ctx| app.render_top_bar(ctx));
            let spinners = super::access_pages::spinner_count(&out);
            if view == View::Profiles {
                assert_eq!(
                    spinners, 0,
                    "top bar painted a spinner on Profiles ({flag})"
                );
            } else {
                assert!(
                    spinners > 0,
                    "top bar missing its spinner on Browse ({flag})"
                );
            }
        }
    }
}

#[test]
fn test_update_banner_notice_kind_wrapping_and_close() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let size = Vec2::new(900.0, 560.0);

    // Info banner shows its text and no error border.
    let mut app = top_bar_app();
    app.update_status = Some("Scaricamento v1.4.0...".into());
    let out = run_settled_frame(&ctx, size, |ctx| app.render_top_bar(ctx));
    let (_, texts) = collect_output(&out);
    let painted: Vec<&str> = texts.iter().map(|t| t.text.as_str()).collect();
    assert!(
        texts
            .iter()
            .any(|t| t.text == "Scaricamento v1.4.0..."),
        "download banner not painted: {painted:?}"
    );
    assert!(
        !rect_stroke_colors(&out).contains(&crate::theme::ERROR),
        "info banner must not have the error border"
    );

    // A long error wraps inside 900 px, has the ERROR border and pushes the page down.
    let mut app = top_bar_app();
    let render_page = |app: &mut StreamFastApp, ctx: &egui::Context| {
        app.render_top_bar(ctx);
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.label("Pagina di prova");
        });
    };
    let out0 = run_settled_frame(&ctx, size, |ctx| render_page(&mut app, ctx));
    let (_, texts0) = collect_output(&out0);
    let page_top0 = texts0
        .iter()
        .find(|t| t.text == "Pagina di prova")
        .expect("page label")
        .rect
        .top();
    let long = format!("Errore {}", "messaggio molto lungo ".repeat(12));
    app.update_status = Some(long.clone());
    let out1 = run_settled_frame(&ctx, size, |ctx| render_page(&mut app, ctx));
    let (rects1, texts1) = collect_output(&out1);
    let notice = texts1
        .iter()
        .find(|t| t.text == long)
        .unwrap_or_else(|| panic!("long error notice not painted"));
    assert!(notice.rows > 1, "long error did not wrap: rows={}", notice.rows);
    assert!(
        notice.rect.left() >= 0.0 && notice.rect.right() <= size.x,
        "long error text outside 900 px: {:?}",
        notice.rect
    );
    assert!(
        rect_stroke_colors(&out1).contains(&crate::theme::ERROR),
        "long error notice has no ERROR border"
    );
    let page_top1 = texts1
        .iter()
        .find(|t| t.text == "Pagina di prova")
        .expect("page label")
        .rect
        .top();
    assert!(
        page_top1 > page_top0 + 20.0,
        "banner did not push the page down: {page_top0} -> {page_top1}"
    );
    let notice_rect = rects1
        .iter()
        .find(|r| r.fill == crate::theme::SURFACE_HOVER)
        .expect("notice box")
        .rect;
    assert!(
        notice_rect.left() >= 0.0 && notice_rect.right() <= size.x,
        "long error notice box outside 900 px: {notice_rect:?}"
    );

    // The close button clears update_status.
    click_pos(
        &ctx,
        size,
        notice_close_pos(notice_rect, notice.rows),
        |ctx| render_page(&mut app, ctx),
    );
    assert!(
        app.update_status.is_none(),
        "notice close button did not clear update_status"
    );
}

#[test]
fn test_notice_closes_above_versions_window_after_click_on_it() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let size = Vec2::new(1000.0, 700.0);
    let mut app = top_bar_app();
    app.show_versions_modal = true;
    app.streams = make_versions(3);
    app.versions_item_id = Some("r1".into());
    app.notice = Some((
        "Errore di prova".to_string(),
        Instant::now() + Duration::from_secs(10),
    ));

    let out = run_settled_frame(&ctx, size, |ctx| {
        app.render_versions_modal(ctx);
        app.render_notice(ctx);
    });
    let (_, texts) = collect_output(&out);
    let title_pos = texts
        .iter()
        .find(|t| t.text == "Scegli versione")
        .expect("versions window title")
        .rect
        .center();
    // Clicking inside the versions window moves its Debug area to the top.
    click_pos(&ctx, size, title_pos, |ctx| {
        app.render_versions_modal(ctx);
        app.render_notice(ctx);
    });
    assert!(app.show_versions_modal, "versions window closed by title click");
    assert!(app.notice.is_some());

    let out = run_settled_frame(&ctx, size, |ctx| {
        app.render_versions_modal(ctx);
        app.render_notice(ctx);
    });
    let (rects, texts) = collect_output(&out);
    let notice = texts
        .iter()
        .find(|t| t.text == "Errore di prova")
        .expect("notice not painted above the versions window");
    let notice_rect = rects
        .iter()
        .find(|r| r.fill == crate::theme::SURFACE_HOVER)
        .expect("notice box")
        .rect;
    click_pos(
        &ctx,
        size,
        notice_close_pos(notice_rect, notice.rows),
        |ctx| {
            app.render_versions_modal(ctx);
            app.render_notice(ctx);
        },
    );
    assert!(
        app.notice.is_none(),
        "notice close button did not clear notice"
    );
    assert!(
        app.show_versions_modal,
        "versions window must stay open after closing the notice"
    );
}

#[test]
fn test_apply_theme_uses_theme_tokens() {
    let ctx = egui::Context::default();
    let mut app = make_home_app(vec![], vec![]);
    app.style_applied = false;
    app.apply_theme(&ctx);
    assert!(app.style_applied);
    let visuals = &ctx.style().visuals;
    assert_eq!(visuals.panel_fill, crate::theme::BG);
    assert_eq!(visuals.window_fill, crate::theme::SURFACE_HOVER);
    assert_eq!(visuals.faint_bg_color, crate::theme::SURFACE_HOVER);
    assert_eq!(
        visuals.widgets.noninteractive.bg_fill,
        crate::theme::SURFACE
    );
    assert_eq!(visuals.widgets.inactive.bg_fill, crate::theme::CONTROL);
    assert_eq!(visuals.widgets.inactive.weak_bg_fill, crate::theme::CONTROL);
    assert_eq!(visuals.widgets.hovered.bg_fill, crate::theme::CONTROL_HOVER);
    assert_eq!(
        visuals.widgets.hovered.weak_bg_fill,
        crate::theme::CONTROL_HOVER
    );
    assert_eq!(visuals.widgets.active.bg_fill, crate::theme::CONTROL_ACTIVE);
    assert_eq!(
        visuals.widgets.active.weak_bg_fill,
        crate::theme::CONTROL_ACTIVE
    );
    assert_eq!(visuals.widgets.open.bg_fill, crate::theme::CONTROL);
    assert_eq!(visuals.widgets.open.weak_bg_fill, crate::theme::CONTROL);
    assert_eq!(visuals.window_stroke, Stroke::NONE);
}
