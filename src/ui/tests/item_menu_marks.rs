use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, Pos2, Rect, Vec2};

use crate::aiostreams::{AioStreamsClient, ItemMarks};
use crate::mock_jellyfin::{
    MockJellyfinServer, MOVIE_LOGO_DARK, MOVIE_LOGO_PADDED, MOVIE_LOGO_TALL, MOVIE_LOGO_WIDE,
};
use crate::theme;
use crate::types::CatalogItem;

use super::*;

fn home_ctx() -> egui::Context {
    let ctx = egui::Context::default();
    theme::load_fonts(&ctx);
    ctx
}

fn menu_item(id: &str, name: &str) -> CatalogItem {
    CatalogItem {
        id: id.into(),
        media_type: "movie".into(),
        name: name.into(),
        ..Default::default()
    }
}

fn mock_search_app(server: &MockJellyfinServer, items: Vec<CatalogItem>) -> StreamFastApp {
    let cfg = server.default_config();
    let active = cfg.active_profile_id.clone();
    let base_url = cfg.base_url.clone();
    let uuid = cfg.uuid.clone();
    let password = cfg.password.clone();
    let mut app = make_home_app(vec![], vec![]);
    app.manifest = None;
    app.search_submitted = "x".into();
    app.base_url = base_url;
    app.uuid = uuid;
    app.password = password;
    app.active_profile_id = active;
    app.client = Some(Arc::new(AioStreamsClient::new(cfg)));
    for item in &items {
        app.items_by_id.insert(item.id.clone(), item.clone());
    }
    app.search_results = items;
    app
}

fn draw(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
) -> egui::FullOutput {
    run_frame(ctx, size, vec![], |ctx| app.draw_frame(ctx))
}

fn card_rect(app: &mut StreamFastApp, ctx: &egui::Context, size: Vec2) -> Rect {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let out = draw(app, ctx, size);
        let (rects, _) = collect_output(&out);
        if let Some(rect) = rects
            .iter()
            .filter(|r| {
                r.fill == theme::SURFACE
                    && r.rect.width() > 100.0
                    && r.rect.height() > 100.0
            })
            .map(|r| r.rect)
            .next()
        {
            return rect;
        }
        assert!(Instant::now() < deadline, "poster card not painted");
        thread::sleep(Duration::from_millis(10));
    }
}

fn right_click(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    pos: Pos2,
) {
    let _ = run_frame(
        ctx,
        size,
        vec![egui::Event::PointerMoved(pos)],
        |ctx| app.draw_frame(ctx),
    );
    for pressed in [true, false] {
        let _ = run_frame(
            ctx,
            size,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.draw_frame(ctx),
        );
    }
}

fn close_menu(app: &mut StreamFastApp, ctx: &egui::Context, size: Vec2) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let out = run_frame(
            ctx,
            size,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.draw_frame(ctx),
        );
        if !has_text(&out, "Aggiungi ai preferiti") {
            return;
        }
        assert!(Instant::now() < deadline, "menu did not close");
    }
}

fn texts(out: &egui::FullOutput) -> Vec<PaintedText> {
    collect_output(out).1
}

fn has_text(out: &egui::FullOutput, wanted: &str) -> bool {
    texts(out).iter().any(|t| t.text == wanted)
}

fn removal_entries(out: &egui::FullOutput) -> Vec<&'static str> {
    [
        "Rimuovi da Continua a guardare",
        "Rimuovi dai preferiti",
        "Rimuovi voto",
    ]
    .into_iter()
    .filter(|label| has_text(out, label))
    .collect()
}

fn user_data_requests(server: &MockJellyfinServer) -> usize {
    server
        .requests()
        .iter()
        .filter(|r| r.method == "GET" && r.target.contains("/UserItems/") && r.target.contains("/UserData"))
        .count()
}

fn open_menu_wait_marks(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    pos: Pos2,
    key: &(Option<String>, String),
) -> egui::FullOutput {
    right_click(app, ctx, size, pos);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut out;
    loop {
        out = draw(app, ctx, size);
        if app.item_marks.contains_key(key) && has_text(&out, "Aggiungi ai preferiti") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "menu marks did not arrive: {:?}",
            app.item_marks.keys().collect::<Vec<_>>()
        );
        thread::sleep(Duration::from_millis(10));
    }
    for _ in 0..3 {
        out = draw(app, ctx, size);
    }
    out
}

fn reopen_menu_wait_ask(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    pos: Pos2,
    server: &MockJellyfinServer,
) -> egui::FullOutput {
    let before = user_data_requests(server);
    right_click(app, ctx, size, pos);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut out;
    loop {
        out = draw(app, ctx, size);
        if has_text(&out, "Aggiungi ai preferiti") && user_data_requests(server) > before {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "reopened menu did not ask the marks again"
        );
        thread::sleep(Duration::from_millis(10));
    }
    for _ in 0..4 {
        out = draw(app, ctx, size);
    }
    out
}

fn wait_action_done(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    key: &(Option<String>, String),
    before: u64,
) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let _ = draw(app, ctx, size);
        let now = app.item_action_seq.get(key).copied().unwrap_or(0);
        if now > before {
            return;
        }
        assert!(Instant::now() < deadline, "action did not finish");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn test_menu_shows_removal_entries_only_when_marks_apply() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let user = server
        .default_config()
        .active_profile_id
        .expect("active profile");
    let cases = [
        (MOVIE_LOGO_WIDE, false, None, Vec::new()),
        (
            MOVIE_LOGO_TALL,
            true,
            None,
            vec!["Rimuovi dai preferiti"],
        ),
        (MOVIE_LOGO_DARK, false, Some(true), vec!["Rimuovi voto"]),
        (
            MOVIE_LOGO_PADDED,
            true,
            Some(false),
            vec!["Rimuovi dai preferiti", "Rimuovi voto"],
        ),
    ];
    for (id, favorite, likes, want) in cases {
        server.set_item_marks(&user, id, favorite, likes, None);
        let size = Vec2::new(1240.0, 760.0);
        let ctx = home_ctx();
        let mut app = mock_search_app(&server, vec![menu_item(id, "Titolo Menu")]);
        let card = card_rect(&mut app, &ctx, size);
        let key = (app.active_profile_id.clone(), id.to_string());
        let out = open_menu_wait_marks(&mut app, &ctx, size, card.center(), &key);
        assert_eq!(
            removal_entries(&out),
            want,
            "removal entries for favorite={favorite} likes={likes:?}"
        );
        for fixed in [
            "Aggiungi ai preferiti",
            "Mi piace",
            "Non mi piace",
            "Segna come visto",
            "Segna come non visto",
        ] {
            assert!(
                has_text(&out, fixed),
                "fixed entry {fixed:?} missing for {id}"
            );
        }
    }
}

#[test]
fn test_removal_entries_follow_favorite_and_vote_actions_on_reopen() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let size = Vec2::new(1240.0, 760.0);
    let ctx = home_ctx();
    let mut app = mock_search_app(&server, vec![menu_item(MOVIE_LOGO_WIDE, "Titolo Menu")]);
    let card = card_rect(&mut app, &ctx, size);
    let key = (app.active_profile_id.clone(), MOVIE_LOGO_WIDE.to_string());

    let out = open_menu_wait_marks(&mut app, &ctx, size, card.center(), &key);
    assert!(!has_text(&out, "Rimuovi dai preferiti"));
    assert!(!has_text(&out, "Rimuovi voto"));

    click_text(&ctx, size, "Aggiungi ai preferiti", |ctx| app.draw_frame(ctx));
    let before = app.item_action_seq.get(&key).copied().unwrap_or(0);
    wait_action_done(&mut app, &ctx, size, &key, before);
    close_menu(&mut app, &ctx, size);
    let out = reopen_menu_wait_ask(&mut app, &ctx, size, card.center(), &server);
    assert!(
        has_text(&out, "Rimuovi dai preferiti"),
        "favourite removal missing after adding"
    );
    assert!(!has_text(&out, "Rimuovi voto"));

    click_text(&ctx, size, "Rimuovi dai preferiti", |ctx| app.draw_frame(ctx));
    let before = app.item_action_seq.get(&key).copied().unwrap_or(0);
    wait_action_done(&mut app, &ctx, size, &key, before);
    close_menu(&mut app, &ctx, size);
    let out = reopen_menu_wait_ask(&mut app, &ctx, size, card.center(), &server);
    assert!(
        !has_text(&out, "Rimuovi dai preferiti"),
        "favourite removal still shown after removing"
    );
    assert!(!has_text(&out, "Rimuovi voto"));

    click_text(&ctx, size, "Mi piace", |ctx| app.draw_frame(ctx));
    let before = app.item_action_seq.get(&key).copied().unwrap_or(0);
    wait_action_done(&mut app, &ctx, size, &key, before);
    close_menu(&mut app, &ctx, size);
    let out = reopen_menu_wait_ask(&mut app, &ctx, size, card.center(), &server);
    assert!(
        has_text(&out, "Rimuovi voto"),
        "vote removal missing after voting"
    );
    assert!(!has_text(&out, "Rimuovi dai preferiti"));

    click_text(&ctx, size, "Rimuovi voto", |ctx| app.draw_frame(ctx));
    let before = app.item_action_seq.get(&key).copied().unwrap_or(0);
    wait_action_done(&mut app, &ctx, size, &key, before);
    close_menu(&mut app, &ctx, size);
    let out = reopen_menu_wait_ask(&mut app, &ctx, size, card.center(), &server);
    assert!(
        !has_text(&out, "Rimuovi voto"),
        "vote removal still shown after removing the vote"
    );
    assert!(!has_text(&out, "Rimuovi dai preferiti"));
}

#[test]
fn test_marks_answer_while_menu_open_only_adds_entries_below() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let user = server
        .default_config()
        .active_profile_id
        .expect("active profile");
    server.set_item_marks(&user, MOVIE_LOGO_WIDE, true, Some(true), None);
    let size = Vec2::new(1240.0, 760.0);
    let ctx = home_ctx();
    let mut app = mock_search_app(&server, vec![menu_item(MOVIE_LOGO_WIDE, "Titolo Menu")]);
    app.client
        .as_ref()
        .expect("client")
        .fetch_profiles()
        .expect("establish session before holding answers");
    let card = card_rect(&mut app, &ctx, size);
    let key = (app.active_profile_id.clone(), MOVIE_LOGO_WIDE.to_string());
    server.set_hold_answers(true);
    right_click(&mut app, &ctx, size, card.center());
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let out = draw(&mut app, &ctx, size);
        if has_text(&out, "Aggiungi ai preferiti") && user_data_requests(&server) > 0 {
            break;
        }
        assert!(Instant::now() < deadline, "menu did not open while answer is held");
        thread::sleep(Duration::from_millis(10));
    }
    let before = draw(&mut app, &ctx, size);
    assert!(!app.item_marks.contains_key(&key));
    assert!(!has_text(&before, "Rimuovi dai preferiti"));
    assert!(!has_text(&before, "Rimuovi voto"));
    let fixed = [
        "Aggiungi ai preferiti",
        "Mi piace",
        "Non mi piace",
        "Segna come visto",
        "Segna come non visto",
    ];
    let before_texts = texts(&before);
    let before_rects: Vec<(&str, Rect)> = fixed
        .iter()
        .map(|label| {
            let rect = before_texts
                .iter()
                .find(|t| t.text == *label)
                .unwrap_or_else(|| panic!("fixed entry {label:?} missing"))
                .rect;
            (*label, rect)
        })
        .collect();

    server.set_hold_answers(false);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut after;
    loop {
        after = draw(&mut app, &ctx, size);
        if app.item_marks.contains_key(&key)
            && has_text(&after, "Rimuovi dai preferiti")
            && has_text(&after, "Rimuovi voto")
        {
            break;
        }
        assert!(Instant::now() < deadline, "marks answer did not arrive");
        thread::sleep(Duration::from_millis(10));
    }
    for _ in 0..3 {
        after = draw(&mut app, &ctx, size);
    }
    let after_texts = texts(&after);
    for (label, old_rect) in &before_rects {
        let new_rect = after_texts
            .iter()
            .find(|t| t.text == *label)
            .unwrap_or_else(|| panic!("fixed entry {label:?} disappeared"))
            .rect;
        assert!(
            (new_rect.min - old_rect.min).length() <= 0.5
                && (new_rect.max - old_rect.max).length() <= 0.5,
            "entry {label:?} moved from {old_rect:?} to {new_rect:?}"
        );
    }
    let last_fixed = before_rects
        .iter()
        .max_by(|a, b| a.1.top().partial_cmp(&b.1.top()).unwrap())
        .expect("fixed entries")
        .1;
    for label in ["Rimuovi dai preferiti", "Rimuovi voto"] {
        let rect = after_texts
            .iter()
            .find(|t| t.text == label)
            .unwrap_or_else(|| panic!("new entry {label:?} missing"))
            .rect;
        assert!(
            rect.top() > last_fixed.bottom() - 0.5,
            "{label:?} at {rect:?} is not below the fixed entries ({last_fixed:?})"
        );
    }
}

#[test]
fn test_late_marks_answer_asked_before_action_does_not_undo_it() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let size = Vec2::new(1240.0, 760.0);
    let ctx = home_ctx();
    let mut app = mock_search_app(&server, vec![menu_item(MOVIE_LOGO_WIDE, "Titolo Menu")]);
    let card = card_rect(&mut app, &ctx, size);
    let key = (app.active_profile_id.clone(), MOVIE_LOGO_WIDE.to_string());
    let out = open_menu_wait_marks(&mut app, &ctx, size, card.center(), &key);
    assert!(!has_text(&out, "Rimuovi dai preferiti"));
    close_menu(&mut app, &ctx, size);

    let asked_actions = app.item_action_seq.get(&key).copied().unwrap_or(0);
    assert_eq!(asked_actions, 0);
    right_click(&mut app, &ctx, size, card.center());
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let out = draw(&mut app, &ctx, size);
        if has_text(&out, "Aggiungi ai preferiti") && user_data_requests(&server) >= 2 {
            break;
        }
        assert!(Instant::now() < deadline, "menu did not ask marks again");
        thread::sleep(Duration::from_millis(10));
    }

    click_text(&ctx, size, "Aggiungi ai preferiti", |ctx| app.draw_frame(ctx));
    wait_action_done(&mut app, &ctx, size, &key, asked_actions);
    assert!(
        app.item_marks.get(&key).expect("marks").favorite,
        "favourite action did not update the known marks"
    );
    app.tx
        .send(WorkerMsg::ItemMarksLoaded {
            gen: app.generation,
            profile_id: app.active_profile_id.clone(),
            item_id: MOVIE_LOGO_WIDE.to_string(),
            asked_actions,
            res: Ok(ItemMarks {
                favorite: false,
                voted: false,
            }),
        })
        .unwrap();
    let _ = draw(&mut app, &ctx, size);
    assert!(
        app.item_marks.get(&key).expect("marks").favorite,
        "a late answer asked before the action undid it"
    );
    let out = reopen_menu_wait_ask(&mut app, &ctx, size, card.center(), &server);
    assert!(
        has_text(&out, "Rimuovi dai preferiti"),
        "favourite removal missing after the late answer"
    );
}

#[test]
fn test_failed_marks_answer_leaves_menu_working_without_notice() {
    let (mut app, _req_rx) = make_action_app(500);
    app.resume_items.clear();
    app.manifest = None;
    app.search_submitted = "x".into();
    let item = menu_item(MOVIE_LOGO_WIDE, "Titolo Senza Segni");
    app.items_by_id.insert(item.id.clone(), item.clone());
    app.search_results = vec![item];
    let size = Vec2::new(1240.0, 760.0);
    let ctx = home_ctx();
    let card = card_rect(&mut app, &ctx, size);
    right_click(&mut app, &ctx, size, card.center());
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut held = Vec::new();
    let marks_msg = loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let msg = app
            .rx
            .recv_timeout(remaining)
            .expect("marks answer did not arrive");
        if matches!(msg, WorkerMsg::ItemMarksLoaded { .. }) {
            break msg;
        }
        held.push(msg);
    };
    if let WorkerMsg::ItemMarksLoaded { res, .. } = &marks_msg {
        assert!(res.is_err(), "server error must be an error: {res:?}");
    }
    held.push(marks_msg);
    for msg in held {
        app.tx.send(msg).unwrap();
    }
    let mut out = draw(&mut app, &ctx, size);
    for _ in 0..3 {
        out = draw(&mut app, &ctx, size);
    }
    assert!(app.notice.is_none(), "failed marks answer showed a notice");
    assert!(!has_text(&out, "Rimuovi dai preferiti"));
    assert!(!has_text(&out, "Rimuovi voto"));
    assert!(!has_text(&out, "Rimuovi da Continua a guardare"));
    for fixed in [
        "Aggiungi ai preferiti",
        "Mi piace",
        "Non mi piace",
        "Segna come visto",
        "Segna come non visto",
    ] {
        assert!(has_text(&out, fixed), "fixed entry {fixed:?} missing");
    }
}

#[test]
fn test_another_profile_does_not_see_the_first_profiles_marks() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let client = AioStreamsClient::new(server.default_config());
    let profiles = client.fetch_profiles().expect("profiles");
    let user1 = profiles[0].id.clone();
    let user2 = profiles[1].id.clone();
    server.set_item_marks(&user1, MOVIE_LOGO_WIDE, true, Some(true), None);
    let size = Vec2::new(1240.0, 760.0);
    let ctx = home_ctx();
    let mut app = mock_search_app(&server, vec![menu_item(MOVIE_LOGO_WIDE, "Titolo Menu")]);
    app.active_profile_id = Some(user1.clone());
    let card = card_rect(&mut app, &ctx, size);
    let key1 = (Some(user1.clone()), MOVIE_LOGO_WIDE.to_string());
    let out = open_menu_wait_marks(&mut app, &ctx, size, card.center(), &key1);
    assert!(has_text(&out, "Rimuovi dai preferiti"));
    assert!(has_text(&out, "Rimuovi voto"));
    close_menu(&mut app, &ctx, size);

    app.active_profile_id = Some(user2.clone());
    let key2 = (Some(user2.clone()), MOVIE_LOGO_WIDE.to_string());
    let out = open_menu_wait_marks(&mut app, &ctx, size, card.center(), &key2);
    assert!(
        !has_text(&out, "Rimuovi dai preferiti"),
        "another profile saw the first profile's favourite"
    );
    assert!(
        !has_text(&out, "Rimuovi voto"),
        "another profile saw the first profile's vote"
    );
}

#[test]
fn test_poster_continue_removal_comes_from_resume_items_not_progress() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let size = Vec2::new(1240.0, 760.0);

    let ctx = home_ctx();
    let in_resume = menu_item(MOVIE_LOGO_WIDE, "Titolo in Continua");
    let mut app = mock_search_app(&server, vec![in_resume.clone()]);
    app.resume_items = vec![in_resume];
    let card = card_rect(&mut app, &ctx, size);
    let key = (app.active_profile_id.clone(), MOVIE_LOGO_WIDE.to_string());
    let out = open_menu_wait_marks(&mut app, &ctx, size, card.center(), &key);
    assert!(
        has_text(&out, "Rimuovi da Continua a guardare"),
        "poster in resume_items did not offer the Continue removal"
    );

    let ctx = home_ctx();
    let mut with_progress = menu_item(MOVIE_LOGO_TALL, "Titolo Con Avanzamento");
    with_progress.progress_percent = Some(40.0);
    let mut app = mock_search_app(&server, vec![with_progress]);
    let card = card_rect(&mut app, &ctx, size);
    let key = (app.active_profile_id.clone(), MOVIE_LOGO_TALL.to_string());
    let out = open_menu_wait_marks(&mut app, &ctx, size, card.center(), &key);
    assert!(
        !has_text(&out, "Rimuovi da Continua a guardare"),
        "progress_percent alone offered the Continue removal"
    );
}
