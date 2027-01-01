use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Instant;

use streamfast::aiostreams::{parse_stream_metadata, AioStreamsClient};
use streamfast::fixtures::encode_png_rgba;
use streamfast::mock_server::{
    MockAioStreamsServer, FAILING_CATALOG_ID, SLOW_CATALOG_DELAY, SLOW_CATALOG_ID,
};
use streamfast::types::{AioConfig, AudioCodec, CatalogRef, DynamicRange, VideoCodec};

#[test]
fn fetches_profiles_with_decoded_avatars_and_normalizes_base_url() {
    let server = MockAioStreamsServer::start().expect("start mock server");
    let mut cfg = server.default_config();
    cfg.base_url = format!("  {}/  ", server.base_url());

    let client = AioStreamsClient::new(cfg);
    assert_eq!(client.config.base_url, server.base_url());

    let profiles = client.fetch_profiles().expect("fetch profiles");
    assert!(profiles.len() >= 2, "expected at least 2 profiles");
    assert_ne!(profiles[0].name, profiles[1].name);

    for p in &profiles {
        let avatar = p.avatar_rgba.as_ref().expect("decoded avatar RGBA");
        assert!(avatar.width > 0 && avatar.height > 0);
        assert_eq!(avatar.pixels.len(), (avatar.width * avatar.height * 4) as usize);
    }
}

#[test]
fn fetches_manifest_catalogs_and_poster_images() {
    let server = MockAioStreamsServer::start().expect("start mock server");
    let client = AioStreamsClient::new(server.default_config());

    let manifest = client.fetch_manifest().expect("fetch manifest");
    assert!(manifest.types.iter().any(|t| t == "movie"));
    assert!(manifest.types.iter().any(|t| t == "series"));
    assert!(manifest.catalogs.len() >= 2);

    let first_cat = &manifest.catalogs[0];
    let items = client
        .fetch_catalog(&first_cat.media_type, &first_cat.id)
        .expect("fetch catalog");
    assert!(!items.is_empty());

    for item in &items {
        assert!(item.poster_rgba.is_none(), "catalog fetch leaves poster_rgba None");
        let poster_url = item.poster.as_deref().expect("poster url");
        let img = client.fetch_image(poster_url).expect("fetch poster image");
        assert!(img.width > 0 && img.height > 0);
        assert_eq!(img.pixels.len(), (img.width * img.height * 4) as usize);
    }
}

#[test]
fn fetches_and_parses_streams_while_skipping_non_http_entries() {
    let server = MockAioStreamsServer::start().expect("start mock server");
    let client = AioStreamsClient::new(server.default_config());

    let streams = client
        .fetch_streams("movie", "tt1254207")
        .expect("fetch streams");
    // Mock server serves 6 HTTP streams + 1 infoHash-only stream that must be skipped.
    assert_eq!(streams.len(), 6);

    let sdr = &streams[0];
    assert_eq!(sdr.resolution.as_deref(), Some("1080p"));
    assert_eq!(sdr.video_codec, Some(VideoCodec::H264));
    assert_eq!(sdr.audio_codec, Some(AudioCodec::Aac));
    assert_eq!(sdr.dynamic_range, DynamicRange::Sdr);
    assert!(sdr.is_cached);
    assert!(sdr.url.ends_with("/media/sample.mp4"));

    let dv = streams
        .iter()
        .find(|s| s.dynamic_range == DynamicRange::DolbyVision)
        .expect("Dolby Vision stream");
    assert_eq!(dv.resolution.as_deref(), Some("2160p"));
    assert_eq!(dv.video_codec, Some(VideoCodec::Hevc));
    assert!(dv.dolby_atmos);
    assert_eq!(dv.size_label.as_deref(), Some("18.4 GB"));

    let hdr10 = streams
        .iter()
        .find(|s| s.dynamic_range == DynamicRange::Hdr10)
        .expect("HDR10 stream");
    assert_eq!(hdr10.resolution.as_deref(), Some("2160p"));
    assert_eq!(hdr10.video_codec, Some(VideoCodec::Hevc));
    assert_eq!(hdr10.audio_codec, Some(AudioCodec::Eac3));
    assert_eq!(hdr10.size_label.as_deref(), Some("12.1 GB"));

    let hlg = streams
        .iter()
        .find(|s| s.dynamic_range == DynamicRange::Hlg)
        .expect("HLG stream");
    assert_eq!(hlg.audio_codec, Some(AudioCodec::Ac3));
}

#[test]
fn returns_401_on_invalid_credentials() {
    let server = MockAioStreamsServer::start().expect("start mock server");
    let bad_cfg = AioConfig {
        base_url: server.base_url().to_string(),
        uuid: "wrong-uuid".to_string(),
        password: "wrong-password".to_string(),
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
    };
    let client = AioStreamsClient::new(bad_cfg);

    let prof_err = client.fetch_profiles().unwrap_err();
    assert!(prof_err.contains("401"), "expected 401 error, got: {prof_err}");

    let man_err = client.fetch_manifest().unwrap_err();
    assert!(man_err.contains("401"), "expected 401 error, got: {man_err}");
}

#[test]
fn media_endpoint_supports_http_range_and_head() {
    let server = MockAioStreamsServer::start().expect("start mock server");
    let media_url = format!("{}/media/sample.mp4", server.base_url());
    let agent = ureq::Agent::new_with_defaults();

    // Full download
    let full = agent
        .get(&media_url)
        .call()
        .expect("GET full mp4")
        .into_body()
        .read_to_vec()
        .expect("read full mp4");
    assert!(full.len() > 64);
    assert_eq!(&full[4..8], b"ftyp");

    // HEAD request
    let head_resp = agent.head(&media_url).call().expect("HEAD mp4");
    assert_eq!(head_resp.status(), 200);
    assert_eq!(
        head_resp.headers().get("Accept-Ranges").and_then(|v| v.to_str().ok()),
        Some("bytes")
    );
    assert_eq!(
        head_resp.headers().get("Content-Length").and_then(|v| v.to_str().ok()),
        Some(full.len().to_string().as_str())
    );
    let head_body = head_resp.into_body().read_to_vec().unwrap_or_default();
    assert!(head_body.is_empty());

    // Range: bytes=0-1
    let r1 = agent
        .get(&media_url)
        .header("Range", "bytes=0-1")
        .call()
        .expect("GET bytes=0-1");
    assert_eq!(r1.status(), 206);
    assert_eq!(
        r1.headers().get("Content-Range").and_then(|v| v.to_str().ok()),
        Some(format!("bytes 0-1/{}", full.len()).as_str())
    );
    let r1_bytes = r1.into_body().read_to_vec().expect("read range 0-1");
    assert_eq!(r1_bytes, &full[0..=1]);

    // Range: bytes=10-
    let r2 = agent
        .get(&media_url)
        .header("Range", "bytes=10-")
        .call()
        .expect("GET bytes=10-");
    assert_eq!(r2.status(), 206);
    let r2_bytes = r2.into_body().read_to_vec().expect("read range 10-");
    assert_eq!(r2_bytes, &full[10..]);

    // Range: bytes=-16
    let r3 = agent
        .get(&media_url)
        .header("Range", "bytes=-16")
        .call()
        .expect("GET bytes=-16");
    assert_eq!(r3.status(), 206);
    let r3_bytes = r3.into_body().read_to_vec().expect("read range -16");
    assert_eq!(r3_bytes, &full[full.len() - 16..]);

    // Codec probe endpoints
    for name in ["hdr10.mp4", "hlg.mp4", "dv.mp4", "dd.mp4", "atmos.mp4"] {
        let probe_url = format!("{}/media/{name}", server.base_url());
        let resp = agent.get(&probe_url).call().expect("GET codec probe mp4");
        assert_eq!(resp.status(), 200);
        let bytes = resp.into_body().read_to_vec().expect("read probe mp4");
        assert_eq!(&bytes[4..8], b"ftyp");
    }
}

#[test]
fn profiles_404_falls_back_to_user_and_manifest() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind temp server");
    let addr = listener.local_addr().unwrap();
    let logo_png = encode_png_rgba(4, 4, &[255u8; 4 * 4 * 4]);

    let handle = thread::spawn(move || {
        for _ in 0..4 {
            let Ok((mut stream, _)) = listener.accept() else { break };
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
            let (status, ctype, body): (&str, &str, Vec<u8>) = if path == "/api/v1/profiles" {
                ("404 Not Found", "application/json", b"{}".to_vec())
            } else if path == "/api/v1/user" {
                (
                    "200 OK",
                    "application/json",
                    br#"{"success":true,"data":{"uuid":"u1","name":"Solo User"}}"#.to_vec(),
                )
            } else if path.ends_with("/manifest.json") {
                (
                    "200 OK",
                    "application/json",
                    br#"{"id":"m","name":"Solo","version":"1","logo":"/logo.png"}"#.to_vec(),
                )
            } else {
                ("200 OK", "image/png", logo_png.clone())
            };
            let hdr = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(hdr.as_bytes());
            let _ = stream.write_all(&body);
        }
    });

    let client = AioStreamsClient::new(AioConfig {
        base_url: format!("http://{addr}"),
        uuid: "u1".to_string(),
        password: "p1".to_string(),
        active_profile_id: None,
        default_audio_lang: None,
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
            default_sub_lang: None,
    });
    let profiles = client.fetch_profiles().expect("fallback profile");
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].name, "Solo User");
    assert_eq!(profiles[0].avatar_rgba.as_ref().map(|i| (i.width, i.height)), Some((4, 4)));

    let _ = handle.join();
}

fn serve_manifest_once(body: &'static str) -> (AioStreamsClient, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind manifest server");
    let addr = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        {
            let mut reader = BufReader::new(&stream);
            let mut req_line = String::new();
            let _ = reader.read_line(&mut req_line);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
            }
        }
        let hdr = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(hdr.as_bytes());
        let _ = stream.write_all(body.as_bytes());
    });
    let client = AioStreamsClient::new(AioConfig {
        base_url: format!("http://{addr}"),
        uuid: "u1".to_string(),
        password: "p1".to_string(),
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
    (client, handle)
}

#[test]
fn manifest_excludes_tv_and_channel_types_even_with_search_extra() {
    let (client, handle) = serve_manifest_once(
        r#"{"id":"m","name":"M","version":"1","catalogs":[
            {"type":"tv","id":"tv_cat","name":"TV Roma","extra":[{"name":"search"}]},
            {"type":"channel","id":"ch_cat","name":"Canale","extraSupported":["search"]},
            {"type":"TV","id":"tv_upper","name":"TV Maiuscolo","extra":[{"name":"search","isRequired":false}]},
            {"type":"Channel","id":"ch_mixed","name":"Canale Maiuscolo"},
            {"type":"movie","id":"keep","name":"Film"}
        ]}"#,
    );
    let manifest = client.fetch_manifest().expect("fetch manifest");
    let catalog_ids: Vec<&str> = manifest.catalogs.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(catalog_ids, vec!["keep"]);
    assert!(manifest.search_catalogs.is_empty());
    handle.join().expect("join manifest server");
}

#[test]
fn manifest_excludes_catalog_with_required_genre_even_when_search_is_accepted() {
    let (client, handle) = serve_manifest_once(
        r#"{"id":"m","name":"M","version":"1","catalogs":[
            {"type":"movie","id":"genre_req","name":"Per genere","extra":[
                {"name":"genre","isRequired":true},{"name":"search"}
            ]},
            {"type":"movie","id":"genre_req_legacy","name":"Legacy","extra":[
                {"name":"search"}
            ],"extraRequired":["genre"]},
            {"type":"movie","id":"keep","name":"Film"}
        ]}"#,
    );
    let manifest = client.fetch_manifest().expect("fetch manifest");
    let catalog_ids: Vec<&str> = manifest.catalogs.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(catalog_ids, vec!["keep"]);
    assert!(manifest.search_catalogs.is_empty());
    handle.join().expect("join manifest server");
}

#[test]
fn manifest_keeps_catalog_with_optional_genre_in_catalogs_only() {
    let (client, handle) = serve_manifest_once(
        r#"{"id":"m","name":"M","version":"1","catalogs":[
            {"type":"movie","id":"opt","name":"Genere opzionale","extra":[
                {"name":"genre","isRequired":false}
            ]},
            {"type":"movie","id":"genre_absent_req","name":"Genere senza flag","extra":[{"name":"genre"}]}
        ]}"#,
    );
    let manifest = client.fetch_manifest().expect("fetch manifest");
    let catalog_ids: Vec<&str> = manifest.catalogs.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(catalog_ids, vec!["opt", "genre_absent_req"]);
    assert!(manifest.search_catalogs.is_empty());
    handle.join().expect("join manifest server");
}

#[test]
fn manifest_puts_required_search_catalog_only_in_search_catalogs() {
    let (client, handle) = serve_manifest_once(
        r#"{"id":"m","name":"M","version":"1","catalogs":[
            {"type":"movie","id":"search_req","name":"Solo ricerca","extra":[
                {"name":"search","isRequired":true}
            ]}
        ]}"#,
    );
    let manifest = client.fetch_manifest().expect("fetch manifest");
    assert!(manifest.catalogs.is_empty());
    let search_ids: Vec<&str> = manifest.search_catalogs.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(search_ids, vec!["search_req"]);
    handle.join().expect("join manifest server");
}

#[test]
fn manifest_puts_optional_search_catalog_in_both_lists() {
    let (client, handle) = serve_manifest_once(
        r#"{"id":"m","name":"M","version":"1","catalogs":[
            {"type":"series","id":"search_opt","name":"Ricerca opzionale","extra":[
                {"name":"search","isRequired":false}
            ]},
            {"type":"movie","id":"search_plain","name":"Ricerca senza flag","extra":[{"name":"search","isRequired":null}]}
        ]}"#,
    );
    let manifest = client.fetch_manifest().expect("fetch manifest");
    let catalog_ids: Vec<&str> = manifest.catalogs.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(catalog_ids, vec!["search_opt", "search_plain"]);
    let search_ids: Vec<&str> = manifest.search_catalogs.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(search_ids, vec!["search_opt", "search_plain"]);
    handle.join().expect("join manifest server");
}

#[test]
fn manifest_older_notation_follows_the_same_search_and_required_rules() {
    let (client, handle) = serve_manifest_once(
        r#"{"id":"m","name":"M","version":"1","catalogs":[
            {"type":"movie","id":"legacy_req","name":"Legacy richiesta","extraRequired":["search"]},
            {"type":"movie","id":"legacy_opt","name":"Legacy opzionale","extraSupported":["genre","search"]},
            {"type":"movie","id":"legacy_genre","name":"Legacy genere","extraSupported":["genre"],"extraRequired":["genre"]},
            {"type":"movie","id":"legacy_supported_only","name":"Legacy base","extraSupported":["genre"]}
        ]}"#,
    );
    let manifest = client.fetch_manifest().expect("fetch manifest");
    let catalog_ids: Vec<&str> = manifest.catalogs.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(catalog_ids, vec!["legacy_opt", "legacy_supported_only"]);
    let search_ids: Vec<&str> = manifest.search_catalogs.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(search_ids, vec!["legacy_req", "legacy_opt"]);
    handle.join().expect("join manifest server");
}

#[test]
fn manifest_keeps_server_order_in_both_search_and_catalogs() {
    let (client, handle) = serve_manifest_once(
        r#"{"id":"m","name":"M","version":"1","catalogs":[
            {"type":"movie","id":"z_catalog","name":"Zeta"},
            {"type":"tv","id":"a_skipped","name":"Alpha"},
            {"type":"series","id":"m_search_only","name":"Mike","extra":[{"name":"search","isRequired":true}]},
            {"type":"movie","id":"b_both","name":"Bravo","extra":[{"name":"search","isRequired":false}]},
            {"type":"movie","id":"y_catalog","name":"Yankee","extra":null,"extraSupported":null,"extraRequired":null}
        ]}"#,
    );
    let manifest = client.fetch_manifest().expect("fetch manifest");
    let catalog_ids: Vec<&str> = manifest.catalogs.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(catalog_ids, vec!["z_catalog", "b_both", "y_catalog"]);
    let search_ids: Vec<&str> = manifest.search_catalogs.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(search_ids, vec!["m_search_only", "b_both"]);
    handle.join().expect("join manifest server");
}

#[test]
fn catalog_meta_reads_logo_background_and_landscape_poster_tolerating_bad_shapes() {
    let (client, handle) = serve_manifest_once(
        r#"{"metas":[
            {"id":"tt1","type":"movie","name":"Con immagini","poster":"/p1.jpg",
             "logo":"/l1.png","background":"/b1.jpg","landscapePoster":"/ls1.jpg"},
            {"id":"tt2","type":"movie","name":"Solo poster","poster":"/p2.jpg"},
            {"id":"tt3","type":"movie","name":"Vuoti","poster":"/p3.jpg",
             "logo":"","background":"","landscapePoster":""},
            {"id":"tt4","type":"movie","name":"Sbagliati","poster":"/p4.jpg",
             "logo":5,"background":[],"landscapePoster":false}
        ]}"#,
    );
    let items = client
        .fetch_catalog("movie", "top")
        .expect("fetch catalog");
    handle.join().expect("join catalog server");

    assert_eq!(items.len(), 4);
    let all = &items[0];
    assert_eq!(all.id, "tt1");
    assert_eq!(all.poster.as_deref(), Some("/p1.jpg"));
    assert_eq!(all.logo.as_deref(), Some("/l1.png"));
    assert_eq!(all.backdrop.as_deref(), Some("/b1.jpg"));
    assert_eq!(all.landscape, vec!["/ls1.jpg", "/b1.jpg"]);
    assert_eq!(all.imdb_id, None);
    assert_eq!(all.tmdb_id, None);

    let only_poster = &items[1];
    assert_eq!(only_poster.logo, None);
    assert_eq!(only_poster.backdrop, None);
    assert!(only_poster.landscape.is_empty());

    let empty = &items[2];
    assert_eq!(empty.logo, None);
    assert_eq!(empty.backdrop, None);
    assert!(empty.landscape.is_empty());

    let wrong = &items[3];
    assert_eq!(wrong.id, "tt4");
    assert_eq!(wrong.poster.as_deref(), Some("/p4.jpg"));
    assert_eq!(wrong.logo, None);
    assert_eq!(wrong.backdrop, None);
    assert!(wrong.landscape.is_empty());
}

#[test]
fn mock_client_keeps_36_catalogs_and_hides_tv_genre_and_search_only() {
    let server = MockAioStreamsServer::start().expect("start mock server");
    let client = AioStreamsClient::new(server.default_config());
    let manifest = client.fetch_manifest().expect("fetch manifest");

    assert_eq!(manifest.catalogs.len(), 36);
    assert_eq!(manifest.catalogs[0].id, "popular_movies");
    assert_eq!(manifest.catalogs[1].id, "top_series");
    assert!(manifest.catalogs.iter().any(|c| c.media_type == "movie"));
    assert!(manifest.catalogs.iter().any(|c| c.media_type == "series"));

    for hidden in ["mock_tv", "mock_genre_required", "mock_search_only"] {
        assert!(
            manifest.catalogs.iter().all(|c| c.id != hidden),
            "{hidden} must not be in manifest.catalogs"
        );
    }
    assert!(manifest
        .search_catalogs
        .iter()
        .any(|c| c.id == "mock_search_only"));
    assert!(manifest.catalogs.iter().all(|c| c.id != FAILING_CATALOG_ID));
    assert!(manifest
        .search_catalogs
        .iter()
        .all(|c| c.id != FAILING_CATALOG_ID));
}

fn raw_get(base_url: &str, path: &str) -> (String, String) {
    let addr = base_url.strip_prefix("http://").expect("http base url");
    let mut stream = TcpStream::connect(addr).expect("connect mock server");
    let request = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .expect("write raw request");
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line).expect("read status line");
    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).expect("read header line");
        if line.trim_end_matches(['\r', '\n']).is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse().expect("content length");
            }
        }
    }
    let mut body = vec![0u8; content_length];
    reader.read_exact(&mut body).expect("read body");
    (
        status_line.trim().to_string(),
        String::from_utf8(body).expect("utf8 body"),
    )
}

#[test]
fn mock_raw_manifest_lists_hidden_catalogs_in_the_middle() {
    let server = MockAioStreamsServer::start().expect("start mock server");
    let cfg = server.default_config();
    let path = format!("/stremio/{}/{}/manifest.json", cfg.uuid, cfg.password);
    let (status, body) = raw_get(server.base_url(), &path);
    assert!(status.contains("200"), "unexpected status {status}");

    let value: serde_json::Value = serde_json::from_str(&body).expect("parse raw manifest");
    let types = value["types"].as_array().expect("types array");
    assert!(types.iter().any(|t| t == "tv"));

    let catalogs = value["catalogs"].as_array().expect("catalogs array");
    assert_eq!(catalogs.len(), 39);
    let ids: Vec<&str> = catalogs
        .iter()
        .map(|c| c["id"].as_str().expect("catalog id"))
        .collect();
    for hidden in ["mock_tv", "mock_genre_required", "mock_search_only"] {
        let pos = ids
            .iter()
            .position(|id| *id == hidden)
            .unwrap_or_else(|| panic!("missing raw catalog {hidden}"));
        assert!(pos >= 6, "{hidden} is too early at {pos}");
        assert!(pos < ids.len() / 2, "{hidden} is not in the middle at {pos}");
    }

    let tv = catalogs
        .iter()
        .find(|c| c["id"] == "mock_tv")
        .expect("mock_tv entry");
    assert_eq!(tv["type"], "tv");
    for id in ["popular_movies", "top_series"] {
        let entry = catalogs
            .iter()
            .find(|c| c["id"] == id)
            .expect("seeded entry");
        assert_eq!(entry["extra"][0]["name"], "search");
        assert_eq!(entry["extra"][0]["isRequired"], false);
    }
    let genre_required = catalogs
        .iter()
        .find(|c| c["id"] == "mock_genre_required")
        .expect("mock_genre_required entry");
    assert_eq!(genre_required["extra"][0]["name"], "genre");
    assert_eq!(genre_required["extra"][0]["isRequired"], true);
    let search_only = catalogs
        .iter()
        .find(|c| c["id"] == "mock_search_only")
        .expect("mock_search_only entry");
    assert_eq!(search_only["extra"][0]["name"], "search");
    assert_eq!(search_only["extra"][0]["isRequired"], true);
}

#[test]
fn mock_all_36_catalogs_return_unique_titles_of_their_own_type() {
    let server = MockAioStreamsServer::start().expect("start mock server");
    let client = AioStreamsClient::new(server.default_config());
    let manifest = client.fetch_manifest().expect("fetch manifest");
    assert_eq!(manifest.catalogs.len(), 36);

    let catalogs = manifest.catalogs;
    let barrier = Arc::new(Barrier::new(6));
    let mut handles = Vec::new();
    for worker_idx in 0..6 {
        let chunk: Vec<_> = catalogs
            .iter()
            .skip(worker_idx)
            .step_by(6)
            .cloned()
            .collect();
        let worker = client.clone();
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            let mut out = Vec::new();
            for cat in chunk {
                let items = worker
                    .fetch_catalog(&cat.media_type, &cat.id)
                    .unwrap_or_else(|e| panic!("catalog {} failed: {e}", cat.id));
                assert!(
                    items.len() >= 20,
                    "catalog {} returned {} items",
                    cat.id,
                    items.len()
                );
                for item in items {
                    assert_eq!(
                        item.media_type, cat.media_type,
                        "item {} in {}",
                        item.id, cat.id
                    );
                    out.push((item.id, item.name));
                }
            }
            out
        }));
    }

    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for handle in handles {
        let pairs = handle.join().expect("join catalog worker");
        for (id, name) in pairs {
            assert!(ids.insert(id.clone()), "duplicate id {id}");
            assert!(names.insert(name.clone()), "duplicate name {name}");
        }
    }
    assert!(ids.len() >= 36 * 20);
}

#[test]
fn mock_slow_catalog_takes_its_delay_while_another_catalog_arrives_first() {
    let server = MockAioStreamsServer::start().expect("start mock server");
    let client = AioStreamsClient::new(server.default_config());
    let slow_client = client.clone();
    let barrier = Arc::new(Barrier::new(2));
    let slow_barrier = Arc::clone(&barrier);
    let slow_handle = thread::spawn(move || {
        slow_barrier.wait();
        let started = Instant::now();
        let res = slow_client.fetch_catalog("movie", SLOW_CATALOG_ID);
        (started.elapsed(), res)
    });

    barrier.wait();
    let fast_started = Instant::now();
    let fast = client
        .fetch_catalog("movie", "popular_movies")
        .expect("fetch fast catalog");
    let fast_elapsed = fast_started.elapsed();
    let (slow_elapsed, slow_res) = slow_handle.join().expect("join slow fetch");
    let slow = slow_res.expect("fetch slow catalog");

    assert!(
        slow_elapsed >= SLOW_CATALOG_DELAY,
        "slow catalog took {slow_elapsed:?}"
    );
    assert!(
        fast_elapsed < slow_elapsed,
        "fast {fast_elapsed:?} slow {slow_elapsed:?}"
    );
    assert!(!fast.is_empty());
    assert!(!slow.is_empty());
}

#[test]
fn mock_failing_catalog_is_listed_and_fails_only_when_enabled() {
    let server = MockAioStreamsServer::start().expect("start mock server");
    let client = AioStreamsClient::new(server.default_config());

    server.set_failing_catalog(true);
    let manifest = client.fetch_manifest().expect("fetch manifest on");
    let pos = manifest
        .catalogs
        .iter()
        .position(|c| c.id == FAILING_CATALOG_ID)
        .expect("failing catalog listed while on");
    assert_eq!(pos, 5);
    assert_eq!(manifest.catalogs.len(), 37);
    assert!(client
        .fetch_catalog("movie", FAILING_CATALOG_ID)
        .is_err());
    let other = client
        .fetch_catalog("movie", "popular_movies")
        .expect("other catalog answers while failing is on");
    assert!(!other.is_empty());

    server.set_failing_catalog(false);
    let manifest = client.fetch_manifest().expect("fetch manifest off");
    assert_eq!(manifest.catalogs.len(), 36);
    assert!(manifest
        .catalogs
        .iter()
        .all(|c| c.id != FAILING_CATALOG_ID));
    assert!(client
        .fetch_catalog("movie", FAILING_CATALOG_ID)
        .is_err());
}

#[test]
fn mock_peak_open_catalog_requests_is_zero_then_one_for_sequential_fetches() {
    let server = MockAioStreamsServer::start().expect("start mock server");
    assert_eq!(server.max_open_catalog_requests(), 0);

    let client = AioStreamsClient::new(server.default_config());
    let manifest = client.fetch_manifest().expect("fetch manifest");
    let selected: Vec<_> = manifest
        .catalogs
        .iter()
        .filter(|c| c.id != SLOW_CATALOG_ID)
        .take(5)
        .collect();
    assert_eq!(selected.len(), 5);
    for cat in selected {
        let items = client
            .fetch_catalog(&cat.media_type, &cat.id)
            .expect("fetch catalog");
        assert!(!items.is_empty());
    }
    assert_eq!(server.max_open_catalog_requests(), 1);
}

#[test]
fn mock_peak_open_catalog_requests_is_four_for_concurrent_slow_catalog() {
    let server = MockAioStreamsServer::start().expect("start mock server");
    let client = AioStreamsClient::new(server.default_config());
    let barrier = Arc::new(Barrier::new(4));
    let mut handles = Vec::new();
    for _ in 0..4 {
        let worker = client.clone();
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            worker.fetch_catalog("movie", SLOW_CATALOG_ID)
        }));
    }
    for handle in handles {
        let items = handle
            .join()
            .expect("join slow worker")
            .expect("fetch slow catalog");
        assert!(!items.is_empty());
    }
    assert_eq!(server.max_open_catalog_requests(), 4);
}

#[test]
fn mock_unknown_catalog_id_returns_error() {
    let server = MockAioStreamsServer::start().expect("start mock server");
    let client = AioStreamsClient::new(server.default_config());
    assert!(client
        .fetch_catalog("movie", "no_such_catalog")
        .is_err());
    assert!(client.fetch_catalog("series", "popular_movies").is_err());
}

#[test]
fn mock_search_route_answers_with_that_catalog_titles_for_any_query() {
    let server = MockAioStreamsServer::start().expect("start mock server");
    let client = AioStreamsClient::new(server.default_config());
    let manifest = client.fetch_manifest().expect("fetch manifest");
    let search_catalog = manifest
        .search_catalogs
        .iter()
        .find(|c| c.id == "mock_search_only")
        .cloned()
        .expect("mock_search_only in search_catalogs");
    let direct = client
        .fetch_catalog(&search_catalog.media_type, &search_catalog.id)
        .expect("fetch catalog directly");
    let searched = client
        .search("qualunque cosa", &[search_catalog])
        .expect("search catalog");
    let direct_ids: Vec<_> = direct.iter().map(|item| item.id.clone()).collect();
    let searched_ids: Vec<_> = searched.iter().map(|item| item.id.clone()).collect();
    assert_eq!(searched_ids, direct_ids);
}

fn expected_search_ids(client: &AioStreamsClient, catalogs: &[CatalogRef]) -> Vec<String> {
    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    for cat in catalogs {
        let items = client
            .fetch_catalog(&cat.media_type, &cat.id)
            .expect("fetch catalog");
        for item in items {
            if seen.insert(item.id.clone()) {
                ids.push(item.id);
            }
        }
    }
    ids
}

#[test]
fn mock_search_asks_every_catalog_four_at_a_time_and_joins_in_order() {
    let search_server = MockAioStreamsServer::start().expect("start search mock server");
    let fetch_server = MockAioStreamsServer::start().expect("start fetch mock server");
    let search_client = AioStreamsClient::new(search_server.default_config());
    let fetch_client = AioStreamsClient::new(fetch_server.default_config());
    let manifest = search_client.fetch_manifest().expect("fetch manifest");
    assert_eq!(manifest.catalogs.len(), 36);
    assert_eq!(
        manifest
            .catalogs
            .iter()
            .position(|c| c.id == SLOW_CATALOG_ID),
        Some(3)
    );
    let found = search_client
        .search("qualunque cosa", &manifest.catalogs)
        .expect("search all catalogs");
    let found_ids: Vec<String> = found.into_iter().map(|item| item.id).collect();
    let expected_ids = expected_search_ids(&fetch_client, &manifest.catalogs);
    assert_eq!(found_ids, expected_ids);
    let peak = search_server.max_open_catalog_requests();
    assert!(peak <= 4, "peak open catalog requests was {peak}");
    assert!(peak > 1, "peak open catalog requests was {peak}");
}

#[test]
fn mock_search_repeated_catalog_keeps_titles_once() {
    let server = MockAioStreamsServer::start().expect("start mock server");
    let client = AioStreamsClient::new(server.default_config());
    let manifest = client.fetch_manifest().expect("fetch manifest");
    let once = client
        .search("qualunque cosa", &manifest.catalogs)
        .expect("search once");
    let mut repeated_catalogs = manifest.catalogs.clone();
    repeated_catalogs.push(manifest.catalogs[0].clone());
    let repeated = client
        .search("qualunque cosa", &repeated_catalogs)
        .expect("search repeated");
    let once_ids: Vec<String> = once.into_iter().map(|item| item.id).collect();
    let repeated_ids: Vec<String> = repeated.into_iter().map(|item| item.id).collect();
    assert_eq!(repeated_ids, once_ids);
}

#[test]
fn mock_search_skips_failing_catalog_and_errors_only_when_it_is_alone() {
    let fail_server = MockAioStreamsServer::start().expect("start failing mock server");
    fail_server.set_failing_catalog(true);
    let fetch_server = MockAioStreamsServer::start().expect("start fetch mock server");
    let fail_client = AioStreamsClient::new(fail_server.default_config());
    let fetch_client = AioStreamsClient::new(fetch_server.default_config());
    let manifest = fail_client.fetch_manifest().expect("fetch manifest");
    assert_eq!(manifest.catalogs.len(), 37);
    let failing = manifest
        .catalogs
        .iter()
        .find(|c| c.id == FAILING_CATALOG_ID)
        .cloned()
        .expect("failing catalog listed");
    let found = fail_client
        .search("qualunque cosa", &manifest.catalogs)
        .expect("search with one failing catalog");
    let found_ids: Vec<String> = found.into_iter().map(|item| item.id).collect();
    let others: Vec<CatalogRef> = manifest
        .catalogs
        .iter()
        .filter(|c| c.id != FAILING_CATALOG_ID)
        .cloned()
        .collect();
    let expected_ids = expected_search_ids(&fetch_client, &others);
    assert_eq!(found_ids, expected_ids);
    let alone = fail_client.search("qualunque cosa", std::slice::from_ref(&failing));
    assert!(alone.is_err(), "failing catalog alone must return an error");
}

#[test]
fn mock_search_while_stops_when_not_wanted() {
    let server = MockAioStreamsServer::start().expect("start mock server");
    let client = AioStreamsClient::new(server.default_config());
    let manifest = client.fetch_manifest().expect("fetch manifest");
    let never = || false;
    let none = client
        .search_while("qualunque cosa", &manifest.catalogs, &never)
        .expect("search with wanted false");
    assert!(none.is_empty());
    assert_eq!(server.max_open_catalog_requests(), 0);

    let partial_server = MockAioStreamsServer::start().expect("start partial mock server");
    let partial_client = AioStreamsClient::new(partial_server.default_config());
    let fetch_server = MockAioStreamsServer::start().expect("start fetch mock server");
    let fetch_client = AioStreamsClient::new(fetch_server.default_config());
    let calls = AtomicUsize::new(0);
    let wanted = || calls.fetch_add(1, Ordering::Relaxed) < 4;
    let partial = partial_client
        .search_while("qualunque cosa", &manifest.catalogs, &wanted)
        .expect("partial search");
    let partial_ids: Vec<String> = partial.into_iter().map(|item| item.id).collect();
    let expected_ids = expected_search_ids(&fetch_client, &manifest.catalogs[..4]);
    assert_eq!(partial_ids, expected_ids);
    assert!(partial_server.max_open_catalog_requests() <= 4);
}

#[test]
fn parse_stream_metadata_handles_edge_cases() {
    let v = parse_stream_metadata(
        "[RD+] Torrentio 4K",
        "Movie.2025.2160p.HDR10+.AV1.TrueHD.Atmos [42.5 GiB]",
        "http://example.com/v.mp4",
    );
    assert_eq!(v.resolution.as_deref(), Some("2160p"));
    assert_eq!(v.video_codec, Some(VideoCodec::Av1));
    assert_eq!(v.audio_codec, Some(AudioCodec::TrueHd));
    assert_eq!(v.dynamic_range, DynamicRange::Hdr10Plus);
    assert!(v.dolby_atmos);
    assert!(v.is_cached);
    assert_eq!(v.size_label.as_deref(), Some("42.5 GIB"));
}
