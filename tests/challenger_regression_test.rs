use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use streamfast::aiostreams::{parse_stream_metadata, AioStreamsClient};
use streamfast::fixtures::{encode_png_rgba, generate_playable_h264_mp4};
use streamfast::mock_server::MockAioStreamsServer;
use streamfast::player::create_player;
use streamfast::types::{AioConfig, AudioCodec, DynamicRange, PlaybackState};

fn write_temp_file(name: &str, bytes: &[u8]) -> PathBuf {
    let mut path = std::env::temp_dir();
    let pid = std::process::id();
    path.push(format!("streamfast_probe2_{pid}_{name}"));
    fs::write(&path, bytes).expect("write temp file");
    path
}

#[test]
fn probe_streams_non_http_schemes_and_401_500() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().unwrap();
    let h = thread::spawn(move || {
        for _ in 0..3 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut reader = BufReader::new(&stream);
            let mut req_line = String::new();
            let _ = reader.read_line(&mut req_line);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
            }
            let path = req_line.split_whitespace().nth(1).unwrap_or("/");
            let (status, body) = match path {
                "/stremio/u/p/stream/movie/mixed.json" => (
                    "200 OK",
                    r#"{"streams":[
                        {"name":"ok","title":"Movie.1080p","url":"https://example.com/a.mp4"},
                        {"name":"rel","title":"Movie.1080p","url":"/media/b.mp4"},
                        {"name":"empty","url":"   "},
                        {"name":"magnet","url":"magnet:?xt=urn:btih:abc"},
                        {"name":"ftp","url":"ftp://example.com/c.mp4"},
                        {"name":"infohash","infoHash":"1234"}
                    ]}"#,
                ),
                "/stremio/u/p/catalog/movie/401.json" => {
                    ("401 Unauthorized", r#"{"error":"nope"}"#)
                }
                "/stremio/u/p/stream/movie/500.json" => {
                    ("500 Internal Server Error", r#"{"error":"boom"}"#)
                }
                _ => ("404 Not Found", r#"{"error":"404"}"#),
            };
            let hdr = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(hdr.as_bytes());
        }
    });

    let client = AioStreamsClient::new(AioConfig {
        base_url: format!("http://{addr}"),
        uuid: "u".into(),
        password: "p".into(),
        active_profile_id: None,
        default_audio_lang: None,
        default_sub_lang: None,
        auto_play_first_stream: false,
            top10_mode: None,
            top10_catalog_ids: Vec::new(),
            default_volume: None,
            poster_labels_enabled: None,
            prepare_ahead: None,
            tmdb_filters: Default::default(),
            search_source: Default::default(),
            badge_prefs: Default::default(),
            badge_languages: Default::default(),
    });

    let mixed = client.fetch_streams("movie", "mixed").expect("mixed");
    assert_eq!(
        mixed.len(),
        2,
        "expected only 2 valid HTTP(S) streams (skipping empty/magnet/ftp/infoHash), got: {mixed:?}"
    );
    assert_eq!(mixed[0].url, "https://example.com/a.mp4");
    assert_eq!(mixed[1].url, format!("http://{addr}/media/b.mp4"));

    let err_401 = client
        .fetch_catalog("movie", "401")
        .expect_err("401 catalog must return Err");
    assert!(err_401.contains("401"), "expected 401 in error, got: {err_401}");

    let err_500 = client
        .fetch_streams("movie", "500")
        .expect_err("500 streams must return Err");
    assert!(err_500.contains("500"), "expected 500 in error, got: {err_500}");

    h.join().expect("mock listener thread joined cleanly");
}

#[test]
fn probe_player_corrupt_local_file_and_http_404_and_http_playable() {
    let mut player = create_player();

    // 1. Corrupt local file (PNG masquerading as .mp4)
    let bad_png = encode_png_rgba(8, 8, &[255u8; 8 * 8 * 4]);
    let bad_path = write_temp_file("corrupt.mp4", &bad_png);
    let _ = player.open(bad_path.to_str().unwrap());
    let _ = player.play();
    let start = Instant::now();
    let mut last_st = player.status();
    while start.elapsed() < Duration::from_secs(5) {
        last_st = player.status();
        if matches!(last_st.state, PlaybackState::Error(_)) {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    player.stop();
    let _ = fs::remove_file(&bad_path);
    assert!(
        matches!(last_st.state, PlaybackState::Error(_)),
        "expected corrupt local .mp4 to reach PlaybackState::Error(_), got: {last_st:?}"
    );

    // 2. HTTP 404 URL
    let server = MockAioStreamsServer::start().expect("mock");
    let missing_url = format!("{}/media/nonexistent.mp4", server.base_url());
    assert!(
        player.inspect_media(&missing_url).is_err(),
        "expected inspect_media on HTTP 404 to return Err"
    );
    let _ = player.open(&missing_url);
    let _ = player.play();
    let start = Instant::now();
    let mut st_404 = player.status();
    while start.elapsed() < Duration::from_secs(5) {
        st_404 = player.status();
        if matches!(st_404.state, PlaybackState::Error(_)) {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    player.stop();
    assert!(
        matches!(st_404.state, PlaybackState::Error(_)),
        "expected HTTP 404 open+play to reach PlaybackState::Error(_), got: {st_404:?}"
    );

    // 3. HTTP valid URL (/media/sample.mp4)
    let ok_url = format!("{}/media/sample.mp4", server.base_url());
    let track_info = player
        .inspect_media(&ok_url)
        .expect("inspect_media on valid HTTP /media/sample.mp4");
    assert_eq!(track_info.width, 160);
    assert_eq!(track_info.height, 96);

    player.open(&ok_url).expect("open http ok");
    player.play().expect("play http ok");
    let start = Instant::now();
    let mut st_ok = player.status();
    let mut saw_playing_or_ended = false;
    let mut decoded_frame = None;
    while start.elapsed() < Duration::from_secs(5) {
        st_ok = player.status();
        if let PlaybackState::Error(err) = &st_ok.state {
            panic!("unexpected error playing valid HTTP sample.mp4: {err}");
        }
        if matches!(st_ok.state, PlaybackState::Playing | PlaybackState::Ended) {
            saw_playing_or_ended = true;
        }
        if decoded_frame.is_none() {
            decoded_frame = player.poll_video_frame();
        }
        if saw_playing_or_ended && decoded_frame.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    player.stop();

    assert!(
        saw_playing_or_ended,
        "expected HTTP /media/sample.mp4 to reach Playing or Ended, got: {st_ok:?}"
    );
    let frame = decoded_frame.expect("expected decoded VideoFrame from HTTP /media/sample.mp4");
    assert_eq!(frame.width, 160);
    assert_eq!(frame.height, 96);
    assert_eq!(frame.rgba.len(), 160 * 96 * 4);
}

#[test]
fn probe_player_seek_nan_and_inf() {
    let mp4 = generate_playable_h264_mp4(160, 96, 30, 15);
    let path = write_temp_file("seek_nan.mp4", &mp4);
    let mut player = create_player();
    player.open(path.to_str().unwrap()).expect("open");
    player.play().expect("play");
    thread::sleep(Duration::from_millis(450));

    let t0 = Instant::now();
    let r_nan = player.seek(f64::NAN);
    let r_inf = player.seek(f64::INFINITY);
    let r_ninf = player.seek(f64::NEG_INFINITY);
    let elapsed = t0.elapsed();

    let st = player.status();
    player.stop();
    let _ = fs::remove_file(&path);

    assert!(r_nan.is_err(), "seek(NAN) must return Err, got: {r_nan:?}");
    assert!(
        r_inf.is_err(),
        "seek(INFINITY) must return Err, got: {r_inf:?}"
    );
    assert!(
        r_ninf.is_err(),
        "seek(NEG_INFINITY) must return Err, got: {r_ninf:?}"
    );
    assert!(
        elapsed < Duration::from_secs(1),
        "non-finite seek took too long: {elapsed:?}"
    );
    assert!(
        !matches!(st.state, PlaybackState::Error(_)),
        "rejected non-finite seek should not corrupt player state: {st:?}"
    );
}

#[test]
fn probe_parse_stream_metadata_more() {
    let s = parse_stream_metadata(
        "EAC3 JOC",
        "Film.2025.2160p.DV.P5.EAC3.JOC",
        "http://x/1.mp4",
    );
    assert_eq!(s.resolution.as_deref(), Some("2160p"));
    assert_eq!(s.dynamic_range, DynamicRange::DolbyVision);
    assert_eq!(s.audio_codec, Some(AudioCodec::Eac3));
    assert!(
        s.dolby_atmos,
        "EAC3 JOC should set dolby_atmos == true, got: {s:?}"
    );
}

#[test]
fn probe_mock_server_invalid_http_ranges() {
    let server = MockAioStreamsServer::start().expect("mock");
    let media_url = format!("{}/media/sample.mp4", server.base_url());
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .new_agent();

    for range_hdr in ["bytes=999999-", "bytes=50-10", "bytes=-0"] {
        let resp = agent
            .get(&media_url)
            .header("Range", range_hdr)
            .call()
            .unwrap_or_else(|e| panic!("request with Range '{range_hdr}' failed: {e}"));
        assert_eq!(
            resp.status(),
            416,
            "expected HTTP 416 Range Not Satisfiable for '{range_hdr}', got {}",
            resp.status()
        );
    }
}
