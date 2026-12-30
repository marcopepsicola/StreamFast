use eframe::egui::{
    self, Color32, FontId, Id, LayerId, Order, Pos2, Rect, Response, Rounding, Vec2,
};

use crate::theme::*;

use super::paint::paint_progress;
use super::test_kit::*;
use super::*;

#[test]
fn all_icons_draw_shapes_without_panic() {
    let icons = [
        Icon::Play,
        Icon::Close,
        Icon::ChevronLeft,
        Icon::ChevronRight,
        Icon::Info,
        Icon::Search,
        Icon::Settings,
        Icon::User,
    ];
    for icon in icons {
        let (_, output) = run_frame(|ctx| {
            let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("icons")));
            draw_icon(
                &painter,
                Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::splat(32.0)),
                icon,
                TEXT_PRIMARY,
            );
        });
        let shapes = shapes_of(&output);
        assert!(
            !shapes.is_empty(),
            "expected painted shapes for {icon:?}"
        );
        let has_mesh_or_geometry = shapes.iter().any(|s| {
            matches!(
                s,
                egui::Shape::Circle(_)
                    | egui::Shape::LineSegment { .. }
                    | egui::Shape::Path(_)
                    | egui::Shape::Mesh(_)
                    | egui::Shape::Rect(_)
            )
        });
        assert!(has_mesh_or_geometry, "no geometry painted for {icon:?}");
    }
}

#[test]
fn buttons_and_section_header_render() {
    let (_, output) = run_frame(|ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            section_header(ui, "Sezione");
            let r1 = primary_button(ui, "Riproduci", Some(Icon::Play));
            assert!(r1.rect.height() == 42.0);
            let r2 = secondary_button(ui, "Dettagli", Some(Icon::Info));
            assert!(r2.rect.height() == 42.0);
            let r3 = icon_button(ui, Icon::Search, 36.0, RADIUS_ICON, "Cerca");
            assert_eq!(r3.rect.size(), Vec2::splat(36.0));
        });
    });
    let shapes = shapes_of(&output);
    let texts = text_shapes(&shapes);
    assert!(texts.iter().any(|t| t == "Sezione"));
    assert!(texts.iter().any(|t| t == "Riproduci"));
    assert!(texts.iter().any(|t| t == "Dettagli"));
    let rects = shapes
        .iter()
        .filter(|s| matches!(s, egui::Shape::Rect(_)))
        .count();
    assert!(rects >= 3, "expected button backgrounds painted");
}

#[test]
fn top_bar_renders_logo_nav_and_actions() {
    let ((nav, icon), output) = run_frame(|ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            top_bar(ui, &["Home", "Film", "Serie"], 1, false)
        })
        .inner
    });
    assert_eq!(nav, None);
    assert_eq!(icon, None);

    let shapes = shapes_of(&output);
    let texts = text_shapes(&shapes);
    assert!(texts.iter().any(|t| t == "StreamFast"), "logo text missing");
    assert!(texts.iter().any(|t| t == "Home"));
    assert!(texts.iter().any(|t| t == "Film"));
    assert!(texts.iter().any(|t| t == "Serie"));
    // Active pill + buttons/logo backgrounds.
    let rects = shapes
        .iter()
        .filter(|s| matches!(s, egui::Shape::Rect(_)))
        .count();
    assert!(rects >= 5);

    // compact mode hides the wordmark and still renders
    let (_, output_compact) = run_frame(|ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            top_bar(ui, &["Home", "Film"], 0, true)
        })
    });
    let compact_texts = text_shapes(&shapes_of(&output_compact));
    assert!(!compact_texts.iter().any(|t| t == "StreamFast"));
    assert!(compact_texts.iter().any(|t| t == "Home"));
}

#[test]
fn poster_card_renders_gradient_mesh_without_text() {
    let (_, output) = run_frame(|ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let r = poster_card(
                ui,
                Vec2::new(160.0, 240.0),
                Color32::from_rgb(40, 60, 120),
                Color32::from_rgb(10, 10, 20),
                "Film",
            );
            assert_eq!(r.rect.size(), Vec2::new(160.0, 240.0));
        });
    });
    let shapes = shapes_of(&output);
    let textured = shapes
        .iter()
        .filter(|s| {
            matches!(s, egui::Shape::Rect(r)
                if r.fill_texture_id != egui::TextureId::default())
        })
        .count();
    assert!(textured >= 1, "poster card should paint a textured gradient rect");
    // No title/year under the poster card.
    assert!(!text_shapes(&shapes).iter().any(|t| t == "Film"));
}

#[test]
fn continue_card_renders_progress_title_and_subtitle() {
    let (_, output) = run_frame(|ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let r = continue_card(
                ui,
                280.0,
                Color32::from_rgb(90, 40, 110),
                Color32::from_rgb(15, 15, 30),
                "Episodio 1",
                "S1 E1 · 42 min",
                0.45,
            );
            let expected_img_h = 280.0 * 9.0 / 16.0;
            assert!(r.rect.height() > expected_img_h);
        });
    });
    let shapes = shapes_of(&output);
    let texts = text_shapes(&shapes);
    assert!(texts.iter().any(|t| t == "Episodio 1"));
    assert!(texts.iter().any(|t| t == "S1 E1 · 42 min"));
    let textured = shapes
        .iter()
        .filter(|s| {
            matches!(s, egui::Shape::Rect(r)
                if r.fill_texture_id != egui::TextureId::default())
        })
        .count();
    assert!(textured >= 1, "continue card image should be a textured gradient rect");
    // BAR_TRACK + ACCENT fill.
    let bar_rects = shapes
        .iter()
        .filter(|s| match s {
            egui::Shape::Rect(r) => {
                r.fill == BAR_TRACK || r.fill == ACCENT
            }
            _ => false,
        })
        .count();
    assert!(bar_rects >= 2, "expected progress track and fill");
}

#[test]
fn gradient_helpers_paint_horizontal_and_vertical_meshes() {
    let (_, output) = run_frame(|ctx| {
        let painter = ctx.layer_painter(LayerId::new(Order::Background, Id::new("grad")));
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 50.0));
        paint_vertical_gradient(&painter, rect, ACCENT, BG);
        paint_horizontal_gradient(&painter, rect, SURFACE, BG);
    });
    let shapes = shapes_of(&output);
    let meshes = shapes
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Mesh(m) => Some(m),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(meshes.len(), 2);
    assert_eq!(meshes[0].vertices.len(), 4);
    assert_eq!(meshes[0].indices.len(), 6);
    // Vertical: top row has top color, bottom row has bottom color.
    assert_eq!(meshes[0].vertices[0].pos.y, 0.0);
    assert_eq!(meshes[0].vertices[0].color, ACCENT);
    assert_eq!(meshes[0].vertices[3].color, BG);
    // Horizontal: left vertices get left color, right get right color.
    assert_eq!(meshes[1].vertices[0].color, SURFACE);
    assert_eq!(meshes[1].vertices[1].color, BG);
}

#[test]
fn cover_uv_crops_wide_tall_and_zero_sizes() {
    let wide = cover_uv(Vec2::new(200.0, 100.0), Vec2::new(100.0, 100.0), 0.5);
    assert_eq!(
        wide,
        Rect::from_min_max(Pos2::new(0.25, 0.0), Pos2::new(0.75, 1.0))
    );

    let tall_mid = cover_uv(Vec2::new(100.0, 200.0), Vec2::new(100.0, 100.0), 0.5);
    assert_eq!(
        tall_mid,
        Rect::from_min_max(Pos2::new(0.0, 0.25), Pos2::new(1.0, 0.75))
    );

    let tall_top = cover_uv(Vec2::new(100.0, 200.0), Vec2::new(100.0, 100.0), 0.2);
    assert_eq!(
        tall_top,
        Rect::from_min_max(Pos2::new(0.0, 0.1), Pos2::new(1.0, 0.6))
    );

    let zero = cover_uv(Vec2::ZERO, Vec2::new(100.0, 100.0), 0.5);
    assert_eq!(zero, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)));
}

fn progress_entries(progress: f32) -> (Rect, Vec<(Rect, egui::Shape)>) {
    let ctx = egui::Context::default();
    let img_rect = Rect::from_min_size(Pos2::new(40.0, 60.0), Vec2::new(200.0, 112.5));
    let (_, out) = run_ui(&ctx, vec![], |ui| {
        let painter = ui.painter().clone();
        paint_progress(&painter, img_rect, RADIUS_CARD, progress);
    });
    (img_rect, clipped_shapes_of(&out))
}

fn bars(
    shapes: &[(Rect, egui::Shape)],
    color: Color32,
) -> Vec<(Rect, egui::epaint::RectShape)> {
    shapes
        .iter()
        .filter_map(|(clip, shape)| match shape {
            egui::Shape::Rect(r) if r.fill == color => Some((*clip, *r)),
            _ => None,
        })
        .collect()
}

#[test]
fn test_progress_bar_inside_rounded_corner() {
    let (img_rect, shapes) = progress_entries(0.5);
    let track = bars(&shapes, BAR_TRACK);
    assert_eq!(track.len(), 1);
    let (tclip, tshape) = &track[0];
    assert_eq!(tshape.rect, img_rect);
    assert_eq!(tshape.rounding, Rounding::same(RADIUS_CARD));
    assert!((tclip.min.y - (img_rect.bottom() - PROGRESS_HEIGHT)).abs() < 1e-3);
    assert!((tclip.max.y - img_rect.bottom()).abs() < 1e-3);
    assert!((tclip.min.x - img_rect.left()).abs() < 1e-3);
    assert!((tclip.max.x - img_rect.right()).abs() < 1e-3);

    let fill = bars(&shapes, ACCENT);
    assert_eq!(fill.len(), 1);
    let (fclip, fshape) = &fill[0];
    assert_eq!(fshape.rect, img_rect);
    assert_eq!(fshape.rounding, Rounding::same(RADIUS_CARD));
    assert!((fclip.width() - img_rect.width() * 0.5).abs() < 1e-3);
    assert!((fclip.min.y - tclip.min.y).abs() < 1e-3);
    assert!((fclip.max.y - img_rect.bottom()).abs() < 1e-3);

    let (img_rect1, shapes1) = progress_entries(1.0);
    let fill1 = bars(&shapes1, ACCENT);
    assert_eq!(fill1.len(), 1);
    assert!((fill1[0].0.width() - img_rect1.width()).abs() < 1e-3);

    for p in [0.0_f32, f32::NAN] {
        let (_, shapes0) = progress_entries(p);
        assert!(bars(&shapes0, ACCENT).is_empty(), "no fill at progress {p}");
        assert_eq!(bars(&shapes0, BAR_TRACK).len(), 1);
    }

    let (_, shapes_tiny) = progress_entries(0.001);
    let fill_tiny = bars(&shapes_tiny, ACCENT);
    assert_eq!(fill_tiny.len(), 1);
    assert!(fill_tiny[0].0.width() >= RADIUS_CARD + 2.0 - 1e-3);
}

#[test]
fn test_long_text_elides_with_ellipsis_in_cards_and_buttons() {
    let long_title = "Episodio con un titolo davvero lunghissimo che non entra";
    let long_sub = "Stagione 1 Episodio 2 · 42 minuti rimanenti da vedere";
    let ctx = egui::Context::default();
    let (card_rect, out) = run_ui(&ctx, vec![], |ui| {
        continue_card(
            ui,
            180.0,
            Color32::from_rgb(90, 40, 110),
            Color32::from_rgb(15, 15, 30),
            long_title,
            long_sub,
            0.45,
        )
        .rect
    });
    let shapes = clipped_shapes_of(&out);
    for text in [long_title, long_sub] {
        let t = text_shape(&shapes, text).unwrap_or_else(|| panic!("missing {text:?}"));
        assert!(t.galley.elided, "{text:?} should be elided");
        assert!(t.pos.x + t.galley.size().x <= card_rect.right() + 1e-3);
        assert!(t.visual_bounding_rect().right() <= card_rect.right() + 1e-3);
    }

    let ctx_short = egui::Context::default();
    let (_, out_short) = run_ui(&ctx_short, vec![], |ui| {
        continue_card(
            ui,
            180.0,
            Color32::from_rgb(90, 40, 110),
            Color32::from_rgb(15, 15, 30),
            "Ep",
            "S1",
            0.45,
        );
    });
    let short_shapes = clipped_shapes_of(&out_short);
    assert!(!text_shape(&short_shapes, "Ep").unwrap().galley.elided);

    let label = "Riproduci questo lunghissimo titolo";
    let ctx_btn = egui::Context::default();
    let (button_rect, out_btn) = run_ui(&ctx_btn, vec![], |ui| {
        ui.allocate_ui(Vec2::new(120.0, 100.0), |ui| {
            primary_button(ui, label, None).rect
        })
        .inner
    });
    assert!(button_rect.width() <= 120.0 + 1e-3);
    let btn_shapes = clipped_shapes_of(&out_btn);
    let bt =
        text_shape(&btn_shapes, label).unwrap_or_else(|| panic!("missing button label"));
    assert!(bt.galley.elided);
    assert!(bt.pos.x + bt.galley.size().x <= button_rect.right() + 1e-3);
    assert!(bt.visual_bounding_rect().right() <= button_rect.right() + 1e-3);
}

#[derive(Clone, Copy, Debug)]
enum CheckedComponent {
    PrimaryButton,
    SecondaryButton,
    IconButton,
    PosterGradient,
    PosterTexture,
    ContinueGradient,
    ContinueTexture,
}

#[test]
fn test_components_paint_inside_their_rect_when_hovered_and_focused() {
    let kinds = [
        CheckedComponent::PrimaryButton,
        CheckedComponent::SecondaryButton,
        CheckedComponent::IconButton,
        CheckedComponent::PosterGradient,
        CheckedComponent::PosterTexture,
        CheckedComponent::ContinueGradient,
        CheckedComponent::ContinueTexture,
    ];
    for kind in kinds {
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.interaction.tooltip_delay = 1000.0);
        let tex = ctx.load_texture(
            "test_art",
            egui::ColorImage::new([4, 4], Color32::from_rgb(10, 20, 30)),
            egui::TextureOptions::LINEAR,
        );
        let mut render = |ui: &mut egui::Ui| -> Response {
            match kind {
                CheckedComponent::PrimaryButton => {
                    primary_button(ui, "Riproduci", Some(Icon::Play))
                }
                CheckedComponent::SecondaryButton => {
                    secondary_button(ui, "Dettagli", Some(Icon::Info))
                }
                CheckedComponent::IconButton => {
                    icon_button(ui, Icon::Search, 36.0, RADIUS_ICON, "Cerca")
                }
                CheckedComponent::PosterGradient => poster_card(
                    ui,
                    Vec2::new(160.0, 240.0),
                    Color32::from_rgb(40, 60, 120),
                    Color32::from_rgb(10, 10, 20),
                    "Film",
                ),
                CheckedComponent::PosterTexture => {
                    poster_card_texture(ui, Vec2::new(160.0, 240.0), &tex)
                }
                CheckedComponent::ContinueGradient => continue_card(
                    ui,
                    240.0,
                    Color32::from_rgb(90, 40, 110),
                    Color32::from_rgb(15, 15, 30),
                    "Episodio",
                    "S1 E1",
                    0.45,
                ),
                CheckedComponent::ContinueTexture => continue_card_texture(
                    ui,
                    240.0,
                    &tex,
                    0.5,
                    "Episodio",
                    "S1 E1",
                    0.45,
                ),
            }
        };
        let (r0, _) = run_ui(&ctx, vec![], &mut render);
        let center = r0.rect.center();
        let (r_hover, out_hover) =
            run_ui(&ctx, vec![egui::Event::PointerMoved(center)], &mut render);
        assert!(r_hover.hovered(), "{kind:?} not hovered");
        assert_shapes_inside(&out_hover, r_hover.rect, &format!("{kind:?} hover"));

        r_hover.request_focus();
        let (r_focus, out_focus) = run_ui(&ctx, vec![egui::Event::PointerGone], &mut render);
        assert!(r_focus.has_focus(), "{kind:?} not focused");
        assert!(
            has_focus_ring(&clipped_shapes_of(&out_focus)),
            "{kind:?} no focus ring"
        );
        assert_shapes_inside(&out_focus, r_focus.rect, &format!("{kind:?} focus"));
    }
}

#[test]
fn test_focus_ring_and_enter_click() {
    assert_focus_and_enter(|ui| primary_button(ui, "Play", None), "primary");
    assert_focus_and_enter(|ui| secondary_button(ui, "Info", None), "secondary");
    assert_focus_and_enter(
        |ui| icon_button(ui, Icon::Search, 36.0, RADIUS_ICON, "Cerca"),
        "icon",
    );
    assert_focus_and_enter(
        |ui| {
            poster_card(
                ui,
                Vec2::new(160.0, 240.0),
                Color32::from_rgb(40, 60, 120),
                Color32::from_rgb(10, 10, 20),
                "Film",
            )
        },
        "poster",
    );
    assert_focus_and_enter(
        |ui| {
            continue_card(
                ui,
                240.0,
                Color32::from_rgb(90, 40, 110),
                Color32::from_rgb(15, 15, 30),
                "Episodio",
                "S1 E1",
                0.45,
            )
        },
        "continue",
    );

    // A nav item reached with Tab.
    let ctx = egui::Context::default();
    let names = ["Home", "Film", "Serie"];
    let mut nav_ids = Vec::new();
    let (_, out0) = run_ui(&ctx, vec![], |ui| {
        let base = ui.id();
        nav_ids = (0..names.len())
            .map(|i| base.with(("top_bar_nav", i)))
            .collect();
        top_bar(ui, &names, 0, false)
    });
    assert!(!has_focus_ring(&clipped_shapes_of(&out0)));
    let (_, out_tab) = run_ui(&ctx, vec![key_event(egui::Key::Tab)], |ui| {
        top_bar(ui, &names, 0, false)
    });
    let focused_nav = nav_ids
        .iter()
        .position(|id| ctx.memory(|m| m.has_focus(*id)))
        .expect("Tab should focus a nav item");
    assert!(has_focus_ring(&clipped_shapes_of(&out_tab)));
    let (clicked, _) = run_ui(&ctx, vec![key_event(egui::Key::Enter)], |ui| {
        top_bar(ui, &names, 0, false)
    });
    assert_eq!(clicked.0, Some(focused_nav));
}

#[test]
fn test_disabled_ignores_clicks_and_hover() {
    let ctx_dis = egui::Context::default();
    let mut render_disabled = |ui: &mut egui::Ui| -> Response {
        let mut resp = None;
        ui.add_enabled_ui(false, |ui| {
            resp = Some(primary_button(ui, "Riproduci", Some(Icon::Play)));
        });
        resp.unwrap()
    };
    let (d0, out_d_idle) = run_ui(&ctx_dis, vec![], &mut render_disabled);
    let disabled_idle_fill = button_fill(&out_d_idle);
    let center = d0.rect.center();
    let (d_hover, out_d_hover) =
        run_ui(&ctx_dis, vec![egui::Event::PointerMoved(center)], &mut render_disabled);
    assert!(!d_hover.hovered(), "disabled button must not hover");
    let disabled_hover_fill = button_fill(&out_d_hover);
    assert_eq!(disabled_hover_fill, disabled_idle_fill);
    assert_ne!(
        out_d_hover.platform_output.cursor_icon,
        egui::CursorIcon::PointingHand
    );
    let _ = run_ui(&ctx_dis, vec![press_event(center, true)], &mut render_disabled);
    let (d_release, _) =
        run_ui(&ctx_dis, vec![press_event(center, false)], &mut render_disabled);
    assert!(!d_release.clicked(), "disabled button must not click");

    let ctx_en = egui::Context::default();
    let mut render_enabled =
        |ui: &mut egui::Ui| -> Response { primary_button(ui, "Riproduci", Some(Icon::Play)) };
    let (e0, _) = run_ui(&ctx_en, vec![], &mut render_enabled);
    let center_en = e0.rect.center();
    let (e_hover, out_e_hover) =
        run_ui(&ctx_en, vec![egui::Event::PointerMoved(center_en)], &mut render_enabled);
    assert!(e_hover.hovered());
    let enabled_hover_fill = button_fill(&out_e_hover);
    assert_eq!(enabled_hover_fill, ACCENT_HOVER);
    assert_ne!(disabled_hover_fill, enabled_hover_fill);
}

#[test]
fn test_min_hit_areas() {
    for size in [20.0_f32, 34.0] {
        let ctx = egui::Context::default();
        let mut render =
            |ui: &mut egui::Ui| -> Response { icon_button(ui, Icon::Search, size, RADIUS_ICON, "Cerca") };
        let (r, _) = run_ui(&ctx, vec![], &mut render);
        assert!(
            r.rect.width() >= MIN_HIT - 1e-3 && r.rect.height() >= MIN_HIT - 1e-3,
            "icon_button size {size}: rect {:?}",
            r.rect
        );
        let click_pos = r.rect.center() + Vec2::new(17.0, 0.0);
        let clicked = click_at(&ctx, click_pos, |ui| {
            icon_button(ui, Icon::Search, size, RADIUS_ICON, "Cerca").clicked()
        });
        assert!(clicked, "icon_button size {size}: click 17 px from centre missed");
    }

    let ctx = egui::Context::default();
    let names = ["Home", "Film", "Serie"];
    let mut nav_id = egui::Id::NULL;
    let (_, _) = run_ui(&ctx, vec![], |ui| {
        nav_id = ui.id().with(("top_bar_nav", 1));
        top_bar(ui, &names, 0, false)
    });
    let nav_rect = ctx.read_response(nav_id).expect("nav response").rect;
    assert!(nav_rect.width() >= MIN_HIT - 1e-3 && nav_rect.height() >= MIN_HIT - 1e-3);
    let click_pos = nav_rect.center() + Vec2::new(0.0, -17.0);
    let (clicked_nav, _) = click_at(&ctx, click_pos, |ui| top_bar(ui, &names, 0, false));
    assert_eq!(clicked_nav, Some(1));
}

#[test]
fn test_top_bar_keeps_every_item_and_stays_before_icons() {
    let names = [
        "Continua a guardare",
        "Novità della settimana",
        "Film in evidenza",
        "Serie TV consigliate",
        "Classici del cinema",
        "Documentari scelti",
    ];
    for width in [1240.0_f32, 900.0, 420.0] {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 720.0));
        let compact = width <= BREAKPOINT_COMPACT;
        let (_, out) = run_ui_at(&ctx, screen, vec![], |ui| {
            top_bar(ui, &names, 1, compact)
        });
        let shapes = clipped_shapes_of(&out);
        for name in names {
            assert!(
                text_shape(&shapes, name).is_some(),
                "width {width}: nav item {name:?} not painted"
            );
        }
        let icons_left = shapes
            .iter()
            .filter_map(|(_, s)| match s {
                egui::Shape::Rect(r)
                    if r.rect.width() >= ICON_BTN_SIZE - 0.01
                        && r.rect.height() >= ICON_BTN_SIZE - 0.01
                        && r.rect.min.x > width * 0.5 =>
                {
                    Some(r.rect.left())
                }
                _ => None,
            })
            .fold(f32::INFINITY, f32::min);
        assert!(
            icons_left.is_finite(),
            "width {width}: right-hand icons missing"
        );
        for (_, shape) in &shapes {
            let vb = shape.visual_bounding_rect();
            if !vb.is_positive() {
                continue;
            }
            if vb.width() >= width - 0.01 && vb.left() <= 0.01 {
                continue;
            }
            if vb.left() >= icons_left - 0.01 {
                continue;
            }
            assert!(
                vb.right() <= icons_left + 0.01,
                "width {width}: shape {shape:?} crosses first right icon at {icons_left}"
            );
        }
    }
}

#[test]
fn test_card_out_of_view_paints_nothing_and_reserves_height() {
    let ctx = egui::Context::default();
    let mut card_rect = Rect::NOTHING;
    let mut poster_rect = Rect::NOTHING;
    let (_, out) = run_ui(&ctx, vec![], |ui| {
        egui::ScrollArea::vertical()
            .max_height(120.0)
            .show(ui, |ui| {
                ui.add_space(400.0);
                let r = continue_card(
                    ui,
                    220.0,
                    Color32::from_rgb(90, 40, 110),
                    Color32::from_rgb(15, 15, 30),
                    "Hidden title",
                    "Hidden subtitle",
                    0.5,
                );
                card_rect = r.rect;
                let p = poster_card(
                    ui,
                    Vec2::new(120.0, 180.0),
                    Color32::from_rgb(40, 60, 120),
                    Color32::from_rgb(10, 10, 20),
                    "Hidden poster",
                );
                poster_rect = p.rect;
            });
    });
    assert!(card_rect.top() > 120.0, "card should be below the visible part");
    let title_font = FontId::new(FONT_CARD_TITLE, egui::FontFamily::Proportional);
    let sub_font = FontId::proportional(FONT_META);
    let (title_h, sub_h) = ctx.fonts(|f| (f.row_height(&title_font), f.row_height(&sub_font)));
    let expected_h = 220.0 * 9.0 / 16.0 + CARD_TEXT_GAP + title_h + CARD_LINE_GAP + sub_h;
    assert!((card_rect.height() - expected_h).abs() < 1e-3);
    assert_eq!(poster_rect.height(), 180.0);
    let shapes = clipped_shapes_of(&out);
    assert!(text_shape(&shapes, "Hidden title").is_none());
    assert!(text_shape(&shapes, "Hidden subtitle").is_none());
    for (_, shape) in &shapes {
        let vb = shape.visual_bounding_rect();
        if !vb.is_positive() {
            continue;
        }
        assert!(
            !vb.intersects(card_rect) && !vb.intersects(poster_rect),
            "off-screen card painted shape {shape:?} at {vb:?}"
        );
    }
}

fn ramp_sets(output: &egui::FullOutput) -> Vec<egui::TextureId> {
    output
        .textures_delta
        .set
        .iter()
        .filter_map(|(id, delta)| match &delta.image {
            egui::ImageData::Color(img) if img.size == [1, 256] => Some(*id),
            _ => None,
        })
        .collect()
}

fn textured_rect_ids(output: &egui::FullOutput) -> Vec<egui::TextureId> {
    clipped_shapes_of(output)
        .into_iter()
        .filter_map(|(_, s)| match s {
            egui::Shape::Rect(r) if r.fill_texture_id != egui::TextureId::default() => {
                Some(r.fill_texture_id)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn test_ramp_texture_created_once_per_context() {
    let ctx = egui::Context::default();
    let (_, out1) = run_ui(&ctx, vec![], |ui| {
        poster_card(ui, Vec2::new(80.0, 120.0), ACCENT, BG, "A");
        poster_card(ui, Vec2::new(80.0, 120.0), SURFACE, BG, "B");
    });
    let created1 = ramp_sets(&out1);
    assert_eq!(created1.len(), 1, "one ramp texture on first frame");
    let ids1 = textured_rect_ids(&out1);
    assert!(!ids1.is_empty());
    assert!(ids1.iter().all(|id| *id == created1[0]));

    let (_, out2) = run_ui(&ctx, vec![], |ui| {
        continue_card(ui, 160.0, ACCENT, BG, "T", "S", 0.3);
        continue_card(ui, 160.0, SURFACE, BG, "T2", "S2", 0.6);
    });
    assert!(ramp_sets(&out2).is_empty(), "second frame must not recreate ramp");
    let ids2 = textured_rect_ids(&out2);
    assert!(!ids2.is_empty());
    assert!(ids2.iter().all(|id| *id == created1[0]));
}

#[test]
fn test_font_weights_after_load_fonts() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let _ = run_ui(&ctx, vec![], |_ui| {});
    let (_, out) = run_ui(&ctx, vec![], |ui| {
        section_header(ui, "Sezione");
        let _ = primary_button(ui, "Play", None);
        let _ = continue_card(
            ui,
            240.0,
            Color32::from_rgb(90, 40, 110),
            Color32::from_rgb(15, 15, 30),
            "Titolo",
            "Sottotitolo",
            0.5,
        );
        let _ = top_bar(ui, &["Home"], 0, false);
    });
    let shapes = clipped_shapes_of(&out);
    let semi = egui::FontFamily::Name("inter_semi".into());
    let bold = egui::FontFamily::Name("inter_bold".into());
    assert_eq!(family_of(&shapes, "Sezione"), semi);
    assert_eq!(family_of(&shapes, "Play"), semi);
    assert_eq!(family_of(&shapes, "Titolo"), semi);
    assert_eq!(family_of(&shapes, "StreamFast"), bold);
    assert_eq!(
        family_of(&shapes, "Sottotitolo"),
        egui::FontFamily::Proportional
    );
    assert_eq!(family_of(&shapes, "Home"), egui::FontFamily::Proportional);
}

fn hand_written_colours(source: &str) -> Vec<String> {
    const PATTERNS: [&str; 9] = [
        "Color32::",
        "Rgba::",
        "Rgba(",
        "Hsva",
        "hex_color",
        "from_rgb",
        "from_gray",
        "gamma_multiply",
        "linear_multiply",
    ];
    source
        .lines()
        .enumerate()
        .filter_map(|(index, line)| {
            let code = line.split("//").next().unwrap_or("");
            if PATTERNS.iter().any(|pattern| code.contains(pattern)) {
                Some(format!("line {}: {}", index + 1, line.trim()))
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn test_no_colour_is_written_by_hand_in_widgets() {
    use std::fs;
    use std::path::Path;

    let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let widgets_dir = src_dir.join("widgets");
    let widgets_rs = src_dir.join("widgets.rs");
    let mut files: Vec<(String, String)> = vec![(
        "widgets.rs".to_owned(),
        fs::read_to_string(&widgets_rs)
            .unwrap_or_else(|e| panic!("read {}: {e}", widgets_rs.display())),
    )];
    for entry in
        fs::read_dir(&widgets_dir).unwrap_or_else(|e| panic!("read_dir {}: {e}", widgets_dir.display()))
    {
        let path = entry.expect("widgets dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .expect("widget file name")
            .to_owned();
        if name == "tests.rs" || name == "test_kit.rs" {
            continue;
        }
        let source =
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        files.push((name, source));
    }

    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert!(
        files.len() >= 6,
        "expected at least 6 widget files, read {names:?}"
    );
    assert!(names.contains(&"paint.rs"), "paint.rs not read: {names:?}");
    assert!(names.contains(&"cards.rs"), "cards.rs not read: {names:?}");
    for (name, source) in &files {
        let offences = hand_written_colours(source);
        assert!(
            offences.is_empty(),
            "{name}: hand-written colours ({}) — colours live in theme.rs",
            offences.join("; ")
        );
    }

    assert_eq!(
        hand_written_colours("let c = Color32::from_rgb(1, 2, 3);").len(),
        1
    );
    assert_eq!(hand_written_colours("fill: Color32::WHITE,").len(), 1);
    assert_eq!(hand_written_colours("hex_color!(\"#fff\")").len(), 1);
    assert!(hand_written_colours("color: Color32,").is_empty());
    assert!(hand_written_colours("// Color32::WHITE").is_empty());
}
