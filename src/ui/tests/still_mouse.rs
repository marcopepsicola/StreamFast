//! The mouse stays on the same Home card while server answers refresh what is around it.

use std::collections::HashMap;
use std::path::Path;

use eframe::egui::{self, Pos2, Rect, Vec2};

use crate::mock_jellyfin::MockJellyfinServer;
use crate::types::{CatalogItem, CatalogRef, Manifest, Profile};

use super::saved_start::{account_of, frame, frames_until, new_ctx, reopened_app, temp_dir};
use super::*;

const USER1_ID: &str = "b1000000000000000000000000000001";
const USER2_ID: &str = "b1000000000000000000000000000002";
const MARCO: &str = "Marco";
const GIULIA: &str = "Giulia";
const ROW1: &str = "catalogo-film-01";
const ROW2: &str = "catalogo-film-02";
const ROW1_TITLE: &str = "Riga Uno";
const ROW2_TITLE: &str = "Riga Due";
const ROW3: &str = "catalogo-film-03";
const ROW3_TITLE: &str = "Riga Tre";
const ROW4: &str = "catalogo-film-04";
const ROW4_TITLE: &str = "Riga Quattro";

fn item(id: &str, name: &str) -> CatalogItem {
    CatalogItem {
        id: id.into(),
        media_type: "movie".into(),
        name: name.into(),
        ..Default::default()
    }
}

fn four(prefix: &str, names: [&str; 4]) -> Vec<CatalogItem> {
    let ids = ["1", "2", "3", "4"];
    names
        .iter()
        .zip(ids)
        .map(|(name, n)| item(&format!("{prefix}{n}"), name))
        .collect()
}

fn manifest(rows: &[(&str, &str)]) -> Manifest {
    Manifest {
        id: "mock".into(),
        name: "Mock".into(),
        version: "1".into(),
        description: None,
        logo: None,
        types: vec!["movie".into()],
        catalogs: rows
            .iter()
            .map(|(id, name)| CatalogRef {
                media_type: "movie".into(),
                id: (*id).into(),
                name: (*name).into(),
            })
            .collect(),
        search_catalogs: Vec::new(),
    }
}

fn save_home(
    server: &MockJellyfinServer,
    dir: &Path,
    manifest: &Manifest,
    rows: &[(&str, Vec<CatalogItem>)],
    resume: &[CatalogItem],
) {
    let account = saved_home::account_key(server.base_url(), "mock-user-uuid-1");
    let map: HashMap<String, Vec<CatalogItem>> = rows
        .iter()
        .map(|(id, items)| ((*id).to_string(), items.clone()))
        .collect();
    saved_home::save_catalogs_in(dir, &account, manifest, &map, &[]);
    let owner = title_index::owner_key(server.base_url(), "mock-user-uuid-1", USER1_ID);
    saved_home::save_resume_in(dir, &owner, resume, &[]);
}

/// An app opened on `dir` whose saved Home is in memory and whose server answers nothing.
fn home_app(server: &MockJellyfinServer, dir: &Path) -> (egui::Context, StreamFastApp) {
    server.set_hold_answers(true);
    let ctx = new_ctx();
    let mut app = reopened_app(server, dir);
    app.image_cache = None;
    app.view = View::Browse;
    app.profile_picked = true;
    app.connect(&ctx);
    (ctx, app)
}

/// Every painted text with the rect it really covers (honours the galley alignment).
fn text_rects(out: &egui::FullOutput) -> Vec<(String, Rect)> {
    fn walk(shape: &egui::epaint::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::epaint::Shape::Text(t) => {
                let rect = Rect::from_min_max(
                    t.pos + t.galley.rect.min.to_vec2(),
                    t.pos + t.galley.rect.max.to_vec2(),
                );
                out.push((t.galley.job.text.clone(), rect));
            }
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, out);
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

fn painted(app: &mut StreamFastApp, ctx: &egui::Context) -> Vec<(String, Rect)> {
    let out = frame(app, ctx, Vec::new());
    text_rects(&out)
}

fn rects_of(texts: &[(String, Rect)], labels: &[&str]) -> Vec<(String, Rect)> {
    labels
        .iter()
        .map(|label| {
            let rect = texts
                .iter()
                .find(|(text, _)| text == label)
                .unwrap_or_else(|| {
                    panic!(
                        "testo {label:?} non dipinto in {:?}",
                        texts.iter().map(|(t, r)| (t.as_str(), r.min.y)).collect::<Vec<_>>()
                    )
                })
                .1;
            ((*label).to_string(), rect)
        })
        .collect()
}

fn assert_same_rects(before: &[(String, Rect)], after: &[(String, Rect)], tol: f32) {
    assert_eq!(before.len(), after.len());
    for ((label, a), (_, b)) in before.iter().zip(after) {
        assert!(
            (a.min.x - b.min.x).abs() <= tol
                && (a.min.y - b.min.y).abs() <= tol
                && (a.max.x - b.max.x).abs() <= tol
                && (a.max.y - b.max.y).abs() <= tol,
            "testo {label:?} spostato: {a:?} -> {b:?}"
        );
    }
}

fn move_pointer(app: &mut StreamFastApp, ctx: &egui::Context, pos: Pos2) {
    let _ = frame(app, ctx, vec![egui::Event::PointerMoved(pos)]);
}

fn click_at(app: &mut StreamFastApp, ctx: &egui::Context, pos: Pos2) {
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

fn reversed(items: &[CatalogItem]) -> Vec<CatalogItem> {
    items.iter().rev().cloned().collect()
}

fn rows_two() -> HashMap<&'static str, Vec<CatalogItem>> {
    let mut rows = HashMap::new();
    rows.insert(
        ROW1,
        four("a", ["Alfa Uno", "Alfa Due", "Alfa Tre", "Alfa Quattro"]),
    );
    rows.insert(
        ROW2,
        four("b", ["Beta Uno", "Beta Due", "Beta Tre", "Beta Quattro"]),
    );
    rows
}

fn rows_four() -> (
    Manifest,
    Vec<(&'static str, Vec<CatalogItem>)>,
) {
    let m = manifest(&[
        (ROW1, ROW1_TITLE),
        (ROW2, ROW2_TITLE),
        (ROW3, ROW3_TITLE),
        (ROW4, ROW4_TITLE),
    ]);
    let rows = vec![
        (
            ROW1,
            four("a", ["Alfa Uno", "Alfa Due", "Alfa Tre", "Alfa Quattro"]),
        ),
        (
            ROW2,
            four("b", ["Beta Uno", "Beta Due", "Beta Tre", "Beta Quattro"]),
        ),
        (
            ROW3,
            four("c", ["Gamma Uno", "Gamma Due", "Gamma Tre", "Gamma Quattro"]),
        ),
        (
            ROW4,
            four("d", ["Delta Uno", "Delta Due", "Delta Tre", "Delta Quattro"]),
        ),
    ];
    (m, rows)
}

#[test]
fn card_under_mouse_stays_while_row_waits_and_click_opens_it() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let server = &server;

    // Case A: the saved row answers with another order while the mouse is on one of its cards.
    let dir = temp_dir("still_card_hold");
    let rows = rows_two();
    let m = manifest(&[(ROW1, ROW1_TITLE), (ROW2, ROW2_TITLE)]);
    let row1 = rows[ROW1].clone();
    save_home(
        server,
        &dir,
        &m,
        &[(ROW1, rows[ROW1].clone()), (ROW2, rows[ROW2].clone())],
        &[],
    );
    let (ctx, mut app) = home_app(server, &dir);
    for _ in 0..3 {
        let _ = frame(&mut app, &ctx, Vec::new());
    }
    let before = painted(&mut app, &ctx);
    let card = rects_of(&before, &["Alfa Tre"])[0].1;
    assert!(
        card.min.y >= theme::TOP_BAR_HEIGHT,
        "carta fuori dalla finestra: {card:?}"
    );
    move_pointer(&mut app, &ctx, card.center());
    assert_eq!(
        app.home_hover,
        Some(HomeBlock::Row(ROW1.to_string())),
        "il mouse deve essere sulla riga salvata"
    );
    let names = ["Alfa Uno", "Alfa Due", "Alfa Tre", "Alfa Quattro"];
    let before = rects_of(&painted(&mut app, &ctx), &names);

    let rev = reversed(&row1);
    let rev_ids: Vec<String> = rev.iter().map(|it| it.id.clone()).collect();
    app.tx
        .send(WorkerMsg::CatalogLoaded {
            gen: app.generation,
            catalog_id: ROW1.into(),
            res: Ok(rev),
        })
        .unwrap();
    let _ = frame(&mut app, &ctx, Vec::new());
    assert!(app.held_rows.contains_key(ROW1), "la riga sotto il mouse deve attendere");
    assert_eq!(
        app.catalog_rows[ROW1].iter().map(|i| i.id.clone()).collect::<Vec<_>>(),
        row1.iter().map(|i| i.id.clone()).collect::<Vec<_>>(),
        "la riga in memoria non deve cambiare mentre il mouse è sopra"
    );
    for _ in 0..5 {
        let after = painted(&mut app, &ctx);
        assert_same_rects(&before, &rects_of(&after, &names), 0.5);
        assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW1.to_string())));
    }

    // The saved file already holds the new order while the row waits.
    let account = account_of(&app);
    let saved = frames_until(&mut app, &ctx, Duration::from_secs(10), |a| {
        a.catalogs_saver.is_none()
            && saved_home::load_catalogs_in(&dir, &account).is_some_and(|s| {
                s.rows.get(ROW1).map(|r| r.iter().map(|i| i.id.clone()).collect::<Vec<_>>())
                    == Some(rev_ids.clone())
            })
    });
    assert!(saved, "il file salvato deve avere già il nuovo ordine");
    assert!(app.held_rows.contains_key(ROW1), "la riga aspetta ancora il mouse");

    // A click opens the title painted under the mouse.
    click_at(&mut app, &ctx, card.center());
    assert!(app.show_detail_modal, "il clic deve aprire la scheda");
    assert_eq!(
        app.selected_item_id.as_deref(),
        Some("a3"),
        "il clic apre il titolo dipinto sotto il mouse"
    );
    let _ = std::fs::remove_dir_all(&dir);

    // Case B: the mouse moves to another row: the new order is painted.
    let dir = temp_dir("still_card_move");
    let row1 = rows[ROW1].clone();
    save_home(
        server,
        &dir,
        &m,
        &[(ROW1, rows[ROW1].clone()), (ROW2, rows[ROW2].clone())],
        &[],
    );
    let (ctx, mut app) = home_app(server, &dir);
    for _ in 0..3 {
        let _ = frame(&mut app, &ctx, Vec::new());
    }
    let before = painted(&mut app, &ctx);
    let card = rects_of(&before, &["Alfa Tre"])[0].1;
    let other = rects_of(&before, &["Beta Due"])[0].1;
    move_pointer(&mut app, &ctx, card.center());
    assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW1.to_string())));
    app.tx
        .send(WorkerMsg::CatalogLoaded {
            gen: app.generation,
            catalog_id: ROW1.into(),
            res: Ok(reversed(&row1)),
        })
        .unwrap();
    let _ = frame(&mut app, &ctx, Vec::new());
    assert!(app.held_rows.contains_key(ROW1));
    move_pointer(&mut app, &ctx, other.center());
    let after = painted(&mut app, &ctx);
    assert!(
        app.held_rows.is_empty(),
        "lasciando la riga, la risposta in attesa si applica"
    );
    assert_eq!(
        app.catalog_rows[ROW1][0].id,
        "a4",
        "la riga deve avere il nuovo ordine"
    );
    let first_card = rects_of(&after, &["Alfa Quattro"])[0].1;
    let old_first = rects_of(&before, &["Alfa Uno"])[0].1;
    assert!(
        (first_card.center().y - old_first.center().y).abs() <= 1.0,
        "la nuova prima carta resta nella stessa posizione della vecchia prima"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn resume_item(id: &str, name: &str) -> CatalogItem {
    CatalogItem {
        id: id.into(),
        media_type: "movie".into(),
        name: name.into(),
        progress_percent: Some(40.0),
        resume_position_secs: Some(600.0),
        ..Default::default()
    }
}

#[test]
fn resume_and_row_answers_in_the_same_frame_keep_the_hovered_row_still() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let dir = temp_dir("still_resume_row");
    let (m, rows) = rows_four();
    let row1 = rows[0].1.clone();
    save_home(&server, &dir, &m, &rows, &[]);
    let (ctx, mut app) = home_app(&server, &dir);
    for _ in 0..3 {
        let _ = frame(&mut app, &ctx, Vec::new());
    }
    let before = painted(&mut app, &ctx);
    let card = rects_of(&before, &["Alfa Due"])[0].1;
    move_pointer(&mut app, &ctx, card.center());
    assert_eq!(
        app.home_hover,
        Some(HomeBlock::Row(ROW1.to_string())),
        "il mouse deve essere sulla prima riga"
    );
    // "Alfa Uno" is also the banner title, so follow the cards that only the row paints.
    let names = ["Alfa Due", "Alfa Tre", "Alfa Quattro"];
    let before = rects_of(&painted(&mut app, &ctx), &names);

    let gen = app.generation;
    app.tx
        .send(WorkerMsg::ResumeLoaded {
            gen,
            profile_id: Some(USER1_ID.into()),
            res: Ok(vec![resume_item("r1", "Visto Di Recente")]),
        })
        .unwrap();
    app.tx
        .send(WorkerMsg::CatalogLoaded {
            gen,
            catalog_id: ROW1.into(),
            res: Ok(reversed(&row1)),
        })
        .unwrap();
    let _ = frame(&mut app, &ctx, Vec::new());
    assert_eq!(app.resume_items.len(), 1, "la lista arriva subito");
    assert!(!app.resume_from_disk);
    assert!(
        app.held_rows.contains_key(ROW1),
        "la riga sotto il mouse deve attendere"
    );
    let after = painted(&mut app, &ctx);
    assert_eq!(
        app.home_hover,
        Some(HomeBlock::Row(ROW1.to_string())),
        "dopo la correzione lo scorrimento il mouse è ancora sulla stessa riga"
    );
    assert_same_rects(&before, &rects_of(&after, &names), 1.0);
    assert!(
        after.iter().any(|(t, _)| t == "Continua a guardare"),
        "la nuova lista è dipinta sopra"
    );
    for _ in 0..5 {
        let texts = painted(&mut app, &ctx);
        assert_same_rects(&before, &rects_of(&texts, &names), 1.0);
        assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW1.to_string())));
        assert!(app.held_rows.contains_key(ROW1), "la riga aspetta ancora");
        assert!(texts.iter().any(|(t, _)| t == "Continua a guardare"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn row_without_the_mouse_changes_in_the_frame_of_its_answer() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let dir = temp_dir("still_other_row");
    let rows = rows_two();
    let m = manifest(&[(ROW1, ROW1_TITLE), (ROW2, ROW2_TITLE)]);
    let row2 = rows[ROW2].clone();
    save_home(
        &server,
        &dir,
        &m,
        &[(ROW1, rows[ROW1].clone()), (ROW2, rows[ROW2].clone())],
        &[],
    );
    let (ctx, mut app) = home_app(&server, &dir);
    for _ in 0..3 {
        let _ = frame(&mut app, &ctx, Vec::new());
    }
    let before = painted(&mut app, &ctx);
    let card = rects_of(&before, &["Alfa Due"])[0].1;
    move_pointer(&mut app, &ctx, card.center());
    assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW1.to_string())));
    let before = painted(&mut app, &ctx);
    let row1_names = ["Alfa Due", "Alfa Tre", "Alfa Quattro"];
    let row1_before = rects_of(&before, &row1_names);
    let beta_first = rects_of(&before, &["Beta Uno"])[0].1;

    app.tx
        .send(WorkerMsg::CatalogLoaded {
            gen: app.generation,
            catalog_id: ROW2.into(),
            res: Ok(reversed(&row2)),
        })
        .unwrap();
    let out = frame(&mut app, &ctx, Vec::new());
    let row2_ids: Vec<String> = app.catalog_rows[ROW2].iter().map(|i| i.id.clone()).collect();
    assert_eq!(row2_ids, vec!["b4", "b3", "b2", "b1"], "la riga lontana dal mouse cambia subito");
    assert!(app.held_rows.is_empty(), "niente deve restare in attesa");
    let texts = text_rects(&out);
    let beta_new = rects_of(&texts, &["Beta Quattro"])[0].1;
    assert!(
        (beta_new.center().x - beta_first.center().x).abs() <= 0.5
            && (beta_new.center().y - beta_first.center().y).abs() <= 0.5,
        "il nuovo primo titolo è dipinto al posto del vecchio nello stesso frame: {beta_new:?} vs {beta_first:?}"
    );
    assert_same_rects(&row1_before, &rects_of(&texts, &row1_names), 0.5);
    assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW1.to_string())));
    let _ = std::fs::remove_dir_all(&dir);
}

fn rects_all(texts: &[(String, Rect)], label: &str) -> Vec<Rect> {
    texts
        .iter()
        .filter(|(text, _)| text == label)
        .map(|(_, rect)| *rect)
        .collect()
}

fn topmost(rects: &[Rect]) -> Rect {
    *rects
        .iter()
        .min_by(|a, b| a.min.y.partial_cmp(&b.min.y).unwrap_or(std::cmp::Ordering::Equal))
        .expect("almeno un rect")
}

#[test]
fn banner_title_waits_until_the_mouse_leaves_the_banner() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let dir = temp_dir("still_banner");
    let (m, rows) = rows_four();
    let row1 = rows[0].1.clone();
    save_home(&server, &dir, &m, &rows, &[]);
    let (ctx, mut app) = home_app(&server, &dir);
    for _ in 0..3 {
        let _ = frame(&mut app, &ctx, Vec::new());
    }
    let before = painted(&mut app, &ctx);
    let hero_before = rects_all(&before, "Alfa Uno");
    assert_eq!(hero_before.len(), 2, "titolo nel banner e nella prima carta");
    let banner_title = topmost(&hero_before);
    move_pointer(&mut app, &ctx, banner_title.center());
    assert_eq!(app.home_hover, Some(HomeBlock::Banner));

    app.tx
        .send(WorkerMsg::CatalogLoaded {
            gen: app.generation,
            catalog_id: ROW1.into(),
            res: Ok(reversed(&row1)),
        })
        .unwrap();
    for round in 0..4 {
        let out = frame(&mut app, &ctx, Vec::new());
        let texts = text_rects(&out);
        assert!(app.held_rows.contains_key(ROW1), "round {round}: la riga attende");
        assert_eq!(app.catalog_rows[ROW1][0].id, "a1");
        let hero = rects_all(&texts, "Alfa Uno");
        assert_eq!(hero.len(), 2, "round {round}: il vecchio titolo resta");
        assert!(
            (topmost(&hero).min.y - banner_title.min.y).abs() <= 0.5,
            "round {round}: il banner non si muove"
        );
        assert_eq!(
            rects_all(&texts, "Alfa Quattro").len(),
            1,
            "round {round}: il nuovo titolo non è nel banner"
        );
        assert_eq!(app.home_hover, Some(HomeBlock::Banner));
    }

    let before_move = painted(&mut app, &ctx);
    let beta = rects_of(&before_move, &["Beta Due"])[0].1;
    move_pointer(&mut app, &ctx, beta.center());
    let texts = painted(&mut app, &ctx);
    assert!(app.held_rows.is_empty(), "lasciando il banner la riga si applica");
    assert_eq!(app.hero_item().map(|it| it.id.clone()), Some("a4".to_string()));
    assert_eq!(rects_all(&texts, "Alfa Uno").len(), 1);
    let quattros = rects_all(&texts, "Alfa Quattro");
    assert_eq!(quattros.len(), 2, "nuovo titolo nel banner e nella carta");
    assert!(
        (topmost(&quattros).min.y - banner_title.min.y).abs() <= 1.0,
        "il nuovo titolo è dipinto nel banner"
    );
    assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW2.to_string())));
    let _ = std::fs::remove_dir_all(&dir);
}

fn wheel(app: &mut StreamFastApp, ctx: &egui::Context, dy: f32) {
    let _ = frame(
        app,
        ctx,
        vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, dy),
            modifiers: egui::Modifiers::NONE,
        }],
    );
}

#[test]
fn first_resume_list_above_the_row_keeps_the_row_and_is_there_scrolling_up() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let dir = temp_dir("still_first_resume");
    let (m, rows) = rows_four();
    save_home(&server, &dir, &m, &rows, &[]);
    let (ctx, mut app) = home_app(&server, &dir);
    for _ in 0..3 {
        let _ = frame(&mut app, &ctx, Vec::new());
    }
    let before = painted(&mut app, &ctx);
    let banner_y = topmost(&rects_all(&before, "Alfa Uno")).min.y;
    let card = rects_of(&before, &["Alfa Due"])[0].1;
    move_pointer(&mut app, &ctx, card.center());
    assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW1.to_string())));
    let names = ["Alfa Due", "Alfa Tre", "Alfa Quattro"];
    let before = rects_of(&painted(&mut app, &ctx), &names);

    app.tx
        .send(WorkerMsg::ResumeLoaded {
            gen: app.generation,
            profile_id: Some(USER1_ID.into()),
            res: Ok(vec![resume_item("r1", "Visto Di Recente")]),
        })
        .unwrap();
    let out = frame(&mut app, &ctx, Vec::new());
    assert_eq!(app.resume_items.len(), 1);
    assert!(!app.resume_from_disk);
    let texts = text_rects(&out);
    assert!(
        texts.iter().any(|(t, _)| t == "Continua a guardare"),
        "la lista arriva e si vede sopra"
    );
    assert_same_rects(&before, &rects_of(&texts, &names), 1.0);
    assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW1.to_string())));
    assert!(app.home_scroll > 100.0, "lo scorrimento compensa la riga: {}", app.home_scroll);
    for _ in 0..3 {
        let texts = painted(&mut app, &ctx);
        assert_same_rects(&before, &rects_of(&texts, &names), 1.0);
        assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW1.to_string())));
    }

    // Scrolling back up shows the list at the top.
    for _ in 0..20 {
        wheel(&mut app, &ctx, 200.0);
        if app.home_scroll <= 0.5 {
            break;
        }
    }
    for _ in 0..4 {
        let _ = frame(&mut app, &ctx, Vec::new());
    }
    assert!(app.home_scroll <= 0.5, "scroll in cima: {}", app.home_scroll);
    let top = painted(&mut app, &ctx);
    let a_uno = rects_all(&top, "Alfa Uno");
    assert_eq!(a_uno.len(), 2);
    assert!(
        (topmost(&a_uno).min.y - banner_y).abs() <= 1.0,
        "il banner è di nuovo in cima: {:?}",
        topmost(&a_uno)
    );
    assert!(top.iter().any(|(t, _)| t == "Continua a guardare"));
    assert!(top.iter().any(|(t, _)| t == "Visto Di Recente"));
    assert_eq!(rects_of(&top, &names).len(), 3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saved_resume_becoming_empty_waits_at_top_and_goes_at_once_with_scroll() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let (m, rows) = rows_four();

    // At the top of the page the list stays until the mouse leaves its row.
    let dir = temp_dir("still_resume_empty_top");
    save_home(
        &server,
        &dir,
        &m,
        &rows,
        &[resume_item("r1", "Visto Di Recente")],
    );
    let (ctx, mut app) = home_app(&server, &dir);
    for _ in 0..3 {
        let _ = frame(&mut app, &ctx, Vec::new());
    }
    let before = painted(&mut app, &ctx);
    assert!(before.iter().any(|(t, _)| t == "Continua a guardare"));
    let card = rects_of(&before, &["Alfa Due"])[0].1;
    move_pointer(&mut app, &ctx, card.center());
    assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW1.to_string())));
    let names = ["Alfa Due", "Alfa Tre", "Alfa Quattro"];
    let before = rects_of(&painted(&mut app, &ctx), &names);

    app.tx
        .send(WorkerMsg::ResumeLoaded {
            gen: app.generation,
            profile_id: Some(USER1_ID.into()),
            res: Ok(Vec::new()),
        })
        .unwrap();
    for _ in 0..3 {
        let texts = painted(&mut app, &ctx);
        assert!(
            app.held_resume.as_ref().is_some_and(|v| v.is_empty()),
            "la lista vuota aspetta che il mouse lasci la riga"
        );
        assert_eq!(app.resume_items.len(), 1, "la lista salvata resta dipinta");
        assert!(texts.iter().any(|(t, _)| t == "Continua a guardare"));
        assert_same_rects(&before, &rects_of(&texts, &names), 0.5);
        assert_eq!(app.home_scroll, 0.0);
        assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW1.to_string())));
    }

    let texts = painted(&mut app, &ctx);
    let banner_title = topmost(&rects_all(&texts, "Alfa Uno"));
    move_pointer(&mut app, &ctx, banner_title.center());
    let texts = painted(&mut app, &ctx);
    assert_eq!(app.home_hover, Some(HomeBlock::Banner));
    assert!(app.held_resume.is_none());
    assert!(app.resume_items.is_empty(), "lasciando la riga la lista sparisce");
    assert!(!app.resume_from_disk);
    assert!(!texts.iter().any(|(t, _)| t == "Continua a guardare"));
    let _ = std::fs::remove_dir_all(&dir);

    // With enough scroll it goes at once and the row under the mouse does not move.
    let dir = temp_dir("still_resume_empty_scroll");
    save_home(
        &server,
        &dir,
        &m,
        &rows,
        &[resume_item("r1", "Visto Di Recente")],
    );
    let (ctx, mut app) = home_app(&server, &dir);
    for _ in 0..3 {
        let _ = frame(&mut app, &ctx, Vec::new());
    }
    let before = painted(&mut app, &ctx);
    let card = rects_of(&before, &["Alfa Due"])[0].1;
    move_pointer(&mut app, &ctx, card.center());
    assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW1.to_string())));
    for _ in 0..10 {
        if app.home_scroll >= 320.0 {
            break;
        }
        wheel(&mut app, &ctx, -160.0);
        for _ in 0..4 {
            let _ = frame(&mut app, &ctx, Vec::new());
        }
    }
    assert!(
        app.home_scroll >= 320.0,
        "scroll insufficiente: {}",
        app.home_scroll
    );
    let mut settled = app.home_scroll;
    for _ in 0..10 {
        let _ = frame(&mut app, &ctx, Vec::new());
        if (app.home_scroll - settled).abs() <= 0.01 {
            break;
        }
        settled = app.home_scroll;
    }
    // Put the mouse on a painted card of whatever row is on screen now.
    let texts = painted(&mut app, &ctx);
    let pick = ["Gamma Due", "Beta Due", "Alfa Due", "Delta Due"]
        .iter()
        .find_map(|label| texts.iter().find(|(t, _)| t == label).map(|(_, r)| (*label, *r)))
        .expect("una carta visibile");
    move_pointer(&mut app, &ctx, pick.1.center());
    let hover = app.home_hover.clone().expect("il mouse deve essere su una riga");
    let HomeBlock::Row(row_id) = &hover else {
        panic!("il mouse deve essere su una riga, non {hover:?}");
    };
    let row_id = row_id.clone();
    let row_names: Vec<String> = app.catalog_rows[&row_id]
        .iter()
        .map(|it| it.name.clone())
        .collect();
    let texts = painted(&mut app, &ctx);
    let labels: Vec<&str> = row_names
        .iter()
        .map(String::as_str)
        .filter(|name| !(row_id == ROW1 && *name == "Alfa Uno"))
        .filter(|name| texts.iter().any(|(t, _)| t == name))
        .collect();
    assert!(!labels.is_empty(), "carte della riga visibili");
    let before = rects_of(&texts, &labels);

    app.tx
        .send(WorkerMsg::ResumeLoaded {
            gen: app.generation,
            profile_id: Some(USER1_ID.into()),
            res: Ok(Vec::new()),
        })
        .unwrap();
    let out = frame(&mut app, &ctx, Vec::new());
    assert!(app.resume_items.is_empty(), "con scroll sufficiente si applica subito");
    assert!(app.held_resume.is_none());
    assert!(!app.resume_from_disk);
    let texts = text_rects(&out);
    assert!(!texts.iter().any(|(t, _)| t == "Continua a guardare"));
    assert_same_rects(&before, &rects_of(&texts, &labels), 1.0);
    assert_eq!(app.home_hover, Some(hover));
    let _ = std::fs::remove_dir_all(&dir);
}

const ROW_EXTRA: &str = "catalogo-film-05";
const ROW_EXTRA_TITLE: &str = "Riga Extra";

#[test]
fn manifest_changes_above_the_mouse_keep_the_row_and_a_removed_row_waits() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let (m, rows) = rows_four();

    // A catalog added above the hovered row: the row stays at the same height.
    let dir = temp_dir("still_manifest_above");
    save_home(&server, &dir, &m, &rows, &[]);
    let (ctx, mut app) = home_app(&server, &dir);
    for _ in 0..3 {
        let _ = frame(&mut app, &ctx, Vec::new());
    }
    let before = painted(&mut app, &ctx);
    let card = rects_of(&before, &["Beta Due"])[0].1;
    move_pointer(&mut app, &ctx, card.center());
    assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW2.to_string())));
    let names = ["Beta Uno", "Beta Due", "Beta Tre", "Beta Quattro"];
    let before = rects_of(&painted(&mut app, &ctx), &names);

    let added = manifest(&[
        (ROW1, ROW1_TITLE),
        (ROW_EXTRA, ROW_EXTRA_TITLE),
        (ROW2, ROW2_TITLE),
        (ROW3, ROW3_TITLE),
        (ROW4, ROW4_TITLE),
    ]);
    app.tx
        .send(WorkerMsg::ManifestLoaded {
            gen: app.generation,
            res: Ok(added.clone()),
        })
        .unwrap();
    let out = frame(&mut app, &ctx, Vec::new());
    assert!(app.held_manifest.is_none(), "il catalogo in più entra subito");
    let ids: Vec<String> = app
        .manifest
        .as_ref()
        .unwrap()
        .catalogs
        .iter()
        .map(|c| c.id.clone())
        .collect();
    assert_eq!(ids[1], ROW_EXTRA);
    let texts = text_rects(&out);
    assert!(texts.iter().any(|(t, _)| t == ROW_EXTRA_TITLE));
    assert_same_rects(&before, &rects_of(&texts, &names), 1.0);
    assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW2.to_string())));
    assert!(app.home_scroll > 300.0, "lo scorrimento compensa la riga in più: {}", app.home_scroll);
    for _ in 0..3 {
        let texts = painted(&mut app, &ctx);
        assert_same_rects(&before, &rects_of(&texts, &names), 1.0);
        assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW2.to_string())));
    }
    let _ = std::fs::remove_dir_all(&dir);

    // A manifest without the hovered row: it stays until the mouse leaves.
    let dir = temp_dir("still_manifest_drop");
    save_home(&server, &dir, &m, &rows, &[]);
    let (ctx, mut app) = home_app(&server, &dir);
    for _ in 0..3 {
        let _ = frame(&mut app, &ctx, Vec::new());
    }
    let before = painted(&mut app, &ctx);
    let card = rects_of(&before, &["Beta Due"])[0].1;
    move_pointer(&mut app, &ctx, card.center());
    assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW2.to_string())));
    let before = painted(&mut app, &ctx);
    let header_before = rects_of(&before, &[ROW2_TITLE])[0].1;
    let card_before = rects_of(&before, &["Beta Due"])[0].1;

    let dropped = manifest(&[
        (ROW1, ROW1_TITLE),
        (ROW3, ROW3_TITLE),
        (ROW4, ROW4_TITLE),
    ]);
    app.tx
        .send(WorkerMsg::ManifestLoaded {
            gen: app.generation,
            res: Ok(dropped.clone()),
        })
        .unwrap();
    for round in 0..4 {
        let out = frame(&mut app, &ctx, Vec::new());
        let texts = text_rects(&out);
        assert!(app.held_manifest.is_some(), "round {round}: il manifest aspetta");
        assert_eq!(
            app.manifest.as_ref().unwrap().catalogs.len(),
            4,
            "round {round}: il manifest in memoria non cambia"
        );
        assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW2.to_string())));
        let header = rects_of(&texts, &[ROW2_TITLE])[0].1;
        assert!((header.min.y - header_before.min.y).abs() <= 0.5);
        let card = rects_of(&texts, &["Beta Due"])[0].1;
        assert!((card.min.y - card_before.min.y).abs() <= 0.5);
    }

    let texts = painted(&mut app, &ctx);
    let banner_title = topmost(&rects_all(&texts, "Alfa Uno"));
    move_pointer(&mut app, &ctx, banner_title.center());
    let texts = painted(&mut app, &ctx);
    assert!(app.held_manifest.is_none(), "lasciando la riga il manifest si applica");
    let ids: Vec<String> = app
        .manifest
        .as_ref()
        .unwrap()
        .catalogs
        .iter()
        .map(|c| c.id.clone())
        .collect();
    assert_eq!(ids, vec![ROW1.to_string(), ROW3.to_string(), ROW4.to_string()]);
    assert!(!app.catalog_rows.contains_key(ROW2), "la riga tolta esce");
    assert!(!texts.iter().any(|(t, _)| t == ROW2_TITLE));
    assert!(!texts.iter().any(|(t, _)| t == "Beta Due"));
    assert_eq!(app.home_hover, Some(HomeBlock::Banner));
    let _ = std::fs::remove_dir_all(&dir);
}

fn profile(id: &str, name: &str, password: Option<&str>) -> Profile {
    Profile {
        id: id.into(),
        name: name.into(),
        uuid: "mock-user-uuid-1".into(),
        password: password.map(str::to_string),
        avatar_url: None,
        avatar_rgba: None,
    }
}

fn profile_tile_rect(texts: &[(String, Rect)], name: &str) -> Rect {
    texts
        .iter()
        .find(|(t, r)| t == name && r.min.y >= theme::TOP_BAR_HEIGHT)
        .unwrap_or_else(|| panic!("profilo {name:?} non dipinto"))
        .1
}

fn fresh_profiles() -> Vec<Profile> {
    vec![
        profile("p-anna", "Anna", Some("anna-pass")),
        profile(USER1_ID, MARCO, Some("fresh-list-pass")),
        profile(USER2_ID, GIULIA, Some("giulia-pass")),
    ]
}

#[test]
fn new_profile_first_in_the_list_waits_under_the_mouse_and_click_takes_fresh_password() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let (m, rows) = rows_four();

    // Case A: the mouse is on a tile and the fresh list puts a new profile first.
    let dir = temp_dir("still_profiles_tile");
    cache::save_profiles_in(
        &dir,
        &[
            profile(USER1_ID, MARCO, None),
            profile(USER2_ID, GIULIA, None),
        ],
    );
    save_home(&server, &dir, &m, &rows, &[]);
    server.set_hold_answers(true);
    let ctx = new_ctx();
    let mut app = reopened_app(&server, &dir);
    app.image_cache = None;
    app.connect(&ctx);
    for _ in 0..3 {
        let _ = frame(&mut app, &ctx, Vec::new());
    }
    let before = painted(&mut app, &ctx);
    let marco = profile_tile_rect(&before, MARCO);
    let giulia = profile_tile_rect(&before, GIULIA);
    move_pointer(&mut app, &ctx, marco.center());
    assert!(app.profile_tile_hover, "il mouse deve essere su una tessera");
    let before = painted(&mut app, &ctx);
    assert_eq!(profile_tile_rect(&before, MARCO), marco);
    assert_eq!(profile_tile_rect(&before, GIULIA), giulia);

    app.tx
        .send(WorkerMsg::ProfilesLoaded {
            gen: app.generation,
            res: Ok(fresh_profiles()),
        })
        .unwrap();
    for _ in 0..3 {
        let texts = painted(&mut app, &ctx);
        assert!(app.held_profiles.is_some(), "la lista nuova aspetta il mouse");
        let names: Vec<String> = app.profiles.iter().map(|p| p.name.clone()).collect();
        assert_eq!(names, vec![MARCO.to_string(), GIULIA.to_string()]);
        assert!(!texts.iter().any(|(t, _)| t == "Anna"));
        assert_eq!(profile_tile_rect(&texts, MARCO), marco);
        assert_eq!(profile_tile_rect(&texts, GIULIA), giulia);
    }

    // Click where Marco was painted: it must open Marco with the fresh password, not Anna.
    click_at(&mut app, &ctx, marco.center());
    assert_eq!(app.view, View::Browse, "la tessera sotto il mouse apre la Home");
    assert_eq!(app.active_profile_id.as_deref(), Some(USER1_ID), "sceglie Marco");
    assert_eq!(app.password, "fresh-list-pass", "usa la password della lista fresca");
    assert_eq!(app.uuid, "mock-user-uuid-1");
    assert!(app.profile_picked);
    assert!(app.pending_profile_choice.is_none());
    assert!(app.held_profiles.is_none());
    let names: Vec<String> = app.profiles.iter().map(|p| p.name.clone()).collect();
    assert_eq!(
        names,
        vec!["Anna".to_string(), MARCO.to_string(), GIULIA.to_string()],
        "la lista fresca è in memoria"
    );
    let home = painted(&mut app, &ctx);
    assert!(home.iter().any(|(t, _)| t == ROW1_TITLE), "la Home si apre dal disco");
    drop(app);
    let _ = std::fs::remove_dir_all(&dir);

    // Case B: the mouse is away from the tiles: the new list is applied at once.
    let dir = temp_dir("still_profiles_away");
    cache::save_profiles_in(
        &dir,
        &[
            profile(USER1_ID, MARCO, None),
            profile(USER2_ID, GIULIA, None),
        ],
    );
    let ctx = new_ctx();
    let mut app = reopened_app(&server, &dir);
    app.image_cache = None;
    app.connect(&ctx);
    for _ in 0..3 {
        let _ = frame(&mut app, &ctx, Vec::new());
    }
    let before = painted(&mut app, &ctx);
    let marco = profile_tile_rect(&before, MARCO);
    move_pointer(&mut app, &ctx, Pos2::new(10.0, 700.0));
    assert!(!app.profile_tile_hover, "il mouse è lontano dalle tessere");
    app.tx
        .send(WorkerMsg::ProfilesLoaded {
            gen: app.generation,
            res: Ok(fresh_profiles()),
        })
        .unwrap();
    let out = frame(&mut app, &ctx, Vec::new());
    assert!(app.held_profiles.is_none(), "lontano dal mouse la lista entra subito");
    let names: Vec<String> = app.profiles.iter().map(|p| p.name.clone()).collect();
    assert_eq!(
        names,
        vec!["Anna".to_string(), MARCO.to_string(), GIULIA.to_string()]
    );
    let texts = text_rects(&out);
    let mut tiles: Vec<(String, Rect)> = ["Anna", MARCO, GIULIA]
        .iter()
        .map(|name| ((*name).to_string(), profile_tile_rect(&texts, name)))
        .collect();
    tiles.sort_by(|a, b| {
        a.1.min.x
            .partial_cmp(&b.1.min.x)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let order: Vec<&str> = tiles.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(order, vec!["Anna", MARCO, GIULIA], "la lista nuova è dipinta in ordine");
    assert!(
        (tiles[0].1.center().y - marco.center().y).abs() <= 1.0,
        "Anna è dipinta nella fila delle tessere"
    );
    let _ = std::fs::remove_dir_all(&dir);
    server.set_hold_answers(false);
}

#[test]
fn without_a_pointer_every_answer_is_applied_on_arrival() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let dir = temp_dir("still_no_pointer");
    let (m, rows) = rows_four();
    let row1 = rows[0].1.clone();
    save_home(&server, &dir, &m, &rows, &[]);
    let (ctx, mut app) = home_app(&server, &dir);
    for _ in 0..2 {
        let _ = frame(&mut app, &ctx, Vec::new());
    }
    assert!(app.home_hover.is_none());
    assert!(app.home_hover_pos.is_none(), "nessun evento del mouse");

    let gen = app.generation;
    app.tx
        .send(WorkerMsg::ResumeLoaded {
            gen,
            profile_id: Some(USER1_ID.into()),
            res: Ok(vec![resume_item("r1", "Visto Di Recente")]),
        })
        .unwrap();
    app.tx
        .send(WorkerMsg::CatalogLoaded {
            gen,
            catalog_id: ROW1.into(),
            res: Ok(reversed(&row1)),
        })
        .unwrap();
    let added = manifest(&[
        (ROW_EXTRA, ROW_EXTRA_TITLE),
        (ROW1, ROW1_TITLE),
        (ROW2, ROW2_TITLE),
        (ROW3, ROW3_TITLE),
        (ROW4, ROW4_TITLE),
    ]);
    app.tx
        .send(WorkerMsg::ManifestLoaded { gen, res: Ok(added) })
        .unwrap();
    let out = frame(&mut app, &ctx, Vec::new());
    assert_eq!(app.resume_items.len(), 1, "la lista arriva subito");
    assert!(!app.resume_from_disk);
    assert!(app.held_resume.is_none());
    assert_eq!(app.catalog_rows[ROW1][0].id, "a4", "la riga cambia subito");
    assert!(app.held_rows.is_empty());
    assert_eq!(
        app.manifest.as_ref().unwrap().catalogs[0].id,
        ROW_EXTRA,
        "il manifest arriva subito"
    );
    assert!(app.held_manifest.is_none());
    let texts = text_rects(&out);
    for wanted in ["Continua a guardare", "Visto Di Recente", ROW_EXTRA_TITLE, "Alfa Quattro"] {
        assert!(
            texts.iter().any(|(t, _)| t == wanted),
            "{wanted:?} non dipinto nello stesso frame: {:?}",
            texts.iter().map(|(t, r)| (t.clone(), r.min.y)).collect::<Vec<_>>()
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_window_above_the_home_holds_nothing() {
    let server = MockJellyfinServer::start().expect("start mock jellyfin");
    let dir = temp_dir("still_settings_open");
    let (m, rows) = rows_four();
    let row1 = rows[0].1.clone();
    save_home(&server, &dir, &m, &rows, &[]);
    let (ctx, mut app) = home_app(&server, &dir);
    for _ in 0..3 {
        let _ = frame(&mut app, &ctx, Vec::new());
    }
    let before = painted(&mut app, &ctx);
    let card = rects_of(&before, &["Alfa Due"])[0].1;
    move_pointer(&mut app, &ctx, card.center());
    assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW1.to_string())));

    app.show_settings_modal = true;
    // The layer list of a frame holds the windows painted before it.
    let _ = frame(&mut app, &ctx, Vec::new());
    let _ = frame(&mut app, &ctx, Vec::new());
    assert!(
        app.home_hover.is_none(),
        "con le impostazioni sopra la pagina il mouse non è sulla Home: {:?}",
        app.home_hover
    );

    let gen = app.generation;
    app.tx
        .send(WorkerMsg::CatalogLoaded {
            gen,
            catalog_id: ROW1.into(),
            res: Ok(reversed(&row1)),
        })
        .unwrap();
    app.tx
        .send(WorkerMsg::ResumeLoaded {
            gen,
            profile_id: Some(USER1_ID.into()),
            res: Ok(vec![resume_item("r1", "Visto Di Recente")]),
        })
        .unwrap();
    let _ = frame(&mut app, &ctx, Vec::new());
    assert!(app.held_rows.is_empty(), "nessuna riga in attesa con la finestra sopra");
    assert!(app.held_resume.is_none(), "nessuna lista in attesa con la finestra sopra");
    assert!(!app.held_any(), "niente di tenuto in sospeso");
    assert_eq!(app.catalog_rows[ROW1][0].id, "a4", "la riga si applica subito");
    assert_eq!(app.resume_items.len(), 1, "la lista si applica subito");
    assert!(!app.resume_from_disk);
    assert!(app.show_settings_modal);

    app.show_settings_modal = false;
    let texts = painted(&mut app, &ctx);
    assert!(texts.iter().any(|(t, _)| t == "Continua a guardare"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cold_load_with_the_mouse_on_an_empty_row_keeps_the_banner_in_view() {
    let server = MockJellyfinServer::start().expect("mock jellyfin");
    let dir = temp_dir("still_cold");
    let (ctx, mut app) = home_app(&server, &dir);
    // More rows than the window holds: otherwise the page could not scroll at all.
    let rows = [
        (ROW1, ROW1_TITLE),
        (ROW2, ROW2_TITLE),
        (ROW3, ROW3_TITLE),
        (ROW4, ROW4_TITLE),
        ("c5", "Riga Cinque"),
        ("c6", "Riga Sei"),
        ("c7", "Riga Sette"),
        ("c8", "Riga Otto"),
    ];
    app.tx
        .send(WorkerMsg::ManifestLoaded {
            gen: app.generation,
            res: Ok(manifest(&rows)),
        })
        .unwrap();
    let texts = painted(&mut app, &ctx);
    let row = rects_of(&texts, &[ROW2_TITLE])[0].1;
    move_pointer(&mut app, &ctx, row.center());
    let _ = painted(&mut app, &ctx);
    assert_eq!(app.home_hover, Some(HomeBlock::Row(ROW2.into())));
    app.tx
        .send(WorkerMsg::CatalogLoaded {
            gen: app.generation,
            catalog_id: ROW1.into(),
            res: Ok(four("a", ["Primo", "Secondo", "Terzo", "Quarto"])),
        })
        .unwrap();
    let _ = painted(&mut app, &ctx);
    let _ = painted(&mut app, &ctx);
    assert!(app.hero_item().is_some());
    assert_eq!(app.home_scroll, 0.0, "la pagina deve restare in cima");
    server.set_hold_answers(false);
    let _ = std::fs::remove_dir_all(&dir);
}
