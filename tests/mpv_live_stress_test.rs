use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use streamfast::fixtures;
use streamfast::mock_server::MockAioStreamsServer;
use streamfast::player::mpv::MpvPlayer;
use streamfast::player::track_menu::{audio_entries, sub_entries};
use streamfast::player::MediaPlayer;
use streamfast::types::{DynamicRange, PlaybackState, VideoFrame};
use streamfast::watch_positions::WatchTracker;

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let id = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = base.join(format!(
            "streamfast_{prefix}_{}_{}",
            std::process::id(),
            id
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create test scratch dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn has_ffmpeg() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

// mpv still decodes and times the audio, but no sound reaches the speakers.
static SILENCE_AUDIO: std::sync::Once = std::sync::Once::new();

fn silence_audio_output() {
    SILENCE_AUDIO.call_once(|| {
        let opts = match std::env::var("STREAMFAST_MPV_TEST_OPTS") {
            Ok(v) if !v.is_empty() => format!("{v},ao=null"),
            _ => "ao=null".to_string(),
        };
        std::env::set_var("STREAMFAST_MPV_TEST_OPTS", opts);
    });
}

fn require_libmpv() -> MpvPlayer {
    silence_audio_output();
    MpvPlayer::try_new().unwrap_or_else(|| {
        panic!(
            "libmpv non trovata: questo test non può girare. \
             Avvia una volta l'app StreamFast rilasciata (estrae libmpv in %LOCALAPPDATA%\\StreamFast\\) \
             oppure copia libmpv-2.dll in quella cartella."
        )
    })
}

// Chiamata dopo require_libmpv(): libmpv resta obbligatoria anche quando
// STREAMFAST_ALLOW_MISSING_FFMPEG=1 permette di saltare i test che usano ffmpeg.
fn ffmpeg_available_or_allowed() -> bool {
    if has_ffmpeg() {
        return true;
    }
    if std::env::var("STREAMFAST_ALLOW_MISSING_FFMPEG").ok().as_deref() == Some("1") {
        eprintln!("SKIP: ffmpeg manca, test saltato perche' la variabile STREAMFAST_ALLOW_MISSING_FFMPEG lo permette");
        return false;
    }
    panic!(
        "ffmpeg non trovato: questo test non può girare. \
         Installa con: winget install Gyan.FFmpeg, poi apri un nuovo terminale."
    );
}

fn run_ffmpeg(args: &[&str]) {
    let out = Command::new("ffmpeg")
        .args(["-y", "-hide_banner", "-loglevel", "error"])
        .args(args)
        .output()
        .expect("spawn ffmpeg");
    assert!(
        out.status.success(),
        "ffmpeg failed: {}\nargs: {:?}",
        String::from_utf8_lossy(&out.stderr),
        args
    );
}

fn wait_for_non_black_frame(player: &mut MpvPlayer, timeout: Duration) -> Option<VideoFrame> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        let _ = player.status();
        if let Some(frame) = player.poll_video_frame() {
            if frame_has_nonzero_rgb(&frame) {
                return Some(frame);
            }
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    None
}

fn frame_has_nonzero_rgb(frame: &VideoFrame) -> bool {
    frame.width > 0
        && frame.height > 0
        && frame.rgba.len() == (frame.width as usize) * (frame.height as usize) * 4
        && frame
            .rgba
            .chunks_exact(4)
            .any(|px| (px[0] | px[1] | px[2]) != 0)
}

fn assert_no_stuck_warning(player: &MpvPlayer) {
    for line in player.recent_logs() {
        assert!(
            !line.contains("not being called or stuck"),
            "mpv reported render stall warning: {line}"
        );
    }
}

#[test]
fn test_mpv_pure_rust_mp4_rapid_stress_and_stale_open() {
    let mut player = require_libmpv();
    let srv = MockAioStreamsServer::start().expect("start mock server");
    let cfg = srv.default_config();
    let stream_url = format!("{}/media/sample.mp4", cfg.base_url);

    player.open(&stream_url).expect("open valid mp4");
    let first = wait_for_non_black_frame(&mut player, Duration::from_secs(6))
        .expect("expected first non-black frame from pure-Rust H.264 MP4");
    assert_eq!(
        first.rgba.len(),
        (first.width as usize) * (first.height as usize) * 4
    );
    assert!(first.rgba.chunks_exact(4).all(|px| px[3] == 255));

    // Rapid 50-operation UI click/control stress test while polling status & frames.
    let mut max_op_ms = 0u128;
    for i in 0..50 {
        let t0 = Instant::now();
        match i % 7 {
            0 => {
                let _ = player.pause();
            }
            1 => {
                let _ = player.play();
            }
            2 => {
                let _ = player.seek((i as f64) * 0.05);
            }
            3 => player.set_volume((i * 2) as f64),
            4 => player.set_muted(i % 2 == 0),
            5 => {
                let audio = player.audio_tracks();
                if let Some(t) = audio.first() {
                    player.set_audio_track(t.id);
                }
            }
            _ => {
                let subs = player.sub_tracks();
                if let Some(t) = subs.first() {
                    player.set_sub_track(t.id);
                } else {
                    player.set_sub_track(0);
                }
            }
        }
        let st = player.status();
        assert!(
            !matches!(st.state, PlaybackState::Error(_)),
            "unexpected error during stress op {i}: {:?}",
            st.state
        );
        let _ = player.poll_video_frame();
        let elapsed = t0.elapsed().as_millis();
        if elapsed > max_op_ms {
            max_op_ms = elapsed;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    assert!(
        max_op_ms < 250,
        "player control op stalled UI thread: max_op_ms={max_op_ms}ms"
    );
    assert_no_stuck_warning(&player);

    // Stop and immediately reopen valid stream to verify clean reset (no stale state).
    player.stop();
    player.open(&stream_url).expect("reopen valid mp4");
    let second = wait_for_non_black_frame(&mut player, Duration::from_secs(6))
        .expect("expected non-black frame after stop+reopen");
    assert!(frame_has_nonzero_rgb(&second));
    assert_no_stuck_warning(&player);
    player.stop();
}

#[test]
fn test_mpv_stale_event_after_error_and_rapid_open_switching() {
    let mut player = require_libmpv();
    let tmp = TempDir::new("stale_open");
    let valid_path = tmp.path().join("valid.mp4");
    let mp4_bytes = fixtures::generate_playable_h264_mp4(320, 180, 48, 24);
    std::fs::write(&valid_path, mp4_bytes).expect("write valid mp4");
    let valid_str = valid_path.to_string_lossy().to_string();

    // First open a nonexistent path so mpv produces an error event.
    let _ = player.open("/nonexistent_streamfast_test_missing.mp4");
    let err_start = Instant::now();
    while err_start.elapsed() < Duration::from_secs(3) {
        if matches!(player.status().state, PlaybackState::Error(_)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(16));
    }

    // Rapidly switch open() 5 times in a row ending on the valid MP4.
    for i in 0..4 {
        let _ = player.open(&format!("/nonexistent_switch_{i}.mp4"));
    }
    player.open(&valid_str).expect("open valid mp4 after errors");

    let mut reached_playing = false;
    let mut got_frame = false;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(6) {
        let st = player.status();
        assert!(
            !matches!(st.state, PlaybackState::Error(_)),
            "stale error leaked into valid open(): {:?}",
            st.state
        );
        if st.state == PlaybackState::Playing {
            reached_playing = true;
        }
        if let Some(frame) = player.poll_video_frame() {
            if frame_has_nonzero_rgb(&frame) {
                got_frame = true;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    assert!(reached_playing || got_frame, "valid stream did not play after error recovery");
    assert!(got_frame, "valid stream did not render non-black frame after error recovery");
    assert_no_stuck_warning(&player);
    player.stop();
}

#[test]
fn test_mpv_ffmpeg_rgb_channel_order_and_non_black() {
    let mut player = require_libmpv();
    if !ffmpeg_available_or_allowed() {
        return;
    }
    let tmp = TempDir::new("rgb_order");
    let out = tmp.path().join("red_blue.mp4");
    let out_s = out.to_string_lossy().to_string();
    // Left half solid pure red, right half solid pure blue.
    run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "color=c=red:s=320x360:d=2:r=15",
        "-f",
        "lavfi",
        "-i",
        "color=c=blue:s=320x360:d=2:r=15",
        "-filter_complex",
        "[0:v][1:v]hstack=inputs=2[v]",
        "-map",
        "[v]",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        &out_s,
    ]);

    player.open(&out_s).expect("open red_blue.mp4");
    let frame = wait_for_non_black_frame(&mut player, Duration::from_secs(6))
        .expect("expected non-black frame");
    let w = frame.width as usize;
    let y = (frame.height as usize) / 2;
    let left_x = w / 4;
    let right_x = (w * 3) / 4;
    let left_idx = (y * w + left_x) * 4;
    let right_idx = (y * w + right_x) * 4;
    let (lr, lg, lb, la) = (
        frame.rgba[left_idx],
        frame.rgba[left_idx + 1],
        frame.rgba[left_idx + 2],
        frame.rgba[left_idx + 3],
    );
    let (rr, rg, rb, ra) = (
        frame.rgba[right_idx],
        frame.rgba[right_idx + 1],
        frame.rgba[right_idx + 2],
        frame.rgba[right_idx + 3],
    );
    assert_eq!(la, 255);
    assert_eq!(ra, 255);
    assert!(
        lr > 160 && lb < 80 && lg < 80,
        "left half should be red (no R/B swap), got RGBA=({lr},{lg},{lb},{la})"
    );
    assert!(
        rb > 160 && rr < 80 && rg < 80,
        "right half should be blue (no R/B swap), got RGBA=({rr},{rg},{rb},{ra})"
    );
    assert_no_stuck_warning(&player);
    player.stop();
}

#[test]
fn test_mpv_ffmpeg_hevc_10bit_hdr10_mkv() {
    let mut player = require_libmpv();
    if !ffmpeg_available_or_allowed() {
        return;
    }
    let tmp = TempDir::new("hevc_hdr10");
    let out = tmp.path().join("hdr10.mkv");
    let out_s = out.to_string_lossy().to_string();
    run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=640x360:rate=24:duration=2",
        "-c:v",
        "libx265",
        "-pix_fmt",
        "yuv420p10le",
        "-x265-params",
        "log-level=error:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc",
        "-color_primaries",
        "bt2020",
        "-color_trc",
        "smpte2084",
        "-colorspace",
        "bt2020nc",
        &out_s,
    ]);

    player.open(&out_s).expect("open 10-bit HEVC HDR10 MKV");
    assert!(!player.frame_shown(), "frame_shown must be false right after open");
    let frame = wait_for_non_black_frame(&mut player, Duration::from_secs(8))
        .expect("expected non-black frame from 10-bit HEVC HDR10 MKV");
    assert!(player.frame_shown(), "frame_shown must be true after the first frame");
    assert!(frame.width >= 320 && frame.height >= 180);
    // Give observed gamma/codec properties a couple ticks to arrive.
    let mut saw_hdr10 = false;
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(2) {
        let st = player.status();
        if st.tracks.dynamic_range == DynamicRange::Hdr10 {
            saw_hdr10 = true;
            break;
        }
        let _ = player.poll_video_frame();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(saw_hdr10, "expected observed DynamicRange::Hdr10 from HDR10 MKV");
    assert!(player.rendered_frames() >= 1);
    assert_no_stuck_warning(&player);
    player.stop();
}

#[test]
fn test_mpv_ffmpeg_multitrack_audio_and_sub_observation() {
    let mut player = require_libmpv();
    if !ffmpeg_available_or_allowed() {
        return;
    }
    let tmp = TempDir::new("multitrack");
    let sub_it = tmp.path().join("it.srt");
    let sub_en = tmp.path().join("en.srt");
    std::fs::write(&sub_it, "1\n00:00:00,000 --> 00:00:03,000\nCiao mondo\n").unwrap();
    std::fs::write(&sub_en, "1\n00:00:00,000 --> 00:00:03,000\nHello world\n").unwrap();
    let out = tmp.path().join("multi.mkv");
    let out_s = out.to_string_lossy().to_string();
    let sub_it_s = sub_it.to_string_lossy().to_string();
    let sub_en_s = sub_en.to_string_lossy().to_string();

    run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=640x360:rate=15:duration=3",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=3",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=880:duration=3",
        "-i",
        &sub_it_s,
        "-i",
        &sub_en_s,
        "-map",
        "0:v",
        "-map",
        "1:a",
        "-map",
        "2:a",
        "-map",
        "3:s",
        "-map",
        "4:s",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-c:s",
        "srt",
        "-metadata:s:a:0",
        "language=ita",
        "-metadata:s:a:0",
        "title=Italiano",
        "-metadata:s:a:1",
        "language=eng",
        "-metadata:s:a:1",
        "title=English",
        "-metadata:s:s:0",
        "language=ita",
        "-metadata:s:s:0",
        "title=Italiano",
        "-metadata:s:s:1",
        "language=eng",
        "-metadata:s:s:1",
        "title=English",
        &out_s,
    ]);

    player.open(&out_s).expect("open multi-track MKV");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(6) {
        let _ = player.status();
        let _ = player.poll_video_frame();
        if player.audio_tracks().len() >= 2 && player.sub_tracks().len() >= 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    let audio = player.audio_tracks();
    let subs = player.sub_tracks();
    assert_eq!(audio.len(), 2, "expected 2 observed audio tracks, got {audio:?}");
    assert_eq!(subs.len(), 2, "expected 2 observed sub tracks, got {subs:?}");
    assert!(audio.iter().any(|t| t.lang == "ita"));
    assert!(audio.iter().any(|t| t.lang == "eng"));
    assert!(subs.iter().any(|t| t.lang == "ita"));
    assert!(subs.iter().any(|t| t.lang == "eng"));

    let eng_audio_id = audio.iter().find(|t| t.lang == "eng").unwrap().id;
    let ita_sub_id = subs.iter().find(|t| t.lang == "ita").unwrap().id;
    player.set_audio_track(eng_audio_id);
    player.set_sub_track(ita_sub_id);

    // Poll until libmpv's observed track-list event confirms the selection (not just optimistic cache).
    let sw_start = Instant::now();
    let mut confirmed_switch = false;
    while sw_start.elapsed() < Duration::from_secs(2) {
        let _ = player.status();
        let _ = player.poll_video_frame();
        let a_ok = player
            .audio_tracks()
            .iter()
            .find(|t| t.id == eng_audio_id)
            .is_some_and(|t| t.selected);
        let s_ok = player
            .sub_tracks()
            .iter()
            .find(|t| t.id == ita_sub_id)
            .is_some_and(|t| t.selected);
        if a_ok && s_ok {
            confirmed_switch = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(confirmed_switch, "expected observed track-list to confirm audio+sub switch");

    // Continue polling slightly longer so an async track-list event from libmpv would overwrite any stale cache.
    std::thread::sleep(Duration::from_millis(120));
    let _ = player.status();
    assert!(
        player
            .audio_tracks()
            .iter()
            .find(|t| t.id == eng_audio_id)
            .unwrap()
            .selected
    );
    assert!(
        player
            .sub_tracks()
            .iter()
            .find(|t| t.id == ita_sub_id)
            .unwrap()
            .selected
    );

    player.set_sub_track(0);
    let sub_off_start = Instant::now();
    while sub_off_start.elapsed() < Duration::from_secs(1) {
        let _ = player.status();
        let _ = player.poll_video_frame();
        if player.sub_tracks().iter().all(|t| !t.selected) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(player.sub_tracks().iter().all(|t| !t.selected));
    assert_no_stuck_warning(&player);
    player.stop();
}

#[test]
fn test_mpv_ffmpeg_track_menu_raw_data_and_entries() {
    let mut player = require_libmpv();
    if !ffmpeg_available_or_allowed() {
        return;
    }
    let tmp = TempDir::new("trackmenu");
    let sub_forced = tmp.path().join("it_forced.srt");
    let sub_full = tmp.path().join("it_full.srt");
    let sub_none = tmp.path().join("none.srt");
    let srt = "1\n00:00:00,000 --> 00:00:03,000\nCiao mondo\n";
    std::fs::write(&sub_forced, srt).unwrap();
    std::fs::write(&sub_full, srt).unwrap();
    std::fs::write(&sub_none, srt).unwrap();
    let out = tmp.path().join("menu.mkv");
    let out_s = out.to_string_lossy().to_string();
    let forced_s = sub_forced.to_string_lossy().to_string();
    let full_s = sub_full.to_string_lossy().to_string();
    let none_s = sub_none.to_string_lossy().to_string();

    run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=640x360:rate=15:duration=3",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=3",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=660:duration=3",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=880:duration=3",
        "-i",
        &forced_s,
        "-i",
        &full_s,
        "-i",
        &none_s,
        "-map",
        "0:v",
        "-map",
        "1:a",
        "-map",
        "2:a",
        "-map",
        "3:a",
        "-map",
        "4:s",
        "-map",
        "5:s",
        "-map",
        "6:s",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-c:a:0",
        "aac",
        "-ac:a:0",
        "2",
        "-c:a:1",
        "ac3",
        "-ac:a:1",
        "6",
        "-c:a:2",
        "aac",
        "-ac:a:2",
        "6",
        "-c:s",
        "srt",
        "-metadata:s:a:0",
        "language=ita",
        "-metadata:s:a:1",
        "language=ita",
        "-metadata:s:a:2",
        "language=ita",
        "-metadata:s:a:2",
        "title=Commento del regista",
        "-metadata:s:s:0",
        "language=ita",
        "-disposition:s:0",
        "forced",
        "-metadata:s:s:1",
        "language=ita",
        &out_s,
    ]);

    player.open(&out_s).expect("open track-menu MKV");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(6) {
        let _ = player.status();
        let _ = player.poll_video_frame();
        if player.audio_tracks().len() >= 3 && player.sub_tracks().len() >= 3 {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let audio = player.audio_tracks();
    let subs = player.sub_tracks();
    assert_eq!(
        audio.len(),
        3,
        "expected 3 observed audio tracks, got {audio:?}"
    );
    assert_eq!(
        subs.len(),
        3,
        "expected 3 observed sub tracks, got {subs:?}"
    );
    let mut channels: Vec<i64> = audio.iter().map(|t| t.channels).collect();
    channels.sort_unstable();
    assert_eq!(channels, vec![2, 6, 6], "audio channels: {audio:?}");
    let ac3 = audio
        .iter()
        .find(|t| t.codec == "ac3")
        .expect("ac3 audio track");
    assert_eq!(ac3.channels, 6);
    assert_eq!(ac3.lang, "ita");
    assert!(!ac3.forced);
    let comment = audio
        .iter()
        .find(|t| t.title.contains("Commento del regista"))
        .expect("commentary title");
    assert_eq!(comment.codec, "aac");
    assert_eq!(comment.channels, 6);
    assert_eq!(comment.lang, "ita");
    let stereo = audio
        .iter()
        .find(|t| t.channels == 2)
        .expect("stereo audio track");
    assert_eq!(stereo.codec, "aac");

    assert_eq!(
        subs.iter().filter(|t| t.forced).count(),
        1,
        "exactly one forced subtitle: {subs:?}"
    );
    let forced_sub = subs
        .iter()
        .find(|t| t.forced)
        .expect("forced subtitle track");
    assert_eq!(forced_sub.lang, "ita");
    let full_sub = subs
        .iter()
        .find(|t| t.lang == "ita" && !t.forced)
        .expect("full Italian subtitle track");
    let no_lang = subs
        .iter()
        .find(|t| t.lang.is_empty() || t.lang.eq_ignore_ascii_case("und"))
        .expect("subtitle track without language");
    assert!(!no_lang.forced);

    let audio = audio_entries(&audio);
    assert_eq!(audio.len(), 1, "audio entries: {audio:?}");
    assert_eq!(audio[0].label, "Italiano");
    assert_eq!(audio[0].id, ac3.id);

    let subs = sub_entries(&subs);
    let labels: Vec<&str> = subs.iter().map(|e| e.label.as_str()).collect();
    assert_eq!(
        labels,
        vec!["Italiano", "Italiano (forzati)", "Lingua sconosciuta"]
    );
    assert_eq!(subs[0].id, full_sub.id);
    assert_eq!(subs[1].id, forced_sub.id);
    assert_eq!(subs[2].id, no_lang.id);
    assert_no_stuck_warning(&player);
    player.stop();
}

#[test]
fn test_mpv_ffmpeg_rotated_90_mp4() {
    let mut player = require_libmpv();
    if !ffmpeg_available_or_allowed() {
        return;
    }
    let tmp = TempDir::new("rot90");
    let out = tmp.path().join("rot90.mp4");
    let out_s = out.to_string_lossy().to_string();
    run_ffmpeg(&[
        "-display_rotation:v:0",
        "90",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=640x360:rate=15:duration=2",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        &out_s,
    ]);

    player.open(&out_s).expect("open rotated MP4");
    let frame = wait_for_non_black_frame(&mut player, Duration::from_secs(6))
        .expect("expected non-black frame from 90-deg rotated MP4");
    assert!(frame_has_nonzero_rgb(&frame));
    assert!(
        frame.height > frame.width,
        "expected portrait orientation after 90-deg rotation, got {}x{}",
        frame.width,
        frame.height
    );
    assert_no_stuck_warning(&player);
    player.stop();
}

#[test]
fn test_mpv_ended_replay_and_edge_regressions() {
    let mut player = require_libmpv();
    if !ffmpeg_available_or_allowed() {
        return;
    }
    let tmp = TempDir::new("regressions");

    // 1. Replay from PlaybackState::Ended transitions back to Playing and emits frames.
    let blue = tmp.path().join("blue_short.mp4");
    let blue_s = blue.to_string_lossy().to_string();
    run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "color=c=blue:s=320x180:d=1.0:r=15",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        &blue_s,
    ]);
    player.open(&blue_s).expect("open blue_short.mp4");
    let first = wait_for_non_black_frame(&mut player, Duration::from_secs(6))
        .expect("first frame before Ended");
    assert!(frame_has_nonzero_rgb(&first));
    let end_wait = Instant::now();
    let mut reached_ended = false;
    while end_wait.elapsed() < Duration::from_secs(6) {
        let st = player.status();
        let _ = player.poll_video_frame();
        if st.state == PlaybackState::Ended {
            reached_ended = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(reached_ended, "expected blue_short.mp4 to reach PlaybackState::Ended");

    player.seek(0.0).expect("seek(0.0) from Ended");
    player.play().expect("play() from Ended");
    let replay_wait = Instant::now();
    let mut saw_playing_after_ended = false;
    let mut saw_frame_after_ended = false;
    while replay_wait.elapsed() < Duration::from_secs(3) {
        let st = player.status();
        if st.state == PlaybackState::Playing {
            saw_playing_after_ended = true;
        }
        if let Some(f) = player.poll_video_frame() {
            if frame_has_nonzero_rgb(&f) {
                saw_frame_after_ended = true;
            }
        }
        if saw_playing_after_ended && saw_frame_after_ended {
            break;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    assert!(
        saw_playing_after_ended,
        "Ended -> seek(0.0)+play() must transition back to PlaybackState::Playing"
    );
    assert!(saw_frame_after_ended, "replay from Ended must emit frames");

    // 2. Video -> audio-only switch must NOT emit a stale blue video frame.
    let audio_only = tmp.path().join("tone.m4a");
    let audio_s = audio_only.to_string_lossy().to_string();
    run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=1",
        "-c:a",
        "aac",
        &audio_s,
    ]);
    player.open(&audio_s).expect("open audio_only.m4a");
    let audio_wait = Instant::now();
    while audio_wait.elapsed() < Duration::from_millis(600) {
        let _ = player.status();
        assert!(
            player.poll_video_frame().is_none(),
            "audio-only stream after video must NOT emit stale video frame"
        );
        std::thread::sleep(Duration::from_millis(16));
    }

    // 3. Short black clip (10 frames) and paused-on-black-frame-0 both emit frames cleanly.
    let short_black = tmp.path().join("short_black.mp4");
    let short_black_s = short_black.to_string_lossy().to_string();
    run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=320x180:d=0.42:r=24",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        &short_black_s,
    ]);
    player.open(&short_black_s).expect("open short_black.mp4");
    let black_wait = Instant::now();
    let mut short_black_emitted = false;
    while black_wait.elapsed() < Duration::from_secs(4) {
        let _ = player.status();
        if let Some(f) = player.poll_video_frame() {
            assert_eq!(f.width, 320);
            assert_eq!(f.height, 180);
            short_black_emitted = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    assert!(short_black_emitted, "short 10-frame black clip must emit a frame");

    let black_3s = tmp.path().join("black_3s.mp4");
    let black_3s_s = black_3s.to_string_lossy().to_string();
    run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=320x180:d=3:r=15",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        &black_3s_s,
    ]);
    player.open(&black_3s_s).expect("open black_3s.mp4");
    player.pause().expect("pause at frame 0");
    let paused_wait = Instant::now();
    let mut paused_black_emitted = false;
    while paused_wait.elapsed() < Duration::from_secs(3) {
        let _ = player.status();
        if let Some(f) = player.poll_video_frame() {
            assert_eq!(f.width, 320);
            assert_eq!(f.height, 180);
            paused_black_emitted = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    assert!(paused_black_emitted, "paused-on-black-frame-0 must emit a frame");

    // 4. Tall portrait video caps height <= 1280 with even dimensions >= 2.
    let tall = tmp.path().join("tall_100x2000.mp4");
    let tall_s = tall.to_string_lossy().to_string();
    run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=100x2000:rate=10:duration=1",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        &tall_s,
    ]);
    player.open(&tall_s).expect("open tall_100x2000.mp4");
    let tall_frame = wait_for_non_black_frame(&mut player, Duration::from_secs(6))
        .expect("tall portrait frame");
    assert!(
        tall_frame.height <= 1280 && tall_frame.width <= 1280,
        "portrait dimensions must be capped <= 1280, got {}x{}",
        tall_frame.width,
        tall_frame.height
    );
    assert_eq!(tall_frame.width % 2, 0);
    assert_eq!(tall_frame.height % 2, 0);

    // 5. open("bad\0url") while playing stops prior playback cleanly.
    let err = player.open("bad\0url.mp4");
    assert!(err.is_err());
    assert!(matches!(player.status().state, PlaybackState::Error(_)));
    std::thread::sleep(Duration::from_millis(100));
    let _ = player.status();
    assert!(
        player.poll_video_frame().is_none(),
        "open(bad\\0url) must stop prior playback and emit no further frames"
    );

    // 6. Invalid volume (NaN) does not panic or error.
    player.set_volume(f64::NAN);
    assert_no_stuck_warning(&player);
    player.stop();
}

#[test]
fn test_mpv_black_audio_no_false_cplayer_5s_abort() {
    let mut player = require_libmpv();
    if !ffmpeg_available_or_allowed() {
        return;
    }
    let tmp = TempDir::new("black_audio");
    let mkv = tmp.path().join("black_audio_6s_1fps.mkv");
    let mkv_s = mkv.to_string_lossy().to_string();
    run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=320x180:d=6:r=1",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=6",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        &mkv_s,
    ]);

    player.open(&mkv_s).expect("open black_audio_6s_1fps.mkv");
    let t0 = Instant::now();
    let mut got_black_frame = false;
    while t0.elapsed() < Duration::from_millis(5300) {
        let st = player.status();
        assert!(
            !matches!(st.state, PlaybackState::Error(_)),
            "false video error triggered on black+audio MKV at {:?}: {:?}",
            t0.elapsed(),
            st.state
        );
        if player.poll_video_frame().is_some() {
            got_black_frame = true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(got_black_frame, "expected black frame from black_audio_6s_1fps.mkv");
    assert_no_stuck_warning(&player);
    player.stop();
}

#[test]
fn test_mpv_seek_at_first_playing_with_duration_lands_near_target() {
    let mut player = require_libmpv();
    if !ffmpeg_available_or_allowed() {
        return;
    }
    let tmp = TempDir::new("seek_first_playing");
    let clip = tmp.path().join("clip_30s.mp4");
    let clip_s = clip.to_string_lossy().to_string();
    run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "color=c=blue:s=320x180:r=10:d=30",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        &clip_s,
    ]);

    player.open(&clip_s).expect("open 30s clip");
    let target = 15.0;
    let mut sought = false;
    let mut landed: Option<f64> = None;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(8) {
        let st = player.status();
        if !sought
            && st.state == PlaybackState::Playing
            && st.duration_secs.is_finite()
            && st.duration_secs > 0.0
        {
            assert!(
                st.duration_secs >= 25.0,
                "generated clip duration too short: {}",
                st.duration_secs
            );
            player
                .seek(target)
                .expect("seek at first Playing status with duration");
            sought = true;
        }
        if sought
            && st.state == PlaybackState::Playing
            && (st.position_secs - target).abs() <= 4.0
        {
            landed = Some(st.position_secs);
            break;
        }
        let _ = player.poll_video_frame();
        std::thread::sleep(Duration::from_millis(16));
    }
    assert!(sought, "never observed Playing with a known duration");
    let pos = landed.expect("seek at first Playing did not land near the target");
    assert!(
        (pos - target).abs() <= 4.0,
        "seek landed at {pos}, expected near {target}"
    );
    assert_no_stuck_warning(&player);
    player.stop();
}

#[test]
fn test_watch_tracker_keeps_seek_target_until_libmpv_lands() {
    let mut player = require_libmpv();
    if !ffmpeg_available_or_allowed() {
        return;
    }
    let tmp = TempDir::new("watch_seek_target");
    let clip = tmp.path().join("clip_30s.mp4");
    let clip_s = clip.to_string_lossy().to_string();
    run_ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "color=c=blue:s=320x180:r=10:d=30",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        &clip_s,
    ]);

    player.open(&clip_s).expect("open 30s clip");
    let target = 15.0;
    let mut tracker = WatchTracker::new(Instant::now());
    let mut sought = false;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(8) && !sought {
        let st = player.status();
        if st.state == PlaybackState::Playing
            && st.duration_secs.is_finite()
            && st.duration_secs > 0.0
        {
            assert!(
                st.duration_secs >= 25.0,
                "generated clip duration too short: {}",
                st.duration_secs
            );
            player
                .seek(target)
                .expect("seek at first Playing status with duration");
            tracker.start_seek_sent(target);
            sought = true;
        }
        let _ = player.poll_video_frame();
        std::thread::sleep(Duration::from_millis(16));
    }
    assert!(sought, "never observed Playing with a known duration");

    let poll_start = Instant::now();
    while poll_start.elapsed() < Duration::from_secs(2) {
        let st = player.status();
        tracker.observe(st.position_secs);
        let point = tracker.point(st.position_secs);
        assert!(
            point >= target - 1.0,
            "tracker point {point} fell below target {target} (player at {})",
            st.position_secs
        );
        let _ = player.poll_video_frame();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        tracker.point(0.0),
        0.0,
        "tracker never released the seek target"
    );
    player.stop();
}
