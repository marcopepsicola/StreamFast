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
        Icon::Pause,
        Icon::Volume,
        Icon::VolumeMuted,
        Icon::Fullscreen,
        Icon::Back,
        Icon::Close,
        Icon::ChevronLeft,
        Icon::ChevronRight,
        Icon::ChevronDown,
        Icon::ChevronUp,
        Icon::Info,
        Icon::Alert,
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
        });
    });
    let shapes = shapes_of(&output);
    let texts = text_shapes(&shapes);
    assert!(texts.iter().any(|t| t == "Sezione"));
    assert!(texts.iter().any(|t| t == "Riproduci"));
    assert!(texts.iter().any(|t| t == "Dettagli"));
    let rects: Vec<egui::epaint::RectShape> = shapes
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Rect(r) => Some(*r),
            _ => None,
        })
        .collect();
    assert!(rects.len() >= 2, "expected button backgrounds painted");
    assert!(rects.iter().any(|r| r.fill == BUTTON_LIGHT), "primary fill");
    assert!(rects.iter().any(|r| r.fill == BUTTON_SOFT), "secondary fill");
    for r in rects.iter().filter(|r| r.fill == BUTTON_LIGHT || r.fill == BUTTON_SOFT) {
        assert_eq!(r.stroke.width, 0.0, "buttons have no border");
    }
}

#[test]
fn top_bar_renders_logo_nav_and_actions() {
    let mut query = String::new();
    let (resp, output) = run_frame(|ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            top_bar(
                ui,
                TopBar {
                    nav: &["Home", "Film", "Serie"],
                    active: Some(1),
                    search: Some(&mut query),
                    update: TopBarUpdate::Ready("1.4.0"),
                    settings: true,
                    profile: TopBarProfile::Name("Marco"),
                    loading: false,
                },
            )
        })
        .inner
    });
    assert!(!resp.brand);
    assert_eq!(resp.nav, None);
    assert!(resp.search.is_some());
    assert!(!resp.update);
    assert!(!resp.settings);
    assert!(resp.profile.is_some());

    let shapes = shapes_of(&output);
    let texts = text_shapes(&shapes);
    assert!(texts.iter().any(|t| t == "StreamFast"), "logo text missing");
    assert!(texts.iter().any(|t| t == "Home"));
    assert!(texts.iter().any(|t| t == "Film"));
    assert!(texts.iter().any(|t| t == "Serie"));
    assert!(shapes
        .iter()
        .any(|s| matches!(s, egui::Shape::Rect(r) if r.fill == BG && r.rect.width() > 0.0)));

    // Narrow bar with search drops the wordmark and still renders the nav.
    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 720.0));
    let mut narrow_query = String::new();
    let (_, out_narrow) = run_ui_at(&ctx, screen, vec![], |ui| {
        top_bar(
            ui,
            TopBar {
                nav: &["Home", "Film"],
                active: Some(0),
                search: Some(&mut narrow_query),
                update: TopBarUpdate::None,
                settings: false,
                profile: TopBarProfile::None,
                loading: false,
            },
        )
    });
    let narrow_texts = text_shapes(&shapes_of(&out_narrow));
    assert!(!narrow_texts.iter().any(|t| t == "StreamFast"));
    assert!(narrow_texts.iter().any(|t| t == "Home"));
}

#[test]
fn poster_card_renders_texture_without_text() {
    let ctx = egui::Context::default();
    let tex = test_texture(&ctx);
    let (_, output) = run_ui(&ctx, vec![], |ui| {
        let r = poster_card_texture(ui, Vec2::new(160.0, 240.0), &tex, "Film");
        assert_eq!(r.rect.size(), Vec2::new(160.0, 240.0));
    });
    let shapes = shapes_of(&output);
    let textured = shapes
        .iter()
        .filter(|s| {
            matches!(s, egui::Shape::Rect(r)
                if r.fill_texture_id != egui::TextureId::default())
        })
        .count();
    assert!(textured >= 1, "poster card should paint a textured picture rect");
    // No title/year under the poster card.
    assert!(!text_shapes(&shapes).iter().any(|t| t == "Film"));
}

fn label_boxes(shapes: &[egui::Shape]) -> Vec<egui::epaint::RectShape> {
    shapes
        .iter()
        .filter_map(|s| match s {
            // The hover name scrim shares the fill but is textured.
            egui::Shape::Rect(r)
                if r.fill == POSTER_LABEL_FILL
                    && r.fill_texture_id == egui::TextureId::default() =>
            {
                Some(*r)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn poster_label_short_text_fills_its_box_at_the_inset() {
    let ctx = egui::Context::default();
    let tex = test_texture(&ctx);
    let (card_rect, out) = run_ui(&ctx, vec![], |ui| {
        let r = poster_card_texture(ui, Vec2::new(212.0, 318.0), &tex, "Film");
        poster_label(ui, r.rect, LabelIcon::Sparkle, "Nuova uscita");
        r.rect
    });
    let shapes = shapes_of(&out);
    let boxes = label_boxes(&shapes);
    assert_eq!(boxes.len(), 1, "exactly one label box");
    let b = &boxes[0];
    assert_eq!(b.stroke.width, 0.0, "label box has no border");
    assert_eq!(b.rounding, Rounding::same(RADIUS_CONTROL));
    assert!(
        (b.rect.min.x - (card_rect.left() + POSTER_LABEL_INSET)).abs() <= 0.01,
        "box left {} vs inset {}",
        b.rect.min.x,
        card_rect.left() + POSTER_LABEL_INSET
    );
    assert!(
        (b.rect.min.y - (card_rect.top() + POSTER_LABEL_INSET)).abs() <= 0.01,
        "box top {} vs inset {}",
        b.rect.min.y,
        card_rect.top() + POSTER_LABEL_INSET
    );
    assert!(
        (b.rect.height() - BADGE_H).abs() <= 0.01,
        "box height {} vs BADGE_H",
        b.rect.height()
    );
    let t = shapes
        .iter()
        .find_map(|s| match s {
            egui::Shape::Text(t) if t.galley.text() == "Nuova uscita" => Some(t),
            _ => None,
        })
        .expect("label text painted");
    assert!(!t.galley.elided, "short label must not be cut");
    let text_rect = Rect::from_min_size(t.pos, t.galley.size());
    assert!(
        b.rect.expand(0.01).contains_rect(text_rect),
        "text {text_rect:?} outside box {:?}",
        b.rect
    );
    assert!(
        (text_rect.left() - (b.rect.left() + TAG_PAD_X + LABEL_ICON + LABEL_ICON_GAP)).abs()
            <= 0.01,
        "text left {} vs box left + pad + icon + gap {}",
        text_rect.left(),
        b.rect.left() + TAG_PAD_X + LABEL_ICON + LABEL_ICON_GAP
    );
    assert!(
        (text_rect.center().y - b.rect.center().y).abs() <= 0.01,
        "text not centred in box"
    );
}

#[test]
fn poster_label_long_text_stays_inside_card_and_elides() {
    let long = "Dal regista Florian Maria Georg Christian Henckel von Donnersmarck";
    for size in [Vec2::new(212.0, 318.0), Vec2::new(96.0, 144.0)] {
        let ctx = egui::Context::default();
        let tex = test_texture(&ctx);
        let (card_rect, out) = run_ui(&ctx, vec![], |ui| {
            let r = poster_card_texture(ui, size, &tex, "Film");
            poster_label(ui, r.rect, LabelIcon::Sparkle, long);
            r.rect
        });
        let shapes = shapes_of(&out);
        let boxes = label_boxes(&shapes);
        assert_eq!(boxes.len(), 1, "one label box at {size:?}");
        let b = &boxes[0];
        assert!(
            b.rect.right() <= card_rect.right() - POSTER_LABEL_INSET + 0.01,
            "box right {} crosses inset at {size:?}",
            b.rect.right()
        );
        assert!(
            b.rect.left() >= card_rect.left() + POSTER_LABEL_INSET - 0.01,
            "box left {} crosses inset at {size:?}",
            b.rect.left()
        );
        let t = shapes
            .iter()
            .find_map(|s| match s {
                egui::Shape::Text(t) if t.galley.text() == long => Some(t),
                _ => None,
            })
            .expect("long label text painted");
        assert_eq!(t.galley.rows.len(), 1, "label stays one row at {size:?}");
        assert!(t.galley.elided, "long label must be cut at {size:?}");
    }
}

#[test]
fn poster_label_clears_the_hovered_name_on_three_rows() {
    let long_name = (0..40)
        .map(|i| format!("parola{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    let ctx = egui::Context::default();
    let tex = test_texture(&ctx);
    let size = Vec2::new(212.0, 318.0);
    let mut render = |ui: &mut egui::Ui| -> Rect {
        let r = poster_card_texture(ui, size, &tex, &long_name);
        poster_label(ui, r.rect, LabelIcon::Sparkle, "Nuova uscita");
        r.rect
    };
    let (card_rect, _) = run_ui(&ctx, vec![], &mut render);
    let (_, out) = run_ui(
        &ctx,
        vec![egui::Event::PointerMoved(card_rect.center())],
        &mut render,
    );
    let shapes = shapes_of(&out);
    let name = shapes
        .iter()
        .find_map(|s| match s {
            egui::Shape::Text(t) if t.galley.text() == long_name => Some(t),
            _ => None,
        })
        .expect("hovered card paints its name");
    assert_eq!(name.galley.rows.len(), 3, "name must take three rows");
    let name_rect = Rect::from_min_size(name.pos, name.galley.size());
    let boxes = label_boxes(&shapes);
    assert_eq!(boxes.len(), 1, "one label box");
    let box_rect = boxes[0].rect;
    assert!(
        !box_rect.intersects(name_rect),
        "label box {box_rect:?} touches name {name_rect:?}"
    );
}

#[test]
fn poster_label_blank_text_paints_nothing() {
    let render = |with_label: bool, text: &'static str| {
        let ctx = egui::Context::default();
        let tex = test_texture(&ctx);
        let (_, out) = run_ui(&ctx, vec![], |ui| {
            let r = poster_card_texture(ui, Vec2::new(212.0, 318.0), &tex, "Film");
            if with_label {
                poster_label(ui, r.rect, LabelIcon::Sparkle, text);
            }
        });
        shapes_of(&out)
    };
    let baseline = render(false, "");
    for blank in ["", "   ", "\n", " \r\n "] {
        let shapes = render(true, blank);
        assert_eq!(
            shapes, baseline,
            "blank label {blank:?} must paint the same shapes as no call"
        );
    }
}

fn label_icon_shapes(shapes: &[egui::Shape]) -> Vec<egui::Shape> {
    shapes
        .iter()
        .filter(|s| match s {
            egui::Shape::Text(_) => false,
            egui::Shape::Rect(r) => {
                r.fill != POSTER_LABEL_FILL
                    && (r.fill != Color32::TRANSPARENT || r.stroke.width > 0.0)
            }
            egui::Shape::Circle(c) => {
                c.fill != Color32::TRANSPARENT || c.stroke.width > 0.0
            }
            egui::Shape::Path(p) => {
                p.fill != Color32::TRANSPARENT || p.stroke.width > 0.0
            }
            _ => true,
        })
        .cloned()
        .collect()
}

#[test]
fn poster_label_draws_a_different_icon_for_each_label() {
    let label = "Nuova uscita";
    let card = Rect::from_min_size(Pos2::ZERO, Vec2::new(212.0, 318.0));
    let mut seen: Vec<(LabelIcon, Vec<egui::Shape>)> = Vec::new();
    for icon in LabelIcon::ALL {
        let ctx = egui::Context::default();
        let (_, out) = run_ui(&ctx, vec![], |ui| {
            poster_label(ui, card, icon, label);
        });
        let shapes = shapes_of(&out);
        assert_eq!(
            text_shapes(&shapes),
            vec![label.to_string()],
            "only the label text is painted for {icon:?}"
        );
        let boxes = label_boxes(&shapes);
        assert_eq!(boxes.len(), 1, "one label box for {icon:?}");
        let box_rect = boxes[0].rect;
        let icon_shapes = label_icon_shapes(&shapes);
        assert!(
            icon_shapes.len() >= 2,
            "expected at least two icon shapes for {icon:?}, got {}",
            icon_shapes.len()
        );
        for shape in &icon_shapes {
            let bounds = shape.visual_bounding_rect();
            assert!(
                box_rect.expand(0.01).contains_rect(bounds),
                "icon shape {shape:?} bounds {bounds:?} outside box {box_rect:?} for {icon:?}"
            );
        }
        for (other, other_shapes) in &seen {
            assert_ne!(
                &icon_shapes, other_shapes,
                "{icon:?} painted the same shapes as {other:?}"
            );
        }
        seen.push((icon, icon_shapes));
    }
    assert_eq!(seen.len(), 9);
}

#[test]
fn poster_label_on_a_narrow_card_paints_the_icon_inside_the_card() {
    let ctx = egui::Context::default();
    let card = Rect::from_min_size(Pos2::new(24.0, 10.0), Vec2::new(40.0, 60.0));
    let (_, out) = run_ui(&ctx, vec![], |ui| {
        poster_label(ui, card, LabelIcon::Sparkle, "Nuova uscita");
    });
    let shapes = shapes_of(&out);
    assert!(
        text_shapes(&shapes).is_empty(),
        "no room for the text on a 40 wide card"
    );
    let icon_shapes = label_icon_shapes(&shapes);
    assert!(!icon_shapes.is_empty(), "the icon is still painted");
    for shape in &icon_shapes {
        let bounds = shape.visual_bounding_rect();
        assert!(
            card.expand(0.01).contains_rect(bounds),
            "icon shape {shape:?} bounds {bounds:?} outside the card {card:?}"
        );
    }
}

#[test]
fn poster_label_takes_no_room_and_clicks_the_card() {
    let ctx = egui::Context::default();
    let tex = test_texture(&ctx);
    let size = Vec2::new(212.0, 318.0);
    let (_, out) = run_ui(&ctx, vec![], |ui| {
        let r = poster_card_texture(ui, size, &tex, "Film");
        let cursor = ui.cursor();
        let available = ui.available_rect_before_wrap();
        poster_label(ui, r.rect, LabelIcon::Sparkle, "Nuova uscita");
        assert_eq!(ui.cursor(), cursor, "label moved the layout cursor");
        assert_eq!(
            ui.available_rect_before_wrap(),
            available,
            "label took layout room"
        );
    });
    let label_rect = label_boxes(&shapes_of(&out))
        .into_iter()
        .next()
        .expect("label box painted")
        .rect;

    let ctx = egui::Context::default();
    let tex = test_texture(&ctx);
    let clicked = click_at(&ctx, label_rect.center(), |ui| {
        let r = poster_card_texture(ui, size, &tex, "Film");
        poster_label(ui, r.rect, LabelIcon::Sparkle, "Nuova uscita");
        r.clicked()
    });
    assert!(clicked, "click on the label must click the card");
}

#[test]
fn continue_card_renders_progress_title_and_subtitle() {
    let ctx = egui::Context::default();
    let tex = test_texture(&ctx);
    let (_, output) = run_ui(&ctx, vec![], |ui| {
        let r = continue_card_texture(
            ui,
            280.0,
            &tex,
            0.5,
            "Episodio 1",
            "S1 E1 · 42 min",
            Some(0.45),
        );
        let expected_img_h = 280.0 * 9.0 / 16.0;
        assert!(r.rect.height() > expected_img_h);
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
    assert!(textured >= 1, "continue card image should be a textured picture rect");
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
fn gradient_helper_paints_vertical_mesh() {
    let (_, output) = run_frame(|ctx| {
        let painter = ctx.layer_painter(LayerId::new(Order::Background, Id::new("grad")));
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 50.0));
        paint_vertical_gradient(&painter, rect, ACCENT, BG);
    });
    let shapes = shapes_of(&output);
    let meshes = shapes
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Mesh(m) => Some(m),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(meshes.len(), 1);
    assert_eq!(meshes[0].vertices.len(), 4);
    assert_eq!(meshes[0].indices.len(), 6);
    // Vertical: top row has top color, bottom row has bottom color.
    assert_eq!(meshes[0].vertices[0].pos.y, 0.0);
    assert_eq!(meshes[0].vertices[0].color, ACCENT);
    assert_eq!(meshes[0].vertices[3].color, BG);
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
    let tex = test_texture(&ctx);
    let (card_rect, out) = run_ui(&ctx, vec![], |ui| {
        continue_card_texture(ui, 180.0, &tex, 0.5, long_title, long_sub, Some(0.45)).rect
    });
    let shapes = clipped_shapes_of(&out);
    for text in [long_title, long_sub] {
        let t = text_shape(&shapes, text).unwrap_or_else(|| panic!("missing {text:?}"));
        assert!(t.galley.elided, "{text:?} should be elided");
        assert!(t.pos.x + t.galley.size().x <= card_rect.right() + 1e-3);
        assert!(t.visual_bounding_rect().right() <= card_rect.right() + 1e-3);
    }

    let ctx_short = egui::Context::default();
    let tex_short = test_texture(&ctx_short);
    let (_, out_short) = run_ui(&ctx_short, vec![], |ui| {
        continue_card_texture(ui, 180.0, &tex_short, 0.5, "Ep", "S1", Some(0.45));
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
    PosterTexture,
    ContinueTexture,
}

#[test]
fn test_components_paint_inside_their_rect_when_hovered_and_focused() {
    let kinds = [
        CheckedComponent::PrimaryButton,
        CheckedComponent::SecondaryButton,
        CheckedComponent::PosterTexture,
        CheckedComponent::ContinueTexture,
    ];
    for kind in kinds {
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.interaction.tooltip_delay = 1000.0);
        let tex = test_texture(&ctx);
        let mut render = |ui: &mut egui::Ui| -> Response {
            match kind {
                CheckedComponent::PrimaryButton => {
                    primary_button(ui, "Riproduci", Some(Icon::Play))
                }
                CheckedComponent::SecondaryButton => {
                    secondary_button(ui, "Dettagli", Some(Icon::Info))
                }
                CheckedComponent::PosterTexture => {
                    poster_card_texture(ui, Vec2::new(160.0, 240.0), &tex, "Film")
                }
                CheckedComponent::ContinueTexture => continue_card_texture(
                    ui,
                    240.0,
                    &tex,
                    0.5,
                    "Episodio",
                    "S1 E1",
                    Some(0.45),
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
        |ui| {
            poster_card_texture(
                ui,
                Vec2::new(160.0, 240.0),
                &test_texture(ui.ctx()),
                "Film",
            )
        },
        "poster",
    );
    assert_focus_and_enter(
        |ui| {
            continue_card_texture(
                ui,
                240.0,
                &test_texture(ui.ctx()),
                0.5,
                "Episodio",
                "S1 E1",
                Some(0.45),
            )
        },
        "continue",
    );

    // A nav item reached with Tab.
    let ctx = egui::Context::default();
    let names = ["Home", "Film", "Serie"];
    let mut render_nav = |ui: &mut egui::Ui| -> (TopBarResponse, Vec<egui::Id>) {
        let base = ui.id();
        let ids: Vec<egui::Id> = (0..names.len())
            .map(|i| base.with(("top_bar_nav", i)))
            .collect();
        let resp = top_bar(
            ui,
            TopBar {
                nav: &names,
                active: Some(0),
                search: None,
                update: TopBarUpdate::None,
                settings: false,
                profile: TopBarProfile::None,
                loading: false,
            },
        );
        (resp, ids)
    };
    let (_, out0) = run_ui(&ctx, vec![], &mut render_nav);
    assert!(!has_focus_ring(&clipped_shapes_of(&out0)));
    let mut focused_nav = None;
    let mut out_tab = None;
    for _ in 0..8 {
        let ((_, ids), out) = run_ui(&ctx, vec![key_event(egui::Key::Tab)], &mut render_nav);
        if let Some(pos) = ids.iter().position(|id| ctx.memory(|m| m.has_focus(*id))) {
            focused_nav = Some(pos);
            out_tab = Some(out);
            break;
        }
    }
    let focused_nav = focused_nav.expect("Tab should focus a nav item");
    assert!(has_focus_ring(&clipped_shapes_of(&out_tab.unwrap())));
    let ((clicked, _), _) = run_ui(&ctx, vec![key_event(egui::Key::Enter)], &mut render_nav);
    assert_eq!(clicked.nav, Some(focused_nav));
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
    assert_eq!(enabled_hover_fill, BUTTON_LIGHT_HOVER);
    assert_ne!(disabled_hover_fill, enabled_hover_fill);
}

#[test]
fn test_min_hit_areas() {
    let ctx = egui::Context::default();
    let names = ["Home", "Film", "Serie"];
    let mut render_nav = |ui: &mut egui::Ui| -> (TopBarResponse, egui::Id) {
        let id = ui.id().with(("top_bar_nav", 1));
        let resp = top_bar(
            ui,
            TopBar {
                nav: &names,
                active: Some(0),
                search: None,
                update: TopBarUpdate::None,
                settings: false,
                profile: TopBarProfile::None,
                loading: false,
            },
        );
        (resp, id)
    };
    let ((_, nav_id), _) = run_ui(&ctx, vec![], &mut render_nav);
    let nav_rect = ctx.read_response(nav_id).expect("nav response").rect;
    assert!(nav_rect.width() >= MIN_HIT - 1e-3 && nav_rect.height() >= MIN_HIT - 1e-3);
    let click_pos = nav_rect.center() + Vec2::new(0.0, -17.0);
    let (clicked_nav, _) = click_at(&ctx, click_pos, &mut render_nav);
    assert_eq!(clicked_nav.nav, Some(1));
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
        let (_, out) = run_ui_at(&ctx, screen, vec![], |ui| {
            top_bar(
                ui,
                TopBar {
                    nav: &names,
                    active: Some(1),
                    search: None,
                    update: TopBarUpdate::None,
                    settings: true,
                    profile: TopBarProfile::None,
                    loading: false,
                },
            )
        });
        let shapes = clipped_shapes_of(&out);
        for name in names {
            assert!(
                text_shape(&shapes, name).is_some(),
                "width {width}: nav item {name:?} not painted"
            );
        }
        let pad = page_padding(width);
        let settings_left = width - pad - MIN_HIT;
        let nav_limit = settings_left - 8.0 - 24.0;
        for (_, shape) in &shapes {
            let vb = shape.visual_bounding_rect();
            if !vb.is_positive() {
                continue;
            }
            if vb.width() >= width - 0.01 && vb.left() <= 0.01 {
                continue;
            }
            if vb.left() >= settings_left - 0.5 {
                continue;
            }
            assert!(
                vb.right() <= nav_limit + 0.5,
                "width {width}: shape {shape:?} crosses the right controls at {nav_limit}"
            );
        }
    }
}

#[test]
fn test_card_out_of_view_paints_nothing_and_reserves_height() {
    let ctx = egui::Context::default();
    let tex = test_texture(&ctx);
    let mut card_rect = Rect::NOTHING;
    let mut poster_rect = Rect::NOTHING;
    let (_, out) = run_ui(&ctx, vec![], |ui| {
        egui::ScrollArea::vertical()
            .max_height(120.0)
            .show(ui, |ui| {
                ui.add_space(400.0);
                let r = continue_card_texture(
                    ui,
                    220.0,
                    &tex,
                    0.5,
                    "Hidden title",
                    "Hidden subtitle",
                    Some(0.5),
                );
                card_rect = r.rect;
                let p = poster_card_texture(
                    ui,
                    Vec2::new(120.0, 180.0),
                    &tex,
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
    let rects = [
        Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(300.0, 200.0)),
        Rect::from_min_size(Pos2::new(320.0, 0.0), Vec2::new(300.0, 200.0)),
    ];
    let (_, out1) = run_ui(&ctx, vec![], |ui| {
        for r in rects {
            sheet_picture(ui.painter(), r, 0.0, None);
        }
    });
    let created1 = ramp_sets(&out1);
    assert_eq!(created1.len(), 1, "one ramp texture on first frame");
    let ids1 = textured_rect_ids(&out1);
    assert!(!ids1.is_empty());
    assert!(ids1.iter().all(|id| *id == created1[0]));

    let (_, out2) = run_ui(&ctx, vec![], |ui| {
        for r in rects {
            sheet_picture(ui.painter(), r, 0.0, None);
        }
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
    let tex = test_texture(&ctx);
    let _ = run_ui(&ctx, vec![], |_ui| {});
    let (_, out) = run_ui(&ctx, vec![], |ui| {
        section_header(ui, "Sezione");
        let _ = primary_button(ui, "Play", None);
        let _ = continue_card_texture(
            ui,
            240.0,
            &tex,
            0.5,
            "Titolo",
            "Sottotitolo",
            Some(0.5),
        );
        let _ = top_bar(
            ui,
            TopBar {
                nav: &["Home"],
                active: None,
                search: None,
                update: TopBarUpdate::None,
                settings: false,
                profile: TopBarProfile::None,
                loading: false,
            },
        );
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

fn field_bg_rect(output: &egui::FullOutput) -> Rect {
    clipped_shapes_of(output)
        .into_iter()
        .find_map(|(_, shape)| match shape {
            egui::Shape::Rect(r)
                if r.fill == SURFACE && r.rounding == Rounding::same(RADIUS_BTN) =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .expect("search field background rect")
}

fn field_rect_from_response(resp: &Response) -> Rect {
    let left = resp.rect.left() - (FIELD_PAD + FIELD_ICON + FIELD_ICON_GAP);
    let right = resp.rect.right() + MIN_HIT;
    let center_y = resp.rect.center().y;
    Rect::from_min_max(
        Pos2::new(left, center_y - FIELD_HEIGHT * 0.5),
        Pos2::new(right, center_y + FIELD_HEIGHT * 0.5),
    )
}

fn has_stroke_rect(output: &egui::FullOutput, color: Color32) -> bool {
    clipped_shapes_of(output).into_iter().any(|(_, shape)| {
        matches!(
            shape,
            egui::Shape::Rect(r) if r.stroke.width == 1.0 && r.stroke.color == color
        )
    })
}

fn plain_icon_fill(output: &egui::FullOutput) -> Color32 {
    clipped_shapes_of(output)
        .into_iter()
        .find_map(|(_, shape)| match shape {
            egui::Shape::Circle(c) if c.fill != Color32::TRANSPARENT => Some(c.fill),
            _ => None,
        })
        .expect("filled icon circle")
}

fn window_close_center(rect: Rect) -> Pos2 {
    let spill = (MIN_HIT - ICON_PLAIN) * 0.5;
    Pos2::new(
        rect.right() - WINDOW_PAD - MIN_HIT * 0.5 + spill,
        rect.top() + WINDOW_PAD + MIN_HIT * 0.5,
    )
}

#[derive(Clone, Copy, Debug)]
enum NewWidget {
    PlainIcon,
    Field,
    NoticeInfo,
    NoticeError,
    Window,
}

#[test]
fn test_new_widgets_measure_expected_rects() {
    let ctx = egui::Context::default();
    let (r, _) = run_ui(&ctx, vec![], |ui| {
        plain_icon_button(ui, Icon::Close, ICON_PLAIN, "Chiudi")
    });
    assert!((r.rect.width() - MIN_HIT).abs() < 1e-3, "icon w {:?}", r.rect);
    assert!((r.rect.height() - MIN_HIT).abs() < 1e-3, "icon h {:?}", r.rect);

    let mut text = String::new();
    let ctx = egui::Context::default();
    let (_, out) = run_ui(&ctx, vec![], |ui| {
        search_field(ui, "measure", &mut text, "Cerca", 260.0)
    });
    let field = field_bg_rect(&out);
    assert!((field.width() - 260.0).abs() < 1e-3, "field w {:?}", field);
    assert!(
        (field.height() - FIELD_HEIGHT).abs() < 1e-3,
        "field h {:?}",
        field
    );

    let ctx = egui::Context::default();
    let narrow = Rect::from_min_size(Pos2::ZERO, Vec2::new(120.0, 400.0));
    let (_, out) = run_ui_at(&ctx, narrow, vec![], |ui| {
        search_field(ui, "narrow", &mut text, "Cerca", 260.0)
    });
    let field = field_bg_rect(&out);
    assert!(
        (field.width() - 120.0).abs() < 1e-3,
        "narrow field w {:?}",
        field
    );
    assert!((field.height() - FIELD_HEIGHT).abs() < 1e-3);

    let ctx = egui::Context::default();
    let (n, out) = run_ui(&ctx, vec![], |ui| {
        notice(ui, NoticeKind::Info, "Ok", 400.0)
    });
    assert!((n.rect.width() - NOTICE_MIN_W).abs() < 1e-3, "notice w {:?}", n.rect);
    let shapes = clipped_shapes_of(&out);
    let t = text_shape(&shapes, "Ok").expect("notice text");
    let expected_h = (t.galley.size().y + 2.0 * NOTICE_PAD).max(MIN_HIT);
    assert!(
        (n.rect.height() - expected_h).abs() < 1e-3,
        "notice h {} expected {expected_h}",
        n.rect.height()
    );

    let ctx = egui::Context::default();
    let mut content_w = 0.0;
    let (w, _) = run_ui(&ctx, vec![], |ui| {
        window_frame(ui, "Titolo", 300.0, |ui| {
            content_w = ui.available_width();
            ui.allocate_space(Vec2::new(40.0, 20.0));
        })
    });
    assert!((w.rect.width() - 300.0).abs() < 1e-3, "window w {:?}", w.rect);
    assert!((content_w - (300.0 - 2.0 * WINDOW_PAD)).abs() < 1e-3);

    let ctx = egui::Context::default();
    let mut content_w = 0.0;
    let (w, _) = run_ui(&ctx, vec![], |ui| {
        window_frame(ui, "Titolo", 300.0, |ui| {
            content_w = ui.available_width();
            ui.allocate_space(Vec2::new(600.0, 40.0));
        })
    });
    assert!(
        (w.rect.width() - 300.0).abs() < 1e-3,
        "wide contents widened window: {:?}",
        w.rect
    );
    assert!((content_w - (300.0 - 2.0 * WINDOW_PAD)).abs() < 1e-3);

    let ctx = egui::Context::default();
    let (w, _) = run_ui(&ctx, vec![], |ui| {
        window_frame(ui, "Titolo", 300.0, |ui| {
            ui.allocate_space(Vec2::new(10.0, 100.0));
        })
    });
    let expected_h = WINDOW_PAD + MIN_HIT + WINDOW_TITLE_GAP + 100.0 + WINDOW_PAD;
    assert!(
        (w.rect.height() - expected_h).abs() < 1e-3,
        "window h {} expected {expected_h}",
        w.rect.height()
    );
}

#[test]
fn test_new_widgets_paint_inside_their_rect() {
    let kinds = [
        NewWidget::PlainIcon,
        NewWidget::Field,
        NewWidget::NoticeInfo,
        NewWidget::NoticeError,
        NewWidget::Window,
    ];
    for kind in kinds {
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.interaction.tooltip_delay = 1000.0);
        let mut text = String::from("ciao");
        let mut render = |ui: &mut egui::Ui| -> (Rect, Option<Response>) {
            match kind {
                NewWidget::PlainIcon => {
                    let r = plain_icon_button(ui, Icon::Close, ICON_PLAIN, "Chiudi");
                    (r.rect, Some(r))
                }
                NewWidget::Field => {
                    let r = search_field(ui, "inside", &mut text, "Cerca", 240.0);
                    (field_rect_from_response(&r), Some(r))
                }
                NewWidget::NoticeInfo => {
                    let n = notice(ui, NoticeKind::Info, "Avviso", 400.0);
                    (n.rect, None)
                }
                NewWidget::NoticeError => {
                    let n = notice(ui, NoticeKind::Error, "Avviso", 400.0);
                    (n.rect, None)
                }
                NewWidget::Window => {
                    let w = window_frame(ui, "Titolo", 300.0, |ui| {
                        ui.label("Contenuto");
                    });
                    (w.rect, None)
                }
            }
        };

        let ((rest_rect, _), out0) = run_ui(&ctx, vec![], &mut render);
        assert_shapes_inside(&out0, rest_rect, &format!("{kind:?} rest"));
        if matches!(kind, NewWidget::Field) {
            assert!(!has_stroke_rect(&out0, BORDER_HOVER));
            assert!(!has_stroke_rect(&out0, TEXT_MUTED));
        }
        if matches!(kind, NewWidget::PlainIcon) {
            assert!(!has_focus_ring(&clipped_shapes_of(&out0)));
        }

        let hover_pos = match kind {
            NewWidget::PlainIcon | NewWidget::Field => rest_rect.center(),
            NewWidget::NoticeInfo | NewWidget::NoticeError => Pos2::new(
                rest_rect.right() - MIN_HIT * 0.5,
                rest_rect.top() + MIN_HIT * 0.5,
            ),
            NewWidget::Window => window_close_center(rest_rect),
        };
        let ((hover_rect, r_hover), out_hover) = run_ui(
            &ctx,
            vec![egui::Event::PointerMoved(hover_pos)],
            &mut render,
        );
        assert_shapes_inside(&out_hover, hover_rect, &format!("{kind:?} hover"));
        if matches!(kind, NewWidget::PlainIcon) {
            assert!(r_hover.as_ref().unwrap().hovered(), "{kind:?} not hovered");
        }
        if matches!(kind, NewWidget::Field) {
            assert!(
                has_stroke_rect(&out_hover, BORDER_HOVER),
                "field hover border missing"
            );
        }

        let events = match kind {
            NewWidget::PlainIcon | NewWidget::Field => {
                r_hover.as_ref().unwrap().request_focus();
                vec![egui::Event::PointerGone]
            }
            NewWidget::NoticeInfo | NewWidget::NoticeError | NewWidget::Window => {
                vec![egui::Event::PointerGone, key_event(egui::Key::Tab)]
            }
        };
        let ((focus_rect, r_focus), out_focus) = run_ui(&ctx, events, &mut render);
        assert_shapes_inside(&out_focus, focus_rect, &format!("{kind:?} focus"));
        match kind {
            NewWidget::PlainIcon => {
                let r = r_focus.as_ref().unwrap();
                assert!(r.has_focus(), "plain icon not focused");
                assert!(
                    has_focus_ring(&clipped_shapes_of(&out_focus)),
                    "plain icon focus ring missing"
                );
            }
            NewWidget::Field => {
                let r = r_focus.as_ref().unwrap();
                assert!(r.has_focus(), "field text not focused");
                assert!(
                    has_stroke_rect(&out_focus, TEXT_MUTED),
                    "focused field border missing"
                );
                let has_cursor = clipped_shapes_of(&out_focus).iter().any(|(_, s)| {
                    matches!(
                        s,
                        egui::Shape::LineSegment { points, .. }
                            if (points[0].x - points[1].x).abs() < 1e-3
                    )
                });
                assert!(has_cursor, "focused field must paint the text cursor");
            }
            _ => {
                assert!(
                    has_focus_ring(&clipped_shapes_of(&out_focus)),
                    "{kind:?} focus ring missing after Tab"
                );
            }
        }
    }
}

#[test]
fn test_new_widgets_click_targets() {
    let ctx = egui::Context::default();
    let (r, _) = run_ui(&ctx, vec![], |ui| {
        plain_icon_button(ui, Icon::Close, ICON_PLAIN, "Chiudi")
    });
    let icon_pos = r.rect.center();
    let clicked = click_at(&ctx, icon_pos, |ui| {
        plain_icon_button(ui, Icon::Close, ICON_PLAIN, "Chiudi").clicked()
    });
    assert!(clicked, "plain icon button must click");

    let ctx = egui::Context::default();
    let (n, _) = run_ui(&ctx, vec![], |ui| {
        notice(ui, NoticeKind::Info, "Avviso", 400.0)
    });
    let close_pos = Pos2::new(n.rect.right() - MIN_HIT * 0.5, n.rect.top() + MIN_HIT * 0.5);
    let closed = click_at(&ctx, close_pos, |ui| {
        notice(ui, NoticeKind::Info, "Avviso", 400.0).closed
    });
    assert!(closed, "notice close button must close");
    let body_pos = Pos2::new(
        n.rect.left() + NOTICE_PAD + NOTICE_ICON + NOTICE_GAP + 5.0,
        n.rect.center().y,
    );
    let closed_body = click_at(&ctx, body_pos, |ui| {
        notice(ui, NoticeKind::Info, "Avviso", 400.0).closed
    });
    assert!(!closed_body, "click on notice body must not close it");

    let ctx = egui::Context::default();
    let (w, _) = run_ui(&ctx, vec![], |ui| {
        window_frame(ui, "Titolo", 300.0, |_ui| ())
    });
    let closed = click_at(&ctx, window_close_center(w.rect), |ui| {
        window_frame(ui, "Titolo", 300.0, |_ui| ()).closed
    });
    assert!(closed, "window close button must close");
    let title_pos = Pos2::new(
        w.rect.left() + WINDOW_PAD + 10.0,
        w.rect.top() + WINDOW_PAD + MIN_HIT * 0.5,
    );
    let closed_title = click_at(&ctx, title_pos, |ui| {
        window_frame(ui, "Titolo", 300.0, |_ui| ()).closed
    });
    assert!(!closed_title, "click on window title must not close it");

    let ctx = egui::Context::default();
    let btn_rect = std::cell::Cell::new(Rect::NOTHING);
    let mut render = |ui: &mut egui::Ui| -> bool {
        let w = window_frame(ui, "Titolo", 300.0, |ui| {
            let b = ui.button("Apri");
            btn_rect.set(b.rect);
            b.clicked()
        });
        w.inner
    };
    let _ = run_ui(&ctx, vec![], &mut render);
    let rect = btn_rect.get();
    assert!(rect.is_positive(), "contents button missing");
    let clicked = click_at(&ctx, rect.center(), &mut render);
    assert!(clicked, "button inside window contents must receive its click");
}

#[test]
fn test_search_field_focus_typing_and_clear() {
    let ctx = egui::Context::default();
    let mut text = String::new();
    let mut text_id = Id::NULL;
    let mut clear_id = Id::NULL;
    let (_, out_empty) = run_ui(&ctx, vec![], |ui| {
        text_id = ui.id().with(("field", "text"));
        clear_id = ui.id().with(("field", "clear"));
        search_field(ui, "field", &mut text, "Cerca", 240.0)
    });
    let field = field_bg_rect(&out_empty);
    assert!(
        ctx.read_response(clear_id).is_none(),
        "clear button must be absent when text is empty"
    );

    let lens_pos = Pos2::new(
        field.left() + FIELD_PAD + FIELD_ICON * 0.5,
        field.center().y,
    );
    let _ = click_at(&ctx, lens_pos, |ui| {
        search_field(ui, "field", &mut text, "Cerca", 240.0)
    });
    assert!(
        ctx.memory(|m| m.has_focus(text_id)),
        "click on the lens must focus the text"
    );
    let (resp, _) = run_ui(&ctx, vec![egui::Event::Text("ab".to_owned())], |ui| {
        search_field(ui, "field", &mut text, "Cerca", 240.0)
    });
    assert_eq!(text, "ab");
    assert!(resp.changed(), "typed text must mark changed");
    assert!(
        ctx.read_response(clear_id).is_some(),
        "clear button must appear with text"
    );

    let clear_pos = Pos2::new(field.right() - MIN_HIT * 0.5, field.center().y);
    let resp = click_at(&ctx, clear_pos, |ui| {
        search_field(ui, "field", &mut text, "Cerca", 240.0)
    });
    assert!(text.is_empty(), "clear click must empty the text");
    assert!(resp.changed(), "clear click must mark the response changed");
    assert!(
        ctx.memory(|m| m.has_focus(text_id)),
        "clear must return focus to the text"
    );
    let (_, _) = run_ui(&ctx, vec![egui::Event::Text("nuovo".to_owned())], |ui| {
        search_field(ui, "field", &mut text, "Cerca", 240.0)
    });
    assert_eq!(text, "nuovo", "typing after clear must enter the field");

    let ctx = egui::Context::default();
    let mut text = String::from("ciao");
    let mut text_id = Id::NULL;
    let mut clear_id = Id::NULL;
    let _ = run_ui(&ctx, vec![], |ui| {
        text_id = ui.id().with(("enter", "text"));
        clear_id = ui.id().with(("enter", "clear"));
        search_field(ui, "enter", &mut text, "Cerca", 240.0)
    });
    ctx.memory_mut(|m| m.request_focus(clear_id));
    let (r_clear_enter, _) = run_ui(&ctx, vec![key_event(egui::Key::Enter)], |ui| {
        search_field(ui, "enter", &mut text, "Cerca", 240.0)
    });
    assert!(text.is_empty(), "Enter on clear button must empty the text");
    assert!(r_clear_enter.changed());
    assert!(ctx.memory(|m| m.has_focus(text_id)));

    let ctx = egui::Context::default();
    let mut text = String::from("ciao");
    let (r0, _) = run_ui(&ctx, vec![], |ui| {
        search_field(ui, "enter_text", &mut text, "Cerca", 240.0)
    });
    r0.request_focus();
    let (r1, _) = run_ui(&ctx, vec![], |ui| {
        search_field(ui, "enter_text", &mut text, "Cerca", 240.0)
    });
    assert!(r1.has_focus(), "field text should be focused");
    let (r2, _) = run_ui(&ctx, vec![key_event(egui::Key::Enter)], |ui| {
        search_field(ui, "enter_text", &mut text, "Cerca", 240.0)
    });
    assert!(r2.lost_focus(), "Enter must make the field lose focus");
    assert_eq!(text, "ciao", "Enter must not empty the field");
    let (r3, _) = run_ui(&ctx, vec![], |ui| {
        search_field(ui, "enter_text", &mut text, "Cerca", 240.0)
    });
    assert!(!r3.has_focus(), "field must not be focused again after Enter");
}

#[test]
fn test_search_field_long_text_stays_between_lens_and_clear() {
    let ctx = egui::Context::default();
    let long: String = "parola ".repeat(80);
    let mut text = String::new();
    let (empty_resp, out_empty) = run_ui(&ctx, vec![], |ui| {
        search_field(ui, "long", &mut text, "Cerca", 240.0)
    });
    let field = field_bg_rect(&out_empty);

    text = long.clone();
    let mut clear_id = Id::NULL;
    let (resp, out) = run_ui(&ctx, vec![], |ui| {
        clear_id = ui.id().with(("long", "clear"));
        search_field(ui, "long", &mut text, "Cerca", 240.0)
    });
    assert!(
        ctx.read_response(clear_id).is_some(),
        "clear button must exist with long text"
    );
    let lens_right = field.left() + FIELD_PAD + FIELD_ICON;
    let clear_left = field.right() - MIN_HIT;
    let shapes = clipped_shapes_of(&out);
    let mut checked = 0;
    for (clip, shape) in &shapes {
        if let egui::Shape::Text(t) = shape {
            if t.galley.text() == long {
                checked += 1;
                assert!(
                    t.galley.size().x > resp.rect.width(),
                    "long text should overflow the visible text width"
                );
                let clipped = t.visual_bounding_rect().intersect(*clip);
                assert!(clipped.is_positive(), "long text not visible");
                assert!(
                    clipped.min.x >= lens_right - 0.01,
                    "long text starts at {} over lens right {lens_right}",
                    clipped.min.x
                );
                assert!(
                    clipped.max.x <= clear_left + 0.01,
                    "long text ends at {} over clear left {clear_left}",
                    clipped.max.x
                );
                assert!(
                    clipped.min.x >= lens_right - 0.01,
                    "long text clipped left {} over lens right {lens_right}",
                    clipped.min.x
                );
                assert!(
                    (t.pos.x - empty_resp.rect.left()).abs() < 1e-3,
                    "text left edge {} differs from the text area left {} without the clear button",
                    t.pos.x,
                    empty_resp.rect.left()
                );
                assert!(
                    (t.pos.x - (lens_right + FIELD_ICON_GAP)).abs() < 1e-3,
                    "text left edge {} != lens gap end {}",
                    t.pos.x,
                    lens_right + FIELD_ICON_GAP
                );
            }
        }
    }
    assert!(checked > 0, "long text shape not painted");

    assert!(
        (resp.rect.left() - empty_resp.rect.left()).abs() < 1e-3,
        "text left edge moved with clear button: {} vs {}",
        resp.rect.left(),
        empty_resp.rect.left()
    );
    assert!(
        (resp.rect.left() - (field.left() + FIELD_PAD + FIELD_ICON + FIELD_ICON_GAP)).abs()
            < 1e-3
    );
}

#[test]
fn test_notice_wraps_and_marks_error() {
    let ctx = egui::Context::default();
    let long_text = "Questa e una notifica abbastanza lunga da dover andare a capo piu volte dentro il limite massimo di larghezza.";
    let (short_n, _) = run_ui(&ctx, vec![], |ui| {
        notice(ui, NoticeKind::Info, "Breve", 260.0)
    });
    let (long_n, long_out) = run_ui(&ctx, vec![], |ui| {
        notice(ui, NoticeKind::Info, long_text, 260.0)
    });
    assert!(
        long_n.rect.width() <= 260.0 + 1e-3,
        "notice wider than max_width: {:?}",
        long_n.rect
    );
    assert!(
        long_n.rect.height() > short_n.rect.height(),
        "wrapped notice must grow in height"
    );
    let long_shapes = clipped_shapes_of(&long_out);
    let t = text_shape(&long_shapes, long_text).expect("long notice text");
    assert!(t.galley.rows.len() > 1, "long notice text must wrap");

    let word = "A".repeat(200);
    let (word_n, word_out) = run_ui(&ctx, vec![], |ui| {
        notice(ui, NoticeKind::Error, &word, 240.0)
    });
    assert!(
        word_n.rect.width() <= 240.0 + 1e-3,
        "word notice wider than max_width: {:?}",
        word_n.rect
    );
    let word_shapes = clipped_shapes_of(&word_out);
    let wt = text_shape(&word_shapes, &word).expect("word notice text");
    assert!(wt.galley.rows.len() > 1, "unbroken word must break across lines");
    assert!(!wt.galley.elided, "unbroken word must not be cut");
    let chars: usize = wt
        .galley
        .rows
        .iter()
        .map(|r| r.char_count_excluding_newline())
        .sum();
    assert_eq!(chars, 200, "unbroken word lost characters");
    let rest_w = NOTICE_PAD + NOTICE_ICON + NOTICE_GAP + NOTICE_GAP + MIN_HIT;
    assert!(
        wt.galley.size().x <= word_n.rect.width() - rest_w + 1.0,
        "word text width {} exceeds text area {}",
        wt.galley.size().x,
        word_n.rect.width() - rest_w
    );
    assert_shapes_inside(&word_out, word_n.rect, "word notice");

    let (info_n, info_out) = run_ui(&ctx, vec![], |ui| {
        notice(ui, NoticeKind::Info, "Avviso", 400.0)
    });
    let (err_n, err_out) = run_ui(&ctx, vec![], |ui| {
        notice(ui, NoticeKind::Error, "Avviso", 400.0)
    });
    let geometry = |out: &egui::FullOutput| -> Vec<String> {
        clipped_shapes_of(out)
            .into_iter()
            .filter_map(|(_, shape)| match shape {
                egui::Shape::Circle(c) => Some(format!(
                    "C {:.3} {:.3} {:.3}",
                    c.center.x, c.center.y, c.radius
                )),
                egui::Shape::LineSegment { points, .. } => Some(format!(
                    "L {:.3} {:.3} {:.3} {:.3}",
                    points[0].x, points[0].y, points[1].x, points[1].y
                )),
                _ => None,
            })
            .collect()
    };
    let info_geo = geometry(&info_out);
    let err_geo = geometry(&err_out);
    assert!(!info_geo.is_empty());
    assert_ne!(
        info_geo, err_geo,
        "Info and Error must differ by icon shapes, not only colour"
    );
    assert!(
        has_stroke_rect(&err_out, ERROR),
        "Error notice must paint a 1px ERROR border"
    );
    assert!(
        !has_stroke_rect(&info_out, ERROR),
        "Info notice must not paint an ERROR border"
    );
    let bg_of = |out: &egui::FullOutput| -> Rect {
        clipped_shapes_of(out)
            .into_iter()
            .find_map(|(_, shape)| match shape {
                egui::Shape::Rect(r) if r.fill == SURFACE_HOVER => Some(r.rect),
                _ => None,
            })
            .expect("notice background")
    };
    assert!((bg_of(&info_out).width() - info_n.rect.width()).abs() < 1e-3);
    assert!((bg_of(&err_out).width() - err_n.rect.width()).abs() < 1e-3);
    let info_bg = clipped_shapes_of(&info_out)
        .into_iter()
        .find_map(|(_, shape)| match shape {
            egui::Shape::Rect(r) if r.fill == SURFACE_HOVER => Some(r.rounding),
            _ => None,
        })
        .expect("notice background rounding");
    assert_eq!(info_bg, Rounding::same(RADIUS_CARD));
}

#[test]
fn test_window_title_elides_before_close_icon() {
    let ctx = egui::Context::default();
    let long_title =
        "Un titolo di finestra davvero molto molto lungo che non ci sta tutto nel riquadro";
    let (w, out) = run_ui(&ctx, vec![], |ui| {
        window_frame(ui, long_title, 280.0, |_ui| ())
    });
    let shapes = clipped_shapes_of(&out);
    let t = text_shape(&shapes, long_title).expect("window title");
    assert!(t.galley.elided, "long window title must be elided");
    assert_eq!(
        t.galley.job.sections[0].format.font_id.size, FONT_WINDOW_TITLE
    );
    let close_icon_left = w.rect.right() - WINDOW_PAD - ICON_PLAIN;
    assert!(
        t.pos.x >= w.rect.left() + WINDOW_PAD - 1e-3,
        "title starts at {} before content left {}",
        t.pos.x,
        w.rect.left() + WINDOW_PAD
    );
    assert!(
        t.pos.x + t.galley.size().x <= close_icon_left + 1e-3,
        "title ends at {} after close icon left {close_icon_left}",
        t.pos.x + t.galley.size().x
    );
    assert!(
        t.visual_bounding_rect().right() <= close_icon_left + 1e-3,
        "title bounds end at {} after close icon left {close_icon_left}",
        t.visual_bounding_rect().right()
    );
    let panel = clipped_shapes_of(&out)
        .into_iter()
        .find_map(|(_, shape)| match shape {
            egui::Shape::Rect(r) if r.fill == SURFACE => Some(r),
            _ => None,
        })
        .expect("window panel");
    assert_eq!(panel.rounding, Rounding::same(RADIUS_WINDOW));
    assert_eq!(panel.stroke.width, 0.0);
}

#[test]
fn test_disabled_new_widgets_ignore_clicks() {
    let ctx = egui::Context::default();
    let mut render_icon = |ui: &mut egui::Ui| -> Response {
        let mut resp = None;
        ui.add_enabled_ui(false, |ui| {
            resp = Some(plain_icon_button(ui, Icon::Info, ICON_PLAIN, "Chiudi"));
        });
        resp.unwrap()
    };
    let (ri, out_rest) = run_ui(&ctx, vec![], &mut render_icon);
    let rest_fill = plain_icon_fill(&out_rest);
    assert_ne!(
        rest_fill, TEXT_PRIMARY,
        "disabled plain icon must not use the hover colour"
    );
    let center = ri.rect.center();
    let (ri_hover, out_hover) = run_ui(
        &ctx,
        vec![egui::Event::PointerMoved(center)],
        &mut render_icon,
    );
    assert!(!ri_hover.hovered(), "disabled plain icon must not hover");
    assert_eq!(
        plain_icon_fill(&out_hover),
        rest_fill,
        "disabled plain icon must not brighten on hover"
    );
    assert_ne!(
        out_hover.platform_output.cursor_icon,
        egui::CursorIcon::PointingHand
    );
    let clicked = click_at(&ctx, center, &mut render_icon);
    assert!(!clicked.clicked(), "disabled plain icon button must not click");

    let ctx_en = egui::Context::default();
    let mut render_en =
        |ui: &mut egui::Ui| plain_icon_button(ui, Icon::Info, ICON_PLAIN, "Chiudi");
    let (re, _) = run_ui(&ctx_en, vec![], &mut render_en);
    let (_, out_en_hover) = run_ui(
        &ctx_en,
        vec![egui::Event::PointerMoved(re.rect.center())],
        &mut render_en,
    );
    assert_eq!(plain_icon_fill(&out_en_hover), TEXT_PRIMARY);

    let ctx = egui::Context::default();
    let mut text = String::from("ciao");
    let (disabled_resp, _) = run_ui(&ctx, vec![], |ui| {
        let mut resp = None;
        ui.add_enabled_ui(false, |ui| {
            resp = Some(search_field(ui, "dis", &mut text, "Cerca", 240.0));
        });
        resp.unwrap()
    });
    let field = field_rect_from_response(&disabled_resp);
    let clear_pos = Pos2::new(field.right() - MIN_HIT * 0.5, field.center().y);
    let (_, out_hover) = run_ui(&ctx, vec![egui::Event::PointerMoved(clear_pos)], |ui| {
        let mut resp = None;
        ui.add_enabled_ui(false, |ui| {
            resp = Some(search_field(ui, "dis", &mut text, "Cerca", 240.0));
        });
        resp.unwrap()
    });
    assert_ne!(
        out_hover.platform_output.cursor_icon,
        egui::CursorIcon::PointingHand,
        "disabled clear button must not show hand cursor"
    );
    let resp = click_at(&ctx, clear_pos, |ui| {
        let mut resp = None;
        ui.add_enabled_ui(false, |ui| {
            resp = Some(search_field(ui, "dis", &mut text, "Cerca", 240.0));
        });
        resp.unwrap()
    });
    assert_eq!(text, "ciao", "disabled clear button must not empty the text");
    assert!(!resp.changed(), "disabled clear click must not mark changed");

    let ctx = egui::Context::default();
    let (n, _) = run_ui(&ctx, vec![], |ui| {
        let mut r = None;
        ui.add_enabled_ui(false, |ui| {
            r = Some(notice(ui, NoticeKind::Info, "Avviso", 400.0));
        });
        r.unwrap()
    });
    let notice_close = Pos2::new(n.rect.right() - MIN_HIT * 0.5, n.rect.top() + MIN_HIT * 0.5);
    let (_, out_hover) = run_ui(&ctx, vec![egui::Event::PointerMoved(notice_close)], |ui| {
        let mut r = None;
        ui.add_enabled_ui(false, |ui| {
            r = Some(notice(ui, NoticeKind::Info, "Avviso", 400.0));
        });
        r.unwrap()
    });
    assert_ne!(
        out_hover.platform_output.cursor_icon,
        egui::CursorIcon::PointingHand,
        "disabled notice close must not show hand cursor"
    );
    let closed = click_at(&ctx, notice_close, |ui| {
        let mut r = None;
        ui.add_enabled_ui(false, |ui| {
            r = Some(notice(ui, NoticeKind::Info, "Avviso", 400.0));
        });
        r.unwrap().closed
    });
    assert!(!closed, "disabled notice close must not close");

    let ctx = egui::Context::default();
    let (w, _) = run_ui(&ctx, vec![], |ui| {
        let mut r = None;
        ui.add_enabled_ui(false, |ui| {
            r = Some(window_frame(ui, "Titolo", 300.0, |_ui| ()));
        });
        r.unwrap()
    });
    let window_close = window_close_center(w.rect);
    let (_, out_hover) = run_ui(&ctx, vec![egui::Event::PointerMoved(window_close)], |ui| {
        let mut r = None;
        ui.add_enabled_ui(false, |ui| {
            r = Some(window_frame(ui, "Titolo", 300.0, |_ui| ()));
        });
        r.unwrap()
    });
    assert_ne!(
        out_hover.platform_output.cursor_icon,
        egui::CursorIcon::PointingHand,
        "disabled window close must not show hand cursor"
    );
    let closed = click_at(&ctx, window_close, |ui| {
        let mut r = None;
        ui.add_enabled_ui(false, |ui| {
            r = Some(window_frame(ui, "Titolo", 300.0, |_ui| ()));
        });
        r.unwrap().closed
    });
    assert!(!closed, "disabled window close must not close");
}

#[test]
fn test_plain_icon_button_focus_and_enter() {
    assert_focus_and_enter(
        |ui| plain_icon_button(ui, Icon::Close, ICON_PLAIN, "Chiudi"),
        "plain icon",
    );
}

#[test]
fn test_notice_uses_natural_galley_when_text_fits() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let _ = run_ui(&ctx, vec![], |_ui| {});
    const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
    for i in 0..200usize {
        let len = 1 + (i % 60);
        let start = i % 26;
        let text: String = (0..len)
            .map(|k| LETTERS[(start + k) % 26] as char)
            .collect();
        let (n, out) = run_ui(&ctx, vec![], |ui| {
            notice(ui, NoticeKind::Info, &text, 1000.0)
        });
        let shapes = clipped_shapes_of(&out);
        let t = text_shape(&shapes, &text)
            .unwrap_or_else(|| panic!("missing notice text of {len} letters"));
        assert_eq!(
            t.galley.rows.len(),
            1,
            "notice text of {len} letters wrapped into {} rows (notice {:?})",
            t.galley.rows.len(),
            n.rect
        );
        assert!(
            t.galley.job.wrap.max_width.is_infinite(),
            "notice text of {len} letters was laid out again inside {:?}",
            t.galley.job.wrap.max_width
        );
    }
}

#[test]
fn test_search_field_hint_hidden_on_first_typed_letter() {
    let ctx = egui::Context::default();
    let mut text = String::new();
    let (r0, out0) = run_ui(&ctx, vec![], |ui| {
        search_field(ui, "hint", &mut text, "Cerca", 240.0)
    });
    assert!(
        text_shape(&clipped_shapes_of(&out0), "Cerca").is_some(),
        "hint must paint while the field is empty"
    );
    r0.request_focus();
    let (r1, out1) = run_ui(&ctx, vec![], |ui| {
        search_field(ui, "hint", &mut text, "Cerca", 240.0)
    });
    assert!(r1.has_focus(), "text field should be focused");
    assert!(
        text_shape(&clipped_shapes_of(&out1), "Cerca").is_some(),
        "hint must paint before typing"
    );
    let (_, out_typed) = run_ui(&ctx, vec![egui::Event::Text("a".to_owned())], |ui| {
        search_field(ui, "hint", &mut text, "Cerca", 240.0)
    });
    assert_eq!(text, "a");
    assert!(
        text_shape(&clipped_shapes_of(&out_typed), "Cerca").is_none(),
        "hint must not paint in the frame that receives the first letter"
    );
}

#[test]
fn test_window_scroll_contents_stay_within_ui_height() {
    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 400.0));
    let (panel, _) = run_ui_at(&ctx, screen, vec![], |ui| {
        window_frame(ui, "Titolo", 300.0, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.allocate_space(Vec2::new(10.0, 2000.0));
                });
        })
        .rect
    });
    assert!(
        panel.bottom() <= screen.bottom() + 0.01,
        "panel bottom {} passes ui bottom {}",
        panel.bottom(),
        screen.bottom()
    );
}

#[test]
fn test_row_edges() {
    let start = row_edges(0.0, 1000.0, 300.0);
    assert_eq!(
        start,
        RowEdges {
            at_start: true,
            at_end: false
        }
    );
    let middle = row_edges(400.0, 1000.0, 300.0);
    assert_eq!(
        middle,
        RowEdges {
            at_start: false,
            at_end: false
        }
    );
    let end = row_edges(700.0, 1000.0, 300.0);
    assert_eq!(
        end,
        RowEdges {
            at_start: false,
            at_end: true
        }
    );
    assert!(row_edges(0.5, 1000.0, 300.0).at_start);
    assert!(!row_edges(0.51, 1000.0, 300.0).at_start);
    assert!(row_edges(699.5, 1000.0, 300.0).at_end);
    assert!(!row_edges(699.49, 1000.0, 300.0).at_end);
    let fits = row_edges(0.0, 200.0, 300.0);
    assert!(fits.at_start && fits.at_end, "a row that fits is at both ends");
    let empty = row_edges(0.0, 0.0, 300.0);
    assert!(empty.at_start && empty.at_end, "empty content is at both ends");
}

#[test]
fn test_row_cards_and_rank_measures() {
    let ctx = egui::Context::default();
    let ((available_w, header), out) = run_ui(&ctx, vec![], |ui| {
        let aw = ui.available_width();
        let h = row_header(
            ui,
            "Titolo",
            true,
            RowEdges {
                at_start: false,
                at_end: false,
            },
        );
        (aw, h)
    });
    assert!(
        (header.rect.width() - available_w).abs() < 1e-3,
        "header width {} vs available {available_w}",
        header.rect.width()
    );
    assert!((header.rect.height() - MIN_HIT).abs() < 1e-3);
    let shapes = clipped_shapes_of(&out);
    let mut icons: Vec<Rect> = shapes
        .iter()
        .filter_map(|(_, shape)| match shape {
            egui::Shape::Path(_) => Some(shape.visual_bounding_rect()),
            _ => None,
        })
        .collect();
    icons.sort_by(|a, b| a.min.x.partial_cmp(&b.min.x).unwrap());
    assert_eq!(icons.len(), 2, "expected back and forward arrow icons");
    let back_slot = Rect::from_min_size(
        Pos2::new(
            header.rect.right() - 2.0 * MIN_HIT - ROW_ARROW_GAP,
            header.rect.top(),
        ),
        Vec2::splat(MIN_HIT),
    );
    let forward_slot = Rect::from_min_size(
        Pos2::new(header.rect.right() - MIN_HIT, header.rect.top()),
        Vec2::splat(MIN_HIT),
    );
    for (icon, slot, name) in [
        (icons[0], back_slot, "back"),
        (icons[1], forward_slot, "forward"),
    ] {
        assert!(
            icon.min.x >= slot.min.x - 0.01
                && icon.max.x <= slot.max.x + 0.01
                && icon.min.y >= slot.min.y - 0.01
                && icon.max.y <= slot.max.y + 0.01,
            "{name} icon {icon:?} outside its 36x36 slot {slot:?}"
        );
    }
    let click_header = |pos: Pos2, edges: RowEdges| -> RowHeader {
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.interaction.interact_radius = 0.0);
        click_at(&ctx, pos, |ui| row_header(ui, "Titolo", true, edges))
    };
    let middle = RowEdges {
        at_start: false,
        at_end: false,
    };
    let cy = header.rect.center().y;
    let right = header.rect.right();
    assert_eq!(
        click_header(Pos2::new(right - 1.0, cy), middle).step,
        Some(RowStep::Forward),
        "forward arrow must reach the right edge"
    );
    assert_eq!(
        click_header(Pos2::new(right - 35.0, cy), middle).step,
        Some(RowStep::Forward),
        "forward arrow must be 36 px wide"
    );
    assert_eq!(
        click_header(Pos2::new(right - 36.5, cy), middle).step,
        None,
        "no arrow in the gap between the arrows"
    );
    assert_eq!(
        click_header(Pos2::new(right - 1.0, header.rect.top() + 1.0), middle).step,
        Some(RowStep::Forward),
        "forward arrow must reach the row top"
    );
    assert_eq!(
        click_header(Pos2::new(right - 1.0, header.rect.bottom() - 1.0), middle).step,
        Some(RowStep::Forward),
        "forward arrow must reach the row bottom"
    );
    let back_left_inside = right - 2.0 * MIN_HIT - ROW_ARROW_GAP + 1.0;
    let back_right_inside = right - MIN_HIT - ROW_ARROW_GAP - 1.0;
    assert_eq!(
        click_header(Pos2::new(back_left_inside, cy), middle).step,
        Some(RowStep::Back),
        "back arrow must be 36 px wide"
    );
    assert_eq!(
        click_header(Pos2::new(back_right_inside, cy), middle).step,
        Some(RowStep::Back)
    );
    assert_eq!(
        click_header(Pos2::new(back_left_inside - 2.0, cy), middle).step,
        None,
        "nothing to the left of the back arrow"
    );

    for size in [Vec2::new(212.0, 312.0), Vec2::new(304.0, 171.0)] {
        let ctx = egui::Context::default();
        let (r, _) = run_ui(&ctx, vec![], |ui| loading_card(ui, size));
        assert!(
            (r.rect.width() - size.x).abs() < 1e-3 && (r.rect.height() - size.y).abs() < 1e-3,
            "loading card {:?} vs {size:?}",
            r.rect
        );
        let ctx = egui::Context::default();
        let (r, _) = run_ui(&ctx, vec![], |ui| missing_image_card(ui, size, "Film"));
        assert!(
            (r.rect.width() - size.x).abs() < 1e-3 && (r.rect.height() - size.y).abs() < 1e-3,
            "missing card {:?} vs {size:?}",
            r.rect
        );
    }

    assert_eq!(rank_width(1, RANK_POSTER_H), RANK_WIDTH);
    assert_eq!(rank_width(9, RANK_POSTER_H), RANK_WIDTH);
    assert_eq!(rank_width(10, RANK_POSTER_H), RANK_WIDTH_WIDE);
    for (rank, expected_w) in [(1, RANK_WIDTH), (10, RANK_WIDTH_WIDE)] {
        let ctx = egui::Context::default();
        let (r, _) = run_ui(&ctx, vec![], |ui| rank_number(ui, rank, 312.0));
        assert!((r.rect.width() - expected_w * 312.0 / RANK_POSTER_H).abs() < 1e-3);
        assert!((r.rect.height() - 312.0).abs() < 1e-3);
    }
}

#[test]
fn test_new_widgets_paint_inside_rect_at_rest_hover_focus() {
    let long_title =
        "Un titolo di riga davvero molto molto lungo che non entra tutto nel riquadro";
    for width in [1240.0_f32, 300.0] {
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.interaction.tooltip_delay = 1000.0);
        let mut render = |ui: &mut egui::Ui| -> Rect {
            ui.allocate_ui(Vec2::new(width, MIN_HIT), |ui| {
                row_header(
                    ui,
                    long_title,
                    true,
                    RowEdges {
                        at_start: false,
                        at_end: false,
                    },
                )
                .rect
            })
            .inner
        };
        let (rest_rect, out0) = run_ui(&ctx, vec![], &mut render);
        assert_shapes_inside(&out0, rest_rect, &format!("header {width} rest"));
        let hover_pos = Pos2::new(rest_rect.left() + 10.0, rest_rect.center().y);
        let (hover_rect, out_hover) = run_ui(
            &ctx,
            vec![egui::Event::PointerMoved(hover_pos)],
            &mut render,
        );
        assert_shapes_inside(&out_hover, hover_rect, &format!("header {width} hover"));
        let (focus_rect, out_focus) = run_ui(
            &ctx,
            vec![egui::Event::PointerGone, key_event(egui::Key::Tab)],
            &mut render,
        );
        assert!(
            has_focus_ring(&clipped_shapes_of(&out_focus)),
            "header {width}: title focus ring missing"
        );
        assert_shapes_inside(&out_focus, focus_rect, &format!("header {width} focus"));
    }

    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.interaction.tooltip_delay = 1000.0);
    let mut render = |ui: &mut egui::Ui| loading_card(ui, Vec2::new(212.0, 312.0)).rect;
    let (rest_rect, out0) = run_ui(&ctx, vec![], &mut render);
    assert_shapes_inside(&out0, rest_rect, "loading rest");
    let (hover_rect, out_hover) = run_ui(
        &ctx,
        vec![egui::Event::PointerMoved(rest_rect.center())],
        &mut render,
    );
    assert_shapes_inside(&out_hover, hover_rect, "loading hover");

    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.interaction.tooltip_delay = 1000.0);
    let mut render = |ui: &mut egui::Ui| {
        missing_image_card(ui, Vec2::new(212.0, 312.0), "Film").rect
    };
    let (rest_rect, out0) = run_ui(&ctx, vec![], &mut render);
    assert_shapes_inside(&out0, rest_rect, "missing rest");
    let (hover_rect, out_hover) = run_ui(
        &ctx,
        vec![egui::Event::PointerMoved(rest_rect.center())],
        &mut render,
    );
    assert_shapes_inside(&out_hover, hover_rect, "missing hover");
    let (focus_rect, out_focus) = run_ui(
        &ctx,
        vec![egui::Event::PointerGone, key_event(egui::Key::Tab)],
        &mut render,
    );
    assert!(
        has_focus_ring(&clipped_shapes_of(&out_focus)),
        "missing card focus ring missing"
    );
    assert_shapes_inside(&out_focus, focus_rect, "missing focus");

    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    ctx.style_mut(|s| s.interaction.tooltip_delay = 1000.0);
    let _ = run_ui(&ctx, vec![], |_ui| {});
    for rank in 1..=10usize {
        let mut render = |ui: &mut egui::Ui| rank_number(ui, rank, 312.0).rect;
        let (rest_rect, out0) = run_ui(&ctx, vec![], &mut render);
        assert_shapes_inside(&out0, rest_rect, &format!("rank {rank} rest"));
        let (hover_rect, out_hover) = run_ui(
            &ctx,
            vec![egui::Event::PointerMoved(rest_rect.center())],
            &mut render,
        );
        assert_shapes_inside(&out_hover, hover_rect, &format!("rank {rank} hover"));
    }
}

#[test]
fn test_row_header_clicks() {
    let ctx = egui::Context::default();
    let (row_rect, _) = run_ui(&ctx, vec![], |ui| {
        row_header(
            ui,
            "Titolo",
            true,
            RowEdges {
                at_start: false,
                at_end: false,
            },
        )
        .rect
    });
    let click_header = |pos: Pos2, opens: bool, edges: RowEdges| -> RowHeader {
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.interaction.interact_radius = 0.0);
        click_at(&ctx, pos, |ui| row_header(ui, "Titolo", opens, edges))
    };
    let middle = RowEdges {
        at_start: false,
        at_end: false,
    };
    let title_pos = Pos2::new(row_rect.left() + 10.0, row_rect.center().y);
    let title_clicked = click_header(title_pos, true, middle);
    assert!(title_clicked.title_clicked, "title must click");
    assert_eq!(title_clicked.step, None, "title click must not step");

    let above = Pos2::new(
        row_rect.left() + 10.0,
        row_rect.center().y - 17.0,
    );
    let above_clicked = click_header(above, true, middle);
    assert!(
        above_clicked.title_clicked,
        "click 17 px above the title centre must still click the title"
    );
    assert_eq!(above_clicked.step, None);

    let plain = click_header(title_pos, false, middle);
    assert!(!plain.title_clicked, "plain title must not click");
    assert_eq!(plain.step, None);

    let forward_pos = Pos2::new(row_rect.right() - MIN_HIT * 0.5, row_rect.center().y);
    let back_pos = Pos2::new(
        row_rect.right() - 1.5 * MIN_HIT - ROW_ARROW_GAP,
        row_rect.center().y,
    );
    let back = click_header(back_pos, true, middle);
    assert_eq!(back.step, Some(RowStep::Back));
    assert!(!back.title_clicked);
    let forward = click_header(forward_pos, true, middle);
    assert_eq!(forward.step, Some(RowStep::Forward));
    assert!(!forward.title_clicked);

    let at_start = RowEdges {
        at_start: true,
        at_end: false,
    };
    let start_back = click_header(back_pos, true, at_start);
    assert_eq!(start_back.step, None, "back arrow disabled at start");
    assert!(!start_back.title_clicked);
    let start_forward = click_header(forward_pos, true, at_start);
    assert_eq!(
        start_forward.step,
        Some(RowStep::Forward),
        "forward arrow must work at start"
    );

    let at_end = RowEdges {
        at_start: false,
        at_end: true,
    };
    let end_forward = click_header(forward_pos, true, at_end);
    assert_eq!(end_forward.step, None, "forward arrow disabled at end");
    assert!(!end_forward.title_clicked);
    let end_back = click_header(back_pos, true, at_end);
    assert_eq!(
        end_back.step,
        Some(RowStep::Back),
        "back arrow must work at end"
    );

    let both = RowEdges {
        at_start: true,
        at_end: true,
    };
    let ctx_both = egui::Context::default();
    let (_, out_both) = run_ui(&ctx_both, vec![], |ui| {
        row_header(ui, "Titolo", true, both)
    });
    let shapes = clipped_shapes_of(&out_both);
    let arrows_left = row_rect.right() - (2.0 * MIN_HIT + ROW_ARROW_GAP);
    let arrow_shapes: Vec<_> = shapes
        .iter()
        .filter(|(_, shape)| {
            let vb = shape.visual_bounding_rect();
            vb.is_positive() && vb.center().x >= arrows_left - 0.5
        })
        .collect();
    assert!(
        arrow_shapes.is_empty(),
        "no arrow must be painted at both edges: {arrow_shapes:?}"
    );
    let both_back = click_header(back_pos, true, both);
    assert_eq!(both_back.step, None);
    assert!(!both_back.title_clicked);
    let both_forward = click_header(forward_pos, true, both);
    assert_eq!(both_forward.step, None);
    assert!(!both_forward.title_clicked);
}

#[test]
fn test_row_header_title_stable_and_chevron() {
    let long_title =
        "Un titolo di riga davvero molto molto lungo che non entra tutto nel riquadro";
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.interaction.tooltip_delay = 1000.0);
    let middle = RowEdges {
        at_start: false,
        at_end: false,
    };
    let arrows_w = 2.0 * MIN_HIT + ROW_ARROW_GAP;
    let (row_rect, out_rest) = run_ui(&ctx, vec![], |ui| {
        row_header(ui, "Titolo", true, middle).rect
    });
    let title_x = |out: &egui::FullOutput| -> f32 {
        text_shape(&clipped_shapes_of(out), "Titolo")
            .expect("missing title")
            .pos
            .x
    };
    let arrows_left = row_rect.right() - arrows_w;
    let chevrons = |out: &egui::FullOutput| -> Vec<Rect> {
        clipped_shapes_of(out)
            .into_iter()
            .filter_map(|(_, shape)| match &shape {
                egui::Shape::Path(p)
                    if matches!(
                        p.stroke.color,
                        egui::epaint::ColorMode::Solid(c) if c == TEXT_MUTED
                    ) =>
                {
                    let r = shape.visual_bounding_rect();
                    if r.is_positive() && r.center().x < arrows_left - 0.5 {
                        Some(r)
                    } else {
                        None
                    }
                }
                _ => None,
            })
            .collect()
    };
    let rest_x = title_x(&out_rest);
    assert!(
        chevrons(&out_rest).is_empty(),
        "chevron must not show at rest"
    );
    let title_hover = Pos2::new(row_rect.left() + 10.0, row_rect.center().y);
    let mut render_middle = |ui: &mut egui::Ui| {
        row_header(ui, "Titolo", true, middle);
    };
    let (_, out_hover) = run_ui(
        &ctx,
        vec![egui::Event::PointerMoved(title_hover)],
        &mut render_middle,
    );
    assert!((title_x(&out_hover) - rest_x).abs() < 1e-3, "title x moved on hover");
    let hover_chevrons = chevrons(&out_hover);
    assert_eq!(hover_chevrons.len(), 1, "chevron must show on hover");
    assert!(hover_chevrons[0].width() <= ROW_CHEVRON + 1.0);
    assert!(hover_chevrons[0].height() <= ROW_CHEVRON + 1.0);

    let ctx_focus = egui::Context::default();
    ctx_focus.style_mut(|s| s.interaction.tooltip_delay = 1000.0);
    let _ = run_ui(&ctx_focus, vec![], |ui| {
        row_header(ui, "Titolo", true, middle);
    });
    let mut render_focus = |ui: &mut egui::Ui| {
        row_header(ui, "Titolo", true, middle);
    };
    let (_, out_focus) = run_ui(
        &ctx_focus,
        vec![key_event(egui::Key::Tab)],
        &mut render_focus,
    );
    assert!((title_x(&out_focus) - rest_x).abs() < 1e-3, "title x moved on focus");
    assert_eq!(chevrons(&out_focus).len(), 1, "chevron must show on focus");

    for edges in [
        RowEdges {
            at_start: true,
            at_end: false,
        },
        RowEdges {
            at_start: false,
            at_end: true,
        },
        RowEdges {
            at_start: true,
            at_end: true,
        },
    ] {
        let ctx_e = egui::Context::default();
        let (_, out_e) = run_ui(&ctx_e, vec![], |ui| {
            row_header(ui, "Titolo", true, edges);
        });
        assert!(
            (title_x(&out_e) - rest_x).abs() < 1e-3,
            "title x moved at edges {edges:?}"
        );
    }

    let ctx_plain = egui::Context::default();
    ctx_plain.style_mut(|s| s.interaction.tooltip_delay = 1000.0);
    let _ = run_ui(&ctx_plain, vec![], |ui| {
        row_header(ui, "Titolo", false, middle);
    });
    let mut render_plain = |ui: &mut egui::Ui| {
        row_header(ui, "Titolo", false, middle);
    };
    let (_, out_plain_hover) = run_ui(
        &ctx_plain,
        vec![egui::Event::PointerMoved(title_hover)],
        &mut render_plain,
    );
    assert!(
        chevrons(&out_plain_hover).is_empty(),
        "a title that does not open has no chevron"
    );

    let ctx_long = egui::Context::default();
    let (long_rect, out_long) = run_ui(&ctx_long, vec![], |ui| {
        ui.allocate_ui(Vec2::new(300.0, MIN_HIT), |ui| {
            row_header(ui, long_title, true, middle).rect
        })
        .inner
    });
    let shapes = clipped_shapes_of(&out_long);
    let long_shape = text_shape(&shapes, long_title).expect("missing long title");
    assert!(long_shape.galley.elided, "long title must be elided");
    let long_arrows_left = long_rect.right() - arrows_w;
    assert!(
        long_shape.pos.x + long_shape.galley.size().x
            <= long_arrows_left - ROW_CHEVRON_GAP - ROW_CHEVRON + 1e-3,
        "long title right {} overlaps arrows at {long_arrows_left}",
        long_shape.pos.x + long_shape.galley.size().x
    );

    let ctx_enter = egui::Context::default();
    let (_, out0) = run_ui(&ctx_enter, vec![], |ui| {
        row_header(ui, "Titolo", true, middle);
    });
    assert!(!has_focus_ring(&clipped_shapes_of(&out0)));
    let mut render_enter = |ui: &mut egui::Ui| {
        row_header(ui, "Titolo", true, middle)
    };
    let (_, out1) = run_ui(&ctx_enter, vec![key_event(egui::Key::Tab)], &mut render_enter);
    assert!(
        has_focus_ring(&clipped_shapes_of(&out1)),
        "Tab must focus the row title"
    );
    let (enter, _) = run_ui(&ctx_enter, vec![key_event(egui::Key::Enter)], &mut render_enter);
    assert!(enter.title_clicked, "Enter on focused title must click it");
    assert_eq!(enter.step, None);
}

#[test]
fn test_missing_image_card_click_focus_and_name() {
    let ctx = egui::Context::default();
    let (rect, _) = run_ui(&ctx, vec![], |ui| {
        missing_image_card(ui, Vec2::new(212.0, 312.0), "Film").rect
    });
    let clicked = click_at(&ctx, rect.center(), |ui| {
        missing_image_card(ui, Vec2::new(212.0, 312.0), "Film").clicked()
    });
    assert!(clicked, "missing image card must click");
    assert_focus_and_enter(
        |ui| missing_image_card(ui, Vec2::new(212.0, 312.0), "Film"),
        "missing image card",
    );

    let forty_words = (0..40)
        .map(|i| format!("parola{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    let ctx = egui::Context::default();
    let (_, out) = run_ui(&ctx, vec![], |ui| {
        missing_image_card(ui, Vec2::new(212.0, 312.0), &forty_words)
    });
    let shapes = clipped_shapes_of(&out);
    let t = text_shape(&shapes, &forty_words).expect("missing 40-word name");
    assert!(
        t.galley.rows.len() <= CARD_NAME_LINES,
        "name used {} rows",
        t.galley.rows.len()
    );
    assert!(t.galley.elided, "40-word name must be elided");

    let ctx = egui::Context::default();
    let (short_rect, out_short) = run_ui(&ctx, vec![], |ui| {
        missing_image_card(ui, Vec2::new(304.0, 60.0), &forty_words).rect
    });
    assert_shapes_inside(&out_short, short_rect, "missing 304x60 long name");

    let word = "M".repeat(100);
    let ctx = egui::Context::default();
    let (word_rect, out_word) = run_ui(&ctx, vec![], |ui| {
        missing_image_card(ui, Vec2::new(304.0, 60.0), &word).rect
    });
    assert_shapes_inside(&out_word, word_rect, "missing unbroken word");
    let word_shapes = clipped_shapes_of(&out_word);
    let wt = text_shape(&word_shapes, &word).expect("missing unbroken word text");
    assert!(
        wt.galley.rows.len() <= CARD_NAME_LINES,
        "unbroken word used {} rows",
        wt.galley.rows.len()
    );

    let ctx = egui::Context::default();
    let (short_name_rect, out_name) = run_ui(&ctx, vec![], |ui| {
        missing_image_card(ui, Vec2::new(212.0, 312.0), "Film").rect
    });
    let name_shapes = clipped_shapes_of(&out_name);
    let nt = text_shape(&name_shapes, "Film").expect("missing short name");
    assert!(!nt.galley.elided, "short name must be painted whole");
    assert_eq!(nt.galley.rows.len(), 1);
    let chars: usize = nt
        .galley
        .rows
        .iter()
        .map(|r| r.char_count_excluding_newline())
        .sum();
    assert_eq!(chars, 4, "short name lost characters");
    let painted = nt.galley.rect.translate(nt.pos.to_vec2());
    assert!(
        (painted.center().x - short_name_rect.center().x).abs() <= 1.0,
        "name centre x {} vs card centre {}",
        painted.center().x,
        short_name_rect.center().x
    );
    assert!(
        (painted.center().y - short_name_rect.center().y).abs() <= 1.0,
        "name centre y {} vs card centre {}",
        painted.center().y,
        short_name_rect.center().y
    );

    let ctx = egui::Context::default();
    let (_, out_empty) = run_ui(&ctx, vec![], |ui| {
        missing_image_card(ui, Vec2::new(212.0, 312.0), "")
    });
    assert!(
        clipped_shapes_of(&out_empty)
            .iter()
            .all(|(_, shape)| !matches!(shape, egui::Shape::Text(_))),
        "empty name must paint no text"
    );
}

#[test]
fn test_loading_card_is_inert_and_static() {
    let ctx = egui::Context::default();
    let (r0, _) = run_ui(&ctx, vec![], |ui| {
        loading_card(ui, Vec2::new(212.0, 312.0))
    });
    let clicked = click_at(&ctx, r0.rect.center(), |ui| {
        loading_card(ui, Vec2::new(212.0, 312.0))
    });
    assert!(!clicked.clicked(), "loading card must not click");
    assert!(!clicked.changed());
    let mut render_loading = |ui: &mut egui::Ui| {
        loading_card(ui, Vec2::new(212.0, 312.0))
    };
    let (_, out_hover) = run_ui(
        &ctx,
        vec![egui::Event::PointerMoved(r0.rect.center())],
        &mut render_loading,
    );
    assert_ne!(
        out_hover.platform_output.cursor_icon,
        egui::CursorIcon::PointingHand,
        "loading card must not show the hand cursor"
    );

    let ctx_tab = egui::Context::default();
    let _ = run_ui(&ctx_tab, vec![], |ui| {
        loading_card(ui, Vec2::new(212.0, 312.0));
    });
    let (r_tab, out_tab) = run_ui(
        &ctx_tab,
        vec![key_event(egui::Key::Tab)],
        &mut render_loading,
    );
    assert!(!r_tab.has_focus(), "loading card must not be focusable");
    assert!(!has_focus_ring(&clipped_shapes_of(&out_tab)));

    let ctx_static = egui::Context::default();
    for _ in 0..3 {
        let _ = run_ui(&ctx_static, vec![], |ui| {
            loading_card(ui, Vec2::new(212.0, 312.0));
        });
    }
    let (_, out_static) = run_ui(&ctx_static, vec![], |ui| {
        loading_card(ui, Vec2::new(212.0, 312.0));
    });
    assert_eq!(
        out_static.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
        std::time::Duration::MAX,
        "loading card must not request a repaint"
    );
}

#[test]
fn test_rank_number_click_tab_and_glyph_bounds() {
    let ctx = egui::Context::default();
    let (r0, _) = run_ui(&ctx, vec![], |ui| rank_number(ui, 1, 312.0));
    let clicked = click_at(&ctx, r0.rect.center(), |ui| {
        rank_number(ui, 1, 312.0).clicked()
    });
    assert!(clicked, "rank number must click");

    let ctx_tab = egui::Context::default();
    let _ = run_ui(&ctx_tab, vec![], |ui| rank_number(ui, 1, 312.0));
    let mut render_rank = |ui: &mut egui::Ui| rank_number(ui, 1, 312.0);
    let (r_tab, _) = run_ui(&ctx_tab, vec![key_event(egui::Key::Tab)], &mut render_rank);
    assert!(!r_tab.has_focus(), "rank number must not be focusable");

    let ctx_i = egui::Context::default();
    crate::theme::load_fonts(&ctx_i);
    let _ = run_ui(&ctx_i, vec![], |_ui| {});
    let mut font_sizes = std::collections::HashMap::new();
    for rank in 1..=10usize {
        let (rect, out) = run_ui(&ctx_i, vec![], |ui| {
            rank_number(ui, rank, 312.0).rect
        });
        let text = rank.to_string();
        let shapes = clipped_shapes_of(&out);
        let t = text_shape(&shapes, &text)
            .unwrap_or_else(|| panic!("missing rank {rank} text"));
        let glyphs = t.galley.mesh_bounds.translate(t.pos.to_vec2());
        assert!(
            (glyphs.max.y - rect.bottom()).abs() <= 1.0,
            "rank {rank}: glyph bottom {} vs rect bottom {}",
            glyphs.max.y,
            rect.bottom()
        );
        assert!(
            glyphs.min.x >= rect.left() - 1e-3 && glyphs.max.x <= rect.right() + 1e-3,
            "rank {rank}: glyph x {:?} outside rect {:?}",
            glyphs,
            rect
        );
        assert!(
            glyphs.min.y >= rect.top() - 1e-3,
            "rank {rank}: glyph top {} above rect top {}",
            glyphs.min.y,
            rect.top()
        );
        let size = t.galley.job.sections[0].format.font_id.size;
        font_sizes.insert(rank, size);
    }
    assert_eq!(
        font_sizes[&9], font_sizes[&10],
        "ranks 9 and 10 must use the same font size"
    );
}

#[test]
fn test_rank_numbers_right_align_ten_px_left_of_rect_edge() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    let _ = run_ui(&ctx, vec![], |_ui| {});
    for rank in 1..=10usize {
        let (rect, out) = run_ui(&ctx, vec![], |ui| rank_number(ui, rank, 312.0).rect);
        let gap = 10.0 * 312.0 / RANK_POSTER_H;
        let shapes = clipped_shapes_of(&out);
        let t = text_shape(&shapes, &rank.to_string())
            .unwrap_or_else(|| panic!("missing rank {rank} text"));
        let glyphs = t.galley.mesh_bounds.translate(t.pos.to_vec2());
        assert!(
            (glyphs.max.x - (rect.right() - gap)).abs() <= 1.0,
            "rank {rank}: glyph right {} != rect right - {gap} = {}",
            glyphs.max.x,
            rect.right() - gap
        );
        assert!(
            glyphs.min.x >= rect.left() - 1e-3,
            "rank {rank}: glyph left {} outside rect left {}",
            glyphs.min.x,
            rect.left()
        );
    }
}

#[test]
fn test_new_widgets_out_of_view_paint_nothing_and_keep_height() {
    let ctx = egui::Context::default();
    let long_title = "Titolo lunghissimo che non entra";
    let mut rects: Vec<(&str, Rect)> = Vec::new();
    let (_, out) = run_ui(&ctx, vec![], |ui| {
        egui::ScrollArea::vertical()
            .max_height(120.0)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.add_space(400.0);
                let row = row_header(
                    ui,
                    long_title,
                    true,
                    RowEdges {
                        at_start: false,
                        at_end: false,
                    },
                );
                rects.push(("row", row.rect));
                let loading = loading_card(ui, Vec2::new(212.0, 312.0));
                rects.push(("loading", loading.rect));
                let missing = missing_image_card(ui, Vec2::new(212.0, 312.0), "Film");
                rects.push(("missing", missing.rect));
                let rank = rank_number(ui, 1, 312.0);
                rects.push(("rank", rank.rect));
            });
    });
    for (name, rect) in &rects {
        assert!(
            rect.top() > 120.0,
            "{name} should be below the visible scroll area: {rect:?}"
        );
    }
    assert!((rects[0].1.height() - MIN_HIT).abs() < 1e-3);
    assert!((rects[1].1.height() - 312.0).abs() < 1e-3);
    assert!((rects[2].1.height() - 312.0).abs() < 1e-3);
    assert!((rects[3].1.height() - 312.0).abs() < 1e-3);
    assert!((rects[3].1.width() - RANK_WIDTH * 312.0 / RANK_POSTER_H).abs() < 1e-3);
    assert!(text_shape(&clipped_shapes_of(&out), long_title).is_none());
    for (_, shape) in clipped_shapes_of(&out) {
        let vb = shape.visual_bounding_rect();
        if !vb.is_positive() {
            continue;
        }
        for (name, rect) in &rects {
            assert!(
                !vb.intersects(*rect),
                "{name}: off-screen widget painted shape {shape:?} at {vb:?}"
            );
        }
    }
}


#[test]
fn compact_button_look_hover_focus_and_disabled() {
    let ctx = egui::Context::default();
    load_fonts(&ctx);
    let _ = run_ui(&ctx, vec![], |_| {});
    let (r0, out0) = run_ui(&ctx, vec![], |ui| compact_button(ui, "Copia"));
    assert!((r0.rect.height() - MIN_HIT).abs() < 1e-3);
    let shapes = clipped_shapes_of(&out0);
    let t = text_shape(&shapes, "Copia").expect("compact text");
    let fmt = &t.galley.job.sections[0].format;
    assert!((fmt.font_id.size - FONT_META).abs() < 1e-3);
    assert_eq!(fmt.font_id.family, semi_family(&ctx));
    assert_eq!(fmt.color, TEXT_PRIMARY);
    assert!((t.pos.x - (r0.rect.left() + COMPACT_BUTTON_PAD_X)).abs() < 1e-3);
    let bg = shapes
        .iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Rect(r) if r.fill == BUTTON_SOFT => Some(r.rect),
            _ => None,
        })
        .expect("compact fill");
    assert!((bg.width() - (t.galley.size().x + 2.0 * COMPACT_BUTTON_PAD_X)).abs() < 1e-3);
    assert!((bg.height() - MIN_HIT).abs() < 1e-3);
    assert!(shapes
        .iter()
        .all(|(_, s)| !matches!(s, egui::Shape::Rect(r) if r.stroke.width > 0.0)));

    let mut render = |ui: &mut egui::Ui| compact_button(ui, "Copia");
    let (_, out_h) = run_ui(
        &ctx,
        vec![egui::Event::PointerMoved(r0.rect.center())],
        &mut render,
    );
    assert!(clipped_shapes_of(&out_h).iter().any(|(_, s)| matches!(
        s,
        egui::Shape::Rect(r) if r.fill == BUTTON_SOFT_HOVER
    )));
    assert_eq!(out_h.platform_output.cursor_icon, egui::CursorIcon::PointingHand);

    assert_focus_and_enter(|ui| compact_button(ui, "Copia"), "compact");

    let ctx_dis = egui::Context::default();
    let mut render_dis = |ui: &mut egui::Ui| -> Response {
        let mut resp = None;
        ui.add_enabled_ui(false, |ui| {
            resp = Some(compact_button(ui, "Copia"));
        });
        resp.unwrap()
    };
    let (d0, _) = run_ui(&ctx_dis, vec![], &mut render_dis);
    let _ = run_ui(
        &ctx_dis,
        vec![egui::Event::PointerMoved(d0.rect.center())],
        &mut render_dis,
    );
    let _ = run_ui(
        &ctx_dis,
        vec![press_event(d0.rect.center(), true)],
        &mut render_dis,
    );
    let (d1, _) = run_ui(
        &ctx_dis,
        vec![press_event(d0.rect.center(), false)],
        &mut render_dis,
    );
    assert!(!d1.clicked(), "disabled compact button ignores clicks");
}

#[test]
fn search_field_on_window_fills_control_and_clears() {
    let ctx = egui::Context::default();
    let mut text = String::new();
    let (_, out) = run_ui(&ctx, vec![], |ui| {
        search_field_on_window(ui, "onwin", &mut text, "Cerca", 240.0)
    });
    let shapes = clipped_shapes_of(&out);
    let bg = shapes
        .iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Rect(r)
                if r.fill == CONTROL && r.rounding == Rounding::same(RADIUS_BTN) =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .expect("window field fill");
    assert!((bg.width() - 240.0).abs() < 1e-3);
    assert!((bg.height() - FIELD_HEIGHT).abs() < 1e-3);
    assert!(text_shape(&shapes, "Cerca").is_some());
    assert!(!shapes
        .iter()
        .any(|(_, s)| matches!(s, egui::Shape::Rect(r) if r.fill == SURFACE)));

    text = "ciao".into();
    let mut clear_id = Id::NULL;
    let (_, out2) = run_ui(&ctx, vec![], |ui| {
        clear_id = ui.id().with(("onwin", "clear"));
        search_field_on_window(ui, "onwin", &mut text, "Cerca", 240.0)
    });
    assert!(ctx.read_response(clear_id).is_some());
    assert!(text_shape(&clipped_shapes_of(&out2), "ciao").is_some());
    let clear_pos = Pos2::new(bg.right() - MIN_HIT * 0.5, bg.center().y);
    let _ = click_at(&ctx, clear_pos, |ui| {
        search_field_on_window(ui, "onwin", &mut text, "Cerca", 240.0)
    });
    assert!(text.is_empty(), "clear button empties window field");
}
