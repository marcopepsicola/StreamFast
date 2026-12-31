use eframe::egui::{self, CursorIcon, Pos2, Rect, Rounding, Vec2};

use crate::theme::*;

use super::buttons::primary_button;
use super::icons::Icon;
use super::player::*;
use super::test_kit::*;

fn check_rest_hover_focus(
    name: &str,
    mut render: impl FnMut(&mut egui::Ui) -> egui::Response,
) {
    // Rest.
    let ctx = egui::Context::default();
    let (r0, out0) = run_ui(&ctx, vec![], &mut render);
    assert_shapes_inside(&out0, r0.rect, &format!("{name} rest"));
    // Hover.
    let center = r0.rect.center();
    let (r1, out1) = run_ui(&ctx, vec![egui::Event::PointerMoved(center)], &mut render);
    assert_shapes_inside(&out1, r1.rect, &format!("{name} hover"));
    assert_eq!(
        out1.platform_output.cursor_icon,
        CursorIcon::PointingHand,
        "{name}: hover cursor"
    );
    // Keyboard focus.
    let ctx_f = egui::Context::default();
    let (rf0, _) = run_ui(&ctx_f, vec![], &mut render);
    rf0.request_focus();
    let (rf1, out_f) = run_ui(&ctx_f, vec![], &mut render);
    assert!(rf1.has_focus(), "{name}: no keyboard focus");
    assert!(
        has_focus_ring(&clipped_shapes_of(&out_f)),
        "{name}: focus ring missing"
    );
    assert_shapes_inside(&out_f, rf1.rect, &format!("{name} focus"));
}

#[test]
fn test_player_buttons_paint_inside_rect_in_all_states() {
    check_rest_hover_focus("overlay_icon_button", |ui| {
        overlay_icon_button(ui, Icon::Play)
    });
    check_rest_hover_focus("overlay_icon_button_back", |ui| {
        overlay_icon_button(ui, Icon::Back)
    });
    check_rest_hover_focus("overlay_button unfilled", |ui| {
        overlay_button(ui, "-10s", false, false)
    });
    check_rest_hover_focus("overlay_button filled", |ui| {
        overlay_button(ui, "Versioni", true, false)
    });
    check_rest_hover_focus("overlay_button active", |ui| {
        overlay_button(ui, "Versioni", true, true)
    });
}

#[test]
fn test_overlay_select_inside_rect_in_all_states_and_width_cap() {
    let options = ["Italiano", "English", "Nessuno"];
    check_rest_hover_focus("overlay_select", |ui| {
        overlay_select(ui, "player_sub_lang", "Sub: Italiano", &options, Some(0)).response
    });

    // Closed width never exceeds PLAYER_SELECT_MAX_W.
    let long_current = format!("Sub: {}", "Canale molto lungo ".repeat(8));
    let long_options = [
        "Italiano",
        "Un'opzione con un nome molto molto lungo per il test",
        "Nessuno",
    ];
    for screen_w in [1280.0_f32, 900.0, 320.0] {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(screen_w, 600.0));
        for (current, opts, selected) in [
            ("Sub: IT", &options[..], Some(0)),
            (long_current.as_str(), &long_options[..], Some(1)),
        ] {
            let (resp, out) = run_ui_at(&ctx, screen, vec![], |ui| {
                overlay_select(ui, "player_sub_lang", current, opts, selected)
            });
            assert!(
                resp.response.rect.width() <= PLAYER_SELECT_MAX_W + 0.01,
                "closed width {} > PLAYER_SELECT_MAX_W at screen {screen_w} current {current:?}",
                resp.response.rect.width()
            );
            assert!(
                resp.response.rect.width() > 0.0,
                "closed width must be positive"
            );
            assert_shapes_inside(&out, resp.response.rect, "select width cap");
        }
    }
}

#[test]
fn test_player_paint_widgets_inside_their_bounds() {
    let ctx = egui::Context::default();
    let screen = default_screen();

    // overlay_loading: content inside its pill, pill inside the window.
    let (_, out) = run_ui_at(&ctx, screen, vec![], |ui| {
        overlay_loading(ui, screen.center(), "Caricamento video...");
    });
    let pill = clipped_shapes_of(&out)
        .into_iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Rect(r) if r.fill == PLAY_DISC => Some(r.rect),
            _ => None,
        })
        .expect("loading pill");
    assert!(screen.contains_rect(pill), "loading pill outside window");
    assert_shapes_inside(&out, pill, "overlay_loading");
    assert!(text_shapes(&shapes_of(&out))
        .iter()
        .any(|t| t == "Caricamento video..."));

    // paint_steady_time: exact text inside the rect around right_center.
    let right_center = Pos2::new(380.0, 60.0);
    let (_, out) = run_ui(&ctx, vec![], |ui| {
        paint_steady_time(ui.painter(), right_center, "-08:58", TEXT_PRIMARY);
    });
    assert!(
        text_shapes(&shapes_of(&out))
            .iter()
            .any(|t| t == "-08:58"),
        "steady time text"
    );
    let clipped = clipped_shapes_of(&out);
    let text = text_shape(&clipped, "-08:58").expect("steady time shape");
    assert_eq!(text.galley.job.text, "-08:58");
    let steady_rect = Rect::from_min_max(
        Pos2::new(right_center.x - 120.0, right_center.y - 20.0),
        Pos2::new(right_center.x + 1.0, right_center.y + 20.0),
    );
    assert_shapes_inside(&out, steady_rect, "paint_steady_time");
}

fn message_panel(shapes: &[(Rect, egui::Shape)]) -> Rect {
    shapes
        .iter()
        .find_map(|(_, s)| match s {
            egui::Shape::Rect(r)
                if r.fill == SURFACE && r.rounding == Rounding::same(RADIUS_WINDOW) =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .expect("message panel")
}

#[test]
fn test_player_message_paints_inside_bounds_in_all_states() {
    let bounds = Rect::from_min_size(Pos2::new(40.0, 40.0), Vec2::new(600.0, 400.0));
    let message = "Un messaggio di errore abbastanza lungo da andare a capo dentro il pannello.";

    // Rest.
    let ctx = egui::Context::default();
    let mut resp: Option<egui::Response> = None;
    let (_, out) = run_ui(&ctx, vec![], |ui| {
        let mut r = None;
        player_message(ui, bounds, None, message, BUTTON_HEIGHT, 160.0, |ui| {
            r = Some(primary_button(ui, "Scegli", None));
        });
        resp = r;
    });
    let r0 = resp.expect("action button");
    let panel = message_panel(&clipped_shapes_of(&out));
    assert!(bounds.contains_rect(panel), "message panel outside bounds");
    assert_shapes_inside(&out, panel, "player_message rest");
    assert!(
        panel.contains_rect(r0.rect),
        "action button outside panel: {:?} vs {:?}",
        r0.rect,
        panel
    );

    // Hover the action button.
    let mut resp_hover: Option<egui::Response> = None;
    let (_, out_h) = run_ui(&ctx, vec![egui::Event::PointerMoved(r0.rect.center())], |ui| {
        let mut r = None;
        player_message(ui, bounds, None, message, BUTTON_HEIGHT, 160.0, |ui| {
            r = Some(primary_button(ui, "Scegli", None));
        });
        resp_hover = r;
    });
    let r_hover = resp_hover.expect("action button hover");
    assert_eq!(out_h.platform_output.cursor_icon, CursorIcon::PointingHand);
    let panel_h = message_panel(&clipped_shapes_of(&out_h));
    assert_shapes_inside(&out_h, panel_h, "player_message hover");
    assert!(panel_h.contains_rect(r_hover.rect));

    // Keyboard focus on the action button.
    let ctx_f = egui::Context::default();
    let mut resp_f: Option<egui::Response> = None;
    let _ = run_ui(&ctx_f, vec![], |ui| {
        let mut r = None;
        player_message(ui, bounds, None, message, BUTTON_HEIGHT, 160.0, |ui| {
            r = Some(primary_button(ui, "Scegli", None));
        });
        resp_f = r;
    });
    resp_f.take().expect("action button focus setup").request_focus();
    let mut resp_f2: Option<egui::Response> = None;
    let (_, out_f) = run_ui(&ctx_f, vec![], |ui| {
        let mut r = None;
        player_message(ui, bounds, None, message, BUTTON_HEIGHT, 160.0, |ui| {
            r = Some(primary_button(ui, "Scegli", None));
        });
        resp_f2 = r;
    });
    let r_f = resp_f2.expect("action button focused");
    assert!(r_f.has_focus(), "action button focus");
    assert!(
        has_focus_ring(&clipped_shapes_of(&out_f)),
        "message action focus ring"
    );
    let panel_f = message_panel(&clipped_shapes_of(&out_f));
    assert_shapes_inside(&out_f, panel_f, "player_message focus");
    assert!(panel_f.contains_rect(r_f.rect));
}

#[test]
fn test_paint_seek_bar_at_zero_half_one_and_nan() {
    let bar = Rect::from_min_size(Pos2::new(100.0, 80.0), Vec2::new(320.0, 20.0));
    for active in [false, true] {
        let expected_h = if active {
            PLAYER_BAR_ACTIVE_H
        } else {
            PROGRESS_HEIGHT
        };
        for (progress, expected) in [
            (0.0_f32, 0.0_f32),
            (0.5_f32, 0.5_f32),
            (1.0_f32, 1.0_f32),
            (f32::NAN, 0.0_f32),
        ] {
            let ctx = egui::Context::default();
            let (_, out) = run_ui(&ctx, vec![], |ui| {
                paint_seek_bar(ui.painter(), bar, progress, active);
            });
            let shapes = clipped_shapes_of(&out);
            for (_, s) in &shapes {
                let b = s.visual_bounding_rect();
                if b == Rect::NOTHING {
                    continue;
                }
                assert!(
                    b.min.x.is_finite()
                        && b.min.y.is_finite()
                        && b.max.x.is_finite()
                        && b.max.y.is_finite(),
                    "progress {progress} active {active}: non-finite shape {s:?}"
                );
            }
            let track = shapes
                .iter()
                .find_map(|(_, s)| match s {
                    egui::Shape::Rect(r) if r.fill == PLAYER_TRACK => Some(r.rect),
                    _ => None,
                })
                .expect("seek track");
            assert!(
                (track.height() - expected_h).abs() <= 0.05,
                "progress {progress} active {active}: track height {} vs {expected_h}",
                track.height()
            );
            assert!((track.width() - bar.width()).abs() <= 0.05, "track width");
            assert!(
                (track.center().y - bar.center().y).abs() <= 0.05,
                "track centred"
            );
            assert!(
                track.left() >= bar.left() - 0.05 && track.right() <= bar.right() + 0.05,
                "track inside bar"
            );

            let fills: Vec<Rect> = shapes
                .iter()
                .filter_map(|(_, s)| match s {
                    egui::Shape::Rect(r) if r.fill == ACCENT => Some(r.rect),
                    _ => None,
                })
                .collect();
            if expected > 0.0 {
                assert_eq!(fills.len(), 1, "progress {progress}: fill rects");
                let fill = fills[0];
                assert!(
                    (fill.width() - track.width() * expected).abs() <= 0.1,
                    "progress {progress} active {active}: fill width {} vs {}",
                    fill.width(),
                    track.width() * expected
                );
                assert!((fill.left() - track.left()).abs() <= 0.05);
                assert!((fill.height() - track.height()).abs() <= 0.05);
                assert!(
                    fill.left() >= bar.left() - 0.05 && fill.right() <= bar.right() + 0.05,
                    "fill inside bar"
                );
            } else {
                assert!(fills.is_empty(), "progress {progress}: unexpected fill");
            }

            let knobs: Vec<&egui::epaint::CircleShape> = shapes
                .iter()
                .filter_map(|(_, s)| match s {
                    egui::Shape::Circle(c) if c.fill == ACCENT => Some(c),
                    _ => None,
                })
                .collect();
            assert_eq!(knobs.len(), 1, "progress {progress}: knob count");
            let knob = knobs[0];
            let expected_x = track.left() + track.width() * expected;
            assert!(
                (knob.center.x - expected_x).abs() <= 0.05,
                "progress {progress} active {active}: knob x {} vs {expected_x}",
                knob.center.x
            );
            assert!(
                (knob.center.y - track.center().y).abs() <= 0.05,
                "knob y"
            );
            assert!((knob.radius - PLAYER_KNOB_RADIUS).abs() <= 0.05, "knob radius");
            assert_eq!(knob.stroke.width, 0.0, "knob stroke");
            let envelope = bar.expand2(Vec2::new(PLAYER_KNOB_RADIUS, PLAYER_KNOB_RADIUS));
            assert_shapes_inside(&out, envelope, &format!("seek bar {progress} active {active}"));
        }
    }
}
