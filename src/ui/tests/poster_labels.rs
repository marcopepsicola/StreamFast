use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, TextureOptions, Vec2};

use crate::posters::{ImageKey, ImageKind};
use crate::theme;
use crate::tmdb_titles::date_from_days;
use crate::types::{CatalogItem, CatalogRef, Manifest};

use super::*;

const SIZE: Vec2 = Vec2::new(1240.0, 900.0);

fn wheel(dy: f32) -> egui::Event {
    egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, dy),
        modifiers: egui::Modifiers::NONE,
    }
}

fn today_days() -> i64 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    (secs / 86_400) as i64
}

/// Ten days before today, or eleven when that falls on 1 January.
fn recent_date() -> String {
    let mut days = today_days() - 10;
    if date_from_days(days).ends_with("-01-01") {
        days -= 1;
    }
    date_from_days(days)
}

fn old_date() -> String {
    date_from_days(today_days() - 400)
}

fn movie_item(
    id: &str,
    name: &str,
    media_type: &str,
    release: &str,
    poster: Option<&str>,
) -> CatalogItem {
    CatalogItem {
        id: id.into(),
        media_type: media_type.into(),
        name: name.into(),
        poster: poster.map(str::to_string),
        release_date: Some(release.into()),
        genres: vec!["Dramma".into()],
        ..Default::default()
    }
}

fn base_app() -> StreamFastApp {
    let log = MockLog::default();
    let status = Arc::new(Mutex::new(PlayerStatus::default()));
    let nf = Arc::new(Mutex::new(None));
    let mut app = make_test_app(Box::new(MockPlayer::new(log, status, nf)));
    app.view = View::Browse;
    app.nav = NavFilter::Home;
    app.profile_picked = true;
    app.active_profile_id = Some("p1".into());
    app.manifest_loading = false;
    app
}

fn set_manifest(app: &mut StreamFastApp, catalogs: &[(&str, &str, &str)]) {
    app.manifest = Some(Manifest {
        id: "m".into(),
        name: "AIO".into(),
        version: "1.0".into(),
        description: None,
        logo: None,
        types: vec!["movie".into(), "series".into()],
        catalogs: catalogs
            .iter()
            .map(|(id, name, media_type)| CatalogRef {
                media_type: (*media_type).into(),
                id: (*id).into(),
                name: (*name).into(),
            })
            .collect(),
        search_catalogs: Vec::new(),
    });
}

fn add_catalog(app: &mut StreamFastApp, id: &str, items: &[CatalogItem]) {
    app.catalog_rows.insert(id.to_string(), items.to_vec());
    app.page_titles.add(items);
    for item in items {
        app.items_by_id.insert(item.id.clone(), item.clone());
    }
}

fn preload_poster(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    item: &CatalogItem,
    on: bool,
) -> Option<egui::TextureId> {
    if !on || item.poster.is_none() {
        return None;
    }
    let key = ImageKey::new(ImageKind::Poster, item.id.as_str());
    let tex = ctx.load_texture(
        key.texture_name(),
        ColorImage::new([8, 12], Color32::WHITE),
        TextureOptions::LINEAR,
    );
    let id = tex.id();
    app.images.arrived(key, tex);
    Some(id)
}

struct Scene {
    app: StreamFastApp,
    ctx: egui::Context,
    recent_tex: Option<egui::TextureId>,
    old_tex: Option<egui::TextureId>,
}

impl Scene {
    fn new(
        mut app: StreamFastApp,
        recent: &CatalogItem,
        old: &CatalogItem,
        preload_recent: bool,
    ) -> Self {
        let ctx = egui::Context::default();
        let _ = run_frame(&ctx, SIZE, vec![], |ctx| app.draw_frame(ctx));
        let recent_tex = preload_poster(&mut app, &ctx, recent, preload_recent);
        let old_tex = preload_poster(&mut app, &ctx, old, true);
        Self {
            app,
            ctx,
            recent_tex,
            old_tex,
        }
    }

    fn run(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        let Scene { app, ctx, .. } = self;
        run_frame(ctx, SIZE, events, |ctx| app.draw_frame(ctx))
    }

    fn settle(&mut self) -> egui::FullOutput {
        for _ in 0..4 {
            let _ = self.run(vec![]);
        }
        self.run(vec![])
    }
}

fn recent_and_old() -> (CatalogItem, CatalogItem) {
    (
        movie_item(
            "recent",
            "Film Recente",
            "movie",
            &recent_date(),
            Some("/p/recent.png"),
        ),
        movie_item(
            "old",
            "Film Vecchio",
            "movie",
            &old_date(),
            Some("/p/old.png"),
        ),
    )
}

fn home_row_scene(labels_enabled: bool) -> Scene {
    let (recent, old) = recent_and_old();
    let mut app = base_app();
    app.poster_labels_enabled = labels_enabled;
    set_manifest(&mut app, &[("c0", "Catalogo", "movie")]);
    add_catalog(&mut app, "c0", &[old.clone(), recent.clone()]);
    Scene::new(app, &recent, &old, true)
}

fn home_top10_scene(labels_enabled: bool) -> Scene {
    let (recent, old) = recent_and_old();
    let mut app = base_app();
    app.poster_labels_enabled = labels_enabled;
    app.top10_mode = "manual".into();
    app.top10_catalog_ids = vec!["c0".into()];
    set_manifest(&mut app, &[("c0", "Catalogo", "movie")]);
    add_catalog(&mut app, "c0", &[old.clone(), recent.clone()]);
    Scene::new(app, &recent, &old, true)
}

fn grid_scene(nav: NavFilter, media_type: &str, labels_enabled: bool) -> Scene {
    let (recent, old) = recent_and_old();
    let recent = CatalogItem {
        media_type: media_type.into(),
        ..recent
    };
    let old = CatalogItem {
        media_type: media_type.into(),
        ..old
    };
    let mut app = base_app();
    app.poster_labels_enabled = labels_enabled;
    app.nav = nav;
    set_manifest(&mut app, &[("c0", "Catalogo", media_type)]);
    add_catalog(&mut app, "c0", &[recent.clone(), old.clone()]);
    Scene::new(app, &recent, &old, true)
}

fn catalog_scene(labels_enabled: bool) -> Scene {
    let (recent, old) = recent_and_old();
    let back = movie_item("back", "Sfondo", "movie", &old_date(), None);
    let mut app = base_app();
    app.poster_labels_enabled = labels_enabled;
    set_manifest(&mut app, &[("c_old", "Vecchi", "movie")]);
    add_catalog(&mut app, "c_old", &[back]);
    app.catalog_rows
        .insert("c0".into(), vec![recent.clone(), old.clone()]);
    app.items_by_id.insert(recent.id.clone(), recent.clone());
    app.items_by_id.insert(old.id.clone(), old.clone());
    app.catalog_modal = Some(("c0".into(), "Catalogo Aperto".into()));
    Scene::new(app, &recent, &old, true)
}

fn search_scene(labels_enabled: bool) -> Scene {
    let (recent, old) = recent_and_old();
    let mut app = base_app();
    app.poster_labels_enabled = labels_enabled;
    app.search_submitted = "film".into();
    app.search_results = vec![recent.clone(), old.clone()];
    set_manifest(&mut app, &[]);
    Scene::new(app, &recent, &old, true)
}

fn similar_scene(labels_enabled: bool) -> Scene {
    let (recent, old) = recent_and_old();
    let current = movie_item("cur", "Corrente", "movie", &old_date(), None);
    let mut app = base_app();
    app.poster_labels_enabled = labels_enabled;
    set_manifest(&mut app, &[]);
    for item in [&current, &recent, &old] {
        app.items_by_id.insert(item.id.clone(), item.clone());
    }
    app.selected_item_id = Some(current.id.clone());
    app.show_detail_modal = true;
    Scene::new(app, &recent, &old, true)
}

fn label_rects(out: &egui::FullOutput) -> Vec<Rect> {
    let (_, texts) = collect_output(out);
    texts
        .iter()
        .filter(|t| t.text == "Nuova uscita")
        .map(|t| t.rect)
        .collect()
}

fn texture_rects(out: &egui::FullOutput, tex: egui::TextureId) -> Vec<Rect> {
    fn walk(shape: &egui::epaint::Shape, tex: egui::TextureId, rects: &mut Vec<Rect>) {
        match shape {
            egui::epaint::Shape::Rect(r) if r.fill_texture_id == tex => rects.push(r.rect),
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, tex, rects);
                }
            }
            _ => {}
        }
    }
    let mut rects = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, tex, &mut rects);
    }
    rects
}

fn inside(inner: Rect, outer: Rect) -> bool {
    inner.min.x >= outer.min.x - 0.5
        && inner.min.y >= outer.min.y - 0.5
        && inner.max.x <= outer.max.x + 0.5
        && inner.max.y <= outer.max.y + 0.5
}

fn assert_no_labels(out: &egui::FullOutput, what: &str) {
    let labels = label_rects(out);
    assert!(
        labels.is_empty(),
        "{what}: {} label(s) painted with labels off: {labels:?}",
        labels.len()
    );
}

fn assert_one_label_in_recent(
    out: &egui::FullOutput,
    recent_tex: egui::TextureId,
    old_tex: egui::TextureId,
    what: &str,
) {
    let labels = label_rects(out);
    assert_eq!(
        labels.len(),
        1,
        "{what}: expected one \"Nuova uscita\" label, got {}",
        labels.len()
    );
    let label = labels[0];
    let recent_cards = texture_rects(out, recent_tex);
    assert!(
        !recent_cards.is_empty(),
        "{what}: recent title's poster not painted"
    );
    assert!(
        recent_cards.iter().any(|card| inside(label, *card)),
        "{what}: label {label:?} not inside the recent poster {recent_cards:?}"
    );
    let old_cards = texture_rects(out, old_tex);
    assert!(
        !old_cards.is_empty(),
        "{what}: old title's poster not painted"
    );
    for card in &old_cards {
        assert!(
            !inside(label, *card),
            "{what}: label {label:?} inside the old poster {card:?}"
        );
        assert!(
            !card.contains(label.center()),
            "{what}: label center inside the old poster {card:?}"
        );
    }
}

fn settle_similar(scene: &mut Scene, want_label: bool) -> egui::FullOutput {
    let recent_tex = scene.recent_tex.expect("recent texture");
    let center = Pos2::new(SIZE.x * 0.5, SIZE.y * 0.5);
    let mut out = scene.settle();
    for _ in 0..80 {
        let card_shown = !texture_rects(&out, recent_tex).is_empty();
        if card_shown && (!want_label || !label_rects(&out).is_empty()) {
            return out;
        }
        let _ = scene.run(vec![egui::Event::PointerMoved(center)]);
        out = scene.run(vec![wheel(-40.0)]);
    }
    out
}

#[test]
fn home_row_shows_label_only_on_recent_poster() {
    let mut scene = home_row_scene(true);
    let out = scene.settle();
    let recent_tex = scene.recent_tex.expect("recent texture");
    let old_tex = scene.old_tex.expect("old texture");
    assert_one_label_in_recent(&out, recent_tex, old_tex, "home row");
}

#[test]
fn home_row_top10_keeps_label_inside_poster_without_rank_over_it() {
    let mut scene = home_top10_scene(true);
    let out = scene.settle();
    let recent_tex = scene.recent_tex.expect("recent texture");
    let old_tex = scene.old_tex.expect("old texture");
    assert_one_label_in_recent(&out, recent_tex, old_tex, "home row top 10");

    let texts = ordered_texts(&out);
    let label_pos = texts
        .iter()
        .position(|t| t.text == "Nuova uscita")
        .expect("label painted");
    let label = texts[label_pos].rect;
    let (rects, _) = collect_output(&out);
    let label_box = rects
        .iter()
        .filter(|r| r.fill == theme::POSTER_LABEL_FILL && r.rect.contains(label.center()))
        .map(|r| r.rect)
        .next()
        .expect("label box painted");
    let is_rank = |t: &OrderedText| {
        !t.text.is_empty() && t.text.len() <= 2 && t.text.chars().all(|c| c.is_ascii_digit())
    };
    let ranks_before: Vec<&OrderedText> = texts[..label_pos].iter().filter(|t| is_rank(t)).collect();
    assert!(
        ranks_before.iter().any(|t| t.text == "1"),
        "rank 1 not painted before the label"
    );
    assert!(
        ranks_before.iter().any(|t| t.text == "2"),
        "rank 2 not painted before the label"
    );
    for t in &texts[label_pos + 1..] {
        if is_rank(t) {
            assert!(
                !t.rect.intersects(label_box),
                "rank number {:?} painted after the label over its box {:?}",
                t.text,
                label_box
            );
        }
    }
}

#[test]
fn film_and_series_pages_show_label_only_on_recent_poster() {
    for (what, nav, media_type) in [
        ("film page", NavFilter::Movies, "movie"),
        ("serie page", NavFilter::Series, "series"),
    ] {
        let mut scene = grid_scene(nav, media_type, true);
        let out = scene.settle();
        let recent_tex = scene.recent_tex.expect("recent texture");
        let old_tex = scene.old_tex.expect("old texture");
        assert_one_label_in_recent(&out, recent_tex, old_tex, what);
    }
}

#[test]
fn open_catalog_shows_label_only_on_recent_poster() {
    let mut scene = catalog_scene(true);
    let out = scene.settle();
    let recent_tex = scene.recent_tex.expect("recent texture");
    let old_tex = scene.old_tex.expect("old texture");
    assert_one_label_in_recent(&out, recent_tex, old_tex, "open catalog");
}

#[test]
fn search_results_show_label_only_on_recent_poster() {
    let mut scene = search_scene(true);
    let out = scene.settle();
    let recent_tex = scene.recent_tex.expect("recent texture");
    let old_tex = scene.old_tex.expect("old texture");
    assert_one_label_in_recent(&out, recent_tex, old_tex, "search results");
}

#[test]
fn similar_titles_in_the_sheet_show_label_only_on_recent_poster() {
    let mut scene = similar_scene(true);
    let out = settle_similar(&mut scene, true);
    let recent_tex = scene.recent_tex.expect("recent texture");
    let old_tex = scene.old_tex.expect("old texture");
    assert_one_label_in_recent(&out, recent_tex, old_tex, "similar titles");
}

#[test]
fn continue_watching_row_has_no_label() {
    let mut recent = movie_item(
        "resume_recent",
        "Ripresa Recente",
        "movie",
        &recent_date(),
        None,
    );
    recent.progress_percent = Some(35.0);
    recent.resume_position_secs = Some(1200.0);
    let mut app = base_app();
    set_manifest(&mut app, &[]);
    app.items_by_id
        .insert(recent.id.clone(), recent.clone());
    app.resume_items.push(recent.clone());
    let ctx = egui::Context::default();
    let _ = run_frame(&ctx, SIZE, vec![], |ctx| app.draw_frame(ctx));
    let mut out = None;
    for _ in 0..5 {
        out = Some(run_frame(&ctx, SIZE, vec![], |ctx| app.draw_frame(ctx)));
    }
    let out = out.unwrap();
    let (_, texts) = collect_output(&out);
    assert!(
        texts.iter().any(|t| t.text == "Continua a guardare"),
        "continue watching row not painted"
    );
    assert!(
        texts.iter().any(|t| t.text == "Ripresa Recente"),
        "recent resume card not painted"
    );
    assert_no_labels(&out, "continue watching");
}

#[test]
fn labels_disabled_paint_no_label_on_any_page() {
    let pages: Vec<(&str, Scene)> = vec![
        ("home row", home_row_scene(false)),
        ("home row top 10", home_top10_scene(false)),
        ("film page", grid_scene(NavFilter::Movies, "movie", false)),
        ("serie page", grid_scene(NavFilter::Series, "series", false)),
        ("open catalog", catalog_scene(false)),
        ("search results", search_scene(false)),
    ];
    for (what, mut scene) in pages {
        let out = scene.settle();
        assert_no_labels(&out, what);
        let recent_tex = scene.recent_tex.expect("recent texture");
        assert!(
            !texture_rects(&out, recent_tex).is_empty(),
            "{what}: recent poster not painted"
        );
    }
    let mut similar = similar_scene(false);
    let out = settle_similar(&mut similar, false);
    assert_no_labels(&out, "similar titles");
    let recent_tex = similar.recent_tex.expect("recent texture");
    assert!(
        !texture_rects(&out, recent_tex).is_empty(),
        "similar titles: recent poster not painted"
    );
}

#[test]
fn labels_switching_off_and_on_changes_within_one_frame() {
    let mut scene = home_row_scene(true);
    let recent_tex = scene.recent_tex.expect("recent texture");
    let old_tex = scene.old_tex.expect("old texture");
    let out_on = scene.settle();
    assert_one_label_in_recent(&out_on, recent_tex, old_tex, "home row labels on");

    scene.app.poster_labels_enabled = false;
    let out_off = scene.run(vec![]);
    assert_no_labels(&out_off, "home row next frame labels off");
    assert!(!texture_rects(&out_off, recent_tex).is_empty());

    scene.app.poster_labels_enabled = true;
    let out_again = scene.run(vec![]);
    assert_one_label_in_recent(&out_again, recent_tex, old_tex, "home row labels on again");
}

#[test]
fn poster_without_picture_shows_label_too() {
    let recent = movie_item(
        "recent",
        "Film Recente",
        "movie",
        &recent_date(),
        None,
    );
    let old = movie_item(
        "old",
        "Film Vecchio",
        "movie",
        &old_date(),
        Some("/p/old.png"),
    );
    let mut app = base_app();
    app.nav = NavFilter::Movies;
    set_manifest(&mut app, &[("c0", "Catalogo", "movie")]);
    add_catalog(&mut app, "c0", &[recent.clone(), old.clone()]);
    let mut scene = Scene::new(app, &recent, &old, false);
    let out = scene.settle();

    let labels = label_rects(&out);
    assert_eq!(
        labels.len(),
        1,
        "label on the poster without picture painted once"
    );
    let label = labels[0];
    let (rects, _) = collect_output(&out);
    let card = rects
        .iter()
        .filter(|r| {
            r.fill == theme::SURFACE
                && r.rect.contains(label.center())
                && r.rect.width() > 80.0
                && r.rect.height() > 120.0
        })
        .map(|r| r.rect)
        .max_by(|a, b| a.area().partial_cmp(&b.area()).unwrap_or(std::cmp::Ordering::Equal))
        .expect("missing-picture card behind the label");
    assert!(
        inside(label, card),
        "label {label:?} not inside the missing-picture card {card:?}"
    );
    let old_tex = scene.old_tex.expect("old texture");
    let old_cards = texture_rects(&out, old_tex);
    assert!(!old_cards.is_empty(), "old poster not painted");
    for old_card in &old_cards {
        assert!(
            !inside(label, *old_card),
            "label {label:?} inside the old poster {old_card:?}"
        );
    }
}

#[test]
fn page_with_only_old_titles_paints_same_shapes_with_labels_on_and_off() {
    let old1 = movie_item(
        "old1",
        "Film Vecchio Uno",
        "movie",
        &old_date(),
        Some("/p/old1.png"),
    );
    let old2 = movie_item(
        "old2",
        "Film Vecchio Due",
        "movie",
        &old_date(),
        Some("/p/old2.png"),
    );
    let mut app = base_app();
    app.nav = NavFilter::Movies;
    set_manifest(&mut app, &[("c0", "Catalogo", "movie")]);
    add_catalog(&mut app, "c0", &[old1.clone(), old2.clone()]);
    let mut scene = Scene::new(app, &old1, &old2, true);
    let out_on = scene.settle();
    let old1_tex = scene.recent_tex.expect("old1 texture");
    assert!(
        !texture_rects(&out_on, old1_tex).is_empty(),
        "old poster not painted"
    );
    assert_no_labels(&out_on, "old-only page labels on");

    scene.app.poster_labels_enabled = false;
    let out_off = scene.run(vec![]);
    assert_no_labels(&out_off, "old-only page labels off");
    assert_eq!(
        out_on.shapes, out_off.shapes,
        "an old-only page changed its shapes when labels were turned off"
    );
}

#[derive(Clone, Debug)]
struct OrderedText {
    text: String,
    rect: Rect,
}

fn ordered_texts(out: &egui::FullOutput) -> Vec<OrderedText> {
    fn walk(shape: &egui::epaint::Shape, out: &mut Vec<OrderedText>) {
        match shape {
            egui::epaint::Shape::Text(t) => {
                out.push(OrderedText {
                    text: t.galley.job.text.clone(),
                    rect: Rect::from_min_size(t.pos, t.galley.size()),
                });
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
