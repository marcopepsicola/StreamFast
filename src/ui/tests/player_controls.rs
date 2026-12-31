use eframe::egui::{self, Pos2, Rect, Vec2};

use crate::player::TrackOption;
use crate::theme;
use crate::types::{MediaTrackInfo, PlaybackState, PlayerStatus};

use super::*;

fn page_ctx() -> egui::Context {
    let ctx = egui::Context::default();
    theme::load_fonts(&ctx);
    theme::apply_theme(&ctx);
    let _ = ctx.run(egui::RawInput::default(), |_| {});
    ctx
}

struct Harness {
    app: StreamFastApp,
    log: MockLog,
    status: Arc<Mutex<PlayerStatus>>,
}

fn make_player_status() -> PlayerStatus {
    PlayerStatus {
        state: PlaybackState::Playing,
        position_secs: 100.0,
        duration_secs: 600.0,
        tracks: MediaTrackInfo::default(),
    }
}

fn harness(with_tracks: bool, with_streams: bool) -> Harness {
    let log = MockLog::default();
    let status = Arc::new(Mutex::new(make_player_status()));
    let nf = Arc::new(Mutex::new(None));
    let mut player = MockPlayer::new(log.clone(), status.clone(), nf);
    if with_tracks {
        player.sub_tracks = vec![
            TrackOption {
                id: 7,
                label: "Italiano".into(),
                selected: true,
            },
            TrackOption {
                id: 8,
                label: "English".into(),
                selected: false,
            },
        ];
        player.audio_tracks = vec![
            TrackOption {
                id: 11,
                label: "Italiano".into(),
                selected: true,
            },
            TrackOption {
                id: 12,
                label: "English".into(),
                selected: false,
            },
        ];
    }
    let mut app = make_test_app(Box::new(player));
    app.view = View::Player;
    app.applied_default_tracks = true;
    app.active_stream_title = Some("Titolo".into());
    if with_streams {
        app.streams = vec![sample_stream("AIO", "Stream")];
    }
    Harness { app, log, status }
}

impl Harness {
    fn reset_playing(&self) {
        let mut st = self.status.lock().unwrap();
        st.state = PlaybackState::Playing;
        st.position_secs = 100.0;
        st.duration_secs = 600.0;
    }
    fn set_state(&self, state: PlaybackState, pos: f64) {
        let mut st = self.status.lock().unwrap();
        st.state = state;
        st.position_secs = pos;
    }
    fn clear_logs(&self) {
        self.log.seeks.lock().unwrap().clear();
        self.log.volumes.lock().unwrap().clear();
        self.log.mutes.lock().unwrap().clear();
        self.log.audio_picks.lock().unwrap().clear();
        self.log.sub_picks.lock().unwrap().clear();
        *self.log.plays.lock().unwrap() = 0;
        *self.log.pauses.lock().unwrap() = 0;
    }
}

fn frame(h: &mut Harness, ctx: &egui::Context, size: Vec2, events: Vec<egui::Event>) -> egui::FullOutput {
    run_frame(ctx, size, events, |ctx| h.app.draw_frame(ctx))
}

fn settle(h: &mut Harness, ctx: &egui::Context, size: Vec2) -> egui::FullOutput {
    run_settled_frame(ctx, size, |ctx| h.app.draw_frame(ctx))
}

fn pointer_click(h: &mut Harness, ctx: &egui::Context, size: Vec2, pos: Pos2) -> egui::FullOutput {
    let _ = frame(h, ctx, size, vec![egui::Event::PointerMoved(pos)]);
    let _ = frame(
        h,
        ctx,
        size,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    frame(
        h,
        ctx,
        size,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    )
}

fn text_rect(out: &egui::FullOutput, exact: &str) -> Rect {
    let (_, texts) = collect_output(out);
    texts
        .iter()
        .find(|t| t.text == exact)
        .unwrap_or_else(|| panic!("text {exact:?} not painted"))
        .rect
}

fn text_rect_prefix(out: &egui::FullOutput, prefix: &str) -> Rect {
    let (_, texts) = collect_output(out);
    texts
        .iter()
        .find(|t| t.text.starts_with(prefix))
        .unwrap_or_else(|| panic!("text starting with {prefix:?} not painted"))
        .rect
}

fn has_text(out: &egui::FullOutput, exact: &str) -> bool {
    let (_, texts) = collect_output(out);
    texts.iter().any(|t| t.text == exact)
}

fn fullscreen_cmd(out: &egui::FullOutput, value: bool) -> bool {
    out.viewport_output.values().any(|vo| {
        vo.commands
            .iter()
            .any(|c| matches!(c, egui::ViewportCommand::Fullscreen(b) if *b == value))
    })
}

/// Sends Space, both arrows, M, F and Esc and checks each command still works.
fn check_keys(h: &mut Harness, ctx: &egui::Context, size: Vec2) {
    // Space pauses while playing.
    h.reset_playing();
    *h.log.pauses.lock().unwrap() = 0;
    let _ = frame(h, ctx, size, vec![key_event(egui::Key::Space)]);
    assert_eq!(*h.log.pauses.lock().unwrap(), 1, "Space must pause");
    // Arrows seek by 10 s either way.
    h.reset_playing();
    h.log.seeks.lock().unwrap().clear();
    let _ = frame(h, ctx, size, vec![key_event(egui::Key::ArrowLeft)]);
    assert_eq!(*h.log.seeks.lock().unwrap(), vec![90.0], "ArrowLeft seeks -10s");
    h.reset_playing();
    h.log.seeks.lock().unwrap().clear();
    let _ = frame(h, ctx, size, vec![key_event(egui::Key::ArrowRight)]);
    assert_eq!(*h.log.seeks.lock().unwrap(), vec![110.0], "ArrowRight seeks +10s");
    // M toggles the mute.
    h.reset_playing();
    h.app.muted = false;
    h.app.volume = 100.0;
    let _ = frame(h, ctx, size, vec![key_event(egui::Key::M)]);
    assert!(h.app.muted, "M must mute");
    // F toggles fullscreen on and off.
    h.reset_playing();
    h.app.is_fullscreen = false;
    let out = frame(h, ctx, size, vec![key_event(egui::Key::F)]);
    assert!(h.app.is_fullscreen, "F must enter fullscreen");
    assert!(fullscreen_cmd(&out, true), "F sends Fullscreen(true)");
    let out = frame(h, ctx, size, vec![key_event(egui::Key::F)]);
    assert!(!h.app.is_fullscreen, "F must leave fullscreen");
    assert!(fullscreen_cmd(&out, false), "F sends Fullscreen(false)");
    // Esc leaves fullscreen (and does not exit the player here).
    h.reset_playing();
    h.app.is_fullscreen = true;
    let _ = frame(h, ctx, size, vec![key_event(egui::Key::Escape)]);
    assert!(!h.app.is_fullscreen, "Esc leaves fullscreen");
    assert_eq!(h.app.view, View::Player, "Esc in fullscreen stays in player");
    h.reset_playing();
}

fn bar_mid_x(size: Vec2) -> f32 {
    (24.0 + (size.x - 94.0)) * 0.5
}

fn click_select_option(
    h: &mut Harness,
    ctx: &egui::Context,
    size: Vec2,
    closed_prefix: &str,
    option: &str,
) {
    let out = settle(h, ctx, size);
    let closed_pos = text_rect_prefix(&out, closed_prefix).center();
    let _ = pointer_click(h, ctx, size, closed_pos);
    // Let the popup appear.
    for _ in 0..3 {
        let _ = frame(h, ctx, size, vec![]);
    }
    let out = frame(h, ctx, size, vec![]);
    let option_pos = text_rect(&out, option).center();
    let _ = pointer_click(h, ctx, size, option_pos);
    let _ = frame(h, ctx, size, vec![]);
}

fn run_full_commands(size: Vec2) {
    let ctx = page_ctx();
    let mut h = harness(true, true);

    // Play / pause.
    let out = settle(&mut h, &ctx, size);
    assert!(has_text(&out, "-10s"));
    assert!(has_text(&out, "+10s"));
    assert!(has_text(&out, "Versioni"));
    let play_pos = Pos2::new(39.0, size.y - 27.0);
    let fs_pos = Pos2::new(size.x - 39.0, size.y - 27.0);
    let back_pos = Pos2::new(37.0, 31.0);

    // Click pause, click play.
    h.reset_playing();
    h.clear_logs();
    let _ = pointer_click(&mut h, &ctx, size, play_pos);
    assert_eq!(*h.log.pauses.lock().unwrap(), 1, "play button pauses");
    assert_eq!(h.status.lock().unwrap().state, PlaybackState::Paused);
    check_keys(&mut h, &ctx, size);
    h.set_state(PlaybackState::Paused, 100.0);
    h.clear_logs();
    let _ = pointer_click(&mut h, &ctx, size, play_pos);
    assert_eq!(*h.log.plays.lock().unwrap(), 1, "play button plays");
    check_keys(&mut h, &ctx, size);

    // Ended: seek(0) then play.
    h.clear_logs();
    h.set_state(PlaybackState::Ended, 600.0);
    let _ = pointer_click(&mut h, &ctx, size, play_pos);
    assert_eq!(*h.log.seeks.lock().unwrap(), vec![0.0]);
    assert_eq!(*h.log.plays.lock().unwrap(), 1);
    check_keys(&mut h, &ctx, size);

    // -10s / +10s.
    h.reset_playing();
    h.clear_logs();
    let out = settle(&mut h, &ctx, size);
    let minus_pos = text_rect(&out, "-10s").center();
    let plus_pos = text_rect(&out, "+10s").center();
    let _ = pointer_click(&mut h, &ctx, size, minus_pos);
    assert_eq!(*h.log.seeks.lock().unwrap(), vec![90.0], "-10s seeks 90");
    h.reset_playing();
    h.clear_logs();
    let _ = pointer_click(&mut h, &ctx, size, plus_pos);
    assert_eq!(*h.log.seeks.lock().unwrap(), vec![110.0], "+10s seeks 110");
    check_keys(&mut h, &ctx, size);

    // Seek bar click in the middle, and 12 px above and below.
    for dy in [0.0_f32, -12.0, 12.0] {
        h.reset_playing();
        h.clear_logs();
        h.app.seek_drag_secs = None;
        h.app.pending_start_secs = None;
        let _ = pointer_click(
            &mut h,
            &ctx,
            size,
            Pos2::new(bar_mid_x(size), size.y - 58.0 + dy),
        );
        let seeks = h.log.seeks.lock().unwrap().clone();
        assert_eq!(seeks.len(), 1, "seek at dy={dy}: {seeks:?}");
        assert!(
            (seeks[0] - 300.0).abs() < 1.0,
            "seek near 300 at dy={dy}: {}",
            seeks[0]
        );
    }
    check_keys(&mut h, &ctx, size);

    // Drag: seeks once, on release, and not before.
    h.reset_playing();
    h.clear_logs();
    h.app.seek_drag_secs = None;
    h.app.pending_start_secs = None;
    let bar_left = 24.0_f32;
    let bar_w = size.x - 118.0;
    let bar_y = size.y - 58.0;
    let start = Pos2::new(bar_left + bar_w * 0.25, bar_y);
    let mid = Pos2::new(bar_left + bar_w * 0.50, bar_y);
    let target = Pos2::new(bar_left + bar_w * 0.75, bar_y);
    let _ = frame(&mut h, &ctx, size, vec![egui::Event::PointerMoved(start)]);
    let _ = frame(
        &mut h,
        &ctx,
        size,
        vec![egui::Event::PointerButton {
            pos: start,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    let _ = frame(&mut h, &ctx, size, vec![egui::Event::PointerMoved(mid)]);
    let _ = frame(&mut h, &ctx, size, vec![egui::Event::PointerMoved(target)]);
    assert!(h.log.seeks.lock().unwrap().is_empty(), "drag must not seek before release");
    let _ = frame(
        &mut h,
        &ctx,
        size,
        vec![egui::Event::PointerButton {
            pos: target,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    let seeks = h.log.seeks.lock().unwrap().clone();
    assert_eq!(seeks.len(), 1, "drag seeks once on release: {seeks:?}");
    assert!((seeks[0] - 450.0).abs() < 1.0, "drag target 450: {}", seeks[0]);
    check_keys(&mut h, &ctx, size);

    // Volume icon mute/unmute and restore from volume 0.
    h.reset_playing();
    h.app.volume = 100.0;
    h.app.muted = false;
    h.clear_logs();
    let out = settle(&mut h, &ctx, size);
    let vol_x = text_rect(&out, "+10s").right() + 34.0;
    let vol_pos = Pos2::new(vol_x, size.y - 27.0);
    let _ = pointer_click(&mut h, &ctx, size, vol_pos);
    assert!(h.app.muted, "volume icon mutes");
    assert_eq!(*h.log.mutes.lock().unwrap(), vec![true]);
    h.clear_logs();
    let _ = pointer_click(&mut h, &ctx, size, vol_pos);
    assert!(!h.app.muted, "volume icon unmutes");
    assert_eq!(*h.log.mutes.lock().unwrap(), vec![false]);
    h.app.volume = 0.0;
    h.app.muted = true;
    h.clear_logs();
    let _ = pointer_click(&mut h, &ctx, size, vol_pos);
    assert!(!h.app.muted);
    assert_eq!(h.app.volume, 80.0, "unmute from 0 restores 80");
    assert_eq!(*h.log.volumes.lock().unwrap(), vec![80.0]);
    check_keys(&mut h, &ctx, size);

    // Slider click and drag call set_volume and set_muted.
    h.reset_playing();
    h.app.volume = 100.0;
    h.app.muted = false;
    h.clear_logs();
    let out = settle(&mut h, &ctx, size);
    let vol_x = text_rect(&out, "+10s").right() + 34.0;
    let slider_pos = Pos2::new(vol_x + 50.0, size.y - 27.0);
    let _ = pointer_click(&mut h, &ctx, size, slider_pos);
    assert!(!h.log.volumes.lock().unwrap().is_empty(), "slider click calls set_volume");
    assert!(!h.log.mutes.lock().unwrap().is_empty(), "slider click calls set_muted");
    assert!(h.app.volume < 100.0, "slider click changes volume: {}", h.app.volume);
    check_keys(&mut h, &ctx, size);

    h.app.volume = 100.0;
    h.app.muted = false;
    h.clear_logs();
    let s_start = Pos2::new(vol_x + 38.0, size.y - 27.0);
    let s_end = Pos2::new(vol_x + 70.0, size.y - 27.0);
    let _ = frame(&mut h, &ctx, size, vec![egui::Event::PointerMoved(s_start)]);
    let _ = frame(
        &mut h,
        &ctx,
        size,
        vec![egui::Event::PointerButton {
            pos: s_start,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    let _ = frame(&mut h, &ctx, size, vec![egui::Event::PointerMoved(s_end)]);
    let _ = frame(
        &mut h,
        &ctx,
        size,
        vec![egui::Event::PointerButton {
            pos: s_end,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(!h.log.volumes.lock().unwrap().is_empty(), "slider drag calls set_volume");
    assert!(!h.log.mutes.lock().unwrap().is_empty(), "slider drag calls set_muted");
    check_keys(&mut h, &ctx, size);

    // Subtitle pick, "Nessuno", audio pick (with tracks).
    h.reset_playing();
    h.clear_logs();
    click_select_option(&mut h, &ctx, size, "Sub: ", "English");
    assert_eq!(*h.log.sub_picks.lock().unwrap(), vec![8]);
    assert_eq!(h.app.selected_sub, "English");
    check_keys(&mut h, &ctx, size);

    h.clear_logs();
    click_select_option(&mut h, &ctx, size, "Sub: ", "Nessuno");
    assert_eq!(*h.log.sub_picks.lock().unwrap(), vec![0]);
    assert_eq!(h.app.selected_sub, "Nessuno");
    check_keys(&mut h, &ctx, size);

    h.clear_logs();
    click_select_option(&mut h, &ctx, size, "Sub: ", "Italiano");
    assert_eq!(*h.log.sub_picks.lock().unwrap(), vec![7]);
    check_keys(&mut h, &ctx, size);

    h.reset_playing();
    h.clear_logs();
    click_select_option(&mut h, &ctx, size, "Audio: ", "English");
    assert_eq!(*h.log.audio_picks.lock().unwrap(), vec![12]);
    assert_eq!(h.app.selected_audio, "English");
    check_keys(&mut h, &ctx, size);

    // Versioni opens and closes.
    h.reset_playing();
    let out = settle(&mut h, &ctx, size);
    let versioni_pos = text_rect(&out, "Versioni").center();
    let _ = pointer_click(&mut h, &ctx, size, versioni_pos);
    assert!(h.app.show_versions_modal, "Versioni opens");
    let _ = pointer_click(&mut h, &ctx, size, versioni_pos);
    assert!(!h.app.show_versions_modal, "Versioni closes");
    check_keys(&mut h, &ctx, size);

    // Fullscreen toggles and sends the viewport command.
    h.reset_playing();
    h.app.is_fullscreen = false;
    let out = pointer_click(&mut h, &ctx, size, fs_pos);
    assert!(h.app.is_fullscreen, "fullscreen button enters fullscreen");
    assert!(fullscreen_cmd(&out, true), "fullscreen sends Fullscreen(true)");
    let out = pointer_click(&mut h, &ctx, size, fs_pos);
    assert!(!h.app.is_fullscreen, "fullscreen button leaves fullscreen");
    assert!(fullscreen_cmd(&out, false), "fullscreen sends Fullscreen(false)");
    check_keys(&mut h, &ctx, size);

    // Click on the picture, away from the controls, calls nothing.
    h.reset_playing();
    h.clear_logs();
    let _ = pointer_click(&mut h, &ctx, size, Pos2::new(size.x * 0.5, size.y * 0.5));
    assert_eq!(*h.log.pauses.lock().unwrap(), 0);
    assert_eq!(*h.log.plays.lock().unwrap(), 0);
    assert_eq!(*h.log.seeks.lock().unwrap(), vec![] as Vec<f64>);
    assert!(h.log.volumes.lock().unwrap().is_empty());
    assert!(h.log.mutes.lock().unwrap().is_empty());
    assert!(h.log.sub_picks.lock().unwrap().is_empty());
    assert!(h.log.audio_picks.lock().unwrap().is_empty());
    assert!(!h.app.is_fullscreen);
    assert!(!h.app.show_versions_modal);
    assert_eq!(h.app.view, View::Player);

    // Back calls stop and leaves to Browse.
    let _ = pointer_click(&mut h, &ctx, size, back_pos);
    assert!(
        h.log.call_order.lock().unwrap().iter().any(|c| *c == "stop"),
        "back stops the player"
    );
    assert_eq!(h.app.view, View::Browse);
}

fn run_no_tracks(size: Vec2) {
    let ctx = page_ctx();
    let mut h = harness(false, false);
    // Without streams "Versioni" is not there.
    let out = settle(&mut h, &ctx, size);
    assert!(!has_text(&out, "Versioni"), "no Versioni without streams");
    assert!(has_text(&out, "Sub: IT"));
    assert!(has_text(&out, "Audio: IT"));

    // Subtitle from the language list: no pick call except "Nessuno" -> 0.
    h.reset_playing();
    h.clear_logs();
    click_select_option(&mut h, &ctx, size, "Sub: ", "EN");
    assert!(h.log.sub_picks.lock().unwrap().is_empty(), "language pick calls nothing");
    assert_eq!(h.app.selected_sub, "EN");
    check_keys(&mut h, &ctx, size);

    h.clear_logs();
    click_select_option(&mut h, &ctx, size, "Sub: ", "Nessuno");
    assert_eq!(*h.log.sub_picks.lock().unwrap(), vec![0]);
    assert_eq!(h.app.selected_sub, "Nessuno");
    check_keys(&mut h, &ctx, size);

    // Audio language pick calls nothing and changes selected_audio.
    h.reset_playing();
    h.clear_logs();
    click_select_option(&mut h, &ctx, size, "Audio: ", "EN");
    assert!(h.log.audio_picks.lock().unwrap().is_empty(), "audio lang pick calls nothing");
    assert_eq!(h.app.selected_audio, "EN");
    check_keys(&mut h, &ctx, size);
}

#[test]
fn test_player_controls_all_commands_at_both_sizes() {
    for size in [Vec2::new(1240.0, 760.0), Vec2::new(900.0, 560.0)] {
        run_full_commands(size);
    }
}

#[test]
fn test_player_controls_without_tracks_and_streams() {
    for size in [Vec2::new(1240.0, 760.0), Vec2::new(900.0, 560.0)] {
        run_no_tracks(size);
    }
}
