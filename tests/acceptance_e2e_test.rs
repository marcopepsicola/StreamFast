use std::time::{Duration, Instant};

use streamfast::aiostreams::AioStreamsClient;
use streamfast::mock_server::MockAioStreamsServer;
use streamfast::player::create_player;
use streamfast::types::{AudioCodec, DynamicRange, PlaybackState, VideoCodec};

#[test]
fn acceptance_e2e_aiostreams_fetch_and_http_inspect() {
    let server = MockAioStreamsServer::start().expect("start mock AIOStreams server");
    let client = AioStreamsClient::new(server.default_config());

    // 1. Fetch profiles (>= 2) and verify decoded avatar ImageRgba payloads.
    let profiles = client.fetch_profiles().expect("fetch profiles");
    assert!(
        profiles.len() >= 2,
        "expected >= 2 profiles, got {}",
        profiles.len()
    );
    for profile in &profiles {
        let avatar = profile
            .avatar_rgba
            .as_ref()
            .expect("decoded profile avatar ImageRgba");
        assert!(avatar.width > 0 && avatar.height > 0);
        assert_eq!(
            avatar.pixels.len(),
            (avatar.width * avatar.height * 4) as usize
        );
    }

    // 2. Fetch manifest, fetch catalog items (>= 1), and decode poster ImageRgba payloads.
    let manifest = client.fetch_manifest().expect("fetch manifest");
    assert!(
        !manifest.catalogs.is_empty(),
        "expected at least 1 catalog in manifest"
    );
    let primary_catalog = &manifest.catalogs[0];
    let items = client
        .fetch_catalog(&primary_catalog.media_type, &primary_catalog.id)
        .expect("fetch catalog items");
    assert!(!items.is_empty(), "expected >= 1 catalog item");

    for item in &items {
        let poster_url = item.poster.as_deref().expect("catalog item poster URL");
        let poster = client
            .fetch_image(poster_url)
            .expect("fetch and decode poster ImageRgba");
        assert!(poster.width > 0 && poster.height > 0);
        assert_eq!(
            poster.pixels.len(),
            (poster.width * poster.height * 4) as usize
        );
    }

    // 3. Fetch streams, verify rich metadata, and resolve HTTP playable & HDR/DV/Atmos URLs.
    let first_item = &items[0];
    let streams = client
        .fetch_streams(&first_item.media_type, &first_item.id)
        .expect("fetch streams");
    assert!(
        streams.len() >= 3,
        "expected rich stream list, got {}",
        streams.len()
    );

    let sdr_stream = streams
        .iter()
        .find(|s| {
            s.resolution.as_deref() == Some("1080p")
                && s.dynamic_range == DynamicRange::Sdr
                && s.video_codec == Some(VideoCodec::H264)
                && s.audio_codec == Some(AudioCodec::Aac)
        })
        .expect("1080p SDR H.264 + AAC stream");
    assert!(sdr_stream.url.starts_with(server.base_url()));
    assert!(sdr_stream.url.ends_with("/media/sample.mp4"));

    let dv_stream = streams
        .iter()
        .find(|s| {
            s.resolution.as_deref() == Some("2160p")
                && s.dynamic_range == DynamicRange::DolbyVision
                && s.dolby_atmos
        })
        .expect("4K Dolby Vision + Atmos stream");
    assert!(dv_stream.url.starts_with(server.base_url()));
    assert!(dv_stream.url.ends_with("/media/dv.mp4"));

    let hdr10_stream = streams
        .iter()
        .find(|s| {
            s.resolution.as_deref() == Some("2160p")
                && s.dynamic_range == DynamicRange::Hdr10
                && s.audio_codec == Some(AudioCodec::Eac3)
        })
        .expect("4K HDR10 + DD+ stream");
    assert!(hdr10_stream.url.starts_with(server.base_url()));
    assert!(hdr10_stream.url.ends_with("/media/hdr10.mp4"));

    let atmos_stream = streams
        .iter()
        .find(|s| s.url.ends_with("/media/atmos.mp4") && s.dolby_atmos)
        .expect("Dolby Atmos HTTP fixture stream");
    assert!(atmos_stream.url.starts_with(server.base_url()));

    // 4. Inspect HDR10, Dolby Vision, and Dolby Atmos fixture URLs directly over HTTP.
    let player = create_player();
    let inspect_cases = [
        ("hdr10", hdr10_stream.url.as_str(), DynamicRange::Hdr10, false),
        ("dv", dv_stream.url.as_str(), DynamicRange::DolbyVision, false),
        ("atmos", atmos_stream.url.as_str(), DynamicRange::Sdr, true),
    ];

    for (label, url, expected_dr, expected_atmos) in inspect_cases {
        let info = player
            .inspect_media(url)
            .unwrap_or_else(|e| panic!("inspect_media({label}: {url}) failed: {e}"));
        assert_eq!(
            info.dynamic_range, expected_dr,
            "dynamic_range mismatch for HTTP {label}: {info:?}"
        );
        assert_eq!(
            info.dolby_atmos, expected_atmos,
            "dolby_atmos mismatch for HTTP {label}: {info:?}"
        );
    }
}

#[test]
fn acceptance_e2e_http_range_playback_and_controls() {
    let server = MockAioStreamsServer::start().expect("start mock AIOStreams server");
    let client = AioStreamsClient::new(server.default_config());

    let manifest = client.fetch_manifest().expect("fetch manifest");
    let primary_catalog = &manifest.catalogs[0];
    let items = client
        .fetch_catalog(&primary_catalog.media_type, &primary_catalog.id)
        .expect("fetch catalog items");
    let streams = client
        .fetch_streams(&items[0].media_type, &items[0].id)
        .expect("fetch streams");
    let sdr_stream = streams
        .iter()
        .find(|s| s.url.ends_with("/media/sample.mp4"))
        .expect("playable /media/sample.mp4 stream");

    // Feed playable HTTP Range URL directly into native MediaPlayer and verify playback + controls.
    let mut player = create_player();
    player
        .open(&sdr_stream.url)
        .expect("open HTTP sample.mp4 in MediaPlayer");
    player.play().expect("start HTTP playback");

    let deadline = Instant::now() + Duration::from_secs(8);
    let mut saw_playing_or_ended = false;
    let mut decoded_frame = None;
    let mut last_state = PlaybackState::Idle;
    while Instant::now() < deadline {
        let status = player.status();
        last_state = status.state.clone();
        if let PlaybackState::Error(err) = &status.state {
            panic!("HTTP playback error: {err}");
        }
        if matches!(status.state, PlaybackState::Playing | PlaybackState::Ended) {
            saw_playing_or_ended = true;
        }
        if decoded_frame.is_none() {
            decoded_frame = player.poll_video_frame();
        }
        if saw_playing_or_ended && decoded_frame.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }

    assert!(
        saw_playing_or_ended,
        "player did not reach Playing or Ended over HTTP within 8s (last_state={last_state:?})"
    );
    let frame = decoded_frame.expect("expected non-empty VideoFrame over HTTP Range streaming");
    assert!(frame.width > 0 && frame.height > 0);
    assert_eq!(frame.rgba.len(), (frame.width * frame.height * 4) as usize);
    assert!(
        frame.rgba.iter().any(|&b| b != 0),
        "expected non-empty pixel data in HTTP VideoFrame"
    );

    player.seek(0.5).expect("seek HTTP playback");
    std::thread::sleep(Duration::from_millis(100));
    let after_seek = player.status();
    assert!(
        !matches!(after_seek.state, PlaybackState::Error(_)),
        "seek produced error: {:?}",
        after_seek.state
    );

    player.pause().expect("pause HTTP playback");
    let after_pause = player.status();
    assert!(
        matches!(after_pause.state, PlaybackState::Paused | PlaybackState::Ended),
        "expected Paused (or Ended if clip finished), got {:?}",
        after_pause.state
    );

    player.stop();
    assert_eq!(player.status().state, PlaybackState::Idle);
}
