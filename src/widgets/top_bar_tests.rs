use eframe::egui::{self, Pos2, Rect, Rounding, Vec2};

use crate::theme::*;

use super::test_kit::*;
use super::*;

const NAV: [&str; 3] = ["Home", "Film", "Serie"];

fn full_bar<'a>(search: &'a mut String, active: Option<usize>) -> TopBar<'a> {
    TopBar {
        nav: &NAV,
        active,
        search: Some(search),
        update: TopBarUpdate::Ready("1.4.0"),
        settings: true,
        profile: TopBarProfile::Name("Marco"),
        loading: false,
    }
}

fn shape_colours(shape: &egui::Shape, out: &mut Vec<egui::Color32>) {
    match shape {
        egui::Shape::Rect(r) => {
            out.push(r.fill);
            out.push(r.stroke.color);
        }
        egui::Shape::Circle(c) => {
            out.push(c.fill);
            out.push(c.stroke.color);
        }
        egui::Shape::LineSegment { stroke, .. } => {
            if let egui::epaint::ColorMode::Solid(c) = stroke.color {
                out.push(c);
            }
        }
        egui::Shape::Text(t) => {
            for s in &t.galley.job.sections {
                out.push(s.format.color);
            }
        }
        egui::Shape::Mesh(m) => {
            for v in &m.vertices {
                out.push(v.color);
            }
        }
        egui::Shape::Path(p) => {
            if let egui::epaint::ColorMode::Solid(c) = p.stroke.color {
                out.push(c);
            }
        }
        egui::Shape::Vec(v) => {
            for s in v {
                shape_colours(s, out);
            }
        }
        _ => {}
    }
}

fn is_container_rect(shape: &egui::Shape) -> bool {
    matches!(
        shape,
        egui::Shape::Rect(r)
            if r.fill == BG || r.fill == SURFACE || r.fill == SURFACE_HOVER
    )
}

#[test]
fn test_top_bar_widths_no_overlap_inside_bar_and_only_dot_accent() {
    for width in [900.0_f32, 1240.0, 1920.0] {
        for loading in [false, true] {
            let ctx = egui::Context::default();
            ctx.style_mut(|s| s.interaction.tooltip_delay = 1000.0);
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 720.0));
            let mut query = String::new();
            let mut render = |ui: &mut egui::Ui| {
                let mut bar = full_bar(&mut query, Some(0));
                bar.loading = loading;
                top_bar(ui, bar)
            };
            let (_, out) = run_ui_at(&ctx, screen, vec![], &mut render);
            let bar_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, TOP_BAR_HEIGHT));
            assert_shapes_inside(
                &out,
                bar_rect,
                &format!("top bar {width} loading {loading}"),
            );
            let shapes = clipped_shapes_of(&out);
            let brand = text_shape(&shapes, "StreamFast")
                .unwrap_or_else(|| panic!("width {width}: wordmark missing"));
            assert!(
                (brand.pos.x - page_padding(width)).abs() < 0.01,
                "width {width}: wordmark left {} not aligned with page pad {}",
                brand.pos.x,
                page_padding(width)
            );
            for name in NAV {
                assert!(
                    text_shape(&shapes, name).is_some(),
                    "width {width}: nav item {name:?} missing"
                );
            }
            // Content shapes (not full-bar or button/field backgrounds): no two texts
            // overlap, no text overlaps an icon/marker, and distinct icon/marker groups stay
            // separate (an overlap between two controls would merge their pieces).
            let mut texts: Vec<(String, Rect)> = Vec::new();
            let mut others: Vec<(String, Rect)> = Vec::new();
            for (clip, shape) in &shapes {
                if is_container_rect(shape) {
                    continue;
                }
                let vb = shape.visual_bounding_rect();
                if !vb.is_positive() {
                    continue;
                }
                let vb = vb.intersect(*clip);
                if !vb.is_positive() {
                    continue;
                }
                if matches!(shape, egui::Shape::Text(_)) {
                    texts.push((format!("{shape:?}"), vb));
                } else {
                    others.push((format!("{shape:?}"), vb));
                }
            }
            assert!(texts.len() >= 6, "width {width}: too few texts");
            for i in 0..texts.len() {
                for j in (i + 1)..texts.len() {
                    assert!(
                        !texts[i].1.intersects(texts[j].1),
                        "width {width} loading {loading}: text {:?} overlaps {:?}",
                        texts[i],
                        texts[j]
                    );
                }
                for other in &others {
                    assert!(
                        !texts[i].1.intersects(other.1),
                        "width {width} loading {loading}: text {:?} overlaps {other:?}",
                        texts[i]
                    );
                }
            }
            let mut groups: Vec<Rect> = Vec::new();
            for (_, r) in &others {
                let mut merged = *r;
                let mut i = 0;
                while i < groups.len() {
                    if groups[i].intersects(merged) {
                        merged = merged.union(groups.remove(i));
                        i = 0;
                    } else {
                        i += 1;
                    }
                }
                groups.push(merged);
            }
            let expected_groups = if loading { 5 } else { 4 };
            assert_eq!(
                groups.len(),
                expected_groups,
                "width {width} loading {loading}: icon/marker groups {groups:?}"
            );
            let mut accent_shapes = 0;
            for (_, shape) in &shapes {
                let mut colours = Vec::new();
                shape_colours(shape, &mut colours);
                if colours.iter().any(|c| *c == ACCENT) {
                    match shape {
                        egui::Shape::Circle(c) if c.radius == 3.5 && c.fill == ACCENT => {
                            accent_shapes += 1;
                        }
                        other => panic!("width {width}: ACCENT painted by {other:?}"),
                    }
                }
            }
            assert_eq!(accent_shapes, 1, "width {width}: expected one update dot");
        }
    }
}

#[test]
fn test_top_bar_tab_order_follows_left_to_right_controls() {
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.interaction.tooltip_delay = 1000.0);
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1240.0, 720.0));
    let mut query = String::new();
    let mut render = |ui: &mut egui::Ui| -> (TopBarResponse, egui::Id, Vec<egui::Id>) {
        let base = ui.id();
        let out = top_bar(ui, full_bar(&mut query, Some(0)));
        let nav_ids = (0..NAV.len())
            .map(|i| base.with(("top_bar_nav", i)))
            .collect();
        (out, base, nav_ids)
    };
    let _ = run_ui_at(&ctx, screen, vec![], &mut render);
    let mut order = Vec::new();
    for _ in 0..8 {
        let ((resp, base, nav_ids), _) =
            run_ui_at(&ctx, screen, vec![key_event(egui::Key::Tab)], &mut render);
        let focused = |id: egui::Id| ctx.memory(|m| m.has_focus(id));
        let name = if focused(base.with("top_bar_brand")) {
            "brand"
        } else if let Some(i) = nav_ids.iter().position(|id| focused(*id)) {
            ["nav0", "nav1", "nav2"][i]
        } else if resp
            .search
            .as_ref()
            .map_or(false, |r| focused(r.id))
        {
            "search"
        } else if focused(base.with("top_bar_update")) {
            "update"
        } else if focused(base.with("top_bar_settings")) {
            "settings"
        } else if resp
            .profile
            .as_ref()
            .map_or(false, |r| focused(r.id))
        {
            "profile"
        } else {
            "none"
        };
        order.push(name);
    }
    assert_eq!(
        order,
        vec![
            "brand", "nav0", "nav1", "nav2", "search", "update", "settings", "profile"
        ]
    );
}

#[test]
fn test_top_bar_label_positions_stay_put_when_active_changes() {
    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1240.0, 720.0));
    let mut by_active: Vec<Vec<f32>> = Vec::new();
    for active in [None, Some(0), Some(1), Some(2)] {
        let mut query = String::new();
        let (_, out) = run_ui_at(&ctx, screen, vec![], |ui| {
            top_bar(ui, full_bar(&mut query, active))
        });
        let shapes = clipped_shapes_of(&out);
        let xs: Vec<f32> = NAV
            .iter()
            .map(|name| text_shape(&shapes, name).expect("nav label").pos.x)
            .collect();
        by_active.push(xs);
    }
    for xs in &by_active {
        for i in 0..NAV.len() {
            assert!(
                (xs[i] - by_active[0][i]).abs() < 0.01,
                "label {i} moved: {xs:?} vs {:?}",
                by_active[0]
            );
        }
    }
}

fn response_for_click(pos: Pos2) -> TopBarResponse {
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.interaction.tooltip_delay = 1000.0);
    let mut query = String::new();
    click_at(&ctx, pos, |ui| {
        top_bar(ui, full_bar(&mut query, Some(0)))
    })
}

#[test]
fn test_top_bar_each_click_reported_in_its_own_field_only() {
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.interaction.tooltip_delay = 1000.0);
    let mut query = String::new();
    let (_, out) = run_ui(&ctx, vec![], |ui| {
        top_bar(ui, full_bar(&mut query, Some(0)))
    });
    let shapes = clipped_shapes_of(&out);
    let brand_pos = text_shape(&shapes, "StreamFast").unwrap().visual_bounding_rect().center();
    let nav_pos = text_shape(&shapes, "Film").unwrap().visual_bounding_rect().center();
    let update_pos = text_shape(&shapes, "Aggiorna v1.4.0").unwrap().visual_bounding_rect().center();
    let profile_pos = text_shape(&shapes, "Marco").unwrap().visual_bounding_rect().center();
    let field_rect = shapes
        .iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Rect(r)
                if r.fill == SURFACE
                    && r.rounding == Rounding::same(RADIUS_BTN)
                    && !r.rect.contains(update_pos) =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .expect("search field rect");
    let search_pos = field_rect.center();
    let mut knobs = Vec::new();
    for (_, shape) in &shapes {
        if let egui::Shape::Circle(c) = shape {
            if c.fill == TEXT_MUTED {
                knobs.push(c.center);
            }
        }
    }
    assert_eq!(knobs.len(), 2, "settings icon knobs");
    let settings_pos = Pos2::new(
        (knobs[0].x + knobs[1].x) * 0.5,
        (knobs[0].y + knobs[1].y) * 0.5,
    );

    let brand = response_for_click(brand_pos);
    assert!(brand.brand);
    assert_eq!(brand.nav, None);
    assert!(!brand.update && !brand.settings);
    assert!(brand.search.map_or(true, |r| !r.clicked()));
    assert!(brand.profile.map_or(true, |r| !r.clicked()));

    let nav = response_for_click(nav_pos);
    assert_eq!(nav.nav, Some(1));
    assert!(!nav.brand && !nav.update && !nav.settings);
    assert!(nav.search.map_or(true, |r| !r.clicked()));
    assert!(nav.profile.map_or(true, |r| !r.clicked()));

    let update = response_for_click(update_pos);
    assert!(update.update);
    assert!(!update.brand && update.nav.is_none() && !update.settings);
    assert!(update.search.map_or(true, |r| !r.clicked()));
    assert!(update.profile.map_or(true, |r| !r.clicked()));

    let settings = response_for_click(settings_pos);
    assert!(settings.settings);
    assert!(!settings.brand && settings.nav.is_none() && !settings.update);
    assert!(settings.search.map_or(true, |r| !r.clicked()));
    assert!(settings.profile.map_or(true, |r| !r.clicked()));

    let profile = response_for_click(profile_pos);
    assert!(profile.profile.as_ref().map_or(false, |r| r.clicked()));
    assert!(!profile.brand && profile.nav.is_none() && !profile.update && !profile.settings);

    let search = response_for_click(search_pos);
    assert!(search.search.is_some());
    assert!(!search.brand && search.nav.is_none() && !search.update && !search.settings);
    assert!(search.profile.map_or(true, |r| !r.clicked()));
}
