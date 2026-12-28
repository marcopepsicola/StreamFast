#![cfg(target_os = "macos")]

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use streamfast::fixtures::{
    generate_codec_probe_mp4, generate_playable_h264_mp4, CodecFixtureKind,
};
use streamfast::player::create_player;
use streamfast::types::{DynamicRange, PlaybackState};

fn write_temp_mp4(name: &str, bytes: &[u8]) -> PathBuf {
    let mut path = std::env::temp_dir();
    let pid = std::process::id();
    path.push(format!("streamfast_{pid}_{name}.mp4"));
    fs::write(&path, bytes).expect("write temp mp4");
    path
}

#[test]
fn macos_capabilities_probe_reports_apple_codecs() {
    let player = create_player();
    let caps = player.capabilities();
    assert_eq!(caps.backend_name, "macos-avfoundation");
    assert!(caps.h264, "expected H.264 support on macOS: {caps:?}");
    assert!(caps.hevc, "expected HEVC support on macOS: {caps:?}");
    assert!(caps.aac, "expected AAC support on macOS: {caps:?}");
    assert!(
        caps.dolby_digital_ac3,
        "expected AC-3 support on macOS: {caps:?}"
    );
    assert!(
        caps.dolby_digital_plus_eac3,
        "expected E-AC-3 support on macOS: {caps:?}"
    );
    assert!(caps.hdr10, "expected HDR10 capability on macOS: {caps:?}");
    assert!(caps.hlg, "expected HLG capability on macOS: {caps:?}");
    assert!(
        caps.dolby_vision,
        "expected Dolby Vision capability on macOS: {caps:?}"
    );
    assert!(
        caps.dolby_atmos,
        "expected Dolby Atmos capability on macOS: {caps:?}"
    );
    assert!(
        caps.hardware_accelerated,
        "expected hardware acceleration on macOS: {caps:?}"
    );
    assert!(!caps.details.is_empty(), "expected diagnostic lines");
    // Ensure VP9 & AV1 fields are actively probed (bools present in details).
    let joined = caps.details.join("\n");
    assert!(joined.contains("AV1="));
    assert!(joined.contains("VP9="));
}

#[test]
fn macos_playback_frames_seek_pause_stop() {
    let mp4 = generate_playable_h264_mp4(160, 96, 30, 15);
    let path = write_temp_mp4("playable_h264", &mp4);
    let path_str = path.to_str().unwrap();

    let mut player = create_player();
    player.open(path_str).expect("open playable mp4");
    player.play().expect("start playback");

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut saw_playing = false;
    let mut first_frame = None;
    let mut max_pos = 0.0f64;

    while Instant::now() < deadline {
        let st = player.status();
        if let PlaybackState::Error(err) = &st.state {
            panic!("unexpected player error: {err}");
        }
        if st.state == PlaybackState::Playing {
            saw_playing = true;
        }
        if st.position_secs > max_pos {
            max_pos = st.position_secs;
        }
        if first_frame.is_none() {
            if let Some(frame) = player.poll_video_frame() {
                first_frame = Some(frame);
            }
        }
        if saw_playing && first_frame.is_some() && max_pos > 0.05 {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }

    assert!(saw_playing, "player did not enter Playing state within 5s");
    assert!(
        max_pos > 0.0,
        "expected playback position to advance, got {max_pos}"
    );

    let frame = first_frame.expect("expected decoded VideoFrame");
    assert_eq!(frame.width, 160);
    assert_eq!(frame.height, 96);
    assert_eq!(frame.rgba.len(), 160 * 96 * 4);

    // Verify decoded pixels are non-uniform (not a solid blank frame).
    let first_px = &frame.rgba[0..4];
    let has_variation = frame.rgba.chunks_exact(4).any(|px| px != first_px);
    assert!(has_variation, "decoded video frame should have non-uniform pixels");

    // Verify track metadata populated on active status.
    let st_before_seek = player.status();
    assert_eq!(st_before_seek.tracks.width, 160);
    assert_eq!(st_before_seek.tracks.height, 96);
    assert!(st_before_seek.duration_secs >= 1.5);

    // Seek forward and pause.
    player.seek(1.0).expect("seek to 1.0s");
    std::thread::sleep(Duration::from_millis(120));
    let st_after_seek = player.status();
    assert!(
        !matches!(st_after_seek.state, PlaybackState::Error(_)),
        "seek produced error: {:?}",
        st_after_seek.state
    );
    assert!(
        st_after_seek.position_secs >= 0.5,
        "expected position near seek target 1.0s, got {}",
        st_after_seek.position_secs
    );

    player.pause().expect("pause playback");
    let st_paused = player.status();
    assert_eq!(st_paused.state, PlaybackState::Paused);

    player.stop();
    let st_stopped = player.status();
    assert_eq!(st_stopped.state, PlaybackState::Idle);

    let _ = fs::remove_file(&path);
}

#[test]
fn macos_inspect_media_hdr_dv_da_fixtures() {
    let player = create_player();

    let cases = [
        (
            "hdr10",
            CodecFixtureKind::Hdr10,
            Some("hvc1"),
            None,
            1920u32,
            1080u32,
            DynamicRange::Hdr10,
            false,
        ),
        (
            "hlg",
            CodecFixtureKind::Hlg,
            Some("hvc1"),
            None,
            1920,
            1080,
            DynamicRange::Hlg,
            false,
        ),
        (
            "dv",
            CodecFixtureKind::DolbyVision,
            Some("dvh1"),
            None,
            1920,
            1080,
            DynamicRange::DolbyVision,
            false,
        ),
        (
            "dd",
            CodecFixtureKind::DolbyDigital,
            None,
            Some("ac-3"),
            0,
            0,
            DynamicRange::Sdr,
            false,
        ),
        (
            "atmos",
            CodecFixtureKind::DolbyAtmos,
            None,
            Some("ec-3"),
            0,
            0,
            DynamicRange::Sdr,
            true,
        ),
    ];

    for (name, kind, exp_v, exp_a, exp_w, exp_h, exp_dr, exp_atmos) in cases {
        let bytes = generate_codec_probe_mp4(kind);
        let path = write_temp_mp4(name, &bytes);
        let info = player
            .inspect_media(path.to_str().unwrap())
            .unwrap_or_else(|e| panic!("inspect_media({name}) failed: {e}"));
        let _ = fs::remove_file(&path);

        assert_eq!(
            info.video_codec.as_deref(),
            exp_v,
            "video_codec mismatch for {name}: {info:?}"
        );
        assert_eq!(
            info.audio_codec.as_deref(),
            exp_a,
            "audio_codec mismatch for {name}: {info:?}"
        );
        assert_eq!(info.width, exp_w, "width mismatch for {name}");
        assert_eq!(info.height, exp_h, "height mismatch for {name}");
        assert_eq!(
            info.dynamic_range, exp_dr,
            "dynamic_range mismatch for {name}: {info:?}"
        );
        assert_eq!(
            info.dolby_atmos, exp_atmos,
            "dolby_atmos mismatch for {name}: {info:?}"
        );
    }

    assert!(
        player.inspect_media("/nonexistent/streamfast_missing.mp4").is_err(),
        "missing file should fail inspect_media"
    );
}
