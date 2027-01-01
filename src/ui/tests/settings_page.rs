use std::collections::BTreeSet;

use eframe::egui::{self, Pos2, Rect, Vec2};

use crate::theme;
use crate::types::CatalogRef;
use crate::updater::UpdateInfo;
use crate::version_badges::{
    example_badges, language_choices, BadgeGroup, BadgeLanguages, BadgePrefs, LanguageList,
};

use super::*;

fn settings_ctx() -> egui::Context {
    let ctx = egui::Context::default();
    theme::load_fonts(&ctx);
    ctx
}

fn settings_sizes() -> [Vec2; 3] {
    [
        Vec2::new(900.0, 560.0),
        Vec2::new(1240.0, 760.0),
        Vec2::new(1920.0, 1080.0),
    ]
}

fn app_with_36_catalogs() -> StreamFastApp {
    let mut app = make_home_app(vec![], vec![]);
    app.manifest = Some(Manifest {
        id: "m".into(),
        name: "AIO".into(),
        version: "1.0".into(),
        description: None,
        logo: None,
        types: vec!["movie".into()],
        catalogs: (1..=36)
            .map(|i| CatalogRef {
                media_type: "movie".into(),
                id: format!("cat{i:02}"),
                name: format!("Catalogo {i:02}"),
            })
            .collect(),
        search_catalogs: Vec::new(),
    });
    app.top10_mode = "manual".into();
    app.settings_tab = 4;
    app.show_settings_modal = true;
    app.base_url = "https://esempio.test".into();
    app
}

fn catalog_names() -> Vec<String> {
    (1..=36).map(|i| format!("Catalogo {i:02}")).collect()
}

fn is_visible_in_clip(rect: Rect, clip: Rect) -> bool {
    let r = rect.intersect(clip);
    r.width() > 0.5 && r.height() > 0.5
}

/// Checks that the list really uses the window at rest; returns the failure message, if any.
fn list_uses_window_failure(out: &egui::FullOutput, screen: Rect) -> Option<String> {
    let names = catalog_names();
    let all_whole = names.iter().all(|name| {
        painted_text_with_clips(out, name)
            .iter()
            .any(|(rect, clip)| rect_inside_clip(*rect, *clip))
    });
    if all_whole {
        for name in &names {
            if !painted_text_with_clips(out, name)
                .iter()
                .any(|(rect, clip)| is_visible_in_clip(*rect, *clip))
            {
                return Some(format!(
                    "all 36 catalogs are supposed to fit, but {name:?} is not visible"
                ));
            }
        }
        return None;
    }
    let mut lowest: Option<f32> = None;
    for name in &names {
        for (rect, clip) in painted_text_with_clips(out, name) {
            if is_visible_in_clip(rect, clip) {
                let bottom = rect.intersect(clip).max.y;
                lowest = Some(match lowest {
                    Some(cur) => cur.max(bottom),
                    None => bottom,
                });
            }
        }
    }
    let Some(lowest) = lowest else {
        return Some("no catalog name is visible".to_owned());
    };
    let gap = screen.bottom() - lowest;
    if lowest > screen.bottom() + 0.5 || gap > 60.0 {
        return Some(format!(
            "assertion failed: catalog list does not use the window: lowest visible catalog name bottom {:.2} px is {:.2} px from the window bottom {:.2} px (more than 60 px), while 36 catalogs do not all fit",
            lowest,
            gap,
            screen.bottom()
        ));
    }
    None
}

fn check_catalog_list_at_size(size: Vec2) -> Result<(), String> {
    let ctx = settings_ctx();
    let mut app = app_with_36_catalogs();
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let mut out = run_settled_frame(&ctx, size, |ctx| app.render_settings_modal(ctx));

    let pointer = {
        let start = painted_text_with_clips(&out, "Catalogo 01")
            .into_iter()
            .find(|(rect, clip)| is_visible_in_clip(*rect, *clip))
            .map(|(_, clip)| clip.center());
        match start {
            Some(p) => p,
            None => Pos2::new(size.x * 0.5, size.y * 0.5),
        }
    };
    out = run_frame(
        &ctx,
        size,
        vec![egui::Event::PointerMoved(pointer)],
        |ctx| app.render_settings_modal(ctx),
    );
    // The TMDB filters sit above the Top 10 list: scroll until the list starts in view.
    for _ in 0..40 {
        if painted_text_with_clips(&out, "Catalogo 01")
            .iter()
            .any(|(rect, clip)| rect_inside_clip(*rect, *clip))
        {
            break;
        }
        out = run_frame(
            &ctx,
            size,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -40.0),
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_settings_modal(ctx),
        );
        for _ in 0..3 {
            out = run_frame(&ctx, size, vec![], |ctx| app.render_settings_modal(ctx));
        }
    }
    let rest_failure = list_uses_window_failure(&out, screen);

    let last_name = "Catalogo 36";
    let last_id = "cat36";
    let mut found: Option<Rect> = None;
    if let Some((rect, _)) = painted_text_with_clips(&out, last_name)
        .into_iter()
        .find(|(rect, clip)| rect_inside_clip(*rect, *clip))
    {
        found = Some(rect);
    }
    for _ in 0..120 {
        if found.is_some() {
            break;
        }
        out = run_frame(
            &ctx,
            size,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -40.0),
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_settings_modal(ctx),
        );
        for _ in 0..4 {
            out = run_frame(&ctx, size, vec![], |ctx| app.render_settings_modal(ctx));
            if found.is_none() {
                if let Some((rect, _)) = painted_text_with_clips(&out, last_name)
                    .into_iter()
                    .find(|(rect, clip)| rect_inside_clip(*rect, *clip))
                {
                    found = Some(rect);
                }
            }
        }
        if found.is_none() {
            if let Some((rect, _)) = painted_text_with_clips(&out, last_name)
                .into_iter()
                .find(|(rect, clip)| rect_inside_clip(*rect, *clip))
            {
                found = Some(rect);
            }
        }
    }
    let Some(last_rect) = found else {
        return Err(format!(
            "at {size:?}: {last_name:?} was never drawn whole inside its clip rect while scrolling"
        ));
    };
    let pos = last_rect.center();
    let _ = run_frame(
        &ctx,
        size,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
        |ctx| app.render_settings_modal(ctx),
    );
    let _ = run_frame(
        &ctx,
        size,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
        |ctx| app.render_settings_modal(ctx),
    );
    let _ = run_frame(&ctx, size, vec![], |ctx| app.render_settings_modal(ctx));
    if !app.top10_catalog_ids.contains(&last_id.to_string()) {
        return Err(format!(
            "at {size:?}: clicking {last_name:?} at {pos:?} did not put {last_id:?} in {:?}",
            app.top10_catalog_ids
        ));
    }
    if let Some(message) = rest_failure {
        return Err(format!("at {size:?}: {message}"));
    }
    Ok(())
}

#[test]
fn test_last_of_36_catalogs_is_reached_and_ticked() {
    let failures: Vec<String> = settings_sizes()
        .into_iter()
        .filter_map(|size| check_catalog_list_at_size(size).err())
        .collect();
    assert!(
        failures.is_empty(),
        "36 catalog list checks failed:\n{}",
        failures.join("\n")
    );
}

fn b_app() -> StreamFastApp {
    let mut app = make_home_app(
        vec![("c1", "Film"), ("c2", "Serie"), ("c3", "Anime")],
        vec![],
    );
    app.base_url = "https://esempio.test".into();
    app.active_profile_id = Some("p1".into());
    app.profiles = vec![Profile {
        id: "p1".into(),
        name: "Profilo Uno".into(),
        uuid: "u1".into(),
        password: None,
        avatar_url: None,
        avatar_rgba: None,
    }];
    app
}

fn make_b_app(name: &str, tab: usize) -> StreamFastApp {
    let mut app = b_app();
    app.show_settings_modal = true;
    app.settings_tab = tab;
    match name {
        "tab1_installing" => app.libmpv_installing = true,
        "tab4_off" => app.top10_mode = "off".into(),
        "tab4_manual" => app.top10_mode = "manual".into(),
        "tab4_aio" => {
            app.top10_mode = "off".into();
            app.search_source = crate::types::SearchSource::AioStreams;
        }
        "tab7" => {
            app.update_status = Some("Aggiornamento pronto".into());
            app.available_update = Some(UpdateInfo {
                version: "9.9.9".into(),
                download_url: "https://esempio.test/dl".into(),
                asset_name: "StreamFast.exe".into(),
                digest: None,
            });
        }
        _ => {}
    }
    app
}

fn b_scenarios() -> Vec<(&'static str, usize, &'static [&'static str])> {
    vec![
        (
            "tab0",
            0,
            &[
                "APP",
                "ASPETTO E STILE",
                "Account",
                "Audio",
                "Badge",
                "Cache",
                "Esplorazione",
                "Informazioni",
                "Lettore",
                "Prepara i video in anticipo quando apri una scheda",
                "Riproduci automaticamente la prima versione",
                "Riproduzione",
                "Sottotitoli",
                "VISIONE",
            ],
        ),
        (
            "tab1_idle",
            1,
            &[
                "100",
                "APP",
                "ASPETTO E STILE",
                "Account",
                "Audio",
                "Badge",
                "Backend attivo: mock",
                "Cache",
                "Esplorazione",
                "Informazioni",
                "Installa libmpv (codec universali)",
                "Lettore",
                "Riproduzione",
                "Sottotitoli",
                "VISIONE",
                "Volume iniziale: 100%",
            ],
        ),
        (
            "tab1_installing",
            1,
            &[
                "100",
                "APP",
                "ASPETTO E STILE",
                "Account",
                "Audio",
                "Badge",
                "Backend attivo: mock",
                "Cache",
                "Esplorazione",
                "Informazioni",
                "Lettore",
                "Riproduzione",
                "Sottotitoli",
                "VISIONE",
                "Volume iniziale: 100%",
            ],
        ),
        (
            "tab2",
            2,
            &[
                "APP",
                "ASPETTO E STILE",
                "Account",
                "Audio",
                "Badge",
                "Cache",
                "Esplorazione",
                "IT",
                "Informazioni",
                "Lettore",
                "Riproduzione",
                "Sottotitoli",
                "VISIONE",
            ],
        ),
        (
            "tab3",
            3,
            &[
                "APP",
                "ASPETTO E STILE",
                "Account",
                "Audio",
                "Badge",
                "Cache",
                "Esplorazione",
                "IT",
                "Informazioni",
                "Lettore",
                "Riproduzione",
                "Sottotitoli",
                "VISIONE",
            ],
        ),
        (
            "tab4_off",
            4,
            &[
                "20",
                "3",
                "APP",
                "ASPETTO E STILE",
                "Account",
                "Audio",
                "Badge",
                "Cache",
                "Cataloghi con numeroni Top 10",
                "Disattivato",
                "Entrambi",
                "Esplorazione",
                "Fonte della ricerca",
                "Generi esclusi: 0",
                "Informazioni",
                "Lettore",
                "Lingue originali escluse: 12",
                "Mentre scrivi, StreamFast cerca nei tuoi cataloghi AIOStreams e su TMDB.",
                "Nascondi i film mai usciti in Italia",
                "Nascondi i titoli non ancora usciti",
                "Numero minimo di voti",
                "Popolarità minima su TMDB",
                "Qualsiasi",
                "Questi filtri valgono solo per i titoli trovati su TMDB, non per quelli dei tuoi cataloghi.",
                "Ricerca su TMDB",
                "Ripristina i valori di partenza",
                "Riproduzione",
                "Scegli",
                "Sottotitoli",
                "Tra voti e popolarità basta raggiungere un minimo: per contare solo i voti, metti la popolarità su Qualsiasi.",
                "Uscito dal",
                "Uscito fino al",
                "VISIONE",
                "Voto medio minimo",
            ],
        ),
        (
            "tab4_manual",
            4,
            &[
                "20",
                "3",
                "APP",
                "ASPETTO E STILE",
                "Account",
                "Anime",
                "Audio",
                "Badge",
                "Cache",
                "Cataloghi con numeroni Top 10",
                "Entrambi",
                "Esplorazione",
                "Film",
                "Fonte della ricerca",
                "Generi esclusi: 0",
                "Informazioni",
                "Lettore",
                "Lingue originali escluse: 12",
                "Manuale",
                "Mentre scrivi, StreamFast cerca nei tuoi cataloghi AIOStreams e su TMDB.",
                "Nascondi i film mai usciti in Italia",
                "Nascondi i titoli non ancora usciti",
                "Numero minimo di voti",
                "Popolarità minima su TMDB",
                "Qualsiasi",
                "Questi filtri valgono solo per i titoli trovati su TMDB, non per quelli dei tuoi cataloghi.",
                "Ricerca su TMDB",
                "Ripristina i valori di partenza",
                "Riproduzione",
                "Scegli",
                "Serie",
                "Sottotitoli",
                "Tra voti e popolarità basta raggiungere un minimo: per contare solo i voti, metti la popolarità su Qualsiasi.",
                "Uscito dal",
                "Uscito fino al",
                "VISIONE",
                "Voto medio minimo",
            ],
        ),
        (
            "tab4_aio",
            4,
            &[
                "APP",
                "ASPETTO E STILE",
                "Account",
                "Audio",
                "Badge",
                "Cache",
                "Cataloghi con numeroni Top 10",
                "Disattivato",
                "Esplorazione",
                "Fonte della ricerca",
                "Informazioni",
                "Lettore",
                "Mentre scrivi, StreamFast cerca solo nei tuoi cataloghi AIOStreams.",
                "Riproduzione",
                "Solo AIOStreams",
                "Sottotitoli",
                "VISIONE",
            ],
        ),
        (
            "tab5",
            5,
            &[
                "APP",
                "ASPETTO E STILE",
                "Account",
                "Audio",
                "Badge",
                "Cache",
                "Cambia profilo",
                "Disconnetti",
                "Esplorazione",
                "Informazioni",
                "Lettore",
                "Profilo attivo: Profilo Uno",
                "Riproduzione",
                "Sottotitoli",
                "VISIONE",
            ],
        ),
        (
            "tab6",
            6,
            &[
                "APP",
                "ASPETTO E STILE",
                "Account",
                "Audio",
                "Badge",
                "Cache",
                "Esplorazione",
                "Informazioni",
                "Lettore",
                "Riproduzione",
                "Sottotitoli",
                "Svuota cache",
                "VISIONE",
            ],
        ),
        (
            "tab7",
            7,
            &[
                "APP",
                "ASPETTO E STILE",
                "Account",
                "Aggiorna v9.9.9",
                "Aggiornamento pronto",
                "Audio",
                "Badge",
                "Backend: mock",
                "Cache",
                "Cerca aggiornamenti",
                "Chiave TMDB: non ancora letta dalla tua istanza.",
                "Esplorazione",
                "Informazioni",
                "Lettore",
                "Questa applicazione usa TMDB e le API di TMDB, ma non è sostenuta, certificata o in altro modo approvata da TMDB.",
                "Riproduzione",
                "Serve a trovare loghi, sfondi e immagini degli episodi quando la tua istanza non li ha, e a cercare titoli su TMDB mentre scrivi.",
                "Server: https://esempio.test",
                "Si mette nella configurazione della tua istanza AIOStreams: menu Services, scheda TMDB, campo \"TMDB API Key\" oppure \"TMDB Read Access Token\". Salva e riapri StreamFast. La chiave si crea dal proprio account su themoviedb.org, nelle impostazioni, alla voce API.",
                "Sottotitoli",
                "StreamFast la tiene solo in memoria e non la salva sul computer.",
                "This application uses TMDB and the TMDB APIs but is not endorsed, certified, or otherwise approved by TMDB.",
                "VISIONE",
                concat!("Versione: ", env!("CARGO_PKG_VERSION")),
            ],
        ),
        (
            "tab8",
            8,
            &[
                "4K UHD",
                "61.2 GB",
                "APP",
                "ASPETTO E STILE",
                "Account",
                "Audio",
                "Badge",
                "Badge delle versioni",
                "Cache",
                "Canali",
                "Codec",
                "DOLBY VISION",
                "Dimensione",
                "EN",
                "Esempio",
                "Esplorazione",
                "Etichette sui poster",
                "HDR",
                "HDR10",
                "IT",
                "Informazioni",
                "Lettore",
                "Lingue",
                "Lingue audio: tutte",
                "Lingue dei sottotitoli: tutte",
                "Lingue nei badge",
                "Mostra tutti",
                "Riproduzione",
                "Risoluzione",
                "SUB EN",
                "SUB IT",
                "Scegli",
                "Scegli quali badge vedere accanto a ogni versione. Quelli nascosti si trovano comunque scrivendoli nel filtro.",
                "Scegli quali lingue vedere accanto a ogni versione. Quelle nascoste si trovano comunque scrivendole nel filtro.",
                "Scelta iniziale",
                "Servizio",
                "Sottotitoli",
                "Sorgente",
                "Una scritta sul poster segnala le nuove uscite, i nuovi episodi e i registi e gli attori che conosci già.",
                "VISIONE",
            ],
        ),
    ]
}

fn content_viewport_center(out: &egui::FullOutput, sidebar_texts: &[&str]) -> Option<Pos2> {
    fn walk(
        shape: &egui::epaint::Shape,
        clip: Rect,
        sidebar: &[&str],
        out: &mut Vec<Rect>,
    ) {
        match shape {
            egui::epaint::Shape::Text(t) => {
                let text = t.galley.job.text.as_str();
                if !text.is_empty() && text != "Impostazioni" && !sidebar.contains(&text) {
                    out.push(clip);
                }
            }
            egui::epaint::Shape::Vec(v) => {
                for inner in v {
                    walk(inner, clip, sidebar, out);
                }
            }
            _ => {}
        }
    }
    let mut clips = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, cs.clip_rect, sidebar_texts, &mut clips);
    }
    clips.sort_by(|a, b| {
        (b.width() * b.height()).total_cmp(&(a.width() * a.height()))
    });
    clips.first().map(|clip| clip.center())
}

fn collect_painted_texts_scrolling(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    let add = |out: &egui::FullOutput, set: &mut BTreeSet<String>| {
        let (_, texts) = collect_output(out);
        for t in texts {
            if !t.text.is_empty() {
                set.insert(t.text);
            }
        }
    };
    let out = run_settled_frame(ctx, size, |ctx| app.render_settings_modal(ctx));
    add(&out, &mut set);
    let sidebar_texts = [
        "VISIONE",
        "ASPETTO E STILE",
        "APP",
        "Riproduzione",
        "Lettore",
        "Audio",
        "Badge",
        "Sottotitoli",
        "Esplorazione",
        "Account",
        "Cache",
        "Informazioni",
    ];
    let pointer = content_viewport_center(&out, &sidebar_texts)
        .unwrap_or_else(|| Pos2::new(size.x * 0.5, size.y * 0.5));
    let out = run_frame(
        ctx,
        size,
        vec![egui::Event::PointerMoved(pointer)],
        |ctx| app.render_settings_modal(ctx),
    );
    add(&out, &mut set);
    for _ in 0..40 {
        let out = run_frame(
            ctx,
            size,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -40.0),
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_settings_modal(ctx),
        );
        add(&out, &mut set);
        for _ in 0..3 {
            let out = run_frame(ctx, size, vec![], |ctx| app.render_settings_modal(ctx));
            add(&out, &mut set);
        }
    }
    set
}

#[test]
fn test_every_section_keeps_its_texts() {
    let size = Vec2::new(1000.0, 700.0);
    let mut failures = Vec::new();
    for (name, tab, expected) in b_scenarios() {
        let ctx = settings_ctx();
        let mut app = make_b_app(name, tab);
        let mut actual = collect_painted_texts_scrolling(&mut app, &ctx, size);
        // The page title is the only text the move may add.
        actual.remove("Impostazioni");
        let expected: BTreeSet<String> = expected.iter().map(|s| s.to_string()).collect();
        if actual != expected {
            failures.push(format!(
                "{name} (tab {tab}):\n  expected {expected:?}\n  got      {actual:?}"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "settings section texts changed:\n{}",
        failures.join("\n")
    );
}

const SIDEBAR_TEXTS: [&str; 12] = [
    "VISIONE",
    "ASPETTO E STILE",
    "APP",
    "Riproduzione",
    "Lettore",
    "Audio",
    "Badge",
    "Sottotitoli",
    "Esplorazione",
    "Account",
    "Cache",
    "Informazioni",
];

fn content_column(size: Vec2) -> (f32, f32) {
    let pad = theme::page_padding(size.x);
    let compact = theme::is_compact(size.x);
    let sidebar_w = if compact {
        theme::SETTINGS_SIDEBAR_W_COMPACT
    } else {
        theme::SETTINGS_SIDEBAR_W
    };
    let gap = if compact {
        theme::SETTINGS_GAP_COMPACT
    } else {
        theme::SETTINGS_GAP
    };
    let left = pad + sidebar_w + gap;
    let width = theme::SETTINGS_TEXT_W.min((size.x - pad - left).max(0.0));
    (left, width)
}

fn rich_settings_app() -> StreamFastApp {
    let mut app = b_app();
    app.top10_mode = "manual".into();
    app.update_status = Some("Aggiornamento pronto".into());
    app.available_update = Some(UpdateInfo {
        version: "9.9.9".into(),
        download_url: "https://esempio.test/dl".into(),
        asset_name: "StreamFast.exe".into(),
        digest: None,
    });
    app.show_settings_modal = true;
    app
}

fn click_pos(
    ctx: &egui::Context,
    size: Vec2,
    pos: Pos2,
    mut render: impl FnMut(&egui::Context),
) {
    let _ = run_frame(ctx, size, vec![egui::Event::PointerMoved(pos)], &mut render);
    for pressed in [true, false] {
        let _ = run_frame(
            ctx,
            size,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut render,
        );
    }
}

#[test]
fn test_page_geometry_at_three_sizes_and_all_tabs() {
    let ctx = settings_ctx();
    let mut app = rich_settings_app();
    let sizes = [
        Vec2::new(900.0, 560.0),
        Vec2::new(1240.0, 760.0),
        Vec2::new(1920.0, 1080.0),
        Vec2::new(900.0, 560.0),
        Vec2::new(1920.0, 1080.0),
    ];
    for (pass, size) in sizes.into_iter().enumerate() {
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        let (content_left, _) = content_column(size);
        for tab in 0..=8usize {
            app.show_settings_modal = true;
            app.settings_tab = tab;
            let out = run_settled_frame(&ctx, size, |ctx| app.render_settings_modal(ctx));
            let (rects, texts) = collect_output(&out);
            let full_bg = rects.iter().any(|r| {
                r.fill == theme::BG
                    && (r.rect.min - screen.min).length() <= 0.5
                    && (r.rect.max - screen.max).length() <= 0.5
            });
            assert!(
                full_bg,
                "pass {pass} size {size:?} tab {tab}: page does not paint a theme::BG rectangle over the whole window"
            );
            for t in &texts {
                assert!(
                    t.rect.min.x >= screen.left() - 0.5
                        && t.rect.max.x <= screen.right() + 0.5,
                    "pass {pass} size {size:?} tab {tab}: text {:?} leaves the window horizontally: {:?}",
                    t.text,
                    t.rect
                );
                let is_header = t.text == "Impostazioni";
                let is_sidebar = SIDEBAR_TEXTS.contains(&t.text.as_str())
                    && t.rect.min.x < content_left - 0.5;
                if !is_header && !is_sidebar {
                    assert!(
                        t.rect.min.x >= content_left - 0.5,
                        "pass {pass} size {size:?} tab {tab}: content text {:?} starts left of the content column {content_left}: {:?}",
                        t.text,
                        t.rect
                    );
                }
                if t.rect.min.x >= content_left - 0.5 {
                    assert!(
                        t.rect.width() <= theme::SETTINGS_TEXT_W + 0.5,
                        "pass {pass} size {size:?} tab {tab}: content text {:?} is wider than {}: width {} at {:?}",
                        t.text,
                        theme::SETTINGS_TEXT_W,
                        t.rect.width(),
                        t.rect
                    );
                }
            }
        }
    }
}

fn take_scroll_clip(
    out: &egui::FullOutput,
    scroll_top: f32,
    content_left: f32,
    screen: Rect,
) -> Vec<Rect> {
    let mut clips = Vec::new();
    for cs in &out.shapes {
        let clip = cs.clip_rect;
        if clip.min.y >= scroll_top - 4.0
            && clip.min.y <= scroll_top + 0.5
            && clip.min.x >= content_left - theme::SETTINGS_CONTENT_INSET - 4.0
            && clip.min.x <= content_left + 0.5
            && clip.max.x <= screen.right() + 0.5
            && clip.max.y <= screen.bottom() + 0.5
        {
            clips.push(clip);
        }
    }
    clips
}

fn check_scrolled_drawing(
    out: &egui::FullOutput,
    scroll_top: f32,
    content_left: f32,
    screen: Rect,
    saw_crossing: &mut bool,
) {
    let clips = take_scroll_clip(out, scroll_top, content_left, screen);
    for cs in &out.shapes {
        if !clips.iter().any(|c| {
            (*c).min.x == cs.clip_rect.min.x
                && (*c).min.y == cs.clip_rect.min.y
                && (*c).max.x == cs.clip_rect.max.x
                && (*c).max.y == cs.clip_rect.max.y
        }) {
            continue;
        }
        let mut leaves = Vec::new();
        clipped_leaves(&cs.shape, cs.clip_rect, &mut leaves);
        for (shape, clip) in leaves {
            let raw = shape.visual_bounding_rect();
            let drawn = raw.intersect(clip);
            if drawn.width() <= 0.5 || drawn.height() <= 0.5 {
                continue;
            }
            if raw.min.y < scroll_top - 0.5 && raw.max.y > scroll_top + 0.5 {
                *saw_crossing = true;
            }
            assert!(
                drawn.min.y >= scroll_top - 0.5,
                "scrolled shape draws above the scroll viewport top {scroll_top}: drawn {:?}, clip {:?}",
                drawn,
                clip
            );
        }
    }
}

#[test]
fn test_scrolling_draws_nothing_over_header_or_section_name() {
    for size in settings_sizes() {
        let ctx = settings_ctx();
        let (content_left, _) = content_column(size);
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        let mut app = app_with_36_catalogs();
        let out = run_settled_frame(&ctx, size, |ctx| app.render_settings_modal(ctx));
        let (_, texts) = collect_output(&out);
        let section = texts
            .iter()
            .find(|t| t.text == "Esplorazione" && t.rect.min.x >= content_left - 0.5)
            .expect("section name must be painted")
            .rect;
        let scroll_top = section.max.y + theme::WINDOW_TITLE_GAP;
        let mut saw_crossing = false;
        check_scrolled_drawing(&out, scroll_top, content_left, screen, &mut saw_crossing);
        let pointer = Pos2::new(
            (content_left - theme::SETTINGS_CONTENT_INSET + screen.right()) * 0.5,
            (scroll_top + screen.bottom()) * 0.5,
        );
        let out = run_frame(
            &ctx,
            size,
            vec![egui::Event::PointerMoved(pointer)],
            |ctx| app.render_settings_modal(ctx),
        );
        check_scrolled_drawing(&out, scroll_top, content_left, screen, &mut saw_crossing);
        for _ in 0..30 {
            let out = run_frame(
                &ctx,
                size,
                vec![egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -40.0),
                    modifiers: egui::Modifiers::NONE,
                }],
                |ctx| app.render_settings_modal(ctx),
            );
            check_scrolled_drawing(&out, scroll_top, content_left, screen, &mut saw_crossing);
            for _ in 0..8 {
                let out = run_frame(&ctx, size, vec![], |ctx| app.render_settings_modal(ctx));
                check_scrolled_drawing(
                    &out,
                    scroll_top,
                    content_left,
                    screen,
                    &mut saw_crossing,
                );
            }
        }
        assert!(
            saw_crossing,
            "at {size:?}: no catalog row crossed the scroll top edge while scrolling"
        );
    }
}

#[test]
fn test_escape_closes_dropdown_then_page_and_section_change_clears_dropdown() {
    let size = Vec2::new(1000.0, 700.0);
    let ctx = settings_ctx();
    let mut app = b_app();
    app.show_settings_modal = true;
    app.settings_tab = 2;
    let _ = run_settled_frame(&ctx, size, |ctx| app.render_settings_modal(ctx));
    click_text(&ctx, size, "IT", |ctx| app.render_settings_modal(ctx));
    let _ = run_settled_frame(&ctx, size, |ctx| app.render_settings_modal(ctx));
    assert!(
        ctx.memory(|m| m.any_popup_open()),
        "audio select popup did not open"
    );
    let _ = run_frame(
        &ctx,
        size,
        vec![key_event(egui::Key::Escape)],
        |ctx| app.render_settings_modal(ctx),
    );
    assert!(
        !ctx.memory(|m| m.any_popup_open()),
        "first Esc must close the drop-down"
    );
    assert!(
        app.show_settings_modal,
        "first Esc must not close the page while a drop-down was open"
    );
    let _ = run_frame(
        &ctx,
        size,
        vec![key_event(egui::Key::Escape)],
        |ctx| app.render_settings_modal(ctx),
    );
    assert!(
        !app.show_settings_modal,
        "second Esc must close the page"
    );

    // A drop-down closed by changing section must not swallow the next Esc.
    let mut app = b_app();
    app.show_settings_modal = true;
    app.settings_tab = 2;
    let _ = run_settled_frame(&ctx, size, |ctx| app.render_settings_modal(ctx));
    click_text(&ctx, size, "IT", |ctx| app.render_settings_modal(ctx));
    let _ = run_settled_frame(&ctx, size, |ctx| app.render_settings_modal(ctx));
    assert!(ctx.memory(|m| m.any_popup_open()), "popup did not open");
    click_text(&ctx, size, "Cache", |ctx| app.render_settings_modal(ctx));
    let _ = run_settled_frame(&ctx, size, |ctx| app.render_settings_modal(ctx));
    assert_eq!(app.settings_tab, 6, "sidebar click must change section");
    assert!(
        !ctx.memory(|m| m.any_popup_open()),
        "changing section must close the drop-down"
    );
    let _ = run_frame(
        &ctx,
        size,
        vec![key_event(egui::Key::Escape)],
        |ctx| app.render_settings_modal(ctx),
    );
    assert!(
        !app.show_settings_modal,
        "one Esc after a section change must close the page"
    );
}

fn home_markers(out: &egui::FullOutput) -> Vec<(String, Pos2)> {
    let (_, texts) = collect_output(out);
    let wanted: Vec<String> = (1..=5)
        .flat_map(|i| [format!("Catalogo {i}"), format!("Film c{i}")])
        .collect();
    let mut seen = BTreeSet::new();
    let mut markers = Vec::new();
    for t in texts {
        if wanted.contains(&t.text) && seen.insert(t.text.clone()) {
            markers.push((t.text, t.rect.min));
        }
    }
    markers
}

#[test]
fn test_closing_settings_keeps_catalog_home_and_scroll() {
    let size = Vec2::new(1000.0, 700.0);
    let ctx = settings_ctx();
    let mut rows = Vec::new();
    for ci in ["c0", "c1", "c2", "c3", "c4", "c5"] {
        rows.push((
            ci,
            vec![CatalogItem {
                id: format!("film_{ci}"),
                media_type: "movie".into(),
                name: format!("Film {ci}"),
                ..Default::default()
            }],
        ));
    }
    let catalogs = vec![
        ("c0", "Catalogo 0"),
        ("c1", "Catalogo 1"),
        ("c2", "Catalogo 2"),
        ("c3", "Catalogo 3"),
        ("c4", "Catalogo 4"),
        ("c5", "Catalogo 5"),
    ];
    let mut app = make_home_app(catalogs, rows);
    let out = run_settled_frame(&ctx, size, |ctx| app.draw_frame(ctx));
    let before_scroll = home_markers(&out);
    let _ = run_frame(
        &ctx,
        size,
        vec![egui::Event::PointerMoved(Pos2::new(size.x * 0.5, size.y * 0.6))],
        |ctx| app.draw_frame(ctx),
    );
    for _ in 0..8 {
        let _ = run_frame(
            &ctx,
            size,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -60.0),
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.draw_frame(ctx),
        );
        for _ in 0..3 {
            let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        }
    }
    let out = run_settled_frame(&ctx, size, |ctx| app.draw_frame(ctx));
    let markers = home_markers(&out);
    assert!(!markers.is_empty(), "no Home text visible after scrolling");
    assert!(
        markers != before_scroll,
        "Home did not scroll: markers unchanged at {markers:?}"
    );

    let check_state = |app: &mut StreamFastApp, label: &str| {
        assert_eq!(
            app.catalog_modal.as_ref().map(|m| m.0.as_str()),
            Some("c0"),
            "{label}: catalog must stay open"
        );
        assert_eq!(app.nav, NavFilter::Home, "{label}: nav changed");
        assert_eq!(app.view, View::Browse, "{label}: view changed");
        let out = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
        let now = home_markers(&out);
        for (text, pos) in &markers {
            assert!(
                now.iter().any(|(t, p)| t == text && (*p - *pos).length() <= 0.01),
                "{label}: Home text {text:?} moved from {pos:?}; now {now:?}"
            );
        }
    };

    app.catalog_modal = Some(("c0".into(), "Catalogo 0".into()));
    app.show_settings_modal = true;
    let _ = run_settled_frame(&ctx, size, |ctx| app.draw_frame(ctx));
    let _ = run_frame(
        &ctx,
        size,
        vec![key_event(egui::Key::Escape)],
        |ctx| app.draw_frame(ctx),
    );
    assert!(!app.show_settings_modal, "Esc must close settings");
    check_state(&mut app, "closed with Esc");

    app.show_settings_modal = true;
    let _ = run_settled_frame(&ctx, size, |ctx| app.draw_frame(ctx));
    let close_center = Pos2::new(
        size.x - theme::page_padding(size.x) - theme::ICON_PLAIN * 0.5,
        theme::SETTINGS_HEADER_H * 0.5,
    );
    click_pos(&ctx, size, close_center, |ctx| app.draw_frame(ctx));
    let _ = run_frame(&ctx, size, vec![], |ctx| app.draw_frame(ctx));
    assert!(
        !app.show_settings_modal,
        "close icon click must close settings"
    );
    check_state(&mut app, "closed with the icon");
}

fn has_window_surface(out: &egui::FullOutput) -> bool {
    fn walk(shape: &egui::epaint::Shape) -> bool {
        match shape {
            egui::epaint::Shape::Vec(v) => v.iter().any(walk),
            egui::epaint::Shape::Rect(r) => {
                r.fill == theme::SURFACE
                    && r.rounding == egui::Rounding::same(theme::RADIUS_WINDOW)
            }
            _ => false,
        }
    }
    out.shapes.iter().any(|cs| walk(&cs.shape))
}

#[test]
fn test_versions_window_waits_while_settings_are_open() {
    let size = Vec2::new(1000.0, 700.0);
    let ctx = settings_ctx();
    let mut app = b_app();
    app.show_settings_modal = true;
    app.show_versions_modal = true;
    let out = run_settled_frame(&ctx, size, |ctx| app.draw_frame(ctx));
    let (_, texts) = collect_output(&out);
    let version_texts: Vec<String> = texts
        .iter()
        .filter(|t| t.text == "Scegli versione" || t.text.contains("versioni"))
        .map(|t| t.text.clone())
        .collect();
    assert!(
        version_texts.is_empty(),
        "versions window painted while settings open: {version_texts:?}"
    );
    assert!(
        !has_window_surface(&out),
        "versions window surface painted while settings open"
    );
    let _ = run_frame(
        &ctx,
        size,
        vec![key_event(egui::Key::Escape)],
        |ctx| app.draw_frame(ctx),
    );
    assert!(!app.show_settings_modal, "Esc must close settings");
    assert!(app.show_versions_modal, "settings close must not drop versions");
    let out = run_settled_frame(&ctx, size, |ctx| app.draw_frame(ctx));
    let texts = painted_texts(&out);
    assert!(
        texts.iter().any(|t| t == "Scegli versione"),
        "versions window not painted after settings closed: {texts:?}"
    );
}

fn run_settings_content_frame(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    events: Vec<egui::Event>,
    changed: &mut bool,
    close: &mut bool,
) -> egui::FullOutput {
    run_frame(ctx, size, events, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let mut content_ui = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("settings_test_content")
                    .max_rect(Rect::from_min_size(
                        Pos2::new(20.0, 20.0),
                        Vec2::new(theme::SETTINGS_TEXT_W, 600.0),
                    ))
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
            );
            content_ui.spacing_mut().item_spacing.y = theme::SETTINGS_ROW_GAP;
            app.render_settings_tab_content(&mut content_ui, ctx, changed, close);
        });
    })
}

fn settle_settings_content(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    changed: &mut bool,
    close: &mut bool,
    count: usize,
) {
    for _ in 0..count {
        let _ = run_settings_content_frame(app, ctx, size, vec![], changed, close);
    }
}

fn click_settings_content(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    pos: Pos2,
    changed: &mut bool,
    close: &mut bool,
) {
    let _ = run_settings_content_frame(
        app,
        ctx,
        size,
        vec![egui::Event::PointerMoved(pos)],
        changed,
        close,
    );
    for pressed in [true, false] {
        let _ = run_settings_content_frame(
            app,
            ctx,
            size,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }],
            changed,
            close,
        );
    }
}

#[test]
fn test_language_select_reports_change_only_for_another_value() {
    let size = Vec2::new(1000.0, 700.0);
    let ctx = settings_ctx();
    let mut app = b_app();
    app.settings_tab = 2;
    assert_eq!(app.default_audio_lang, "IT");
    assert_eq!(app.mode, AppMode::MockDemo);
    let mut changed = false;
    let mut close = false;
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 6);
    let out = run_settings_content_frame(&mut app, &ctx, size, vec![], &mut changed, &mut close);
    let (_, texts) = collect_output(&out);
    let control_pos = texts
        .iter()
        .find(|t| t.text == "IT")
        .expect("selected audio language text")
        .rect
        .center();
    changed = false;
    click_settings_content(
        &mut app,
        &ctx,
        size,
        control_pos,
        &mut changed,
        &mut close,
    );
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 4);
    assert!(ctx.memory(|m| m.any_popup_open()), "select popup must open");
    let out = run_settings_content_frame(&mut app, &ctx, size, vec![], &mut changed, &mut close);
    let (_, texts) = collect_output(&out);
    let current_option = texts
        .iter()
        .filter(|t| t.text == "IT")
        .map(|t| t.rect.center())
        .find(|c| (*c - control_pos).length() > 1.0)
        .expect("current option in popup");
    changed = false;
    click_settings_content(
        &mut app,
        &ctx,
        size,
        current_option,
        &mut changed,
        &mut close,
    );
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 4);
    assert_eq!(app.default_audio_lang, "IT");
    assert!(
        !changed,
        "picking the current audio language must not report a change"
    );

    changed = false;
    click_settings_content(
        &mut app,
        &ctx,
        size,
        control_pos,
        &mut changed,
        &mut close,
    );
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 4);
    assert!(ctx.memory(|m| m.any_popup_open()), "select popup must reopen");
    let out = run_settings_content_frame(&mut app, &ctx, size, vec![], &mut changed, &mut close);
    let (_, texts) = collect_output(&out);
    let es_pos = texts
        .iter()
        .find(|t| t.text == "ES")
        .expect("ES option in popup")
        .rect
        .center();
    changed = false;
    click_settings_content(&mut app, &ctx, size, es_pos, &mut changed, &mut close);
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 4);
    assert_eq!(app.default_audio_lang, "ES");
    assert!(changed, "picking another audio language must report a change");
}

#[test]
fn test_prepare_ahead_checkbox_flips_setting_and_reports_change() {
    let size = Vec2::new(1000.0, 700.0);
    let ctx = settings_ctx();
    let mut app = b_app();
    app.settings_tab = 0;
    assert!(app.prepare_ahead);
    let mut changed = false;
    let mut close = false;
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 6);
    let out = run_settings_content_frame(&mut app, &ctx, size, vec![], &mut changed, &mut close);
    let (_, texts) = collect_output(&out);
    let pos = texts
        .iter()
        .find(|t| t.text == "Prepara i video in anticipo quando apri una scheda")
        .expect("prepare ahead label")
        .rect
        .center();
    changed = false;
    click_settings_content(&mut app, &ctx, size, pos, &mut changed, &mut close);
    assert!(!app.prepare_ahead, "click must turn prepare ahead off");
    assert!(changed, "turning prepare ahead off must report a change");
}

fn content_text_set(app: &mut StreamFastApp, ctx: &egui::Context, size: Vec2) -> BTreeSet<String> {
    let mut changed = false;
    let mut close = false;
    let out = run_settings_content_frame(app, ctx, size, vec![], &mut changed, &mut close);
    let (_, texts) = collect_output(&out);
    texts.into_iter().map(|t| t.text).collect()
}

fn content_text_center(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    wanted: &str,
) -> Pos2 {
    let mut changed = false;
    let mut close = false;
    let out = run_settings_content_frame(app, ctx, size, vec![], &mut changed, &mut close);
    let (_, texts) = collect_output(&out);
    texts
        .iter()
        .find(|t| t.text == wanted)
        .unwrap_or_else(|| panic!("text {wanted:?} not painted in settings content"))
        .rect
        .center()
}

/// Centers of every painted `wanted` text, top to bottom.
fn content_text_centers(
    app: &mut StreamFastApp,
    ctx: &egui::Context,
    size: Vec2,
    wanted: &str,
) -> Vec<Pos2> {
    let mut changed = false;
    let mut close = false;
    let out = run_settings_content_frame(app, ctx, size, vec![], &mut changed, &mut close);
    let (_, texts) = collect_output(&out);
    let mut centers: Vec<Pos2> = texts
        .iter()
        .filter(|t| t.text == wanted)
        .map(|t| t.rect.center())
        .collect();
    centers.sort_by(|a, b| a.y.total_cmp(&b.y));
    centers
}

#[test]
fn test_badge_settings_checkboxes_flip_only_selected_group_and_update_example() {
    let size = Vec2::new(1000.0, 700.0);
    let ctx = settings_ctx();
    for group in BadgeGroup::ALL {
        let mut app = b_app();
        app.settings_tab = 8;
        let mut changed = false;
        let mut close = false;
        settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 6);
        let before = app.badge_prefs;
        let before_texts = content_text_set(&mut app, &ctx, size);
        let pos = content_text_center(&mut app, &ctx, size, group.label());
        changed = false;
        click_settings_content(&mut app, &ctx, size, pos, &mut changed, &mut close);
        assert!(changed, "clicking {} must report a change", group.label());
        for other in BadgeGroup::ALL {
            let expected = if other == group {
                !before.shows(group)
            } else {
                before.shows(other)
            };
            assert_eq!(
                app.badge_prefs.shows(other),
                expected,
                "clicking {} changed group {other:?}",
                group.label()
            );
        }
        let after_texts = content_text_set(&mut app, &ctx, size);
        assert_ne!(
            after_texts, before_texts,
            "clicking {} must change the example texts",
            group.label()
        );
    }
}

#[test]
fn test_badge_settings_buttons_reset_all_and_empty_example_message() {
    let size = Vec2::new(1000.0, 700.0);
    let ctx = settings_ctx();
    let mut app = b_app();
    app.settings_tab = 8;
    let mut changed = false;
    let mut close = false;
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 6);
    assert_eq!(app.badge_prefs, BadgePrefs::default());

    let all_pos = content_text_center(&mut app, &ctx, size, "Mostra tutti");
    changed = false;
    click_settings_content(&mut app, &ctx, size, all_pos, &mut changed, &mut close);
    assert_eq!(app.badge_prefs, BadgePrefs::all());
    assert!(changed, "Mostra tutti must report a change");
    changed = false;
    click_settings_content(&mut app, &ctx, size, all_pos, &mut changed, &mut close);
    assert_eq!(app.badge_prefs, BadgePrefs::all());
    assert!(!changed, "a second Mostra tutti click must report no change");

    let initial_pos = content_text_center(&mut app, &ctx, size, "Scelta iniziale");
    changed = false;
    click_settings_content(&mut app, &ctx, size, initial_pos, &mut changed, &mut close);
    assert_eq!(app.badge_prefs, BadgePrefs::default());
    assert!(changed, "Scelta iniziale must report a change");
    changed = false;
    click_settings_content(&mut app, &ctx, size, initial_pos, &mut changed, &mut close);
    assert_eq!(app.badge_prefs, BadgePrefs::default());
    assert!(!changed, "a second Scelta iniziale click must report no change");

    for label in ["Lingue", "Sottotitoli", "Risoluzione", "HDR", "Dimensione"] {
        let pos = content_text_center(&mut app, &ctx, size, label);
        changed = false;
        click_settings_content(&mut app, &ctx, size, pos, &mut changed, &mut close);
        assert!(changed, "{label} must turn off");
    }
    let mut none = BadgePrefs::all();
    for group in BadgeGroup::ALL {
        *none.group_mut(group) = false;
    }
    assert_eq!(app.badge_prefs, none, "all groups must be off");
    let texts = content_text_set(&mut app, &ctx, size);
    assert!(
        texts.contains("Nessun badge: resta solo il nome della versione."),
        "empty example message not painted: {texts:?}"
    );
}

#[test]
fn test_badge_settings_choice_survives_saving_and_loading() {
    let size = Vec2::new(1000.0, 700.0);
    let ctx = settings_ctx();
    let mut app = b_app();
    app.settings_tab = 8;
    let mut changed = false;
    let mut close = false;
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 6);
    let pos = content_text_center(&mut app, &ctx, size, "Sorgente");
    changed = false;
    click_settings_content(&mut app, &ctx, size, pos, &mut changed, &mut close);
    assert!(changed, "turning Sorgente on must report a change");
    assert!(app.badge_prefs.source);
    assert_ne!(app.badge_prefs, BadgePrefs::default());

    let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("sf_t6c2_badge_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.json");
    crate::config::save_config_at(&path, &app.current_config()).unwrap();
    let loaded = crate::config::load_config_at(&path).expect("saved config should load");
    assert_eq!(loaded.badge_prefs, app.badge_prefs);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_badge_settings_last_example_badge_reachable_at_narrow_window() {
    let size = Vec2::new(900.0, 560.0);
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let ctx = settings_ctx();
    let mut app = b_app();
    app.show_settings_modal = true;
    app.settings_tab = 8;
    app.badge_prefs = BadgePrefs::all();
    let (content_left, _) = content_column(size);
    let last_text = example_badges(&BadgeLanguages::default())
        .last()
        .expect("example has badges")
        .label();
    let find_last = |out: &egui::FullOutput| -> Option<Rect> {
        painted_text_with_clips(out, &last_text)
            .into_iter()
            .find(|(rect, clip)| {
                rect.min.x >= content_left - 0.5
                    && rect_inside_clip(*rect, *clip)
                    && rect.min.y >= screen.top() - 0.5
                    && rect.max.y <= screen.bottom() + 0.5
                    && rect.max.x <= screen.right() + 0.5
            })
            .map(|(rect, _)| rect)
    };
    let _ = run_settled_frame(&ctx, size, |ctx| app.render_settings_modal(ctx));
    let pointer = Pos2::new(
        (content_left + screen.right()) * 0.5,
        (theme::SETTINGS_HEADER_H + screen.bottom()) * 0.5,
    );
    let mut out = run_frame(&ctx, size, vec![egui::Event::PointerMoved(pointer)], |ctx| {
        app.render_settings_modal(ctx)
    });
    let mut found = find_last(&out);
    for _ in 0..120 {
        if found.is_some() {
            break;
        }
        out = run_frame(
            &ctx,
            size,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -40.0),
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_settings_modal(ctx),
        );
        found = find_last(&out);
        for _ in 0..3 {
            if found.is_some() {
                break;
            }
            out = run_frame(&ctx, size, vec![], |ctx| app.render_settings_modal(ctx));
            found = find_last(&out);
        }
    }
    let rect = found.unwrap_or_else(|| {
        panic!("the last example badge {last_text:?} was never wholly inside the window while scrolling")
    });
    assert!(
        rect.min.y >= screen.top() - 0.5 && rect.max.y <= screen.bottom() + 0.5,
        "last example badge {last_text:?} not wholly inside the window: {rect:?}"
    );
}

#[test]
fn test_badge_language_rows_start_all_shown_and_lists_closed() {
    let size = Vec2::new(1000.0, 1200.0);
    let ctx = settings_ctx();
    let mut app = b_app();
    app.settings_tab = 8;
    assert!(!app.badge_audio_open && !app.badge_subtitles_open);
    let texts = content_text_set(&mut app, &ctx, size);
    for wanted in ["Lingue audio: tutte", "Lingue dei sottotitoli: tutte"] {
        assert!(
            texts.contains(wanted),
            "row {wanted:?} not painted: {texts:?}"
        );
    }
    for closed in ["Nessuna", "Tutte", "Italiano"] {
        assert!(
            !texts.contains(closed),
            "a closed list painted {closed:?}: {texts:?}"
        );
    }
}

#[test]
fn test_badge_language_audio_list_toggles_one_choice_and_shows_count() {
    let size = Vec2::new(1000.0, 2000.0);
    let ctx = settings_ctx();
    let mut app = b_app();
    app.settings_tab = 8;
    let mut changed = false;
    let mut close = false;
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 6);
    let scegli = content_text_centers(&mut app, &ctx, size, "Scegli");
    assert_eq!(scegli.len(), 2, "one Scegli button per language row");
    changed = false;
    click_settings_content(&mut app, &ctx, size, scegli[0], &mut changed, &mut close);
    assert!(app.badge_audio_open, "the first Scegli must open the audio list");
    assert!(!app.badge_subtitles_open, "opening audio must leave subtitles closed");
    assert!(!changed, "opening a list changes no choice");
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 4);

    let total = language_choices(LanguageList::Audio).len();
    let italian = content_text_center(&mut app, &ctx, size, "Italiano");
    changed = false;
    click_settings_content(&mut app, &ctx, size, italian, &mut changed, &mut close);
    assert_eq!(
        app.badge_languages.hidden_audio,
        BTreeSet::from(["IT".to_string()]),
        "clicking Italiano must hide IT in audio only"
    );
    assert!(app.badge_languages.hidden_subtitles.is_empty());
    assert!(changed, "hiding a language must report a change");
    let texts = content_text_set(&mut app, &ctx, size);
    let row = format!("Lingue audio: {} di {}", total - 1, total);
    assert!(texts.contains(&row), "row {row:?} not painted: {texts:?}");

    let italian = content_text_center(&mut app, &ctx, size, "Italiano");
    changed = false;
    click_settings_content(&mut app, &ctx, size, italian, &mut changed, &mut close);
    assert!(app.badge_languages.hidden_audio.is_empty(), "the second click must show IT again");
    assert!(changed, "showing Italiano again must report a change");
    let texts = content_text_set(&mut app, &ctx, size);
    assert!(
        texts.contains("Lingue audio: tutte"),
        "row must go back to tutte: {texts:?}"
    );
}

#[test]
fn test_badge_language_both_lists_open_subtitles_click_leaves_audio() {
    let size = Vec2::new(1000.0, 2600.0);
    let ctx = settings_ctx();
    let mut app = b_app();
    app.settings_tab = 8;
    app.badge_audio_open = true;
    app.badge_subtitles_open = true;
    let mut changed = false;
    let mut close = false;
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 6);

    let italian = content_text_centers(&mut app, &ctx, size, "Italiano");
    assert_eq!(italian.len(), 2, "Italiano must be painted in both open lists");
    assert!(italian[1].y > italian[0].y, "audio grid must sit above the subtitles grid");
    let total = language_choices(LanguageList::Subtitles).len();
    changed = false;
    click_settings_content(&mut app, &ctx, size, italian[1], &mut changed, &mut close);
    assert!(
        app.badge_languages.hidden_audio.is_empty(),
        "clicking Italiano in the subtitles list changed the audio choice"
    );
    assert_eq!(
        app.badge_languages.hidden_subtitles,
        BTreeSet::from(["IT".to_string()]),
        "clicking Italiano must hide IT in subtitles only"
    );
    assert!(changed, "hiding a subtitle language must report a change");
    let texts = content_text_set(&mut app, &ctx, size);
    let row = format!("Lingue dei sottotitoli: {} di {}", total - 1, total);
    assert!(texts.contains(&row), "row {row:?} not painted: {texts:?}");
    assert!(
        texts.contains("Lingue audio: tutte"),
        "the audio row must stay tutte: {texts:?}"
    );

    let italian = content_text_centers(&mut app, &ctx, size, "Italiano");
    assert_eq!(italian.len(), 2, "Italiano must still be painted in both open lists");
    changed = false;
    click_settings_content(&mut app, &ctx, size, italian[1], &mut changed, &mut close);
    assert!(
        app.badge_languages.hidden_subtitles.is_empty(),
        "the second click must show IT in subtitles again"
    );
    assert!(app.badge_languages.hidden_audio.is_empty());
    assert!(changed, "showing Italiano again in subtitles must report a change");
    let texts = content_text_set(&mut app, &ctx, size);
    assert!(
        texts.contains("Lingue dei sottotitoli: tutte"),
        "the subtitles row must go back to tutte: {texts:?}"
    );
}

#[test]
fn test_badge_language_nessuna_hides_example_audio_badges_and_tutte_restores() {
    let size = Vec2::new(1000.0, 2000.0);
    let ctx = settings_ctx();
    let mut app = b_app();
    app.settings_tab = 8;
    let mut changed = false;
    let mut close = false;
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 6);
    let scegli = content_text_centers(&mut app, &ctx, size, "Scegli");
    click_settings_content(&mut app, &ctx, size, scegli[0], &mut changed, &mut close);
    assert!(app.badge_audio_open);
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 4);
    let before = content_text_set(&mut app, &ctx, size);
    for badge in ["IT", "EN", "SUB IT", "SUB EN"] {
        assert!(before.contains(badge), "example must start with {badge:?}: {before:?}");
    }

    let nessuna = content_text_center(&mut app, &ctx, size, "Nessuna");
    changed = false;
    click_settings_content(&mut app, &ctx, size, nessuna, &mut changed, &mut close);
    assert!(changed, "Nessuna must report a change");
    assert_eq!(app.badge_languages.shown_count(LanguageList::Audio), 0);
    assert!(
        app.badge_languages.hidden_subtitles.is_empty(),
        "Nessuna in audio must leave subtitles alone"
    );
    let after = content_text_set(&mut app, &ctx, size);
    assert!(
        after.contains("Lingue audio: nessuna"),
        "row must say nessuna: {after:?}"
    );
    for gone in ["IT", "EN"] {
        assert!(
            !after.contains(gone),
            "audio language badge {gone:?} must disappear from the example: {after:?}"
        );
    }
    for kept in ["SUB IT", "SUB EN"] {
        assert!(
            after.contains(kept),
            "subtitle badge {kept:?} must stay in the example: {after:?}"
        );
    }

    let nessuna = content_text_center(&mut app, &ctx, size, "Nessuna");
    changed = false;
    click_settings_content(&mut app, &ctx, size, nessuna, &mut changed, &mut close);
    assert!(!changed, "a second Nessuna click must report no change");

    let tutte = content_text_center(&mut app, &ctx, size, "Tutte");
    changed = false;
    click_settings_content(&mut app, &ctx, size, tutte, &mut changed, &mut close);
    assert!(changed, "Tutte must report a change");
    assert!(app.badge_languages.hidden_audio.is_empty());
    let restored = content_text_set(&mut app, &ctx, size);
    assert!(
        restored.contains("Lingue audio: tutte"),
        "row must go back to tutte: {restored:?}"
    );
    for badge in ["IT", "EN", "SUB IT", "SUB EN"] {
        assert!(
            restored.contains(badge),
            "example must show {badge:?} again: {restored:?}"
        );
    }
    let tutte = content_text_center(&mut app, &ctx, size, "Tutte");
    changed = false;
    click_settings_content(&mut app, &ctx, size, tutte, &mut changed, &mut close);
    assert!(!changed, "a second Tutte click must report no change");
}

#[test]
fn test_badge_settings_buttons_leave_badge_languages_unchanged() {
    let size = Vec2::new(1000.0, 700.0);
    let ctx = settings_ctx();
    let mut app = b_app();
    app.settings_tab = 8;
    app.badge_prefs = BadgePrefs::all();
    app.badge_languages.hidden_audio.insert("IT".to_string());
    app.badge_languages.hidden_subtitles.insert("FR".to_string());
    let before = app.badge_languages.clone();
    let mut changed = false;
    let mut close = false;
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 6);

    let initial_pos = content_text_center(&mut app, &ctx, size, "Scelta iniziale");
    changed = false;
    click_settings_content(&mut app, &ctx, size, initial_pos, &mut changed, &mut close);
    assert_eq!(app.badge_prefs, BadgePrefs::default());
    assert!(changed, "Scelta iniziale must report a change");
    assert_eq!(
        app.badge_languages, before,
        "Scelta iniziale must leave the badge languages alone"
    );

    let all_pos = content_text_center(&mut app, &ctx, size, "Mostra tutti");
    changed = false;
    click_settings_content(&mut app, &ctx, size, all_pos, &mut changed, &mut close);
    assert_eq!(app.badge_prefs, BadgePrefs::all());
    assert!(changed, "Mostra tutti must report a change");
    assert_eq!(
        app.badge_languages, before,
        "Mostra tutti must leave the badge languages alone"
    );
}

#[test]
fn test_badge_language_choice_survives_saving_and_loading() {
    let size = Vec2::new(1000.0, 2600.0);
    let ctx = settings_ctx();
    let mut app = b_app();
    app.settings_tab = 8;
    let mut changed = false;
    let mut close = false;
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 6);
    let scegli = content_text_centers(&mut app, &ctx, size, "Scegli");
    click_settings_content(&mut app, &ctx, size, scegli[0], &mut changed, &mut close);
    assert!(app.badge_audio_open);
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 4);
    let italian = content_text_center(&mut app, &ctx, size, "Italiano");
    click_settings_content(&mut app, &ctx, size, italian, &mut changed, &mut close);
    let scegli = content_text_centers(&mut app, &ctx, size, "Scegli");
    assert_eq!(scegli.len(), 1, "only the subtitles row must still say Scegli");
    click_settings_content(&mut app, &ctx, size, scegli[0], &mut changed, &mut close);
    assert!(app.badge_subtitles_open);
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 4);
    let italian = content_text_centers(&mut app, &ctx, size, "Italiano");
    assert_eq!(italian.len(), 2, "Italiano must be painted in both open lists");
    click_settings_content(&mut app, &ctx, size, italian[1], &mut changed, &mut close);
    assert_eq!(app.badge_languages.hidden_audio, BTreeSet::from(["IT".to_string()]));
    assert_eq!(app.badge_languages.hidden_subtitles, BTreeSet::from(["IT".to_string()]));

    let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("sf_t8c2_badge_languages_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.json");
    crate::config::save_config_at(&path, &app.current_config()).unwrap();
    let loaded = crate::config::load_config_at(&path).expect("saved config should load");
    assert_eq!(loaded.badge_languages, app.badge_languages);
    assert_eq!(loaded.badge_languages.hidden_audio, BTreeSet::from(["IT".to_string()]));
    assert_eq!(loaded.badge_languages.hidden_subtitles, BTreeSet::from(["IT".to_string()]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_badge_settings_last_example_badge_reachable_with_both_language_lists_open() {
    let size = Vec2::new(900.0, 560.0);
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let ctx = settings_ctx();
    let mut app = b_app();
    app.show_settings_modal = true;
    app.settings_tab = 8;
    app.badge_prefs = BadgePrefs::all();
    app.badge_audio_open = true;
    app.badge_subtitles_open = true;
    let (content_left, _) = content_column(size);
    let last_text = example_badges(&app.badge_languages)
        .last()
        .expect("example has badges")
        .label();
    let find_last = |out: &egui::FullOutput| -> Option<Rect> {
        painted_text_with_clips(out, &last_text)
            .into_iter()
            .find(|(rect, clip)| {
                rect.min.x >= content_left - 0.5
                    && rect_inside_clip(*rect, *clip)
                    && rect.min.y >= screen.top() - 0.5
                    && rect.max.y <= screen.bottom() + 0.5
                    && rect.max.x <= screen.right() + 0.5
            })
            .map(|(rect, _)| rect)
    };
    let _ = run_settled_frame(&ctx, size, |ctx| app.render_settings_modal(ctx));
    let pointer = Pos2::new(
        (content_left + screen.right()) * 0.5,
        (theme::SETTINGS_HEADER_H + screen.bottom()) * 0.5,
    );
    let mut out = run_frame(&ctx, size, vec![egui::Event::PointerMoved(pointer)], |ctx| {
        app.render_settings_modal(ctx)
    });
    let mut found = find_last(&out);
    for _ in 0..160 {
        if found.is_some() {
            break;
        }
        out = run_frame(
            &ctx,
            size,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -40.0),
                modifiers: egui::Modifiers::NONE,
            }],
            |ctx| app.render_settings_modal(ctx),
        );
        found = find_last(&out);
        for _ in 0..3 {
            if found.is_some() {
                break;
            }
            out = run_frame(&ctx, size, vec![], |ctx| app.render_settings_modal(ctx));
            found = find_last(&out);
        }
    }
    let rect = found.unwrap_or_else(|| {
        panic!("the last example badge {last_text:?} was never wholly inside the window while scrolling")
    });
    assert!(
        rect.min.y >= screen.top() - 0.5 && rect.max.y <= screen.bottom() + 0.5,
        "last example badge {last_text:?} not wholly inside the window: {rect:?}"
    );
}

#[test]
fn test_badge_settings_poster_labels_checkbox_only_in_section_8_and_on_by_default() {
    let size = Vec2::new(1000.0, 700.0);
    let ctx = settings_ctx();
    let mut app = b_app();
    assert!(app.poster_labels_enabled, "poster labels must be on in a new app");
    app.settings_tab = 8;
    let texts = content_text_set(&mut app, &ctx, size);
    for wanted in [
        "Etichette sui poster",
        "Una scritta sul poster segnala le nuove uscite, i nuovi episodi e i registi e gli attori che conosci già.",
        "Badge delle versioni",
    ] {
        assert!(
            texts.contains(wanted),
            "section 8 does not paint {wanted:?}: {texts:?}"
        );
    }
    app.settings_tab = 4;
    let texts = content_text_set(&mut app, &ctx, size);
    assert!(
        !texts.contains("Etichette sui poster"),
        "section 4 must not paint the poster labels check box: {texts:?}"
    );
}

#[test]
fn test_badge_settings_poster_labels_checkbox_toggles_off_and_on_alone() {
    let size = Vec2::new(1000.0, 700.0);
    let ctx = settings_ctx();
    let mut app = b_app();
    app.settings_tab = 8;
    let mut changed = false;
    let mut close = false;
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 6);
    let before = app.badge_prefs;
    let pos = content_text_center(&mut app, &ctx, size, "Etichette sui poster");
    changed = false;
    click_settings_content(&mut app, &ctx, size, pos, &mut changed, &mut close);
    assert!(!app.poster_labels_enabled, "first click must turn poster labels off");
    assert!(changed, "turning poster labels off must report a change");
    assert_eq!(app.badge_prefs, before, "poster labels click changed badge_prefs");
    changed = false;
    click_settings_content(&mut app, &ctx, size, pos, &mut changed, &mut close);
    assert!(app.poster_labels_enabled, "second click must turn poster labels on");
    assert!(changed, "turning poster labels on must report a change");
    assert_eq!(app.badge_prefs, before, "poster labels click changed badge_prefs");
}

#[test]
fn test_badge_settings_buttons_leave_poster_labels_off() {
    let size = Vec2::new(1000.0, 700.0);
    let ctx = settings_ctx();
    let mut app = b_app();
    app.settings_tab = 8;
    app.poster_labels_enabled = false;
    let mut changed = false;
    let mut close = false;
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 6);
    let all_pos = content_text_center(&mut app, &ctx, size, "Mostra tutti");
    changed = false;
    click_settings_content(&mut app, &ctx, size, all_pos, &mut changed, &mut close);
    assert_eq!(app.badge_prefs, BadgePrefs::all());
    assert!(changed, "Mostra tutti must report a change");
    assert!(!app.poster_labels_enabled, "Mostra tutti must leave poster labels off");
    let initial_pos = content_text_center(&mut app, &ctx, size, "Scelta iniziale");
    changed = false;
    click_settings_content(&mut app, &ctx, size, initial_pos, &mut changed, &mut close);
    assert_eq!(app.badge_prefs, BadgePrefs::default());
    assert!(changed, "Scelta iniziale must report a change");
    assert!(!app.poster_labels_enabled, "Scelta iniziale must leave poster labels off");
}

#[test]
fn test_badge_settings_poster_labels_choice_survives_saving_and_loading() {
    let size = Vec2::new(1000.0, 700.0);
    let ctx = settings_ctx();
    let mut app = b_app();
    app.settings_tab = 8;
    let mut changed = false;
    let mut close = false;
    settle_settings_content(&mut app, &ctx, size, &mut changed, &mut close, 6);
    let pos = content_text_center(&mut app, &ctx, size, "Etichette sui poster");
    changed = false;
    click_settings_content(&mut app, &ctx, size, pos, &mut changed, &mut close);
    assert!(!app.poster_labels_enabled);
    assert!(changed, "turning poster labels off must report a change");

    let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("sf_t3c3_poster_labels_{}", std::process::id()));
    let path = dir.join("config.json");
    crate::config::save_config_at(&path, &app.current_config()).unwrap();
    let loaded = crate::config::load_config_at(&path).expect("saved config should load");
    assert_eq!(loaded.poster_labels_enabled, Some(false));
    assert_eq!(loaded.badge_prefs, app.badge_prefs);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Starts the app in a child process: the settings folder comes from environment variables,
/// which must not change under the other tests of this process. Windows only: elsewhere the
/// folder has another name and place.
#[cfg(target_os = "windows")]
#[test]
fn test_poster_labels_setting_loads_from_saved_config_at_start() {
    const EXPECTED: &str = "STREAMFAST_TEST_POSTER_LABELS_EXPECTED";
    if let Some(expected) = std::env::var_os(EXPECTED) {
        let app = StreamFastApp::build(AppMode::Normal, None, None);
        assert_eq!(app.base_url, "https://esempio.test", "saved config not read");
        assert_eq!(app.poster_labels_enabled, expected == "on");
        return;
    }

    let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("sf_t3c3_startup_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let config_dir = dir.join("StreamFast");
    std::fs::create_dir_all(&config_dir).unwrap();
    let thread = std::thread::current();
    let test_name = thread.name().expect("test name").to_string();
    for (saved, expected) in [(r#","poster_labels_enabled":false"#, "off"), ("", "on")] {
        std::fs::write(
            config_dir.join("config.json"),
            format!(
                r#"{{"base_url":"https://esempio.test","uuid":"u1","password":"pw","active_profile_id":"p1"{saved}}}"#
            ),
        )
        .unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([test_name.as_str(), "--exact"])
            .env(EXPECTED, expected)
            .env("APPDATA", &dir)
            // Keeps the start off the real cache.
            .env_remove("LOCALAPPDATA")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && text.contains("1 passed"),
            "start with labels {expected}: {text}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
