use std::time::{Duration, Instant};

use eframe::egui;

use crate::posters::{ImageKey, ImageKind};
use crate::theme;
use crate::title_logo::BANNER_LOGO_MAX;
use crate::types::CatalogItem;

use super::*;

fn banner_item(id: &str) -> CatalogItem {
    CatalogItem {
        id: id.into(),
        media_type: "movie".into(),
        name: "Oppenheimer".into(),
        poster: None,
        backdrop: None,
        logo: None,
        description: Some("Una descrizione di prova.".into()),
        release_info: Some("2024".into()),
        imdb_rating: Some("8.4".into()),
        ..Default::default()
    }
}

fn app_with_item(item: CatalogItem) -> StreamFastApp {
    let id = item.id.clone();
    let mut app = make_home_app(vec![("c0", "Film")], vec![("c0", vec![item.clone()])]);
    app.view = View::Browse;
    app.nav = NavFilter::Home;
    app.selected_item_id = None;
    app.show_detail_modal = false;
    app.items_by_id.insert(id, item);
    app
}

fn banner_rect(out: &egui::FullOutput, size: Vec2) -> Rect {
    let hero_h = theme::hero_height(size.y);
    let (rects, _) = collect_output(out);
    rects
        .iter()
        .filter(|r| {
            r.fill == theme::BG
                && (r.rect.height() - hero_h).abs() < 1.0
                && (r.rect.width() - size.x).abs() < 1.0
        })
        .map(|r| r.rect)
        .max_by(|a, b| a.width().partial_cmp(&b.width()).unwrap())
        .expect("banner background rect painted")
}

fn inside(inner: Rect, outer: Rect) -> bool {
    inner.min.x >= outer.min.x - 0.5
        && inner.min.y >= outer.min.y - 0.5
        && inner.max.x <= outer.max.x + 0.5
        && inner.max.y <= outer.max.y + 0.5
}

#[derive(Clone, Debug)]
struct TextShape {
    text: String,
    size: f32,
    rect: Rect,
    rows: usize,
    elided: bool,
}

fn painted_text_shapes(out: &egui::FullOutput) -> Vec<TextShape> {
    fn walk(shape: &egui::epaint::Shape, out: &mut Vec<TextShape>) {
        match shape {
            egui::epaint::Shape::Text(t) => {
                let size = t
                    .galley
                    .job
                    .sections
                    .first()
                    .map(|s| s.format.font_id.size)
                    .unwrap_or(0.0);
                out.push(TextShape {
                    text: t.galley.job.text.clone(),
                    size,
                    rect: Rect::from_min_size(t.pos, t.galley.size()),
                    rows: t.galley.rows.len(),
                    elided: t.galley.elided,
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
    let mut texts = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, &mut texts);
    }
    texts
}

#[derive(Clone, Debug)]
struct PictureShape {
    id: egui::TextureId,
    rect: Rect,
    uv: Rect,
    rounding: Option<egui::Rounding>,
}

fn painted_pictures(out: &egui::FullOutput) -> Vec<PictureShape> {
    fn walk(shape: &egui::epaint::Shape, out: &mut Vec<PictureShape>) {
        match shape {
            egui::epaint::Shape::Mesh(m) => {
                let mut uv = Rect::from_min_max(
                    Pos2::new(f32::INFINITY, f32::INFINITY),
                    Pos2::new(f32::NEG_INFINITY, f32::NEG_INFINITY),
                );
                for v in &m.vertices {
                    uv.min.x = uv.min.x.min(v.uv.x);
                    uv.min.y = uv.min.y.min(v.uv.y);
                    uv.max.x = uv.max.x.max(v.uv.x);
                    uv.max.y = uv.max.y.max(v.uv.y);
                }
                out.push(PictureShape {
                    id: m.texture_id,
                    rect: m.calc_bounds(),
                    uv,
                    rounding: None,
                });
            }
            egui::epaint::Shape::Rect(r)
                if r.fill_texture_id != egui::TextureId::default() =>
            {
                out.push(PictureShape {
                    id: r.fill_texture_id,
                    rect: r.rect,
                    uv: r.uv,
                    rounding: Some(r.rounding),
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
    let mut pictures = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, &mut pictures);
    }
    pictures
}

fn pictures_in(out: &egui::FullOutput, area: Rect) -> Vec<PictureShape> {
    painted_pictures(out)
        .into_iter()
        .filter(|p| p.id != egui::TextureId::default() && inside(p.rect, area))
        .collect()
}

fn meshes_in(out: &egui::FullOutput, area: Rect) -> Vec<Rect> {
    fn walk(shape: &egui::epaint::Shape, area: Rect, out: &mut Vec<Rect>) {
        match shape {
            egui::epaint::Shape::Mesh(m) => {
                let bounds = m.calc_bounds();
                if bounds.intersects(area) {
                    out.push(bounds);
                }
            }
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, area, out);
                }
            }
            _ => {}
        }
    }
    let mut meshes = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, area, &mut meshes);
    }
    meshes
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct LayoutSnapshot {
    facts: Rect,
    overview: Rect,
    play_text: Rect,
    info_text: Rect,
    play_btn: Rect,
    info_btn: Rect,
}

fn layout_snapshot(
    out: &egui::FullOutput,
    banner: Rect,
    facts_prefix: &str,
    overview_prefix: &str,
) -> LayoutSnapshot {
    let texts = painted_text_shapes(out);
    let find_text = |pred: &dyn Fn(&TextShape) -> bool, what: &str| -> Rect {
        texts
            .iter()
            .filter(|t| inside(t.rect, banner) && pred(t))
            .map(|t| t.rect)
            .next()
            .unwrap_or_else(|| {
                panic!(
                    "{what} not painted inside banner: {:?}",
                    texts
                        .iter()
                        .map(|t| (&t.text, t.rect))
                        .collect::<Vec<_>>()
                )
            })
    };
    let facts = find_text(
        &|t| (t.size - theme::FONT_META).abs() < 0.6 && t.text.starts_with(facts_prefix),
        "facts",
    );
    let overview = find_text(
        &|t| (t.size - theme::FONT_BODY).abs() < 0.6 && t.text.starts_with(overview_prefix),
        "overview",
    );
    let play_text = find_text(&|t| t.text == "Riproduci", "Riproduci");
    let info_text = find_text(&|t| t.text == "Altre info", "Altre info");
    let (rects, _) = collect_output(out);
    let find_rect = |fill: Color32, what: &str| -> Rect {
        rects
            .iter()
            .filter(|r| r.fill == fill && inside(r.rect, banner))
            .map(|r| r.rect)
            .next()
            .unwrap_or_else(|| panic!("{what} not painted inside banner"))
    };
    LayoutSnapshot {
        facts,
        overview,
        play_text,
        info_text,
        play_btn: find_rect(theme::BUTTON_LIGHT, "primary button"),
        info_btn: find_rect(theme::BUTTON_SOFT, "secondary button"),
    }
}

fn assert_same_layout(a: &LayoutSnapshot, b: &LayoutSnapshot, label: &str) {
    let close = |x: Rect, y: Rect| {
        (x.min.x - y.min.x).abs() < 0.01
            && (x.min.y - y.min.y).abs() < 0.01
            && (x.max.x - y.max.x).abs() < 0.01
            && (x.max.y - y.max.y).abs() < 0.01
    };
    assert!(close(a.facts, b.facts), "{label}: facts moved {:?} vs {:?}", a.facts, b.facts);
    assert!(
        close(a.overview, b.overview),
        "{label}: overview moved {:?} vs {:?}",
        a.overview,
        b.overview
    );
    assert!(
        close(a.play_text, b.play_text),
        "{label}: Riproduci moved {:?} vs {:?}",
        a.play_text,
        b.play_text
    );
    assert!(
        close(a.info_text, b.info_text),
        "{label}: Altre info moved {:?} vs {:?}",
        a.info_text,
        b.info_text
    );
    assert!(
        close(a.play_btn, b.play_btn),
        "{label}: primary button moved {:?} vs {:?}",
        a.play_btn,
        b.play_btn
    );
    assert!(
        close(a.info_btn, b.info_btn),
        "{label}: secondary button moved {:?} vs {:?}",
        a.info_btn,
        b.info_btn
    );
}

fn arrive_logo(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    item_id: &str,
    size: [usize; 2],
) -> egui::TextureId {
    let tex = ctx.load_texture(
        format!("logo_{item_id}"),
        egui::ColorImage::new(size, Color32::from_rgb(200, 100, 50)),
        egui::TextureOptions::LINEAR,
    );
    let tex_id = tex.id();
    app.images
        .arrived(ImageKey::new(ImageKind::Logo, item_id), tex);
    tex_id
}

#[test]
fn test_banner_title_texts_and_buttons_keep_their_rects_across_logo_states() {
    let size = Vec2::new(1240.0, 760.0);
    let ctx = egui::Context::default();
    theme::load_fonts(&ctx);
    let id = "hero_logo_states";
    let name = "Oppenheimer";
    let mut item = banner_item(id);
    item.name = name.into();
    item.logo = Some("http://example.invalid/logo.png".into());
    let mut app = app_with_item(item);
    // Fonts take effect on the frame after load_fonts.
    let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));

    // Waiting for the logo: title area reserved, nothing of the title painted.
    app.title_logos.clear();
    let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    let banner = banner_rect(&out, size);
    let waiting = layout_snapshot(&out, banner, "Film", "Una descrizione");
    let texts = painted_text_shapes(&out);
    assert!(
        !texts
            .iter()
            .any(|t| t.text == name && inside(t.rect, banner)),
        "name painted while the logo is awaited"
    );
    assert!(
        pictures_in(&out, banner).is_empty(),
        "picture painted while the logo is awaited"
    );

    // Name shown after the wait.
    app.title_logos
        .set_waiting_since(id, Instant::now() - Duration::from_secs(2));
    let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    let banner = banner_rect(&out, size);
    let named = layout_snapshot(&out, banner, "Film", "Una descrizione");
    let texts = painted_text_shapes(&out);
    let name_rect = texts
        .iter()
        .find(|t| t.text == name && (t.size - theme::FONT_HERO_TITLE).abs() < 0.6)
        .unwrap_or_else(|| panic!("name not painted with FONT_HERO_TITLE"))
        .rect;
    assert!(inside(name_rect, banner), "name {name_rect:?} outside banner");
    assert!(pictures_in(&out, banner).is_empty());
    assert_same_layout(&waiting, &named, "name");

    let max_logo = Vec2::new(
        BANNER_LOGO_MAX.x,
        (0.28 * theme::hero_height(size.y)).min(BANNER_LOGO_MAX.y),
    );
    // Wide logo.
    let wide = arrive_logo(&mut app, &ctx, id, [620, 140]);
    let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    let banner = banner_rect(&out, size);
    let with_logo = layout_snapshot(&out, banner, "Film", "Una descrizione");
    let texts = painted_text_shapes(&out);
    assert!(
        !texts
            .iter()
            .any(|t| t.text == name && inside(t.rect, banner)),
        "name painted under the logo"
    );
    let logo = pictures_in(&out, banner)
        .into_iter()
        .find(|p| p.id == wide)
        .unwrap_or_else(|| panic!("wide logo not painted inside banner"));
    assert!(
        ((logo.rect.width() / logo.rect.height()) / (620.0 / 140.0) - 1.0).abs() < 0.01,
        "wide logo lost its proportions: {:?}",
        logo.rect
    );
    assert!(
        logo.rect.width() <= max_logo.x + 0.5 && logo.rect.height() <= max_logo.y + 0.5,
        "wide logo {:?} exceeds max {max_logo:?}",
        logo.rect
    );
    assert!(
        logo.rect.top() > banner.top() + 1.0,
        "wide logo {:?} touches the banner top {banner:?}",
        logo.rect
    );
    assert!(
        logo.rect.bottom() < with_logo.facts.top() - 1.0,
        "wide logo {:?} touches the facts line {:?}",
        logo.rect,
        with_logo.facts
    );
    assert!((logo.rect.bottom() - name_rect.bottom()).abs() < 0.5);
    assert!((logo.rect.left() - name_rect.left()).abs() < 0.5);
    assert_same_layout(&waiting, &with_logo, "wide logo");

    // Tall logo.
    app.images.clear();
    let tall = arrive_logo(&mut app, &ctx, id, [180, 520]);
    let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    let banner = banner_rect(&out, size);
    let with_tall = layout_snapshot(&out, banner, "Film", "Una descrizione");
    let logo = pictures_in(&out, banner)
        .into_iter()
        .find(|p| p.id == tall)
        .unwrap_or_else(|| panic!("tall logo not painted inside banner"));
    assert!(
        ((logo.rect.width() / logo.rect.height()) / (180.0 / 520.0) - 1.0).abs() < 0.01,
        "tall logo lost its proportions: {:?}",
        logo.rect
    );
    assert!(
        logo.rect.width() <= max_logo.x + 0.5 && logo.rect.height() <= max_logo.y + 0.5,
        "tall logo {:?} exceeds max {max_logo:?}",
        logo.rect
    );
    assert!(
        logo.rect.top() > banner.top() + 1.0,
        "tall logo {:?} touches the banner top {banner:?}",
        logo.rect
    );
    assert!(
        logo.rect.bottom() < with_tall.facts.top() - 1.0,
        "tall logo {:?} touches the facts line {:?}",
        logo.rect,
        with_tall.facts
    );
    assert!((logo.rect.bottom() - name_rect.bottom()).abs() < 0.5);
    assert!(inside(logo.rect, banner), "tall logo {:?} outside banner", logo.rect);
    assert_same_layout(&waiting, &with_tall, "tall logo");
}

#[test]
fn test_banner_only_poster_is_whole_rounded_and_clear_of_text() {
    for size in [Vec2::new(1240.0, 760.0), Vec2::new(900.0, 560.0)] {
        let ctx = egui::Context::default();
        theme::load_fonts(&ctx);
        let id = "hero_only_poster";
        let mut item = banner_item(id);
        item.name = "Film Solo Poster".into();
        item.poster = Some("http://example.invalid/poster.png".into());
        item.backdrop = None;
        item.logo = None;
        item.description = Some("Descrizione del film.".into());
        let mut app = app_with_item(item);
        let poster = ctx.load_texture(
            format!("poster_{id}"),
            egui::ColorImage::new([300, 450], Color32::from_rgb(60, 90, 120)),
            egui::TextureOptions::LINEAR,
        );
        let poster_id = poster.id();
        app.images
            .arrived(ImageKey::new(ImageKind::Poster, id), poster);
        let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        let banner = banner_rect(&out, size);
        let pics = pictures_in(&out, banner);
        let pic = pics
            .iter()
            .find(|p| p.id == poster_id)
            .unwrap_or_else(|| panic!("poster not painted at {size:?}: {pics:?}"));
        assert!(
            pic.uv.min.x.abs() < 1e-3
                && pic.uv.min.y.abs() < 1e-3
                && (pic.uv.max.x - 1.0).abs() < 1e-3
                && (pic.uv.max.y - 1.0).abs() < 1e-3,
            "poster uv is not the whole texture at {size:?}: {:?}",
            pic.uv
        );
        let ratio = pic.rect.width() / pic.rect.height();
        let expected = 300.0 / 450.0;
        assert!(
            (ratio / expected - 1.0).abs() < 0.01,
            "poster ratio {ratio} differs from {expected} at {size:?}: {:?}",
            pic.rect
        );
        assert_eq!(
            pic.rounding,
            Some(egui::Rounding::same(theme::RADIUS_CARD)),
            "poster radius is not RADIUS_CARD at {size:?}"
        );
        assert!(
            inside(pic.rect, banner),
            "poster {:?} outside banner {banner:?} at {size:?}",
            pic.rect
        );
        let texts = painted_text_shapes(&out);
        for t in texts.iter().filter(|t| inside(t.rect, banner)) {
            assert!(
                !pic.rect.intersects(t.rect),
                "poster {:?} overlaps text {:?} {:?} at {size:?}",
                pic.rect,
                t.text,
                t.rect
            );
        }
        let (rects, _) = collect_output(&out);
        for r in rects.iter().filter(|r| {
            inside(r.rect, banner)
                && (r.fill == theme::BUTTON_LIGHT || r.fill == theme::BUTTON_SOFT)
        }) {
            assert!(
                !pic.rect.intersects(r.rect),
                "poster {:?} overlaps button {:?} at {size:?}",
                pic.rect,
                r.rect
            );
        }
    }
}

#[test]
fn test_banner_without_any_picture_paints_texts_and_buttons_only() {
    let size = Vec2::new(1240.0, 760.0);
    let ctx = egui::Context::default();
    theme::load_fonts(&ctx);
    let id = "hero_no_picture";
    let mut item = banner_item(id);
    item.name = "Film Senza Immagini".into();
    item.release_info = Some("2023".into());
    item.imdb_rating = None;
    item.description = Some("Solo testo nel banner.".into());
    let mut app = app_with_item(item);
    let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    let banner = banner_rect(&out, size);
    let texts = painted_text_shapes(&out);
    let painted = |needle: &str, size: f32| {
        texts.iter().any(|t| {
            inside(t.rect, banner) && t.text == needle && (t.size - size).abs() < 0.6
        })
    };
    assert!(painted("Film Senza Immagini", theme::FONT_HERO_TITLE), "name not painted");
    assert!(painted("Film   2023", theme::FONT_META), "facts not painted");
    assert!(painted("Solo testo nel banner.", theme::FONT_BODY), "overview not painted");
    assert!(painted("Riproduci", theme::FONT_BUTTON), "Riproduci not painted");
    assert!(painted("Altre info", theme::FONT_BUTTON), "Altre info not painted");
    assert!(
        pictures_in(&out, banner).is_empty(),
        "picture painted without any picture: {:?}",
        pictures_in(&out, banner)
    );
    assert!(
        meshes_in(&out, banner).is_empty(),
        "fade or picture mesh painted without a picture: {:?}",
        meshes_in(&out, banner)
    );
}

#[test]
fn test_banner_long_name_and_overview_with_newlines_stay_inside_without_overlap() {
    let size = Vec2::new(900.0, 560.0);
    let ctx = egui::Context::default();
    theme::load_fonts(&ctx);
    let id = "hero_long_texts";
    let name = "Un titolo davvero lunghissimo che non finisce mai e che deve restare dentro il banner senza toccare i bordi";
    let raw_desc = "Prima riga di descrizione.\n\nSeconda riga   con    spazi\n\n\nTerza riga lunghissima che continua ancora e ancora per riempire molte righe del banner della home.";
    let normalized = "Prima riga di descrizione. Seconda riga con spazi Terza riga lunghissima che continua ancora e ancora per riempire molte righe del banner della home.";
    let mut item = banner_item(id);
    item.media_type = "series".into();
    item.name = name.into();
    item.release_info = Some("2024".into());
    item.imdb_rating = Some("8.4".into());
    item.description = Some(raw_desc.into());
    let mut app = app_with_item(item);
    let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    let banner = banner_rect(&out, size);
    let texts = painted_text_shapes(&out);
    let banner_texts: Vec<&TextShape> = texts
        .iter()
        .filter(|t| {
            let c = t.rect.center();
            c.x >= banner.left() && c.x <= banner.right() && c.y >= banner.top() && c.y <= banner.bottom()
        })
        .collect();
    assert!(!banner_texts.is_empty(), "no banner text painted");
    for t in &banner_texts {
        assert!(
            inside(t.rect, banner),
            "banner text {:?} at {:?} leaves banner {banner:?}",
            t.text,
            t.rect
        );
    }
    let name_text = banner_texts
        .iter()
        .find(|t| t.text == name)
        .unwrap_or_else(|| panic!("long name not painted: {:?}", banner_texts));
    assert!(name_text.rows <= 2, "name used {} rows", name_text.rows);
    let overview_text = banner_texts
        .iter()
        .find(|t| t.text.starts_with("Prima riga"))
        .expect("overview not painted");
    assert_eq!(overview_text.text, normalized, "overview whitespace not collapsed");
    assert!(!overview_text.text.contains('\n'));
    assert!(!overview_text.text.contains("  "));
    assert!(
        banner_texts
            .iter()
            .any(|t| t.text == "Serie   2024   IMDb 8.4" && (t.size - theme::FONT_META).abs() < 0.6),
        "facts not painted: {:?}",
        banner_texts
    );
    for i in 0..banner_texts.len() {
        for j in (i + 1)..banner_texts.len() {
            assert!(
                !banner_texts[i].rect.intersects(banner_texts[j].rect),
                "texts overlap: {:?} {:?} vs {:?} {:?}",
                banner_texts[i].text,
                banner_texts[i].rect,
                banner_texts[j].text,
                banner_texts[j].rect
            );
        }
    }
    let (rects, _) = collect_output(&out);
    let find_button = |fill: Color32| -> Rect {
        rects
            .iter()
            .filter(|r| {
                r.fill == fill
                    && r.rect.center().y > banner.top()
                    && r.rect.center().y < banner.bottom()
            })
            .map(|r| r.rect)
            .next()
            .unwrap_or_else(|| panic!("button fill {fill:?} not painted in banner"))
    };
    let play_btn = find_button(theme::BUTTON_LIGHT);
    let info_btn = find_button(theme::BUTTON_SOFT);
    assert!(inside(play_btn, banner), "primary button {play_btn:?} leaves banner");
    assert!(inside(info_btn, banner), "secondary button {info_btn:?} leaves banner");
    assert!(!play_btn.intersects(info_btn), "buttons overlap");
    let play_label = banner_texts
        .iter()
        .find(|t| t.text == "Riproduci")
        .expect("Riproduci label not painted");
    let info_label = banner_texts
        .iter()
        .find(|t| t.text == "Altre info")
        .expect("Altre info label not painted");
    assert!(
        !play_label.elided && play_label.rows == 1,
        "Riproduci label cut: rows={} elided={}",
        play_label.rows,
        play_label.elided
    );
    assert!(
        !info_label.elided && info_label.rows == 1,
        "Altre info label cut: rows={} elided={}",
        info_label.rows,
        info_label.elided
    );
    assert!(
        inside(play_label.rect, play_btn),
        "Riproduci label {:?} outside its button {play_btn:?}",
        play_label.rect
    );
    assert!(
        inside(info_label.rect, info_btn),
        "Altre info label {:?} outside its button {info_btn:?}",
        info_label.rect
    );
}

#[test]
fn test_banner_altre_info_click_opens_the_sheet() {
    let size = Vec2::new(1240.0, 760.0);
    let ctx = egui::Context::default();
    theme::load_fonts(&ctx);
    let id = "hero_info_click";
    let mut item = banner_item(id);
    item.name = "Film Info".into();
    let mut app = app_with_item(item);
    let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    assert!(!app.show_detail_modal);
    click_text(&ctx, size, "Altre info", |ctx| app.draw_frame(ctx));
    assert!(app.show_detail_modal, "Altre info must open the detail sheet");
    assert_eq!(app.selected_item_id.as_deref(), Some(id));
}

#[test]
fn test_banner_without_description_places_facts_20_above_buttons() {
    let size = Vec2::new(1240.0, 760.0);
    for description in [None, Some("  \n\t ")] {
        let ctx = egui::Context::default();
        theme::load_fonts(&ctx);
        let id = "hero_no_description";
        let mut item = banner_item(id);
        item.name = "Film Senza Descrizione".into();
        item.description = description.map(str::to_string);
        item.release_info = Some("2024".into());
        item.imdb_rating = Some("8.4".into());
        let mut app = app_with_item(item);
        let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        let banner = banner_rect(&out, size);
        let texts = painted_text_shapes(&out);
        let banner_texts: Vec<&TextShape> = texts
            .iter()
            .filter(|t| inside(t.rect, banner))
            .collect();
        assert!(
            !banner_texts
                .iter()
                .any(|t| t.text.starts_with("Una descrizione")),
            "overview painted without description: {:?}",
            banner_texts
        );
        for t in &banner_texts {
            assert!(
                t.text == "Film Senza Descrizione"
                    || t.text == "Film   2024   IMDb 8.4"
                    || t.text == "Riproduci"
                    || t.text == "Altre info",
                "unexpected text painted without description: {:?}",
                t.text
            );
        }
        let facts = banner_texts
            .iter()
            .find(|t| t.text == "Film   2024   IMDb 8.4")
            .unwrap_or_else(|| panic!("facts not painted: {:?}", banner_texts));
        assert!((facts.size - theme::FONT_META).abs() < 0.6);
        let (rects, _) = collect_output(&out);
        let play_btn = rects
            .iter()
            .filter(|r| r.fill == theme::BUTTON_LIGHT && inside(r.rect, banner))
            .map(|r| r.rect)
            .next()
            .expect("primary button not painted");
        let gap = play_btn.top() - facts.rect.bottom();
        assert!(
            (gap - 20.0).abs() < 0.5,
            "facts sit {gap} above the buttons, expected 20 at description={description:?}: facts {:?}, button {:?}",
            facts.rect,
            play_btn
        );
        assert!(
            !facts.rect.intersects(play_btn),
            "facts overlap the buttons"
        );
    }
}
