use eframe::egui::{self, Pos2, Rect, Rounding, Vec2};
use std::time::{Duration, Instant};

use crate::player::track_menu;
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
                lang: "ita".into(),
                codec: "subrip".into(),
                selected: true,
                ..Default::default()
            },
            TrackOption {
                id: 8,
                lang: "eng".into(),
                codec: "subrip".into(),
                ..Default::default()
            },
        ];
        player.audio_tracks = vec![
            TrackOption {
                id: 11,
                lang: "ita".into(),
                codec: "ac3".into(),
                channels: 6,
                selected: true,
                ..Default::default()
            },
            TrackOption {
                id: 12,
                lang: "eng".into(),
                codec: "ac3".into(),
                channels: 6,
                ..Default::default()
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
    click_select_option(&mut h, &ctx, size, "Sub: ", "Inglese");
    assert_eq!(*h.log.sub_picks.lock().unwrap(), vec![8]);
    assert_eq!(h.app.selected_sub, "Inglese");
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
    click_select_option(&mut h, &ctx, size, "Audio: ", "Inglese");
    assert_eq!(*h.log.audio_picks.lock().unwrap(), vec![12]);
    assert_eq!(h.app.selected_audio, "Inglese");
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

fn has_shade_mesh(out: &egui::FullOutput) -> bool {
    fn walk(shape: &egui::Shape) -> bool {
        match shape {
            egui::Shape::Mesh(_) => true,
            egui::Shape::Vec(v) => v.iter().any(walk),
            _ => false,
        }
    }
    out.shapes.iter().any(|cs| walk(&cs.shape))
}

fn has_accent_circle(out: &egui::FullOutput) -> bool {
    fn walk(shape: &egui::Shape) -> bool {
        match shape {
            egui::Shape::Circle(c) => c.fill == theme::ACCENT,
            egui::Shape::Vec(v) => v.iter().any(walk),
            _ => false,
        }
    }
    out.shapes.iter().any(|cs| walk(&cs.shape))
}

fn assert_controls_visible(out: &egui::FullOutput, what: &str) {
    assert!(has_text(out, "-10s"), "{what}: -10s missing");
    assert!(has_text(out, "+10s"), "{what}: +10s missing");
    assert!(has_shade_mesh(out), "{what}: shade mesh missing");
    assert!(has_accent_circle(out), "{what}: accent knob missing");
}

fn assert_controls_hidden(out: &egui::FullOutput, what: &str) {
    assert!(!has_text(out, "-10s"), "{what}: -10s still painted");
    assert!(!has_text(out, "+10s"), "{what}: +10s still painted");
    assert!(!has_shade_mesh(out), "{what}: shade mesh still painted");
    assert!(!has_accent_circle(out), "{what}: accent knob still painted");
}

fn set_idle(h: &mut Harness, ctx: &egui::Context, millis: u64) {
    h.app.last_mouse_move = Instant::now() - Duration::from_millis(millis);
    // Keep the stored pointer equal to the pointer, or the next frame counts as a move.
    h.app.last_pointer_pos = ctx.input(|i| i.pointer.hover_pos());
}

#[test]
fn test_player_auto_hide() {
    for size in [Vec2::new(1240.0, 760.0), Vec2::new(900.0, 560.0)] {
        // 2.5 s ago: still painted. 3.1 s ago: gone.
        let ctx = page_ctx();
        let mut h = harness(true, true);
        let _ = settle(&mut h, &ctx, size);
        set_idle(&mut h, &ctx, 2500);
        let out = frame(&mut h, &ctx, size, vec![]);
        assert_controls_visible(&out, "2.5s");
        set_idle(&mut h, &ctx, 3100);
        let out = frame(&mut h, &ctx, size, vec![]);
        assert_controls_hidden(&out, "3.1s");

        // A click where "Play" is: the pointer move brings the controls back and pauses.
        let play_pos = Pos2::new(39.0, size.y - 27.0);
        let out = frame(&mut h, &ctx, size, vec![egui::Event::PointerMoved(play_pos)]);
        assert_controls_visible(&out, "pointer move after hide");
        h.reset_playing();
        h.clear_logs();
        let _ = pointer_click(&mut h, &ctx, size, play_pos);
        assert_eq!(*h.log.pauses.lock().unwrap(), 1, "click on hidden Play pauses");
        assert_eq!(h.status.lock().unwrap().state, PlaybackState::Paused);
        let out = frame(&mut h, &ctx, size, vec![]);
        assert_controls_visible(&out, "after pause click");

        // A key works while hidden and brings the controls back.
        let ctx = page_ctx();
        let mut h = harness(false, false);
        let _ = settle(&mut h, &ctx, size);
        set_idle(&mut h, &ctx, 3100);
        let out = frame(&mut h, &ctx, size, vec![]);
        assert_controls_hidden(&out, "hidden before key");
        h.reset_playing();
        h.clear_logs();
        let out = frame(&mut h, &ctx, size, vec![key_event(egui::Key::ArrowRight)]);
        assert_eq!(*h.log.seeks.lock().unwrap(), vec![110.0], "ArrowRight seeks while hidden");
        assert_controls_visible(&out, "key after hide");

        // Paused: painted whatever last_mouse_move is.
        let ctx = page_ctx();
        let mut h = harness(true, true);
        let _ = settle(&mut h, &ctx, size);
        h.set_state(PlaybackState::Paused, 100.0);
        set_idle(&mut h, &ctx, 60_000);
        let out = frame(&mut h, &ctx, size, vec![]);
        assert_controls_visible(&out, "paused");

        // With player_error: painted whatever last_mouse_move is.
        let ctx = page_ctx();
        let mut h = harness(true, true);
        let _ = settle(&mut h, &ctx, size);
        h.app.player_error = Some("Errore di prova".into());
        set_idle(&mut h, &ctx, 60_000);
        let out = frame(&mut h, &ctx, size, vec![]);
        assert_controls_visible(&out, "player_error");

        // With an open list: painted whatever last_mouse_move is.
        let ctx = page_ctx();
        let mut h = harness(true, true);
        let out = settle(&mut h, &ctx, size);
        let sub_pos = text_rect_prefix(&out, "Sub: ").center();
        let _ = pointer_click(&mut h, &ctx, size, sub_pos);
        for _ in 0..3 {
            let _ = frame(&mut h, &ctx, size, vec![]);
        }
        let out = frame(&mut h, &ctx, size, vec![]);
        assert!(has_text(&out, "Inglese"), "sub list must be open");
        set_idle(&mut h, &ctx, 60_000);
        let out = frame(&mut h, &ctx, size, vec![]);
        assert!(has_text(&out, "Inglese"), "sub list must stay open");
        assert_controls_visible(&out, "open list");
    }
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.75
}

fn all_shapes<'a>(out: &'a egui::FullOutput) -> Vec<&'a egui::Shape> {
    fn walk<'a>(shape: &'a egui::Shape, out: &mut Vec<&'a egui::Shape>) {
        match shape {
            egui::Shape::Vec(v) => {
                for s in v {
                    walk(s, out);
                }
            }
            other => out.push(other),
        }
    }
    let mut shapes = Vec::new();
    for cs in &out.shapes {
        walk(&cs.shape, &mut shapes);
    }
    shapes
}

fn leaf_rects(out: &egui::FullOutput) -> Vec<egui::epaint::RectShape> {
    collect_clipped_rects(out).into_iter().map(|(_, r)| r).collect()
}

fn rect_where(
    leaves: &[egui::epaint::RectShape],
    what: &str,
    pred: impl Fn(&egui::epaint::RectShape) -> bool,
) -> Rect {
    leaves
        .iter()
        .find(|r| pred(r))
        .map(|r| r.rect)
        .unwrap_or_else(|| panic!("{what}: rect not painted"))
}

fn find_painted_text<'a>(
    texts: &'a [PaintedText],
    what: &str,
    pred: impl Fn(&str) -> bool,
) -> &'a PaintedText {
    texts
        .iter()
        .find(|t| pred(&t.text))
        .unwrap_or_else(|| panic!("{what}: text not painted"))
}

fn test_texture(ctx: &egui::Context, name: &str) -> egui::TextureHandle {
    let img = ImageRgba {
        width: 2,
        height: 2,
        pixels: vec![180; 16],
    };
    texture_from_rgba(ctx, name, &img)
}

fn harness_custom(subs: Vec<TrackOption>, audio: Vec<TrackOption>, with_streams: bool) -> Harness {
    let log = MockLog::default();
    let status = Arc::new(Mutex::new(make_player_status()));
    let nf = Arc::new(Mutex::new(None));
    let mut player = MockPlayer::new(log.clone(), status.clone(), nf);
    player.sub_tracks = subs;
    player.audio_tracks = audio;
    let mut app = make_test_app(Box::new(player));
    app.view = View::Player;
    app.applied_default_tracks = true;
    app.active_stream_title = Some("Titolo".into());
    if with_streams {
        app.streams = vec![sample_stream("AIO", "Stream")];
    }
    Harness { app, log, status }
}

fn overlaps(a: Rect, b: Rect) -> bool {
    let i = a.intersect(b);
    i.width() > 0.5 && i.height() > 0.5
}

fn in_window(r: Rect, size: Vec2, what: &str) {
    let window = Rect::from_min_size(Pos2::ZERO, size);
    assert!(
        r.min.x >= window.min.x - 0.5
            && r.max.x <= window.max.x + 0.5
            && r.min.y >= window.min.y - 0.5
            && r.max.y <= window.max.y + 0.5,
        "{what}: rect {r:?} outside window {size:?}"
    );
}

fn assert_pairwise_disjoint(rects: &[(&str, Rect)]) {
    for i in 0..rects.len() {
        for j in (i + 1)..rects.len() {
            assert!(
                !overlaps(rects[i].1, rects[j].1),
                "{} and {} overlap: {:?} / {:?}",
                rects[i].0,
                rects[j].0,
                rects[i].1,
                rects[j].1
            );
        }
    }
}

fn unique_rect_with(
    leaves: &[egui::epaint::RectShape],
    what: &str,
    pred: impl Fn(&egui::epaint::RectShape) -> bool,
) -> Rect {
    let found: Vec<Rect> = leaves
        .iter()
        .filter(|r| pred(r))
        .map(|r| r.rect)
        .collect();
    assert_eq!(found.len(), 1, "{what}: expected one rect, got {found:?}");
    found[0]
}

fn player_control_rects(
    out: &egui::FullOutput,
    size: Vec2,
    time_label: &str,
    require_title: bool,
) -> Vec<(&'static str, Rect)> {
    let (_, texts) = collect_output(out);
    let leaves = leaf_rects(out);
    let minus_text = find_painted_text(&texts, "-10s", |t| t == "-10s");
    let plus_text = find_painted_text(&texts, "+10s", |t| t == "+10s");
    let versioni_text = find_painted_text(&texts, "Versioni", |t| t == "Versioni");
    let sub_text = find_painted_text(&texts, "Sub select", |t| t.starts_with("Sub: "));
    let audio_text = find_painted_text(&texts, "Audio select", |t| t.starts_with("Audio: "));
    let title_text = texts.iter().find(|t| t.text.starts_with("WWWW"));
    if require_title {
        assert!(title_text.is_some(), "title: text not painted");
    }
    let time_text = find_painted_text(&texts, "time", |t| t == time_label);

    let minus = unique_rect_with(&leaves, "-10s", |r| {
        r.fill == theme::SHADE_CLEAR
            && approx(r.rect.height(), theme::MIN_HIT)
            && r.rounding == Rounding::same(theme::RADIUS_BTN)
            && r.rect.contains(minus_text.rect.center())
    });
    let plus = unique_rect_with(&leaves, "+10s", |r| {
        r.fill == theme::SHADE_CLEAR
            && approx(r.rect.height(), theme::MIN_HIT)
            && r.rounding == Rounding::same(theme::RADIUS_BTN)
            && r.rect.contains(plus_text.rect.center())
    });
    let soft = |center: Pos2, what: &str, leaves: &[egui::epaint::RectShape]| {
        unique_rect_with(leaves, what, |r| {
            r.fill == theme::BUTTON_SOFT
                && approx(r.rect.height(), theme::MIN_HIT)
                && r.rounding == Rounding::same(theme::RADIUS_BTN)
                && r.rect.contains(center)
        })
    };
    let versioni = soft(versioni_text.rect.center(), "Versioni", &leaves);
    let sub = soft(sub_text.rect.center(), "Sub select", &leaves);
    let audio = soft(audio_text.rect.center(), "Audio select", &leaves);

    let ctrl_top = size.y - theme::PLAYER_CTRL_INSET_BOTTOM - theme::PLAYER_CTRL_H;
    let ctrl_center_y = ctrl_top + theme::PLAYER_CTRL_H * 0.5;
    let back = Rect::from_center_size(
        Pos2::new(theme::PLAYER_BACK_CENTER_X, theme::PLAYER_BACK_CENTER_Y),
        Vec2::splat(theme::MIN_HIT),
    );
    let play = Rect::from_min_size(
        Pos2::new(theme::PLAYER_CTRL_INSET_X, ctrl_top),
        Vec2::splat(theme::MIN_HIT),
    );
    let volume = Rect::from_min_size(
        Pos2::new(plus.right() + theme::PLAYER_GROUP_GAP, ctrl_top),
        Vec2::splat(theme::MIN_HIT),
    );
    let slider = Rect::from_center_size(
        Pos2::new(
            volume.right() + theme::PLAYER_VOLUME_GAP + theme::PLAYER_SLIDER_W * 0.5,
            ctrl_center_y,
        ),
        Vec2::new(theme::PLAYER_SLIDER_W, theme::SLIDER_HEIGHT),
    );
    let fullscreen = Rect::from_min_size(
        Pos2::new(
            size.x - theme::PLAYER_CTRL_INSET_X - theme::MIN_HIT,
            ctrl_top,
        ),
        Vec2::splat(theme::MIN_HIT),
    );
    let track = rect_where(&leaves, "seek track", |r| r.fill == theme::PLAYER_TRACK);
    let knob = all_shapes(out).into_iter().find_map(|s| match s {
        egui::Shape::Circle(c) if c.fill == theme::ACCENT => {
            Some(Rect::from_center_size(c.center, Vec2::splat(c.radius * 2.0)))
        }
        _ => None,
    });
    let seek = track.union(knob.expect("seek knob not painted"));
    let mut rects = vec![
        ("back", back),
        ("play", play),
        ("-10s", minus),
        ("+10s", plus),
        ("volume", volume),
        ("slider", slider),
        ("fullscreen", fullscreen),
        ("Versioni", versioni),
        ("sub", sub),
        ("audio", audio),
        ("time", time_text.rect),
        ("seek", seek),
    ];
    if let Some(title) = title_text {
        rects.push(("title", title.rect));
    }
    rects
}

#[test]
fn test_player_no_overlap_at_both_sizes() {
    let title = format!("{}{}", "W".repeat(100), "漢".repeat(100));
    assert_eq!(title.chars().count(), 200);
    for (lang, require_title) in [("ita", true), ("es-419", false)] {
        let subs = vec![TrackOption {
            id: 1,
            lang: lang.to_string(),
            forced: lang == "es-419",
            ..Default::default()
        }];
        let audio = vec![TrackOption {
            id: 2,
            lang: lang.to_string(),
            ..Default::default()
        }];
        for size in [Vec2::new(1240.0, 760.0), Vec2::new(900.0, 560.0)] {
            let ctx = page_ctx();
            let mut h = harness_custom(subs.clone(), audio.clone(), true);
            h.app.active_stream_title = Some(title.clone());
            let out = settle(&mut h, &ctx, size);
            let rects = player_control_rects(
                &out,
                size,
                "-08:20",
                require_title || size.x >= 1240.0,
            );
            for (name, r) in &rects {
                in_window(*r, size, name);
            }
            assert_pairwise_disjoint(&rects);
        }
    }
}

#[test]
fn test_player_error_panel() {
    let short = "Errore di riproduzione";
    let mut long = "Errore lungo di prova. ".repeat(60);
    long.truncate(1200);
    for size in [Vec2::new(1240.0, 760.0), Vec2::new(900.0, 560.0)] {
        for text in [short.to_string(), long.clone()] {
            // No texture path: panel with two buttons.
            let ctx = page_ctx();
            let mut h = harness(true, true);
            h.app.active_stream_title = Some("WWWWWWWW Titolo".into());
            h.set_state(PlaybackState::Error(text.clone()), 100.0);
            let out = settle(&mut h, &ctx, size);
            let (_, texts) = collect_output(&out);
            assert!(
                texts.iter().any(|t| t.text == text),
                "error text not painted: {text:?}"
            );
            let leaves = leaf_rects(&out);
            let panel = rect_where(&leaves, "error panel", |r| {
                r.fill == theme::SURFACE && r.rounding == Rounding::same(theme::RADIUS_WINDOW)
            });
            in_window(panel, size, "error panel");
            let choose_text =
                find_painted_text(&texts, "Scegli un'altra versione", |t| {
                    t == "Scegli un'altra versione"
                });
            let install_text =
                find_painted_text(&texts, "Installa libmpv", |t| t == "Installa libmpv");
            let choose_btn = unique_rect_with(&leaves, "Scegli un'altra versione button", |r| {
                r.fill == theme::BUTTON_LIGHT
                    && approx(r.rect.height(), theme::BUTTON_HEIGHT)
                    && r.rounding == Rounding::same(theme::RADIUS_BTN)
                    && r.rect.contains(choose_text.rect.center())
            });
            let install_btn = unique_rect_with(&leaves, "Installa libmpv button", |r| {
                r.fill == theme::BUTTON_SOFT
                    && approx(r.rect.height(), theme::BUTTON_HEIGHT)
                    && r.rounding == Rounding::same(theme::RADIUS_BTN)
                    && r.rect.contains(install_text.rect.center())
            });
            for (name, r) in [("choose button", choose_btn), ("install button", install_btn)] {
                in_window(r, size, name);
                assert!(
                    r.min.x >= panel.min.x - 0.5
                        && r.max.x <= panel.max.x + 0.5
                        && r.min.y >= panel.min.y - 0.5
                        && r.max.y <= panel.max.y + 0.5,
                    "{name}: {r:?} not inside panel {panel:?}"
                );
            }
            let controls = player_control_rects(&out, size, "-08:20", true);
            for (name, r) in &controls {
                in_window(*r, size, name);
                assert!(
                    !overlaps(panel, *r),
                    "error panel {panel:?} overlaps control {name} {r:?}"
                );
            }
            let _ = pointer_click(&mut h, &ctx, size, choose_btn.center());
            assert!(
                h.app.show_versions_modal,
                "Scegli un'altra versione must open the versions window"
            );
        }

        // With a texture: panel shows the text and does not touch the back button.
        for text in [short.to_string(), long.clone()] {
            let ctx = page_ctx();
            let mut h = harness(true, true);
            h.app.active_stream_title = Some("WWWWWWWW Titolo".into());
            h.app.video_texture = Some(test_texture(&ctx, "video_tex"));
            h.set_state(PlaybackState::Error(text.clone()), 100.0);
            let out = settle(&mut h, &ctx, size);
            let (_, texts) = collect_output(&out);
            assert!(
                texts.iter().any(|t| t.text == text),
                "textured error text not painted: {text:?}"
            );
            let leaves = leaf_rects(&out);
            let panel = rect_where(&leaves, "textured error panel", |r| {
                r.fill == theme::SURFACE && r.rounding == Rounding::same(theme::RADIUS_WINDOW)
            });
            in_window(panel, size, "textured error panel");
            let controls = player_control_rects(&out, size, "-08:20", true);
            let back = controls.iter().find(|(n, _)| *n == "back").unwrap().1;
            assert!(
                !overlaps(panel, back),
                "textured error panel {panel:?} touches back button {back:?}"
            );
        }
    }
}

fn open_select_list(
    h: &mut Harness,
    ctx: &egui::Context,
    size: Vec2,
    prefix: &str,
) -> egui::FullOutput {
    let out = settle(h, ctx, size);
    let pos = text_rect_prefix(&out, prefix).center();
    let _ = pointer_click(h, ctx, size, pos);
    for _ in 0..3 {
        let _ = frame(h, ctx, size, vec![]);
    }
    frame(h, ctx, size, vec![])
}

fn popup_rect(out: &egui::FullOutput) -> Rect {
    let leaves = leaf_rects(out);
    leaves
        .iter()
        .filter(|r| {
            r.fill == theme::SURFACE_HOVER && r.rounding == Rounding::same(theme::RADIUS_BTN)
        })
        .map(|r| r.rect)
        .max_by(|a, b| a.area().partial_cmp(&b.area()).unwrap())
        .expect("popup list rect not painted")
}

fn text_shape_in<'a>(
    out: &'a egui::FullOutput,
    exact: &str,
) -> Option<&'a egui::epaint::TextShape> {
    fn walk<'a>(
        shape: &'a egui::Shape,
        exact: &str,
    ) -> Option<&'a egui::epaint::TextShape> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == exact => Some(t),
            egui::Shape::Vec(v) => v.iter().find_map(|s| walk(s, exact)),
            _ => None,
        }
    }
    out.shapes
        .iter()
        .find_map(|cs| walk(&cs.shape, exact))
}

#[test]
fn test_player_open_lists_inside_window() {
    let size = Vec2::new(900.0, 560.0);
    let long_sub = "Spagnolo (America Latina) (forzati)";
    assert_eq!(long_sub.chars().count(), 35);
    for count in [2usize, 30] {
        let audio: Vec<TrackOption> = (0..count)
            .map(|i| TrackOption {
                id: i as i64 + 101,
                selected: i == 0,
                ..Default::default()
            })
            .collect();
        let subs: Vec<TrackOption> = (0..count)
            .map(|i| {
                if count == 30 && i == 0 {
                    TrackOption {
                        id: 1,
                        lang: "es-419".into(),
                        forced: true,
                        selected: true,
                        ..Default::default()
                    }
                } else {
                    TrackOption {
                        id: i as i64 + 1,
                        selected: i == 0,
                        ..Default::default()
                    }
                }
            })
            .collect();
        for (prefix, what) in [("Sub: ", "sub list"), ("Audio: ", "audio list")] {
            let ctx = page_ctx();
            let mut h = harness_custom(subs.clone(), audio.clone(), true);
            let out = open_select_list(&mut h, &ctx, size, prefix);
            let list = popup_rect(&out);
            in_window(list, size, what);
            if count == 30 {
                let entries = if what == "sub list" {
                    track_menu::sub_entries(&h.app.player.sub_tracks())
                } else {
                    track_menu::audio_entries(&h.app.player.audio_tracks())
                };
                let label = if what == "sub list" {
                    long_sub.to_string()
                } else {
                    entries[0].label.clone()
                };
                assert_eq!(entries.len(), 30, "{what}: entries");
                assert_eq!(entries[0].label, label, "{what}: first entry");
                assert_eq!(
                    entries[29].label,
                    if what == "sub list" {
                        "Lingua sconosciuta 29"
                    } else {
                        "Lingua sconosciuta 30"
                    },
                    "{what}: last entry"
                );
                let shape = text_shape_in(&out, &label)
                    .unwrap_or_else(|| panic!("{what}: long track name not painted"));
                assert!(
                    !shape.galley.elided,
                    "{what}: long track name is elided"
                );
                assert!(
                    !shape.galley.job.text.contains('…'),
                    "{what}: ellipsis in long track name"
                );
                let r = Rect::from_min_size(shape.pos, shape.galley.size());
                in_window(r, size, "long track name");
                assert!(
                    r.min.x >= list.min.x - 0.5 && r.max.x <= list.max.x + 0.5,
                    "{what}: long track name {r:?} escapes list {list:?}"
                );
            }
        }
    }
}

fn menu_tracks() -> (Vec<TrackOption>, Vec<TrackOption>) {
    let subs = vec![
        TrackOption {
            id: 31,
            lang: "ita".into(),
            codec: "subrip".into(),
            forced: true,
            ..Default::default()
        },
        TrackOption {
            id: 32,
            lang: "ita".into(),
            codec: "subrip".into(),
            selected: true,
            ..Default::default()
        },
        TrackOption {
            id: 33,
            lang: "eng".into(),
            title: "SDH".into(),
            codec: "subrip".into(),
            ..Default::default()
        },
        TrackOption {
            id: 34,
            codec: "subrip".into(),
            ..Default::default()
        },
    ];
    let audio = vec![
        TrackOption {
            id: 21,
            lang: "ita".into(),
            title: "Stereo".into(),
            codec: "aac".into(),
            channels: 2,
            selected: true,
            ..Default::default()
        },
        TrackOption {
            id: 22,
            lang: "ita".into(),
            title: "DTS-HD MA 5.1".into(),
            codec: "truehd".into(),
            channels: 8,
            ..Default::default()
        },
        TrackOption {
            id: 23,
            lang: "ita".into(),
            title: "Commento del regista".into(),
            codec: "ac3".into(),
            channels: 6,
            commentary: true,
            ..Default::default()
        },
        TrackOption {
            id: 24,
            lang: "eng".into(),
            codec: "eac3".into(),
            channels: 6,
            ..Default::default()
        },
    ];
    (subs, audio)
}

fn assert_no_track_text_leak(out: &egui::FullOutput, expected: &[&str]) {
    let (_, texts) = collect_output(out);
    for t in &texts {
        let lower = t.text.to_lowercase();
        for needle in [
            "aac", "truehd", "ac3", "eac3", "subrip", "dts", "stereo", "5.1", "hd ma",
            "commento", "regista", "sdh",
        ] {
            assert!(
                !lower.contains(needle),
                "painted text {:?} leaks {needle}",
                t.text
            );
        }
    }
    for label in expected {
        assert!(
            texts.iter().any(|t| t.text == **label),
            "expected label {label:?} not painted"
        );
    }
}

#[test]
fn test_player_menus_one_entry_per_language_and_best_track() {
    let size = Vec2::new(900.0, 560.0);

    let ctx = page_ctx();
    let (subs, audio) = menu_tracks();
    let mut h = harness_custom(subs, audio, true);

    let out = open_select_list(&mut h, &ctx, size, "Audio: ");
    let list = popup_rect(&out);
    let (_, texts) = collect_output(&out);
    let mut painted: Vec<(f32, String)> = texts
        .iter()
        .filter(|t| list.contains(t.rect.center()))
        .map(|t| (t.rect.top(), t.text.clone()))
        .collect();
    painted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    assert_eq!(
        painted.into_iter().map(|(_, text)| text).collect::<Vec<_>>(),
        vec!["Italiano", "Inglese"],
        "audio menu labels"
    );
    assert_no_track_text_leak(&out, &["Italiano", "Inglese"]);
    let pos = text_rect(&out, "Italiano").center();
    let _ = pointer_click(&mut h, &ctx, size, pos);
    let _ = frame(&mut h, &ctx, size, vec![]);
    assert_eq!(*h.log.audio_picks.lock().unwrap(), vec![22]);
    assert_eq!(h.app.selected_audio, "Italiano");
    let audio_now = track_menu::audio_entries(&h.app.player.audio_tracks());
    let selected_audio: Vec<_> = audio_now.iter().filter(|e| e.selected).collect();
    assert_eq!(selected_audio.len(), 1);
    assert_eq!(selected_audio[0].label, "Italiano");
    assert_eq!(selected_audio[0].id, 22);

    let out = open_select_list(&mut h, &ctx, size, "Sub: ");
    let list = popup_rect(&out);
    let (_, texts) = collect_output(&out);
    let mut painted: Vec<(f32, String)> = texts
        .iter()
        .filter(|t| list.contains(t.rect.center()))
        .map(|t| (t.rect.top(), t.text.clone()))
        .collect();
    painted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    assert_eq!(
        painted.into_iter().map(|(_, text)| text).collect::<Vec<_>>(),
        vec![
            "Nessuno",
            "Italiano",
            "Italiano (forzati)",
            "Inglese",
            "Lingua sconosciuta"
        ],
        "subtitle menu labels"
    );
    assert_no_track_text_leak(
        &out,
        &[
            "Nessuno",
            "Italiano",
            "Italiano (forzati)",
            "Inglese",
            "Lingua sconosciuta",
        ],
    );
    let pos = text_rect(&out, "Italiano (forzati)").center();
    let _ = pointer_click(&mut h, &ctx, size, pos);
    let _ = frame(&mut h, &ctx, size, vec![]);
    assert_eq!(*h.log.sub_picks.lock().unwrap(), vec![31]);
    assert_eq!(h.app.selected_sub, "Italiano (forzati)");
    let subs_now = track_menu::sub_entries(&h.app.player.sub_tracks());
    let selected_subs: Vec<_> = subs_now.iter().filter(|e| e.selected).collect();
    assert_eq!(selected_subs.len(), 1);
    assert_eq!(selected_subs[0].label, "Italiano (forzati)");
    assert_eq!(selected_subs[0].id, 31);
    assert!(!subs_now
        .iter()
        .find(|e| e.label == "Italiano")
        .unwrap()
        .selected);

    let ctx = page_ctx();
    let (subs, audio) = menu_tracks();
    let mut h = harness_custom(subs, audio, true);
    h.app.applied_default_tracks = false;
    h.app.selected_audio = "IT".into();
    h.app.selected_sub = "IT".into();
    let _ = settle(&mut h, &ctx, size);
    assert_eq!(*h.log.audio_picks.lock().unwrap(), vec![22]);
    assert_eq!(*h.log.sub_picks.lock().unwrap(), vec![32]);
    assert_eq!(h.app.selected_audio, "Italiano");
    assert_eq!(h.app.selected_sub, "Italiano");
}

fn assert_accent_only_seek(out: &egui::FullOutput, what: &str) -> Rect {
    let leaves = leaf_rects(out);
    let track = rect_where(&leaves, "seek track", |r| r.fill == theme::PLAYER_TRACK);
    let mut fills: Vec<Rect> = Vec::new();
    let mut knobs: Vec<(Pos2, f32)> = Vec::new();
    let mut bad: Vec<String> = Vec::new();
    for s in all_shapes(out) {
        match s {
            egui::Shape::Rect(r) => {
                if r.fill == theme::ACCENT {
                    fills.push(r.rect);
                }
                if r.stroke.color == theme::ACCENT {
                    bad.push(format!("rect stroke {:?}", r.rect));
                }
            }
            egui::Shape::Circle(c) => {
                if c.fill == theme::ACCENT {
                    knobs.push((c.center, c.radius));
                }
                if c.stroke.color == theme::ACCENT {
                    bad.push(format!("circle stroke at {:?}", c.center));
                }
            }
            egui::Shape::Path(p) => {
                if p.fill == theme::ACCENT {
                    bad.push("path fill".into());
                }
                if let egui::epaint::ColorMode::Solid(c) = p.stroke.color {
                    if c == theme::ACCENT {
                        bad.push("path stroke".into());
                    }
                }
            }
            egui::Shape::LineSegment { stroke, .. } => {
                if let egui::epaint::ColorMode::Solid(c) = stroke.color {
                    if c == theme::ACCENT {
                        bad.push("line stroke".into());
                    }
                }
            }
            egui::Shape::Text(t) => {
                if t.galley
                    .job
                    .sections
                    .iter()
                    .any(|s| s.format.color == theme::ACCENT)
                    || t.fallback_color == theme::ACCENT
                    || t.override_text_color == Some(theme::ACCENT)
                {
                    bad.push(format!("text {:?}", t.galley.text()));
                }
            }
            egui::Shape::Mesh(m) => {
                if m.vertices.iter().any(|v| v.color == theme::ACCENT) {
                    bad.push("mesh".into());
                }
            }
            _ => {}
        }
    }
    assert!(
        bad.is_empty(),
        "{what}: ACCENT outside the seek bar fill and knob: {bad:?}"
    );
    assert_eq!(fills.len(), 1, "{what}: seek fill ACCENT rects {fills:?}");
    assert_eq!(knobs.len(), 1, "{what}: seek knob ACCENT circles {knobs:?}");
    let fill = fills[0];
    let (knob_center, knob_r) = knobs[0];
    assert!(
        approx(knob_r, theme::PLAYER_KNOB_RADIUS),
        "{what}: knob radius {knob_r}"
    );
    assert!(
        fill.min.x >= track.min.x - 0.5
            && fill.max.x <= track.max.x + 0.5
            && fill.min.y >= track.min.y - 0.5
            && fill.max.y <= track.max.y + 0.5,
        "{what}: fill {fill:?} not inside seek track {track:?}"
    );
    assert!(
        approx(knob_center.y, track.center().y) && approx(knob_center.x, fill.max.x),
        "{what}: knob at {knob_center:?}, fill ends {} track {track:?}",
        fill.max.x
    );
    track
}

#[test]
fn test_player_look() {
    let size = Vec2::new(900.0, 560.0);
    let ctx = page_ctx();
    let mut h = harness(true, true);
    h.app.active_stream_title = Some("WWWWWWWW Titolo".into());
    let out = settle(&mut h, &ctx, size);

    // No visible stroke on rects at rest.
    for r in leaf_rects(&out) {
        assert!(
            r.stroke.width == 0.0 || r.stroke.color.a() == 0,
            "visible rect stroke at rest: {:?} stroke {:?}",
            r.rect,
            r.stroke
        );
    }

    // First full-window fill is VIDEO_BG; no opaque full-window fill after it.
    let window = Rect::from_min_size(Pos2::ZERO, size);
    let opaque_full: Vec<egui::epaint::RectShape> = leaf_rects(&out)
        .into_iter()
        .filter(|r| {
            r.fill_texture_id == egui::TextureId::default()
                && r.fill.a() == 255
                && r.rect.min.x <= window.min.x + 0.5
                && r.rect.min.y <= window.min.y + 0.5
                && r.rect.max.x >= window.max.x - 0.5
                && r.rect.max.y >= window.max.y - 0.5
        })
        .collect();
    assert!(
        !opaque_full.is_empty(),
        "no opaque full-window fill painted"
    );
    assert_eq!(
        opaque_full[0].fill,
        theme::VIDEO_BG,
        "first full-window fill must be VIDEO_BG"
    );
    assert_eq!(
        opaque_full.len(),
        1,
        "opaque full-window fill after VIDEO_BG: {:?}",
        opaque_full
            .iter()
            .skip(1)
            .map(|r| r.fill)
            .collect::<Vec<_>>()
    );

    // ACCENT only in the seek bar fill and knob at rest and while hovering each control.
    assert_accent_only_seek(&out, "rest");
    let controls = player_control_rects(&out, size, "-08:20", true);
    for name in [
        "back", "play", "-10s", "+10s", "volume", "slider", "fullscreen", "Versioni", "sub",
        "audio", "seek",
    ] {
        let pos = controls
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("control {name} missing"))
            .1
            .center();
        let _ = frame(&mut h, &ctx, size, vec![egui::Event::PointerMoved(pos)]);
        let out = frame(&mut h, &ctx, size, vec![]);
        assert_accent_only_seek(&out, &format!("hover {name}"));
    }
}

#[test]
fn test_player_steady_time_does_not_move() {
    let size = Vec2::new(900.0, 560.0);
    let mut measured = Vec::new();
    for (label, dur, pos) in [("-11:11", 700.0, 29.0), ("-08:58", 600.0, 62.0)] {
        let ctx = page_ctx();
        let mut h = harness(true, true);
        {
            let mut st = h.status.lock().unwrap();
            st.state = PlaybackState::Paused;
            st.duration_secs = dur;
            st.position_secs = pos;
        }
        let _ = settle(&mut h, &ctx, size);
        let out = frame(&mut h, &ctx, size, vec![]);
        let (_, texts) = collect_output(&out);
        assert!(
            texts.iter().any(|t| t.text == label),
            "time text {label:?} not painted exactly"
        );
        let font = egui::FontId::new(theme::FONT_META, theme::semi_family(&ctx));
        let advance = |c: char| {
            let galley = ctx
                .fonts(|f| f.layout_no_wrap(c.to_string(), font.clone(), theme::TEXT_PRIMARY));
            galley
                .rows
                .first()
                .and_then(|r| r.glyphs.first())
                .map(|g| g.advance_width)
                .unwrap_or(0.0)
        };
        let near = |a: f32, b: f32| (a - b).abs() <= 0.05;
        let cell_w = ('0'..='9').map(advance).fold(0.0_f32, f32::max);
        let shape = text_shape_in(&out, label)
            .unwrap_or_else(|| panic!("time shape {label:?} missing"));
        assert_eq!(
            shape.galley.job.text, label,
            "painted time string must be exact"
        );
        assert_eq!(shape.galley.rows.len(), 1, "{label}: rows");
        let glyphs = &shape.galley.rows[0].glyphs;
        assert_eq!(
            glyphs.len(),
            label.chars().count(),
            "{label}: one glyph per char"
        );
        let mut cells: Vec<(f32, f32)> = Vec::new();
        for (ch, g) in label.chars().zip(glyphs.iter()) {
            assert_eq!(g.chr, ch, "{label}: glyph char");
            let glyph_left = shape.pos.x + g.pos.x;
            let glyph_advance = g.advance_width;
            assert!(
                near(glyph_advance, advance(ch)),
                "{label}: advance for {ch:?} {glyph_advance} vs {}",
                advance(ch)
            );
            let (left, right) = if ch.is_ascii_digit() {
                let left = glyph_left - (cell_w - glyph_advance) * 0.5;
                let right = left + cell_w;
                let glyph_center = glyph_left + glyph_advance * 0.5;
                assert!(
                    near(glyph_center, (left + right) * 0.5),
                    "{label}: digit {ch:?} not centred in its cell"
                );
                (left, right)
            } else {
                (glyph_left, glyph_left + glyph_advance)
            };
            cells.push((left, right));
        }
        let right_edge = cells.last().unwrap().1;
        assert!(
            near(right_edge, size.x - theme::PLAYER_TIME_RIGHT),
            "{label}: right edge {right_edge} vs {}",
            size.x - theme::PLAYER_TIME_RIGHT
        );
        measured.push((label, cells, right_edge));
    }
    let a = &measured[0];
    let b = &measured[1];
    assert_eq!(a.1.len(), b.1.len());
    for (i, (ca, cb)) in a.1.iter().zip(b.1.iter()).enumerate() {
        assert!(
            (ca.0 - cb.0).abs() <= 0.05 && (ca.1 - cb.1).abs() <= 0.05,
            "cell {i} moved between {} ({ca:?}) and {} ({cb:?})",
            a.0,
            b.0
        );
    }
    assert!(
        (a.2 - b.2).abs() <= 0.05,
        "right edge moved between {} ({}) and {} ({})",
        a.0,
        a.2,
        b.0,
        b.2
    );
}

#[test]
fn test_start_screen_layout_and_cancel_click() {
    let one_word = "Film";
    let mut long_title = "Titolo lungo di prova ".repeat(10);
    long_title.truncate(200);
    assert_eq!(long_title.chars().count(), 200);
    for size in [Vec2::new(1240.0, 760.0), Vec2::new(900.0, 560.0)] {
        for title in [one_word, long_title.as_str()] {
            for with_picture in [false, true] {
                let ctx = page_ctx();
                let picture = if with_picture {
                    Some(test_texture(&ctx, "start_picture"))
                } else {
                    None
                };
                let run = |events: Vec<egui::Event>| -> (bool, egui::FullOutput) {
                    let clicked = std::cell::Cell::new(false);
                    let out = run_frame(&ctx, size, events, |ctx| {
                        let mut result = false;
                        egui::CentralPanel::default()
                            .frame(egui::Frame::none())
                            .show(ctx, |ui| {
                                result =
                                    crate::start_screen::draw(ui, title, picture.as_ref());
                            });
                        clicked.set(result);
                    });
                    (clicked.get(), out)
                };
                for _ in 0..5 {
                    let _ = run(vec![]);
                }
                let (_, out) = run(vec![]);
                let (_, texts) = collect_output(&out);
                let title_text = find_painted_text(&texts, "title", |t| t == title);
                let loading_text = find_painted_text(&texts, "loading line", |t| {
                    t == "Avvio del video..."
                });
                let annulla_text = find_painted_text(&texts, "Annulla", |t| t == "Annulla");
                let leaves = leaf_rects(&out);
                let button = unique_rect_with(&leaves, "Annulla button", |r| {
                    r.fill == theme::BUTTON_SOFT
                        && approx(r.rect.height(), theme::BUTTON_HEIGHT)
                        && r.rounding == Rounding::same(theme::RADIUS_BTN)
                        && r.rect.contains(annulla_text.rect.center())
                });
                let line_rect = Rect::from_min_max(
                    Pos2::new(
                        loading_text.rect.left() - theme::SPINNER - theme::SPINNER_GAP,
                        loading_text.rect.top(),
                    ),
                    loading_text.rect.right_bottom(),
                );
                for (name, r) in [
                    ("title", title_text.rect),
                    ("loading line", line_rect),
                    ("Annulla button", button),
                    ("Annulla text", annulla_text.rect),
                ] {
                    in_window(r, size, name);
                }
                let center_x = size.x * 0.5;
                assert!(
                    (title_text.rect.center().x - center_x).abs() <= 1.0,
                    "{title:?} {size:?} pic={with_picture}: title centre {} vs {center_x}",
                    title_text.rect.center().x
                );
                assert!(
                    (line_rect.center().x - center_x).abs() <= 1.0,
                    "{title:?} {size:?} pic={with_picture}: loading centre {} vs {center_x}",
                    line_rect.center().x
                );
                assert!(
                    (button.center().x - center_x).abs() <= 1.0,
                    "{title:?} {size:?} pic={with_picture}: button centre {} vs {center_x}",
                    button.center().x
                );
                assert!(
                    (annulla_text.rect.center().x - center_x).abs() <= 1.0,
                    "{title:?} {size:?} pic={with_picture}: Annulla text centre {} vs {center_x}",
                    annulla_text.rect.center().x
                );
                assert_pairwise_disjoint(&[
                    ("title", title_text.rect),
                    ("loading line", line_rect),
                    ("Annulla button", button),
                ]);
                // Real click on "Annulla" returns true.
                let _ = run(vec![egui::Event::PointerMoved(button.center())]);
                let _ = run(vec![egui::Event::PointerButton {
                    pos: button.center(),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                }]);
                let (clicked, _) = run(vec![egui::Event::PointerButton {
                    pos: button.center(),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }]);
                assert!(
                    clicked,
                    "{title:?} {size:?} pic={with_picture}: Annulla click must return true"
                );
            }
        }
    }
}
