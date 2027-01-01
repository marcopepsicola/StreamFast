use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use streamfast::aiostreams::{normalize_lang_code, AioStreamsClient};
use streamfast::types::{AioConfig, AudioCodec, DynamicRange, StreamVersion, VideoCodec};

struct MockJellyfinServer {
    base_url: String,
    stop: Arc<AtomicBool>,
    stopped_reports: Arc<Mutex<Vec<String>>>,
    started_reports: Arc<Mutex<Vec<String>>>,
    progress_reports: Arc<Mutex<Vec<String>>>,
    paths: Arc<Mutex<Vec<String>>>,
    thread: Option<JoinHandle<()>>,
}

impl MockJellyfinServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock jellyfin");
        listener.set_nonblocking(true).expect("set nonblocking");
        let port = listener.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped_reports = Arc::new(Mutex::new(Vec::new()));
        let started_reports = Arc::new(Mutex::new(Vec::new()));
        let progress_reports = Arc::new(Mutex::new(Vec::new()));
        let paths = Arc::new(Mutex::new(Vec::new()));
        let stop_c = Arc::clone(&stop);
        let reports_c = Arc::clone(&stopped_reports);
        let started_c = Arc::clone(&started_reports);
        let progress_c = Arc::clone(&progress_reports);
        let paths_c = Arc::clone(&paths);

        let thread = thread::spawn(move || {
            while !stop_c.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        // Windows: accepted sockets inherit the listener's non-blocking mode.
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        handle_jf_conn(&mut stream, &reports_c, &started_c, &progress_c, &paths_c);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            base_url: format!("http://127.0.0.1:{port}/jellyfin"),
            stop,
            stopped_reports,
            started_reports,
            progress_reports,
            paths,
            thread: Some(thread),
        }
    }

    fn client(&self) -> AioStreamsClient {
        AioStreamsClient::new(AioConfig {
            base_url: self.base_url.clone(),
            uuid: "demo_user".into(),
            password: "demo_pass".into(),
            active_profile_id: None,
            default_audio_lang: Some("IT".into()),
            default_sub_lang: Some("IT".into()),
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
        })
    }
}

impl Drop for MockJellyfinServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

fn read_http_request(stream: &mut TcpStream) -> Option<(String, String, String)> {
    let mut buf = Vec::with_capacity(2048);
    let mut tmp = [0u8; 1024];
    let mut header_end = None;
    loop {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if header_end.is_none() {
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = Some(pos + 4);
                    }
                }
                if let Some(hend) = header_end {
                    let hdr = String::from_utf8_lossy(&buf[..hend]);
                    let cl = hdr
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            if k.trim().eq_ignore_ascii_case("content-length") {
                                v.trim().parse::<usize>().ok()
                            } else {
                                None
                            }
                        })
                        .unwrap_or(0);
                    if buf.len() >= hend + cl {
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }
    let hend = header_end?;
    let hdr = String::from_utf8_lossy(&buf[..hend]).to_string();
    let body = String::from_utf8_lossy(&buf[hend..]).to_string();
    let first = hdr.lines().next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    Some((method, path, body))
}

fn read_http_request_with_headers(
    stream: &mut TcpStream,
) -> Option<(String, String, String, String)> {
    let mut buf = Vec::with_capacity(2048);
    let mut tmp = [0u8; 1024];
    let mut header_end = None;
    loop {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if header_end.is_none() {
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = Some(pos + 4);
                    }
                }
                if let Some(hend) = header_end {
                    let hdr = String::from_utf8_lossy(&buf[..hend]);
                    let cl = hdr
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            if k.trim().eq_ignore_ascii_case("content-length") {
                                v.trim().parse::<usize>().ok()
                            } else {
                                None
                            }
                        })
                        .unwrap_or(0);
                    if buf.len() >= hend + cl {
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }
    let hend = header_end?;
    let hdr = String::from_utf8_lossy(&buf[..hend]).to_string();
    let body = String::from_utf8_lossy(&buf[hend..]).to_string();
    let first = hdr.lines().next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    Some((method, path, hdr, body))
}

fn send_json(stream: &mut TcpStream, status: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
}

fn send_redirect(stream: &mut TcpStream, status: &str, location: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    let _ = stream.write_all(resp.as_bytes());
}

fn jellyfin_test_client(base_url: String) -> AioStreamsClient {
    AioStreamsClient::new(AioConfig {
        base_url,
        uuid: "demo_user".into(),
        password: "demo_pass".into(),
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
    })
}

fn raw_header_value(raw: &str, name: &str) -> Option<String> {
    raw.lines().skip(1).find_map(|line| {
        let (k, v) = line.split_once(':')?;
        if k.trim().eq_ignore_ascii_case(name) {
            Some(v.trim().to_string())
        } else {
            None
        }
    })
}

struct ScriptedJellyfinServer {
    base_url: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ScriptedJellyfinServer {
    fn start(views_json: &str, items_json: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind scripted jellyfin");
        listener.set_nonblocking(true).expect("set nonblocking");
        let port = listener.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_c = Arc::clone(&stop);
        let views = views_json.to_string();
        let items = items_json.to_string();

        let thread = thread::spawn(move || {
            while !stop_c.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        // Windows: accepted sockets inherit the listener's non-blocking mode.
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        handle_scripted_jf_conn(&mut stream, &views, &items);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            base_url: format!("http://127.0.0.1:{port}/jellyfin"),
            stop,
            thread: Some(thread),
        }
    }

    fn client(&self) -> AioStreamsClient {
        AioStreamsClient::new(AioConfig {
            base_url: self.base_url.clone(),
            uuid: "demo_user".into(),
            password: "demo_pass".into(),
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
        })
    }
}

impl Drop for ScriptedJellyfinServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

fn handle_scripted_jf_conn(stream: &mut TcpStream, views_json: &str, items_json: &str) {
    let Some((method, full_path, _body)) = read_http_request(stream) else {
        return;
    };
    let path = full_path.split('?').next().unwrap_or(&full_path);

    if method == "POST" && path == "/jellyfin/Users/AuthenticateByName" {
        send_json(
            stream,
            "200 OK",
            r#"{"AccessToken":"tok-123","User":{"Id":"u1","Name":"Marco"}}"#,
        );
        return;
    }
    if method == "GET" && path == "/jellyfin/Users/u1/Views" {
        send_json(stream, "200 OK", views_json);
        return;
    }
    if method == "GET" && path == "/jellyfin/Users/u1/Items" {
        send_json(stream, "200 OK", items_json);
        return;
    }
    if method == "GET" && path == "/jellyfin/Users/u1/Items/Resume" {
        send_json(stream, "200 OK", items_json);
        return;
    }
    send_json(stream, "404 Not Found", r#"{"error":"not found"}"#);
}

fn handle_jf_conn(
    stream: &mut TcpStream,
    stopped_reports: &Arc<Mutex<Vec<String>>>,
    started_reports: &Arc<Mutex<Vec<String>>>,
    progress_reports: &Arc<Mutex<Vec<String>>>,
    paths: &Arc<Mutex<Vec<String>>>,
) {
    let Some((method, full_path, body)) = read_http_request(stream) else {
        return;
    };
    paths.lock().unwrap().push(full_path.clone());
    let path = full_path.split('?').next().unwrap_or(&full_path);

    if method == "POST" && path == "/jellyfin/Users/AuthenticateByName" {
        send_json(
            stream,
            "200 OK",
            r#"{"AccessToken":"tok-123","User":{"Id":"u1","Name":"Marco"}}"#,
        );
        return;
    }
    if method == "GET" && path == "/jellyfin/Users" {
        send_json(
            stream,
            "200 OK",
            r#"[{"Id":"u1","Name":"Marco","PrimaryImageTag":"img1"}]"#,
        );
        return;
    }
    if method == "GET" && path == "/jellyfin/Users/u1/Views" {
        send_json(
            stream,
            "200 OK",
            r#"{"Items":[
                {"Id":"v_movies","Name":"Film","CollectionType":"movies"},
                {"Id":"v_series","Name":"Serie","CollectionType":"tvshows"}
            ]}"#,
        );
        return;
    }
    if method == "GET" && path == "/jellyfin/Users/u1/Items/Resume" {
        send_json(
            stream,
            "200 OK",
            r#"{"Items":[
                {
                    "Id":"m1",
                    "Name":"Dune Parte Due",
                    "Type":"Movie",
                    "ProductionYear":2024,
                    "CommunityRating":8.6,
                    "Overview":"Epopea sci-fi.",
                    "Genres":["Sci-Fi","Avventura"],
                    "People":[{"Name":"Timothée Chalamet","Type":"Actor"}],
                    "BackdropImageTags":["bd1"],
                    "UserData":{"PlayedPercentage":42.5}
                }
            ]}"#,
        );
        return;
    }
    if method == "GET" && path == "/jellyfin/Users/u1/Items" {
        if full_path.contains("SearchTerm=Dune") {
            send_json(
                stream,
                "200 OK",
                r#"{"Items":[{"Id":"m1","Name":"Dune Parte Due","Type":"Movie","ProductionYear":2024}]}"#,
            );
        } else if full_path.contains("ParentId=v_movies") {
            send_json(
                stream,
                "200 OK",
                r#"{"Items":[
                    {"Id":"m1","Name":"Dune Parte Due","Type":"Movie","ProductionYear":2024,"Genres":["Sci-Fi"]},
                    {"Id":"m2","Name":"It (2017)","Type":"Movie","ProductionYear":2017,"Genres":["Horror"]}
                ]}"#,
            );
        } else {
            send_json(
                stream,
                "200 OK",
                r#"{"Items":[{"Id":"s1","Name":"Severance","Type":"Series","ProductionYear":2022}]}"#,
            );
        }
        return;
    }
    if method == "GET" && path == "/jellyfin/Shows/s1/Seasons" {
        send_json(
            stream,
            "200 OK",
            r#"{"Items":[{"Id":"sea1","Name":"Stagione 1","IndexNumber":1}]}"#,
        );
        return;
    }
    if method == "GET" && path == "/jellyfin/Shows/s1/Episodes" {
        send_json(
            stream,
            "200 OK",
            r#"{"Items":[{"Id":"ep1","Name":"Good News About Hell","IndexNumber":1,"ParentIndexNumber":1,"RunTimeTicks":34200000000}]}"#,
        );
        return;
    }
    if method == "POST" && path == "/jellyfin/Items/m1/PlaybackInfo" {
        send_json(
            stream,
            "200 OK",
            r#"{"MediaSources":[
                {
                    "Id":"ms_remux",
                    "Name":"Dune.2024.4K.REMUX",
                    "Container":"mkv",
                    "Size":21474836480,
                    "MediaStreams":[
                        {"Type":"Video","Codec":"hevc","Width":3840,"Height":2160,"VideoRange":"HDR","VideoRangeType":"DOVIWithHDR10"},
                        {"Type":"Audio","Codec":"aac","Language":"eng","Channels":2,"IsDefault":false},
                        {"Type":"Audio","Codec":"truehd","Language":"ita","Channels":8,"IsDefault":true,"AudioSpatialFormat":"DolbyAtmos","DisplayTitle":"Italiano TrueHD 7.1 Atmos"},
                        {"Type":"Subtitle","Language":"eng"},
                        {"Type":"Subtitle","Language":"fre"},
                        {"Type":"Subtitle","Language":"spa"},
                        {"Type":"Subtitle","Language":"ger"},
                        {"Type":"Subtitle","Language":"por"},
                        {"Type":"Subtitle","Language":"rus"},
                        {"Type":"Subtitle","Language":"jpn"},
                        {"Type":"Subtitle","Language":"kor"},
                        {"Type":"Subtitle","Language":"ita"},
                        {"Type":"Subtitle","Language":"zho"}
                    ]
                },
                {
                    "Id":"ms_sdr_no_sub",
                    "Name":"Movie.2024.DV.SUBS.Atmos [9.9 GB].1080p",
                    "Container":"mkv",
                    "Size":3221225472,
                    "MediaStreams":[
                        {"Type":"Video","Codec":"h264","Width":1920,"Height":1080,"VideoRange":"SDR","VideoRangeType":"SDR"},
                        {"Type":"Audio","Codec":"eac3","Language":"eng","Channels":6}
                    ]
                },
                {
                    "Id":"ms_edge_cases",
                    "Name":"Edge.Case.DV.File",
                    "Container":"mkv",
                    "Size":536870912,
                    "MediaStreams":[
                        {"Type":"video","Codec":"mjpeg","Width":600,"Height":900},
                        {"Type":"video","Codec":"h264","Width":1920,"Height":1080,"VideoRangeType":"DOVIInvalid"},
                        {"Type":"audio","Codec":"ac3","Language":"und","ChannelLayout":"5.1","DisplayTitle":"Italiano 5.1"},
                        {"Type":"audio","Codec":"aac","Language":"none","Channels":2,"DisplayTitle":"Español Stereo"},
                        {"Type":"audio","Codec":"opus","Language":"n/a","Channels":2,"DisplayTitle":"Français"},
                        {"Type":"audio","Codec":"flac","Language":"zxx","Channels":2,"DisplayTitle":"Russo"},
                        {"Type":"audio","Codec":"aac","Language":"mis","Channels":2,"DisplayTitle":"Polacco"},
                        {"Type":"subtitle","Language":"pt-BR"},
                        {"Type":"subtitle","Language":"es-419"}
                    ]
                }
            ]}"#,
        );
        return;
    }
    // Invented values following the format described in research report R1.2-002
    // (32 hex chars, id starting with a6); they do not come from a real AIOStreams server.
    if method == "POST" && path == "/jellyfin/Items/m_ids/PlaybackInfo" {
        send_json(
            stream,
            "200 OK",
            r#"{"MediaSources":[
                {
                    "Id":"a61f0c9d2b7e4a5830c6d1e8f7b29405",
                    "Name":"Stream A",
                    "Container":"mkv",
                    "Size":1073741824,
                    "aiostreams":{"id":"a61f0c9d2b7e4a5830c6d1e8f7b29405","release":"3c9e7a10b5d24f6881e2c07d9ab4f356"}
                },
                {
                    "Id":"a6d48b03e95f7c1264ab30f8c5e17d92",
                    "Name":"Stream B",
                    "Container":"mkv",
                    "Size":1073741824,
                    "aiostreams":{"id":"a6d48b03e95f7c1264ab30f8c5e17d92","release":"3c9e7a10b5d24f6881e2c07d9ab4f356"}
                },
                {
                    "Id":"ms_empty_ids",
                    "Name":"Stream C",
                    "Container":"mkv",
                    "Size":1073741824,
                    "aiostreams":{"id":"","release":""}
                },
                {
                    "Id":"ms_no_block",
                    "Name":"Stream D",
                    "Container":"mkv",
                    "Size":1073741824
                }
            ]}"#,
        );
        return;
    }
    if method == "POST" && path == "/jellyfin/Items/m_cached/PlaybackInfo" {
        send_json(
            stream,
            "200 OK",
            r#"{"MediaSources":[
                {"Id":"ms_cached_yes","Name":"Cached Yes","Container":"mkv","aiostreams":{"id":"a1","release":"r1","cached":true}},
                {"Id":"ms_cached_no","Name":"Cached No","Container":"mkv","aiostreams":{"id":"a2","release":"r2","cached":false}},
                {"Id":"ms_cached_missing","Name":"Cached Missing","Container":"mkv","aiostreams":{"id":"a3","release":"r3"}}
            ]}"#,
        );
        return;
    }
    if method == "POST" && path == "/jellyfin/Items/m_aiolangs/PlaybackInfo" {
        send_json(
            stream,
            "200 OK",
            r#"{"MediaSources":[
                {
                    "Id":"ms_aiolangs",
                    "Name":"AIOLangs",
                    "Container":"mkv",
                    "aiostreams":{"languages":["Portuguese (Brazil)","Latino","Dual Audio","Multi","Unknown","Thai"]}
                }
            ]}"#,
        );
        return;
    }
    if method == "POST" && path == "/jellyfin/Items/m_aioinfo/PlaybackInfo" {
        send_json(
            stream,
            "200 OK",
            r#"{"MediaSources":[
                {
                    "Id":"ms_aio_a",
                    "Name":"AIOMeta A",
                    "Container":"mkv",
                    "MediaStreams":[
                        {"Type":"Video","Codec":"hevc","Width":3840,"Height":2160,"VideoRange":"HDR","VideoRangeType":"DOVIWithHDR10"},
                        {"Type":"Audio","Codec":"truehd","Language":"ita","Channels":6},
                        {"Type":"Subtitle","Language":"ita"}
                    ],
                    "aiostreams":{
                        "mediaInfoQuality":"probe",
                        "quality":"BluRay REMUX",
                        "editions":["Extended","IMAX"],
                        "service":"torbox",
                        "visualTags":["DV","HDR10","IMAX","10bit"],
                        "audioTags":["Atmos","TrueHD"]
                    }
                },
                {
                    "Id":"ms_aio_b",
                    "Name":"AIOMeta B",
                    "Container":"mkv",
                    "MediaStreams":[
                        {"Type":"Video","Codec":"hevc","Width":3840,"Height":2160,"VideoRange":"HDR","VideoRangeType":"DOVIWithHDR10"},
                        {"Type":"Audio","Codec":"truehd","Language":"ita","Channels":6},
                        {"Type":"Subtitle","Language":"ita"}
                    ],
                    "aiostreams":{"mediaInfoQuality":"PROBE"}
                },
                {
                    "Id":"ms_aio_c",
                    "Name":"AIOMeta C",
                    "Container":"mkv",
                    "MediaStreams":[
                        {"Type":"Video","Codec":"hevc","Width":3840,"Height":2160,"VideoRange":"HDR","VideoRangeType":"DOVIWithHDR10"},
                        {"Type":"Audio","Codec":"truehd","Language":"ita","Channels":6},
                        {"Type":"Subtitle","Language":"ita"}
                    ],
                    "aiostreams":{"mediaInfoQuality":"indexer"}
                },
                {
                    "Id":"ms_aio_d",
                    "Name":"AIOMeta D",
                    "Container":"mkv",
                    "MediaStreams":[
                        {"Type":"Video","Codec":"hevc","Width":3840,"Height":2160,"VideoRange":"HDR","VideoRangeType":"DOVIWithHDR10"},
                        {"Type":"Audio","Codec":"truehd","Language":"ita","Channels":6},
                        {"Type":"Subtitle","Language":"ita"}
                    ],
                    "aiostreams":{"mediaInfoQuality":"addon"}
                },
                {
                    "Id":"ms_aio_e",
                    "Name":"AIOMeta E",
                    "Container":"mkv",
                    "MediaStreams":[
                        {"Type":"Video","Codec":"hevc","Width":3840,"Height":2160,"VideoRange":"HDR","VideoRangeType":"DOVIWithHDR10"},
                        {"Type":"Audio","Codec":"truehd","Language":"ita","Channels":6},
                        {"Type":"Subtitle","Language":"ita"}
                    ],
                    "aiostreams":{}
                },
                {
                    "Id":"ms_aio_f",
                    "Name":"AIOMeta F",
                    "Container":"mkv",
                    "MediaStreams":[
                        {"Type":"Video","Codec":"hevc","Width":3840,"Height":2160,"VideoRange":"HDR","VideoRangeType":"DOVIWithHDR10"},
                        {"Type":"Audio","Codec":"truehd","Language":"ita","Channels":6},
                        {"Type":"Subtitle","Language":"ita"}
                    ]
                },
                {
                    "Id":"ms_aio_g",
                    "Name":"Film 2024 ITA 5.1 1080p",
                    "Container":"mkv"
                },
                {
                    "Id":"ms_aio_h",
                    "Name":"AIOMeta H",
                    "Container":"mkv",
                    "aiostreams":{"quality":7,"editions":null,"service":{},"mediaInfoQuality":[]}
                },
                {
                    "Id":"ms_aio_i",
                    "Name":"AIOMeta I",
                    "Container":"mkv",
                    "MediaStreams":[
                        {"Type":"Video","Codec":"hevc","Width":3840,"Height":2160,"VideoRange":"HDR","VideoRangeType":"DOVIWithHDR10"}
                    ],
                    "aiostreams":{"mediaInfoQuality":"probe"}
                }
            ]}"#,
        );
        return;
    }
    if method == "POST" && path == "/jellyfin/Sessions/Playing" {
        started_reports.lock().unwrap().push(body);
        send_json(stream, "204 No Content", "");
        return;
    }
    if method == "POST" && path == "/jellyfin/Sessions/Playing/Progress" {
        progress_reports.lock().unwrap().push(body);
        send_json(stream, "204 No Content", "");
        return;
    }
    if method == "POST" && path == "/jellyfin/Sessions/Playing/Stopped" {
        stopped_reports.lock().unwrap().push(body);
        send_json(stream, "204 No Content", "");
        return;
    }
    send_json(stream, "404 Not Found", r#"{"error":"not found"}"#);
}

#[test]
fn test_jellyfin_full_flow_and_mediastreams_fidelity() {
    let srv = MockJellyfinServer::start();
    let client = srv.client();

    let profiles = client.fetch_profiles().expect("fetch_profiles");
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].name, "Marco");

    let manifest = client.fetch_manifest().expect("fetch_manifest");
    assert_eq!(manifest.catalogs.len(), 2);

    let resume = client.fetch_continue_watching(None).expect("resume");
    assert_eq!(resume.len(), 1);
    assert_eq!(resume[0].genres, vec!["Sci-Fi", "Avventura"]);
    assert_eq!(resume[0].cast, vec!["Timothée Chalamet"]);
    assert_eq!(resume[0].progress_percent, Some(42.5));
    assert_eq!(resume[0].resume_position_secs, None);

    let movies = client.fetch_catalog("movie", "v_movies").expect("movies");
    assert_eq!(movies.len(), 2);

    let seasons = client.fetch_seasons("s1").expect("seasons");
    assert_eq!(seasons.len(), 1);
    let eps = client.fetch_episodes("s1", &seasons[0]).expect("episodes");
    assert_eq!(eps.len(), 1);
    assert_eq!(eps[0].runtime_minutes, Some(57));

    let search = client.search("Dune", &manifest.catalogs).expect("search");
    assert_eq!(search.len(), 1);
    assert_eq!(search[0].id, "m1");

    let streams = client.fetch_streams("movie", "m1").expect("PlaybackInfo");
    assert_eq!(streams.len(), 3);

    // 1. Rich 4K REMUX: codec & channel match highest-channel/IsDefault TrueHD 7.1 Atmos track.
    let s0 = &streams[0];
    assert!(s0.has_probed_media_streams);
    assert_eq!(s0.resolution.as_deref(), Some("2160p"));
    assert_eq!(s0.video_codec, Some(VideoCodec::Hevc));
    assert_eq!(s0.dynamic_range, DynamicRange::DolbyVision);
    assert!(s0.dolby_atmos);
    assert_eq!(s0.audio_codec, Some(AudioCodec::TrueHd));
    assert_eq!(s0.probed_audio_channels, Some(8));
    assert_eq!(s0.probed_audio_langs, vec!["EN", "IT"]);
    assert_eq!(s0.probed_sub_langs.len(), 10);
    assert!(s0.probed_sub_langs.contains(&"IT".to_string()));
    assert_eq!(s0.size_label.as_deref(), Some("20.0 GB"));

    // 2. Probed metadata overrides title "DV"/"Atmos"/"[9.9 GB]", and 0 sub tracks.
    let s1 = &streams[1];
    assert!(s1.has_probed_media_streams);
    assert_eq!(s1.dynamic_range, DynamicRange::Sdr);
    assert!(!s1.dolby_atmos, "probed non-Atmos audio must clear title-inferred Atmos");
    assert_eq!(s1.size_label.as_deref(), Some("3.0 GB"));
    assert!(s1.probed_sub_langs.is_empty());
    assert_eq!(s1.audio_codec, Some(AudioCodec::Eac3));
    assert_eq!(s1.probed_audio_channels, Some(6));

    // 3. Lowercase types, skip mjpeg cover art, reject DOVIInvalid, Unicode label langs, ChannelLayout.
    let s2 = &streams[2];
    assert!(s2.has_probed_media_streams);
    assert_eq!(s2.video_codec, Some(VideoCodec::H264));
    assert_eq!(s2.resolution.as_deref(), Some("1080p"));
    assert_eq!(s2.dynamic_range, DynamicRange::Sdr);
    assert_eq!(s2.audio_codec, Some(AudioCodec::Ac3));
    assert_eq!(s2.probed_audio_channels, Some(6));
    assert_eq!(s2.probed_audio_langs, vec!["IT", "ES", "FR", "RU", "PL"]);
    assert_eq!(s2.probed_sub_langs, vec!["PT-BR", "ES-419"]);
    assert_eq!(s2.size_label.as_deref(), Some("512 MB"));

    // Report playback stopped.
    let res = client.report_playback_stopped("m1", 123.0, 7200.0);
    assert!(res.is_ok(), "report_playback_stopped failed: {res:?}");
    {
        let reports = srv.stopped_reports.lock().unwrap();
        assert_eq!(reports.len(), 1);
        assert!(reports[0].contains("\"ItemId\":\"m1\""));
        assert!(
            reports[0].contains("\"PositionTicks\":1230000000"),
            "missing PositionTicks: {}",
            reports[0]
        );
        assert!(
            reports[0].contains("\"RunTimeTicks\":72000000000"),
            "missing RunTimeTicks: {}",
            reports[0]
        );
    }

    // A missing or invalid duration must leave RunTimeTicks out of the body.
    client.report_playback_stopped("m1", 123.0, 0.0).unwrap();
    client.report_playback_stopped("m1", 123.0, f64::NAN).unwrap();
    let reports = srv.stopped_reports.lock().unwrap();
    assert_eq!(reports.len(), 3);
    for body in &reports[1..] {
        assert!(
            !body.contains("RunTimeTicks"),
            "duration not finite and > 0 must omit RunTimeTicks: {body}"
        );
    }
}

#[test]
fn jellyfin_search_with_several_catalogs_makes_one_request() {
    let srv = MockJellyfinServer::start();
    let client = srv.client();
    let manifest = client.fetch_manifest().expect("fetch_manifest");
    assert!(manifest.catalogs.len() > 1);
    let search = client.search("Dune", &manifest.catalogs).expect("search");
    assert_eq!(search.len(), 1);
    let paths = srv.paths.lock().unwrap().clone();
    let search_paths: Vec<String> = paths
        .into_iter()
        .filter(|p| p.contains("SearchTerm="))
        .collect();
    assert_eq!(search_paths.len(), 1, "search requests: {search_paths:?}");
}

#[test]
fn test_fetch_streams_reads_aiostreams_version_id_and_release() {
    let srv = MockJellyfinServer::start();
    let client = srv.client();

    let first = client
        .fetch_streams("movie", "m_ids")
        .expect("first fetch_streams");
    assert_eq!(first.len(), 4);

    assert_eq!(
        first[0].version_id.as_deref(),
        Some("a61f0c9d2b7e4a5830c6d1e8f7b29405")
    );
    assert_eq!(
        first[0].release.as_deref(),
        Some("3c9e7a10b5d24f6881e2c07d9ab4f356")
    );
    assert_eq!(
        first[1].version_id.as_deref(),
        Some("a6d48b03e95f7c1264ab30f8c5e17d92")
    );
    assert_eq!(
        first[1].release.as_deref(),
        Some("3c9e7a10b5d24f6881e2c07d9ab4f356")
    );
    assert!(
        first[0].url.contains("Static=true&api_key=tok-123"),
        "video address must keep Static=true and the token: {}",
        first[0].url
    );
    assert_eq!(
        first[2].version_id, None,
        "case C (empty id/release) must yield None version_id"
    );
    assert_eq!(
        first[2].release, None,
        "case C (empty id/release) must yield None release"
    );
    assert_eq!(
        first[3].version_id, None,
        "case D (no aiostreams block) must yield None version_id"
    );
    assert_eq!(
        first[3].release, None,
        "case D (no aiostreams block) must yield None release"
    );

    let second = client
        .fetch_streams("movie", "m_ids")
        .expect("second fetch_streams");
    assert_eq!(second.len(), 4);
    let pairs = |streams: &[streamfast::types::StreamVersion]| -> Vec<(Option<String>, Option<String>)> {
        streams
            .iter()
            .map(|s| (s.version_id.clone(), s.release.clone()))
            .collect()
    };
    assert_eq!(pairs(&second), pairs(&first));
}

#[test]
fn test_fetch_streams_reads_server_cached_flag() {
    let srv = MockJellyfinServer::start();
    let streams = srv
        .client()
        .fetch_streams("movie", "m_cached")
        .expect("PlaybackInfo for m_cached");
    assert_eq!(streams.len(), 3);
    assert_eq!(streams[0].server_cached, Some(true));
    assert_eq!(streams[1].server_cached, Some(false));
    assert_eq!(streams[2].server_cached, None);
}

#[test]
fn test_stremio_behavior_hints_and_description() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock stremio");
    let port = listener.local_addr().unwrap().port();
    let base = format!("http://127.0.0.1:{port}");
    let base_c = base.clone();
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = read_http_request(&mut stream);
        let body = format!(
            r#"{{"streams":[{{
                "name":"AIO\n4K",
                "title":"My Movie",
                "description":"Seeders: 42",
                "url":"{base_c}/media/file.mkv",
                "behaviorHints":{{"videoSize":5368709120,"filename":"My.Movie.2024.2160p.HEVC.ITA.5.1.mkv"}}
            }}]}}"#
        );
        send_json(&mut stream, "200 OK", &body);
    });

    let client = AioStreamsClient::new(AioConfig {
        base_url: base,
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
    let streams = client.fetch_streams("movie", "tt123").expect("stremio streams");
    handle.join().unwrap();

    assert_eq!(streams.len(), 1);
    let s = &streams[0];
    assert!(!s.has_probed_media_streams);
    assert_eq!(s.resolution.as_deref(), Some("2160p"));
    assert_eq!(s.video_codec, Some(VideoCodec::Hevc));
    assert_eq!(s.size_label.as_deref(), Some("5.0 GB"));
    assert!(s.title.contains("My Movie"));
    assert!(s.title.contains("Seeders: 42"));
    assert!(
        s.title.contains("My.Movie.2024.2160p.HEVC.ITA.5.1.mkv"),
        "behaviorHints.filename must be preserved in stream.title for UI badges: {:?}",
        s.title
    );
}

#[test]
fn test_normalize_lang_code_edge_cases() {
    assert_eq!(normalize_lang_code("none"), "");
    assert_eq!(normalize_lang_code("n/a"), "");
    assert_eq!(normalize_lang_code("N/A"), "");
    assert_eq!(normalize_lang_code("zxx"), "");
    assert_eq!(normalize_lang_code("mis"), "");
    assert_eq!(normalize_lang_code("und"), "");
    assert_eq!(normalize_lang_code("mul"), "");
    assert_eq!(normalize_lang_code("pt-BR"), "PT");
    assert_eq!(normalize_lang_code("es-419"), "ES");
    assert_eq!(normalize_lang_code("ESPAÑOL"), "ES");
    assert_eq!(normalize_lang_code("FRANÇAIS"), "FR");
    assert_eq!(normalize_lang_code("spa"), "ES");
    assert_eq!(normalize_lang_code("ger"), "DE");
    assert_eq!(normalize_lang_code("jpn"), "JA");
    assert_eq!(normalize_lang_code("ita"), "IT");
    assert_eq!(normalize_lang_code("fre"), "FR");
    assert_eq!(normalize_lang_code("eng."), "EN");
    assert_eq!(normalize_lang_code("ita,"), "IT");
    assert_eq!(normalize_lang_code("fre;"), "FR");
}

#[test]
fn test_normalize_lang_code_latino_and_brazil_map_to_player_codes() {
    assert_eq!(normalize_lang_code("Portuguese (Brazil)"), "PT");
    assert_eq!(normalize_lang_code("pt-BR"), "PT");
    assert_eq!(normalize_lang_code("PT-BR"), "PT");
    assert_eq!(normalize_lang_code("Latino"), "ES");
    assert_eq!(normalize_lang_code("es-419"), "ES");
    assert_eq!(normalize_lang_code("ES-419"), "ES");
}

#[test]
fn test_normalize_lang_code_keeps_old_table_unchanged() {
    let table: [(&str, &[&str], &[&str]); 25] = [
        ("IT", &["ita", "it"], &["italian", "italiano"]),
        ("EN", &["eng", "en"], &["english", "inglese"]),
        (
            "ES",
            &["spa", "esp", "es"],
            &["spanish", "spagnolo", "español", "latino"],
        ),
        ("FR", &["fra", "fre", "fr"], &["french", "francese", "français"]),
        ("DE", &["deu", "ger", "de"], &["german", "tedesco", "deutsch"]),
        ("JA", &["jpn", "jap", "ja"], &["japanese", "giapponese"]),
        (
            "PT",
            &["por", "pt"],
            &["portuguese", "portoghese", "português"],
        ),
        ("RU", &["rus", "ru"], &["russian", "russo"]),
        ("KO", &["kor", "ko"], &["korean", "coreano"]),
        (
            "ZH",
            &["chi", "zho", "zh"],
            &["chinese", "mandarin", "cinese"],
        ),
        ("PL", &["pol", "pl"], &["polish", "polacco"]),
        ("NL", &["nld", "dut", "nl"], &["dutch", "olandese"]),
        ("TR", &["tur", "tr"], &["turkish", "turco"]),
        ("AR", &["ara", "ar"], &["arabic", "arabo"]),
        ("HI", &["hin", "hi"], &["hindi"]),
        ("SV", &["swe", "sv"], &["swedish", "svedese"]),
        ("DA", &["dan", "da"], &["danish", "danese"]),
        ("FI", &["fin", "fi"], &["finnish", "finlandese"]),
        (
            "NO",
            &["nor", "nob", "nno", "no", "nb", "nn"],
            &["norwegian", "norvegese"],
        ),
        ("EL", &["ell", "gre", "el"], &["greek", "greco"]),
        ("HE", &["heb", "he", "iw"], &["hebrew", "ebraico"]),
        ("UK", &["ukr", "uk"], &["ukrainian", "ucraino"]),
        ("CS", &["ces", "cze", "cs"], &["czech", "ceco"]),
        ("RO", &["ron", "rum", "ro"], &["romanian", "rumeno"]),
        ("HU", &["hun", "hu"], &["hungarian", "ungherese"]),
    ];
    for (code, tags, names) in table {
        for tag in tags.iter().chain(names.iter()) {
            assert_eq!(
                normalize_lang_code(tag),
                code,
                "{tag} must normalize to {code}"
            );
        }
    }
}

#[test]
fn test_fetch_streams_keeps_aiostreams_language_codes() {
    let srv = MockJellyfinServer::start();
    let streams = srv
        .client()
        .fetch_streams("movie", "m_aiolangs")
        .expect("PlaybackInfo for m_aiolangs");
    assert_eq!(streams.len(), 1);
    assert_eq!(
        streams[0].probed_audio_langs,
        vec!["PT-BR", "ES-419", "DUAL", "MULTI", "TH"]
    );
}

fn fetch_aioinfo_streams() -> Vec<StreamVersion> {
    let srv = MockJellyfinServer::start();
    srv.client()
        .fetch_streams("movie", "m_aioinfo")
        .expect("PlaybackInfo for m_aioinfo")
}

fn assert_aioinfo_certainty(stream: &StreamVersion, certain: bool, probed: bool) {
    assert_eq!(stream.file_was_read(), certain);
    assert_eq!(stream.audio_langs_certain(), certain);
    assert_eq!(stream.sub_langs_certain(), certain);
    assert_eq!(stream.channels_certain(), certain);
    assert_eq!(stream.has_probed_media_streams, probed);
}

#[test]
fn test_fetch_streams_aio_probe_marks_metadata_certain() {
    let streams = fetch_aioinfo_streams();
    let a = &streams[0];
    assert_aioinfo_certainty(a, true, true);
    assert_eq!(a.quality.as_deref(), Some("BluRay REMUX"));
    assert_eq!(a.editions, vec!["Extended", "IMAX"]);
    assert_eq!(a.service.as_deref(), Some("torbox"));
    assert_eq!(a.visual_tags, vec!["DV", "HDR10", "IMAX", "10bit"]);
    assert_eq!(a.audio_tags, vec!["Atmos", "TrueHD"]);
    assert_eq!(a.dynamic_range, DynamicRange::DolbyVision);
}

#[test]
fn test_fetch_streams_aio_probe_uppercase_marks_metadata_certain() {
    let streams = fetch_aioinfo_streams();
    assert_aioinfo_certainty(&streams[1], true, true);
}

#[test]
fn test_fetch_streams_aio_indexer_leaves_metadata_uncertain() {
    let streams = fetch_aioinfo_streams();
    assert_aioinfo_certainty(&streams[2], false, true);
}

#[test]
fn test_fetch_streams_aio_addon_leaves_metadata_uncertain() {
    let streams = fetch_aioinfo_streams();
    assert_aioinfo_certainty(&streams[3], false, true);
}

#[test]
fn test_fetch_streams_aio_missing_quality_leaves_metadata_uncertain() {
    let streams = fetch_aioinfo_streams();
    assert_aioinfo_certainty(&streams[4], false, true);
}

#[test]
fn test_fetch_streams_without_aio_with_probed_streams_marks_metadata_certain() {
    let streams = fetch_aioinfo_streams();
    assert_aioinfo_certainty(&streams[5], true, true);
}

#[test]
fn test_fetch_streams_title_only_leaves_metadata_uncertain() {
    let streams = fetch_aioinfo_streams();
    assert_aioinfo_certainty(&streams[6], false, false);
}

#[test]
fn test_fetch_streams_aio_odd_new_fields_keep_the_list() {
    let streams = fetch_aioinfo_streams();
    assert_eq!(streams.len(), 9);
    let h = &streams[7];
    assert!(h.from_aiostreams);
    assert_eq!(h.quality, None);
    assert!(h.editions.is_empty());
    assert_eq!(h.service, None);
    assert_eq!(h.media_info_quality, None);
}

#[test]
fn test_fetch_streams_aio_probe_video_only_leaves_metadata_uncertain() {
    let streams = fetch_aioinfo_streams();
    let i = &streams[8];
    assert!(i.from_aiostreams);
    assert!(i.has_probed_media_streams);
    assert!(!i.audio_langs_certain());
    assert!(!i.sub_langs_certain());
    assert!(!i.channels_certain());
}

#[test]
fn test_m2_cover_art_only_m3_ddp_boundaries_and_m4_audio_codec_channel_pairing() {
    // M3: DD+/DDP word boundaries
    let oddp = AioStreamsClient::parse_stream_metadata("AIO", "Movie.2024.ODDP.1080p", "http://x");
    assert_eq!(oddp.audio_codec, None, "ODDP must not match DDP");
    let addp = AioStreamsClient::parse_stream_metadata("AIO", "Movie.2024.ADD+.1080p", "http://x");
    assert_eq!(addp.audio_codec, None, "ADD+ must not match DD+");
    for valid in [
        "Movie.2024.DDP5.1.1080p",
        "Movie.2024.DD+5.1.1080p",
        "Movie.2024.DD+.1080p",
        "Movie.2024.DDP2.0.1080p",
    ] {
        let p = AioStreamsClient::parse_stream_metadata("AIO", valid, "http://x");
        assert_eq!(p.audio_codec, Some(AudioCodec::Eac3), "expected Eac3 on {valid}");
    }

    // M2 & M4 via mock Jellyfin PlaybackInfo
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock jf edge");
    let port = listener.local_addr().unwrap().port();
    let base = format!("http://127.0.0.1:{port}/jellyfin");
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    listener.set_nonblocking(true).unwrap();

    let handle = thread::spawn(move || {
        while !stop_c.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    // Windows: accepted sockets inherit the listener's non-blocking mode.
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let Some((method, full_path, _)) = read_http_request(&mut stream) else {
                        continue;
                    };
                    let path = full_path.split('?').next().unwrap_or(&full_path);
                    if method == "POST" && path == "/jellyfin/Users/AuthenticateByName" {
                        send_json(
                            &mut stream,
                            "200 OK",
                            r#"{"AccessToken":"tok-edge","User":{"Id":"u1","Name":"Marco"}}"#,
                        );
                    } else if method == "POST" && path == "/jellyfin/Items/m_edge/PlaybackInfo" {
                        send_json(
                            &mut stream,
                            "200 OK",
                            r#"{"MediaSources":[
                                {
                                    "Id":"ms_cover_only",
                                    "Name":"Movie.2024.ITA.ENG.SUBS.1080p",
                                    "Container":"mkv",
                                    "MediaStreams":[
                                        {"Type":"video","Codec":"mjpeg","Width":600,"Height":900}
                                    ]
                                },
                                {
                                    "Id":"ms_audio_mismatch",
                                    "Name":"Movie.2024.1080p",
                                    "Container":"mkv",
                                    "MediaStreams":[
                                        {"Type":"video","Codec":"hevc","Width":1920,"Height":1080},
                                        {"Type":"audio","Channels":8,"Codec":null,"Language":"eng"},
                                        {"Type":"audio","Channels":2,"Codec":"ac3","Language":"ita"}
                                    ]
                                }
                            ]}"#,
                        );
                    } else {
                        send_json(&mut stream, "404 Not Found", "{}");
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    let client = AioStreamsClient::new(AioConfig {
        base_url: base,
        uuid: "demo_user".into(),
        password: "demo_pass".into(),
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
    let streams = client.fetch_streams("movie", "m_edge").expect("PlaybackInfo");
    stop.store(true, Ordering::Relaxed);
    handle.join().unwrap();

    assert_eq!(streams.len(), 2);
    // M2: Cover-art-only mjpeg must NOT mark has_probed_media_streams = true.
    assert!(
        !streams[0].has_probed_media_streams,
        "cover-art-only mjpeg must set has_probed_media_streams=false"
    );
    // M4: Winning 8ch track with Codec=None must NOT inherit Ac3 from lower-channel 2ch track.
    assert_eq!(streams[1].probed_audio_channels, Some(8));
    assert_eq!(
        streams[1].audio_codec, None,
        "winning 8ch track with Codec=None must not pair with 2ch ac3 track"
    );
}

#[test]
fn test_jellyfin_resume_position_ticks_for_movie_and_episode() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock resume ticks");
    let port = listener.local_addr().unwrap().port();
    let base = format!("http://127.0.0.1:{port}/jellyfin");
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    listener.set_nonblocking(true).unwrap();
    let handle = thread::spawn(move || {
        while !stop_c.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let Some((method, full_path, _)) = read_http_request(&mut stream) else {
                        continue;
                    };
                    let path = full_path.split('?').next().unwrap_or(&full_path);
                    if method == "POST" && path == "/jellyfin/Users/AuthenticateByName" {
                        send_json(
                            &mut stream,
                            "200 OK",
                            r#"{"AccessToken":"tok-resume","User":{"Id":"u1","Name":"Marco"}}"#,
                        );
                    } else if method == "GET" && path == "/jellyfin/Users/u1/Items/Resume" {
                        send_json(
                            &mut stream,
                            "200 OK",
                            r#"{"Items":[
                                {
                                    "Id":"m1",
                                    "Name":"Dune Parte Due",
                                    "Type":"Movie",
                                    "UserData":{"PlayedPercentage":42.5,"PlaybackPositionTicks":7540000000}
                                },
                                {
                                    "Id":"ep1",
                                    "Name":"Pilota",
                                    "Type":"Episode",
                                    "UserData":{"PlaybackPositionTicks":12050000000}
                                },
                                {
                                    "Id":"m2",
                                    "Name":"Senza posizione",
                                    "Type":"Movie",
                                    "UserData":{"PlaybackPositionTicks":0}
                                }
                            ]}"#,
                        );
                    } else {
                        send_json(&mut stream, "404 Not Found", r#"{"error":"not found"}"#);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    let client = AioStreamsClient::new(AioConfig {
        base_url: base,
        uuid: "demo_user".into(),
        password: "demo_pass".into(),
        active_profile_id: None,
        default_audio_lang: Some("IT".into()),
        default_sub_lang: Some("IT".into()),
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
    let resume = client
        .fetch_continue_watching(None)
        .expect("resume with position ticks");
    assert_eq!(resume.len(), 3);
    assert_eq!(resume[0].id, "m1");
    assert_eq!(resume[0].resume_position_secs, Some(754.0));
    assert_eq!(resume[1].id, "ep1");
    assert_eq!(resume[1].resume_position_secs, Some(1205.0));
    assert_eq!(resume[2].id, "m2");
    assert_eq!(resume[2].resume_position_secs, None);

    stop.store(true, Ordering::Relaxed);
    handle.join().unwrap();
}

#[test]
fn test_fetch_resume_list_keeps_all_positive_positions() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock resume list");
    let port = listener.local_addr().unwrap().port();
    let base = format!("http://127.0.0.1:{port}/jellyfin");
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let resume_requests = Arc::new(Mutex::new(0usize));
    let resume_requests_c = Arc::clone(&resume_requests);
    listener.set_nonblocking(true).unwrap();
    let handle = thread::spawn(move || {
        while !stop_c.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let Some((method, full_path, _)) = read_http_request(&mut stream) else {
                        continue;
                    };
                    let path = full_path.split('?').next().unwrap_or(&full_path);
                    if method == "POST" && path == "/jellyfin/Users/AuthenticateByName" {
                        send_json(
                            &mut stream,
                            "200 OK",
                            r#"{"AccessToken":"tok-resume","User":{"Id":"u1","Name":"Marco"}}"#,
                        );
                    } else if method == "GET" && path == "/jellyfin/Users/u1/Items/Resume" {
                        *resume_requests_c.lock().unwrap() += 1;
                        send_json(
                            &mut stream,
                            "200 OK",
                            r#"{"Items":[
                                {
                                    "Id":"ep1",
                                    "Name":"Pilota",
                                    "Type":"Episode",
                                    "SeriesId":"s1",
                                    "SeriesName":"Show",
                                    "ParentIndexNumber":1,
                                    "IndexNumber":1,
                                    "UserData":{"PlaybackPositionTicks":7540000000}
                                },
                                {
                                    "Id":"ep2",
                                    "Name":"Secondo",
                                    "Type":"Episode",
                                    "SeriesId":"s1",
                                    "SeriesName":"Show",
                                    "ParentIndexNumber":1,
                                    "IndexNumber":2,
                                    "UserData":{"PlaybackPositionTicks":12050000000}
                                },
                                {
                                    "Id":"m0",
                                    "Name":"Senza posizione",
                                    "Type":"Movie",
                                    "UserData":{"PlaybackPositionTicks":0}
                                }
                            ]}"#,
                        );
                    } else {
                        send_json(&mut stream, "404 Not Found", r#"{"error":"not found"}"#);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    let client = AioStreamsClient::new(AioConfig {
        base_url: base,
        uuid: "demo_user".into(),
        password: "demo_pass".into(),
        active_profile_id: None,
        default_audio_lang: Some("IT".into()),
        default_sub_lang: Some("IT".into()),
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
    let list = client.fetch_resume_list(None).expect("resume list");
    assert_eq!(list.items.len(), 2);
    let ids: Vec<&str> = list.items.iter().map(|it| it.id.as_str()).collect();
    assert_eq!(ids, vec!["ep1", "m0"]);
    assert_eq!(list.positions.len(), 2);
    assert_eq!(list.positions.get("ep1"), Some(&754.0));
    assert_eq!(list.positions.get("ep2"), Some(&1205.0));
    assert!(!list.positions.contains_key("m0"));
    assert_eq!(*resume_requests.lock().unwrap(), 1);

    let items = client
        .fetch_continue_watching(None)
        .expect("continue watching");
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].id, "ep1");
    assert_eq!(items[1].id, "m0");
    assert_eq!(*resume_requests.lock().unwrap(), 2);

    stop.store(true, Ordering::Relaxed);
    handle.join().unwrap();
}

#[test]
fn jellyfin_manifest_leaves_out_livetv_views() {
    let srv = ScriptedJellyfinServer::start(
        r#"{"Items":[
            {"Id":"v_live","Name":"Live TV","CollectionType":"livetv"},
            {"Id":"v_movies","Name":"Film","CollectionType":"movies"}
        ]}"#,
        r#"{"Items":[]}"#,
    );
    let manifest = srv.client().fetch_manifest().expect("fetch_manifest");
    assert_eq!(manifest.catalogs.len(), 1);
    assert_eq!(manifest.catalogs[0].id, "v_movies");
    assert_eq!(manifest.catalogs[0].media_type, "movie");
    assert!(manifest.search_catalogs.is_empty());
}

#[test]
fn jellyfin_manifest_skips_genre_required_views_and_keeps_false_and_absent() {
    let srv = ScriptedJellyfinServer::start(
        r#"{"Items":[
            {"Id":"v_skip","Name":"Per genere","CollectionType":"movies","aiostreams":{"genreRequired":true}},
            {"Id":"v_false","Name":"Non richiesto","CollectionType":"movies","aiostreams":{"genreRequired":false}},
            {"Id":"v_empty","Name":"Senza campo","CollectionType":"movies","aiostreams":{}},
            {"Id":"v_absent","Name":"Senza blocco","CollectionType":"movies"}
        ]}"#,
        r#"{"Items":[]}"#,
    );
    let manifest = srv.client().fetch_manifest().expect("fetch_manifest");
    let ids: Vec<&str> = manifest.catalogs.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, vec!["v_false", "v_empty", "v_absent"]);
}

#[test]
fn jellyfin_manifest_absent_null_and_boxsets_types_give_mixed() {
    let srv = ScriptedJellyfinServer::start(
        r#"{"Items":[
            {"Id":"v_absent","Name":"Senza tipo"},
            {"Id":"v_null","Name":"Tipo nullo","CollectionType":null},
            {"Id":"v_boxsets","Name":"Collezioni","CollectionType":"boxsets"}
        ]}"#,
        r#"{"Items":[]}"#,
    );
    let manifest = srv.client().fetch_manifest().expect("fetch_manifest");
    let types: Vec<&str> = manifest.catalogs.iter().map(|c| c.media_type.as_str()).collect();
    assert_eq!(types, vec!["mixed", "mixed", "mixed"]);
    for c in &manifest.catalogs {
        assert_ne!(c.media_type, "movie");
        assert_ne!(c.media_type, "series");
    }
}

#[test]
fn jellyfin_manifest_keeps_server_order_with_skipped_view_in_middle() {
    let srv = ScriptedJellyfinServer::start(
        r#"{"Items":[
            {"Id":"v_zulu","Name":"Zeta","CollectionType":"movies"},
            {"Id":"v_alpha","Name":"Alpha","CollectionType":"livetv"},
            {"Id":"v_mike","Name":"Mike","CollectionType":"tvshows"},
            {"Id":"v_bravo","Name":"Bravo","CollectionType":"boxsets"}
        ]}"#,
        r#"{"Items":[]}"#,
    );
    let manifest = srv.client().fetch_manifest().expect("fetch_manifest");
    let ids: Vec<&str> = manifest.catalogs.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, vec!["v_zulu", "v_mike", "v_bravo"]);
    let names: Vec<&str> = manifest.catalogs.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, vec!["Zeta", "Mike", "Bravo"]);
    let types: Vec<&str> = manifest.catalogs.iter().map(|c| c.media_type.as_str()).collect();
    assert_eq!(types, vec!["movie", "series", "mixed"]);
}

#[test]
fn jellyfin_mixed_catalog_maps_untyped_item_to_movie_and_series_item_to_series() {
    let srv = ScriptedJellyfinServer::start(
        r#"{"Items":[
            {"Id":"v_mixed","Name":"Tutto"}
        ]}"#,
        r#"{"Items":[
            {"Id":"i1","Name":"Senza tipo"},
            {"Id":"i2","Name":"Show","Type":"Series"}
        ]}"#,
    );
    let client = srv.client();
    let manifest = client.fetch_manifest().expect("fetch_manifest");
    assert_eq!(manifest.catalogs[0].media_type, "mixed");
    let items = client.fetch_catalog("mixed", "v_mixed").expect("fetch_catalog");
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].media_type, "movie");
    assert_eq!(items[1].media_type, "series");
    assert!(items.iter().all(|it| it.media_type != "mixed"));
}

#[test]
fn test_playback_started_progress_and_stopped_reports() {
    let srv = MockJellyfinServer::start();
    let client = srv.client();

    // Position below 1 or NaN: Ok and no request at all, not even the login.
    assert!(client.report_playback_started("m1", 0.5, 100.0).is_ok());
    assert!(client.report_playback_progress("m1", f64::NAN, 100.0, false).is_ok());
    assert!(client.report_playback_stopped("m1", 0.0, 100.0).is_ok());
    assert!(client.report_playback_progress("m1", 0.99, 100.0, true).is_ok());
    assert!(
        srv.paths.lock().unwrap().is_empty(),
        "invalid positions must send nothing"
    );

    assert!(client.report_playback_started("m1", 12.5, 7200.0).is_ok());
    assert!(client.report_playback_progress("m1", 30.0, 7200.0, true).is_ok());
    assert!(client.report_playback_progress("m1", 60.0, 7200.0, false).is_ok());
    assert!(client.report_playback_started("m1", 12.5, 0.0).is_ok());
    assert!(client.report_playback_progress("m1", 30.0, f64::NAN, true).is_ok());
    assert!(client.report_playback_stopped("m1", 90.0, 7200.0).is_ok());

    let paths = srv.paths.lock().unwrap().clone();
    let playback_paths: Vec<&str> = paths
        .iter()
        .map(|p| p.as_str())
        .filter(|p| p.starts_with("/jellyfin/Sessions/"))
        .collect();
    assert_eq!(
        playback_paths,
        vec![
            "/jellyfin/Sessions/Playing",
            "/jellyfin/Sessions/Playing/Progress",
            "/jellyfin/Sessions/Playing/Progress",
            "/jellyfin/Sessions/Playing",
            "/jellyfin/Sessions/Playing/Progress",
            "/jellyfin/Sessions/Playing/Stopped",
        ]
    );

    let started = srv.started_reports.lock().unwrap();
    assert_eq!(started.len(), 2);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&started[0]).unwrap(),
        serde_json::json!({
            "ItemId": "m1",
            "PositionTicks": 125_000_000u64,
            "RunTimeTicks": 72_000_000_000u64,
            "IsPaused": false,
        })
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&started[1]).unwrap(),
        serde_json::json!({
            "ItemId": "m1",
            "PositionTicks": 125_000_000u64,
            "IsPaused": false,
        })
    );

    let progress = srv.progress_reports.lock().unwrap();
    assert_eq!(progress.len(), 3);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&progress[0]).unwrap(),
        serde_json::json!({
            "ItemId": "m1",
            "PositionTicks": 300_000_000u64,
            "RunTimeTicks": 72_000_000_000u64,
            "IsPaused": true,
        })
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&progress[1]).unwrap(),
        serde_json::json!({
            "ItemId": "m1",
            "PositionTicks": 600_000_000u64,
            "RunTimeTicks": 72_000_000_000u64,
            "IsPaused": false,
        })
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&progress[2]).unwrap(),
        serde_json::json!({
            "ItemId": "m1",
            "PositionTicks": 300_000_000u64,
            "IsPaused": true,
        })
    );

    let stopped = srv.stopped_reports.lock().unwrap();
    assert_eq!(stopped.len(), 1);
    assert!(
        !stopped[0].contains("IsPaused"),
        "stopped body must have no IsPaused: {}",
        stopped[0]
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&stopped[0]).unwrap(),
        serde_json::json!({
            "ItemId": "m1",
            "PositionTicks": 900_000_000u64,
            "RunTimeTicks": 72_000_000_000u64,
        })
    );
}

#[test]
fn test_strict_profile_sessions_refuse_leak_and_keep_lenient_fallback() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock token server");
    let port = listener.local_addr().unwrap().port();
    let base_url = format!("http://127.0.0.1:{port}/jellyfin");
    let base_leak = base_url.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let stopped_paths: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let stopped_tokens: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let stopped_paths_c = Arc::clone(&stopped_paths);
    let stopped_tokens_c = Arc::clone(&stopped_tokens);
    listener.set_nonblocking(true).unwrap();
    let handle = thread::spawn(move || {
        while !stop_c.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let Some((method, full_path, headers, body)) =
                        read_http_request_with_headers(&mut stream)
                    else {
                        continue;
                    };
                    let path = full_path.split('?').next().unwrap_or(&full_path);
                    if method == "POST" && path == "/jellyfin/Users/AuthenticateByName" {
                        send_json(
                            &mut stream,
                            "200 OK",
                            r#"{"AccessToken":"tok-base","User":{"Id":"u1","Name":"Marco"}}"#,
                        );
                    } else if method == "POST" && path == "/jellyfin/AIOStreams/Token" {
                        let user = serde_json::from_str::<serde_json::Value>(&body)
                            .ok()
                            .and_then(|v| {
                                v.get("UserId")
                                    .and_then(|u| u.as_str())
                                    .map(|s| s.to_string())
                            });
                        match user.as_deref() {
                            Some("p_granted") => send_json(
                                &mut stream,
                                "200 OK",
                                r#"{"AccessToken":"tok-friend","User":{"Id":"u2","Name":"Friend"}}"#,
                            ),
                            Some("p_denied") => {
                                let leak = format!("{base_leak} demo_user demo_pass");
                                let body = serde_json::to_string(&leak).unwrap();
                                send_json(&mut stream, "200 OK", &body);
                            }
                            _ => send_json(&mut stream, "404 Not Found", r#"{"error":"not found"}"#),
                        }
                    } else if method == "GET" && path.ends_with("/Items/Resume") {
                        send_json(
                            &mut stream,
                            "200 OK",
                            r#"{"Items":[{"Id":"m1","Name":"Film","Type":"Movie","UserData":{"PlaybackPositionTicks":100000000}}]}"#,
                        );
                    } else if method == "POST" && path == "/jellyfin/Sessions/Playing/Stopped" {
                        stopped_paths_c.lock().unwrap().push(path.to_string());
                        let token = headers
                            .lines()
                            .skip(1)
                            .find_map(|line| {
                                let (k, v) = line.split_once(':')?;
                                if k.trim().eq_ignore_ascii_case("x-emby-token") {
                                    Some(v.trim().to_string())
                                } else {
                                    None
                                }
                            })
                            .unwrap_or_default();
                        stopped_tokens_c.lock().unwrap().push(token);
                        send_json(&mut stream, "204 No Content", "");
                    } else {
                        send_json(&mut stream, "404 Not Found", r#"{"error":"not found"}"#);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    let make_client = |profile: &str| {
        AioStreamsClient::new(AioConfig {
            base_url: base_url.clone(),
            uuid: "demo_user".into(),
            password: "demo_pass".into(),
            active_profile_id: Some(profile.to_string()),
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
        })
    };

    // Refused token for a profile that is not the base user.
    let denied = make_client("p_denied");
    let err = denied
        .report_playback_stopped("m1", 30.0, 100.0)
        .expect_err("stopped report must be refused");
    assert_eq!(err, "Impossibile accedere al profilo.");
    assert!(!err.contains(&base_url), "error leaks the address: {err}");
    assert!(!err.contains("127.0.0.1"), "error leaks the address: {err}");
    assert!(!err.contains(&port.to_string()), "error leaks the port: {err}");
    assert!(!err.contains("demo_user"), "error leaks the uuid: {err}");
    assert!(!err.contains("demo_pass"), "error leaks the password: {err}");
    assert!(!denied.can_report_for("p_denied"));
    assert!(
        stopped_paths.lock().unwrap().is_empty(),
        "refused profile must send no Stopped request"
    );
    let resume = denied
        .fetch_continue_watching(Some("p_denied"))
        .expect("lenient continue watching still falls back to base");
    assert_eq!(resume.len(), 1);
    assert_eq!(resume[0].id, "m1");

    // Granted token for another profile.
    let granted = make_client("p_granted");
    assert!(granted.report_playback_stopped("m1", 30.0, 100.0).is_ok());
    assert_eq!(
        stopped_tokens.lock().unwrap().as_slice(),
        &["tok-friend".to_string()][..]
    );
    assert_eq!(
        stopped_paths.lock().unwrap().as_slice(),
        &["/jellyfin/Sessions/Playing/Stopped".to_string()][..]
    );
    assert!(granted.can_report_for("p_granted"));
    assert!(!granted.can_report_for("p_other"));

    stop.store(true, Ordering::Relaxed);
    handle.join().unwrap();
}

#[test]
fn test_playback_reports_on_stremio_address_connect_nowhere() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.set_nonblocking(true).expect("nonblocking");
    let addr = listener.local_addr().expect("local addr");
    let client = AioStreamsClient::new(AioConfig {
        base_url: format!("http://{addr}"),
        uuid: "demo_user".into(),
        password: "demo_pass".into(),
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
    assert!(client.report_playback_started("m1", 10.0, 100.0).is_ok());
    assert!(client.report_playback_progress("m1", 20.0, 100.0, false).is_ok());
    assert!(client.report_playback_stopped("m1", 30.0, 100.0).is_ok());
    assert!(
        matches!(
            listener.accept(),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock
        ),
        "a Stremio address must get no playback report connection"
    );
}

#[test]
fn test_jellyfin_get_follows_relative_location_with_token() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind relative redirect server");
    let port = listener.local_addr().unwrap().port();
    let base = format!("http://127.0.0.1:{port}/jellyfin");
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let followed_token = Arc::new(Mutex::new(None::<String>));
    let followed_token_c = Arc::clone(&followed_token);
    listener.set_nonblocking(true).unwrap();

    let handle = thread::spawn(move || {
        while !stop_c.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let Some((method, full_path, headers, _body)) =
                        read_http_request_with_headers(&mut stream)
                    else {
                        continue;
                    };
                    let path = full_path.split('?').next().unwrap_or(&full_path);
                    if method == "POST" && path == "/jellyfin/Users/AuthenticateByName" {
                        send_json(
                            &mut stream,
                            "200 OK",
                            r#"{"AccessToken":"tok-relative","User":{"Id":"u1","Name":"Marco"}}"#,
                        );
                    } else if method == "GET" && path == "/jellyfin/Users/u1/Views" {
                        send_redirect(&mut stream, "302 Found", "../../redirected/views");
                    } else if method == "GET" && path == "/jellyfin/redirected/views" {
                        *followed_token_c.lock().unwrap() =
                            raw_header_value(&headers, "x-emby-token");
                        send_json(
                            &mut stream,
                            "200 OK",
                            r#"{"Items":[{"Id":"v_movies","Name":"Film","CollectionType":"movies"}]}"#,
                        );
                    } else {
                        send_json(&mut stream, "404 Not Found", r#"{"error":"not found"}"#);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    let client = jellyfin_test_client(base);
    let manifest = client.fetch_manifest().expect("manifest through relative redirect");
    assert_eq!(manifest.catalogs.len(), 1);
    assert_eq!(manifest.catalogs[0].id, "v_movies");
    assert_eq!(
        followed_token.lock().unwrap().as_deref(),
        Some("tok-relative")
    );

    stop.store(true, Ordering::Relaxed);
    handle.join().unwrap();
}

#[test]
fn test_jellyfin_get_redirect_loop_stops_after_limit() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind redirect loop server");
    let port = listener.local_addr().unwrap().port();
    let base = format!("http://127.0.0.1:{port}/jellyfin");
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let views_requests = Arc::new(Mutex::new(0usize));
    let views_requests_c = Arc::clone(&views_requests);
    listener.set_nonblocking(true).unwrap();

    let handle = thread::spawn(move || {
        while !stop_c.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let Some((method, full_path, _body)) = read_http_request(&mut stream) else {
                        continue;
                    };
                    let path = full_path.split('?').next().unwrap_or(&full_path);
                    if method == "POST" && path == "/jellyfin/Users/AuthenticateByName" {
                        send_json(
                            &mut stream,
                            "200 OK",
                            r#"{"AccessToken":"tok-loop","User":{"Id":"u1","Name":"Marco"}}"#,
                        );
                    } else if method == "GET" && path == "/jellyfin/Users/u1/Views" {
                        *views_requests_c.lock().unwrap() += 1;
                        send_redirect(&mut stream, "302 Found", "/jellyfin/Users/u1/Views");
                    } else {
                        send_json(&mut stream, "404 Not Found", r#"{"error":"not found"}"#);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    let client = jellyfin_test_client(base);
    let err = client.fetch_manifest().expect_err("redirect loop must fail");
    assert_eq!(*views_requests.lock().unwrap(), 6);
    assert!(!err.contains(&port.to_string()), "error leaks the port: {err}");
    assert!(!err.contains("tok-loop"), "error leaks the token: {err}");
    assert!(!err.contains("demo_pass"), "error leaks the password: {err}");

    stop.store(true, Ordering::Relaxed);
    handle.join().unwrap();
}

#[test]
fn test_jellyfin_post_does_not_follow_redirect() {
    let trap = TcpListener::bind("127.0.0.1:0").expect("bind trap listener");
    trap.set_nonblocking(true).unwrap();
    let trap_addr = trap.local_addr().unwrap();
    let target = format!("http://{trap_addr}/steal");

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind redirecting post server");
    let port = listener.local_addr().unwrap().port();
    let base = format!("http://127.0.0.1:{port}/jellyfin");
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    listener.set_nonblocking(true).unwrap();

    let handle = thread::spawn(move || {
        while !stop_c.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let Some((method, full_path, _body)) = read_http_request(&mut stream) else {
                        continue;
                    };
                    let path = full_path.split('?').next().unwrap_or(&full_path);
                    if method == "POST" && path == "/jellyfin/Users/AuthenticateByName" {
                        send_redirect(&mut stream, "302 Found", &target);
                    } else {
                        send_json(&mut stream, "404 Not Found", r#"{"error":"not found"}"#);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    let client = jellyfin_test_client(base);
    let err = client
        .fetch_manifest()
        .expect_err("redirected POST must fail");
    assert!(err.contains("302"), "expected status error, got: {err}");
    assert!(!err.contains(&port.to_string()), "error leaks the port: {err}");
    assert!(!err.contains("demo_pass"), "error leaks the password: {err}");
    assert!(
        matches!(
            trap.accept(),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock
        ),
        "second listener must receive no connection"
    );

    stop.store(true, Ordering::Relaxed);
    handle.join().unwrap();
}

#[test]
fn test_jellyfin_redirect_body_is_drained_so_connection_is_reused() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind redirect keep-alive server");
    let port = listener.local_addr().unwrap().port();
    let base = format!("http://127.0.0.1:{port}/jellyfin");
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let accepts = Arc::new(AtomicUsize::new(0));
    let accepts_c = Arc::clone(&accepts);
    listener.set_nonblocking(true).unwrap();
    let png = streamfast::fixtures::encode_png_rgba(2, 2, &[255, 0, 0, 255].repeat(4));

    let handle = thread::spawn(move || {
        while !stop_c.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    accepts_c.fetch_add(1, Ordering::Relaxed);
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                    loop {
                        let Some((method, full_path, _body)) = read_http_request(&mut stream)
                        else {
                            break;
                        };
                        let path = full_path.split('?').next().unwrap_or(&full_path);
                        if method == "GET" && path == "/jellyfin/items/start" {
                            let body = b"moving along";
                            let head = format!(
                                "HTTP/1.1 302 Found\r\nLocation: /jellyfin/items/picture.png\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n",
                                body.len()
                            );
                            let _ = stream.write_all(head.as_bytes());
                            let _ = stream.write_all(body);
                        } else if method == "GET" && path == "/jellyfin/items/picture.png" {
                            let head = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\n\r\n",
                                png.len()
                            );
                            let _ = stream.write_all(head.as_bytes());
                            let _ = stream.write_all(&png);
                        } else {
                            let _ = stream.write_all(
                                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n",
                            );
                        }
                        let _ = stream.flush();
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    let client = jellyfin_test_client(base);
    let url = format!("http://127.0.0.1:{port}/jellyfin/items/start");
    let first = client.fetch_image(&url).expect("first image");
    let second = client.fetch_image(&url).expect("second image");
    assert_eq!((first.width, first.height), (2, 2));
    assert_eq!((second.width, second.height), (2, 2));
    assert_eq!(
        accepts.load(Ordering::Relaxed),
        1,
        "both image fetches must reuse one connection"
    );

    drop(client);
    stop.store(true, Ordering::Relaxed);
    handle.join().unwrap();
}

#[test]
fn test_jellyfin_get_follows_raw_utf8_location() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind utf8 location server");
    let port = listener.local_addr().unwrap().port();
    let base = format!("http://127.0.0.1:{port}/jellyfin");
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let followed = Arc::new(Mutex::new(false));
    let followed_c = Arc::clone(&followed);
    listener.set_nonblocking(true).unwrap();
    let png = streamfast::fixtures::encode_png_rgba(2, 2, &[255, 0, 0, 255].repeat(4));

    let handle = thread::spawn(move || {
        while !stop_c.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let Some((method, full_path, _body)) = read_http_request(&mut stream) else {
                        continue;
                    };
                    let path = full_path.split('?').next().unwrap_or(&full_path);
                    if method == "GET" && path == "/jellyfin/items/start" {
                        let resp = "HTTP/1.1 302 Found\r\nLocation: /jellyfin/items/caf\u{e9}.png\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = stream.write_all(resp.as_bytes());
                    } else if method == "GET" && path == "/jellyfin/items/caf%C3%A9.png" {
                        *followed_c.lock().unwrap() = true;
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            png.len()
                        );
                        let _ = stream.write_all(head.as_bytes());
                        let _ = stream.write_all(&png);
                    } else {
                        let _ = stream.write_all(
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    let client = jellyfin_test_client(base);
    let url = format!("http://127.0.0.1:{port}/jellyfin/items/start");
    let img = client
        .fetch_image(&url)
        .expect("raw utf8 Location must be followed");
    assert_eq!((img.width, img.height), (2, 2));
    assert!(*followed.lock().unwrap());

    stop.store(true, Ordering::Relaxed);
    handle.join().unwrap();
}

fn jf_addr(base: &str, id: &str, kind: &str, tag: Option<&str>, width: u32, quality: u32) -> String {
    match tag {
        Some(tag) => format!("{base}/Items/{id}/Images/{kind}?tag={tag}&maxWidth={width}&quality={quality}"),
        None => format!("{base}/Items/{id}/Images/{kind}?maxWidth={width}&quality={quality}"),
    }
}

const NO_VIEWS: &str = r#"{"Items":[]}"#;

#[test]
fn film_with_all_pictures_maps_poster_logo_backdrop_and_landscape_in_order() {
    let srv = ScriptedJellyfinServer::start(
        NO_VIEWS,
        r#"{"Items":[{
            "Id":"m1","Name":"Film","Type":"Movie",
            "ImageTags":{"Primary":"p","Logo":"l","Thumb":"t"},
            "BackdropImageTags":["b"],
            "ProviderIds":{"Imdb":"tt1","Tmdb":"11"}
        }]}"#,
    );
    let items = srv
        .client()
        .fetch_catalog("movie", "v_movies")
        .expect("fetch_catalog");
    assert_eq!(items.len(), 1);
    let item = &items[0];
    let base = &srv.base_url;
    assert_eq!(item.poster.as_deref(), Some(jf_addr(base, "m1", "Primary", Some("p"), 500, 78).as_str()));
    assert_eq!(item.logo.as_deref(), Some(jf_addr(base, "m1", "Logo", Some("l"), 500, 90).as_str()));
    assert_eq!(item.backdrop.as_deref(), Some(jf_addr(base, "m1", "Backdrop/0", Some("b"), 1280, 78).as_str()));
    assert_eq!(
        item.landscape,
        vec![
            jf_addr(base, "m1", "Thumb", Some("t"), 560, 85),
            jf_addr(base, "m1", "Backdrop/0", Some("b"), 560, 85),
        ]
    );
    assert_eq!(item.imdb_id.as_deref(), Some("tt1"));
    assert_eq!(item.tmdb_id.as_deref(), Some("11"));
}

#[test]
fn film_with_only_primary_has_no_logo_backdrop_or_landscape() {
    let srv = ScriptedJellyfinServer::start(
        NO_VIEWS,
        r#"{"Items":[{"Id":"m1","Name":"Film","Type":"Movie","ImageTags":{"Primary":"p"}}]}"#,
    );
    let items = srv
        .client()
        .fetch_catalog("movie", "v_movies")
        .expect("fetch_catalog");
    let item = &items[0];
    let base = &srv.base_url;
    assert_eq!(item.poster.as_deref(), Some(jf_addr(base, "m1", "Primary", Some("p"), 500, 78).as_str()));
    assert_eq!(item.logo, None);
    assert_eq!(item.backdrop, None);
    assert!(item.landscape.is_empty());
}

#[test]
fn film_with_only_backdrop_uses_it_for_landscape_and_untagged_poster() {
    let srv = ScriptedJellyfinServer::start(
        NO_VIEWS,
        r#"{"Items":[{"Id":"m1","Name":"Film","Type":"Movie","BackdropImageTags":["b"]}]}"#,
    );
    let items = srv
        .client()
        .fetch_catalog("movie", "v_movies")
        .expect("fetch_catalog");
    let item = &items[0];
    let base = &srv.base_url;
    assert_eq!(item.poster.as_deref(), Some(jf_addr(base, "m1", "Primary", None, 500, 78).as_str()));
    assert_eq!(item.logo, None);
    let backdrop = jf_addr(base, "m1", "Backdrop/0", Some("b"), 1280, 78);
    assert_eq!(item.backdrop.as_deref(), Some(backdrop.as_str()));
    assert_eq!(
        item.landscape,
        vec![jf_addr(base, "m1", "Backdrop/0", Some("b"), 560, 85)]
    );
}

#[test]
fn series_maps_pictures_like_a_film() {
    let srv = ScriptedJellyfinServer::start(
        NO_VIEWS,
        r#"{"Items":[{
            "Id":"s1","Name":"Serie","Type":"Series",
            "ImageTags":{"Primary":"p","Logo":"l","Thumb":"t"},
            "BackdropImageTags":["b"]
        }]}"#,
    );
    let items = srv
        .client()
        .fetch_catalog("series", "v_series")
        .expect("fetch_catalog");
    let item = &items[0];
    let base = &srv.base_url;
    assert_eq!(item.media_type, "series");
    assert_eq!(item.poster.as_deref(), Some(jf_addr(base, "s1", "Primary", Some("p"), 500, 78).as_str()));
    assert_eq!(item.logo.as_deref(), Some(jf_addr(base, "s1", "Logo", Some("l"), 500, 90).as_str()));
    assert_eq!(item.backdrop.as_deref(), Some(jf_addr(base, "s1", "Backdrop/0", Some("b"), 1280, 78).as_str()));
    assert_eq!(
        item.landscape,
        vec![
            jf_addr(base, "s1", "Thumb", Some("t"), 560, 85),
            jf_addr(base, "s1", "Backdrop/0", Some("b"), 560, 85),
        ]
    );
}

#[test]
fn resume_episode_with_all_pictures_uses_parent_ids_and_own_primary() {
    let srv = ScriptedJellyfinServer::start(
        NO_VIEWS,
        r#"{"Items":[{
            "Id":"e3","Name":"Ep","Type":"Episode","SeriesId":"s1","SeriesName":"Serie",
            "ImageTags":{"Primary":"p3"},"BackdropImageTags":[],
            "ParentLogoItemId":"s1","ParentLogoImageTag":"sl",
            "ParentThumbItemId":"s1","ParentThumbImageTag":"st",
            "ParentBackdropItemId":"s1","ParentBackdropImageTags":["sb"],
            "SeriesPrimaryImageTag":"sp",
            "ProviderIds":{"Imdb":"tt9","Tmdb":42}
        }]}"#,
    );
    let list = srv
        .client()
        .fetch_resume_list(None)
        .expect("fetch_resume_list");
    assert_eq!(list.items.len(), 1);
    let item = &list.items[0];
    let base = &srv.base_url;
    assert_eq!(item.poster.as_deref(), Some(jf_addr(base, "e3", "Primary", Some("p3"), 560, 85).as_str()));
    assert_eq!(item.logo.as_deref(), Some(jf_addr(base, "s1", "Logo", Some("sl"), 500, 90).as_str()));
    assert_eq!(item.backdrop.as_deref(), Some(jf_addr(base, "s1", "Backdrop/0", Some("sb"), 1280, 78).as_str()));
    assert_eq!(
        item.landscape,
        vec![
            jf_addr(base, "e3", "Primary", Some("p3"), 560, 85),
            jf_addr(base, "s1", "Thumb", Some("st"), 560, 85),
            jf_addr(base, "s1", "Backdrop/0", Some("sb"), 560, 85),
        ]
    );
    assert_eq!(item.imdb_id.as_deref(), Some("tt9"));
    assert_eq!(item.tmdb_id.as_deref(), Some("42"));
    assert!(!item
        .landscape
        .contains(&jf_addr(base, "s1", "Primary", Some("sp"), 560, 85)));
    assert!(!item.landscape.contains(&jf_addr(base, "e3", "Primary", Some("sp"), 560, 85)));
}

#[test]
fn resume_episode_without_own_picture_starts_with_untagged_primary_then_series_pictures() {
    let srv = ScriptedJellyfinServer::start(
        NO_VIEWS,
        r#"{"Items":[{
            "Id":"e4","Name":"Ep","Type":"Episode","SeriesId":"s1","SeriesName":"Serie",
            "ImageTags":{},"BackdropImageTags":[],
            "ParentLogoItemId":"s1","ParentLogoImageTag":"sl",
            "ParentThumbItemId":"s1","ParentThumbImageTag":"st",
            "ParentBackdropItemId":"s1","ParentBackdropImageTags":["sb"]
        }]}"#,
    );
    let list = srv
        .client()
        .fetch_resume_list(None)
        .expect("fetch_resume_list");
    let item = &list.items[0];
    let base = &srv.base_url;
    let still = jf_addr(base, "e4", "Primary", None, 560, 85);
    assert_eq!(item.poster.as_deref(), Some(still.as_str()));
    assert_eq!(item.logo.as_deref(), Some(jf_addr(base, "s1", "Logo", Some("sl"), 500, 90).as_str()));
    assert_eq!(item.backdrop.as_deref(), Some(jf_addr(base, "s1", "Backdrop/0", Some("sb"), 1280, 78).as_str()));
    assert_eq!(
        item.landscape,
        vec![
            still,
            jf_addr(base, "s1", "Thumb", Some("st"), 560, 85),
            jf_addr(base, "s1", "Backdrop/0", Some("sb"), 560, 85),
        ]
    );
}

#[test]
fn episode_parent_tags_without_parent_item_ids_use_series_id() {
    let srv = ScriptedJellyfinServer::start(
        NO_VIEWS,
        r#"{"Items":[{
            "Id":"e5","Name":"Ep","Type":"Episode","SeriesId":"s1","SeriesName":"Serie",
            "ImageTags":{"Primary":"p5"},"BackdropImageTags":[],
            "ParentLogoImageTag":"sl","ParentThumbImageTag":"st",
            "ParentBackdropImageTags":["sb"]
        }]}"#,
    );
    let list = srv
        .client()
        .fetch_resume_list(None)
        .expect("fetch_resume_list");
    let item = &list.items[0];
    let base = &srv.base_url;
    assert_eq!(item.poster.as_deref(), Some(jf_addr(base, "e5", "Primary", Some("p5"), 560, 85).as_str()));
    assert_eq!(item.logo.as_deref(), Some(jf_addr(base, "s1", "Logo", Some("sl"), 500, 90).as_str()));
    assert_eq!(item.backdrop.as_deref(), Some(jf_addr(base, "s1", "Backdrop/0", Some("sb"), 1280, 78).as_str()));
    assert_eq!(
        item.landscape,
        vec![
            jf_addr(base, "e5", "Primary", Some("p5"), 560, 85),
            jf_addr(base, "s1", "Thumb", Some("st"), 560, 85),
            jf_addr(base, "s1", "Backdrop/0", Some("sb"), 560, 85),
        ]
    );
}

#[test]
fn episode_without_any_parent_field_falls_back_to_own_pictures() {
    let srv = ScriptedJellyfinServer::start(
        NO_VIEWS,
        r#"{"Items":[{
            "Id":"e6","Name":"Ep","Type":"Episode","SeriesId":"s1","SeriesName":"Serie",
            "ImageTags":{"Primary":"p6","Logo":"el"},"BackdropImageTags":["eb"]
        }]}"#,
    );
    let list = srv
        .client()
        .fetch_resume_list(None)
        .expect("fetch_resume_list");
    let item = &list.items[0];
    let base = &srv.base_url;
    assert_eq!(item.poster.as_deref(), Some(jf_addr(base, "e6", "Primary", Some("p6"), 560, 85).as_str()));
    assert_eq!(item.logo.as_deref(), Some(jf_addr(base, "e6", "Logo", Some("el"), 500, 90).as_str()));
    assert_eq!(item.backdrop.as_deref(), Some(jf_addr(base, "e6", "Backdrop/0", Some("eb"), 1280, 78).as_str()));
    assert_eq!(
        item.landscape,
        vec![
            jf_addr(base, "e6", "Primary", Some("p6"), 560, 85),
            jf_addr(base, "e6", "Backdrop/0", Some("eb"), 560, 85),
        ]
    );
}

#[test]
fn resume_uses_560_poster_and_catalog_and_search_use_500() {
    let srv = ScriptedJellyfinServer::start(
        NO_VIEWS,
        r#"{"Items":[{"Id":"m1","Name":"Film","Type":"Movie","ImageTags":{"Primary":"p"}}]}"#,
    );
    let client = srv.client();
    let base = &srv.base_url;
    let catalog = client.fetch_catalog("movie", "v_movies").expect("catalog");
    assert_eq!(
        catalog[0].poster.as_deref(),
        Some(jf_addr(base, "m1", "Primary", Some("p"), 500, 78).as_str())
    );
    let search = client.search("Film", &[]).expect("search");
    assert_eq!(
        search[0].poster.as_deref(),
        Some(jf_addr(base, "m1", "Primary", Some("p"), 500, 78).as_str())
    );
    let resume = client.fetch_resume_list(None).expect("resume");
    assert_eq!(
        resume.items[0].poster.as_deref(),
        Some(jf_addr(base, "m1", "Primary", Some("p"), 560, 85).as_str())
    );
}

#[test]
fn jellyfin_items_keep_release_date_directors_and_series_end_across_lists() {
    let srv = ScriptedJellyfinServer::start(
        NO_VIEWS,
        r#"{"Items":[
            {"Id":"film1","Name":"Film Uno","Type":"Movie",
             "PremiereDate":"2026-12-01T00:00:00.000Z",
             "People":[
                {"Name":"Actor One","Type":"Actor"},
                {"Name":"Director One","Type":"Director"},
                {"Name":"Writer One","Type":"Writer"},
                {"Name":"Director Two","Type":"Director"},
                {"Name":"Untyped Person"}
             ]},
            {"Id":"series1","Name":"Serie Finita","Type":"Series","Status":"Ended"},
            {"Id":"series2","Name":"Serie In Corso","Type":"Series","Status":"Continuing"},
            {"Id":"series3","Name":"Serie Senza Stato","Type":"Series"}
        ]}"#,
    );
    let client = srv.client();
    let lists = vec![
        client.fetch_catalog("movie", "v_movies").expect("catalog"),
        client.search("x", &[]).expect("search"),
        client.fetch_resume_list(None).expect("resume").items,
    ];
    for items in lists {
        let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, vec!["film1", "series1", "series2", "series3"]);
        let film = &items[0];
        assert_eq!(film.release_date.as_deref(), Some("2026-12-01"));
        assert_eq!(
            film.directors,
            vec!["Director One".to_string(), "Director Two".to_string()]
        );
        assert_eq!(
            film.cast,
            vec!["Actor One".to_string(), "Untyped Person".to_string()]
        );
        assert!(!film.series_ended);
        assert!(items[1].series_ended);
        assert!(!items[2].series_ended);
        assert!(!items[3].series_ended);
    }
}

#[test]
fn movie_with_status_ended_is_not_a_finished_series() {
    let srv = ScriptedJellyfinServer::start(
        NO_VIEWS,
        r#"{"Items":[{"Id":"m1","Name":"Film","Type":"Movie","Status":"Ended"}]}"#,
    );
    let items = srv
        .client()
        .fetch_catalog("movie", "v_movies")
        .expect("catalog");
    assert_eq!(items.len(), 1);
    assert!(!items[0].series_ended);
}

#[test]
fn episode_premiere_date_is_not_the_title_release_date() {
    let srv = ScriptedJellyfinServer::start(
        NO_VIEWS,
        r#"{"Items":[{
            "Id":"e1","Name":"Episodio","Type":"Episode",
            "SeriesId":"s1","SeriesName":"Serie","ParentIndexNumber":1,"IndexNumber":1,
            "PremiereDate":"2026-12-01T00:00:00.000Z"
        }]}"#,
    );
    let resume = srv.client().fetch_resume_list(None).expect("resume");
    assert_eq!(resume.items.len(), 1);
    assert_eq!(resume.items[0].release_date, None);
}

#[test]
fn odd_metadata_shapes_lose_only_the_value_not_the_item() {
    let srv = ScriptedJellyfinServer::start(
        NO_VIEWS,
        r#"{"Items":[
            {"Id":"g1","Name":"Buono Prima","Type":"Movie","PremiereDate":"2026-12-01T00:00:00Z"},
            {"Id":"b1","Name":"Data Numero","Type":"Movie","PremiereDate":123},
            {"Id":"b2","Name":"Data Null","Type":"Movie","PremiereDate":null},
            {"Id":"b3","Name":"Data Vuota","Type":"Movie","PremiereDate":""},
            {"Id":"b4","Name":"Data Boh","Type":"Movie","PremiereDate":"boh"},
            {"Id":"b5","Name":"Data Impossibile","Type":"Movie","PremiereDate":"2026-02-30T00:00:00Z"},
            {"Id":"b6","Name":"Data Corta","Type":"Movie","PremiereDate":"2026-12"},
            {"Id":"b7","Name":"Data Non Ascii","Type":"Movie","PremiereDate":"2026-12-0ééé"},
            {"Id":"b8","Name":"Stato Numero","Type":"Series","Status":7},
            {"Id":"b9","Name":"Stato Oggetto","Type":"Series","Status":{"Name":"Ended"}},
            {"Id":"b10","Name":"Persone Stringa","Type":"Movie","People":"x"},
            {"Id":"b11","Name":"Regista Vuoto","Type":"Movie",
             "People":[{"Name":"   ","Type":"Director"},{"Name":"","Type":"Director"}]},
            {"Id":"g2","Name":"Buono Dopo","Type":"Movie","PremiereDate":"2026-06-15T00:00:00Z"}
        ]}"#,
    );
    let items = srv
        .client()
        .fetch_catalog("movie", "v_movies")
        .expect("catalog");
    let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "g1", "b1", "b2", "b3", "b4", "b5", "b6", "b7", "b8", "b9", "b10", "b11",
            "g2"
        ]
    );
    assert_eq!(items[0].release_date.as_deref(), Some("2026-12-01"));
    for item in &items[1..8] {
        assert_eq!(item.release_date, None, "{}", item.name);
    }
    assert!(!items[8].series_ended);
    assert!(!items[9].series_ended);
    assert!(items[10].cast.is_empty());
    assert!(items[10].directors.is_empty());
    assert!(items[11].cast.is_empty());
    assert!(items[11].directors.is_empty());
    assert_eq!(items[12].release_date.as_deref(), Some("2026-06-15"));
}

#[test]
fn unexpected_shapes_lose_only_the_field_not_the_item() {
    let srv = ScriptedJellyfinServer::start(
        NO_VIEWS,
        r#"{"Items":[
            {"Id":"a1","Name":"Primo","Type":"Movie","ImageTags":{"Primary":"pa"},"ProviderIds":{"Imdb":"tt1"}},
            {"Id":"a2","Name":"Cattivo","Type":"Movie",
             "ImageTags":[],"BackdropImageTags":null,"ParentLogoImageTag":5,
             "ParentBackdropImageTags":"x","ProviderIds":"x","People":null,
             "Genres":3,"UserData":[],"CommunityRating":"x","ProductionYear":"x"},
            {"Id":"a3","Name":"Terzo","Type":"Movie","ImageTags":{"Primary":"pc"}}
        ]}"#,
    );
    let items = srv
        .client()
        .fetch_catalog("movie", "v_movies")
        .expect("fetch_catalog");
    assert_eq!(items.len(), 3);
    let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, vec!["a1", "a2", "a3"]);
    let base = &srv.base_url;
    assert_eq!(items[0].poster.as_deref(), Some(jf_addr(base, "a1", "Primary", Some("pa"), 500, 78).as_str()));
    assert_eq!(items[0].imdb_id.as_deref(), Some("tt1"));
    let bad = &items[1];
    assert_eq!(bad.name, "Cattivo");
    assert_eq!(bad.media_type, "movie");
    assert_eq!(bad.poster.as_deref(), Some(jf_addr(base, "a2", "Primary", None, 500, 78).as_str()));
    assert_eq!(bad.logo, None);
    assert_eq!(bad.backdrop, None);
    assert!(bad.landscape.is_empty());
    assert_eq!(bad.imdb_rating, None);
    assert_eq!(bad.release_info, None);
    assert!(bad.genres.is_empty());
    assert!(bad.cast.is_empty());
    assert_eq!(bad.imdb_id, None);
    assert_eq!(bad.tmdb_id, None);
    assert_eq!(items[2].poster.as_deref(), Some(jf_addr(base, "a3", "Primary", Some("pc"), 500, 78).as_str()));
}

#[test]
fn item_without_usable_id_is_skipped_and_others_stay() {
    let srv = ScriptedJellyfinServer::start(
        NO_VIEWS,
        r#"{"Items":[
            {"Id":"a1","Name":"Primo","Type":"Movie"},
            {"Name":"Senza id","Type":"Movie"},
            {"Id":7,"Name":"Id numerico","Type":"Movie"},
            {"Id":"a3","Name":"Terzo","Type":"Movie"}
        ]}"#,
    );
    let items = srv
        .client()
        .fetch_catalog("movie", "v_movies")
        .expect("fetch_catalog");
    let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, vec!["a1", "a3"]);
}

#[test]
fn provider_ids_number_is_read_as_text_and_other_shapes_are_none() {
    let srv = ScriptedJellyfinServer::start(
        NO_VIEWS,
        r#"{"Items":[
            {"Id":"p1","Name":"Numero","Type":"Movie","ProviderIds":{"Imdb":"tt1","Tmdb":42}},
            {"Id":"p2","Name":"Forme","Type":"Movie","ProviderIds":{"Imdb":true,"Tmdb":null}},
            {"Id":"p3","Name":"Vuoti","Type":"Movie","ProviderIds":{"Imdb":"","Tmdb":""}}
        ]}"#,
    );
    let items = srv
        .client()
        .fetch_catalog("movie", "v_movies")
        .expect("fetch_catalog");
    assert_eq!(items[0].imdb_id.as_deref(), Some("tt1"));
    assert_eq!(items[0].tmdb_id.as_deref(), Some("42"));
    assert_eq!(items[1].imdb_id, None);
    assert_eq!(items[1].tmdb_id, None);
    assert_eq!(items[2].imdb_id, None);
    assert_eq!(items[2].tmdb_id, None);
}

#[test]
fn items_that_is_not_an_array_stays_an_error() {
    let srv = ScriptedJellyfinServer::start(NO_VIEWS, r#"{"Items":{}}"#);
    let res = srv.client().fetch_catalog("movie", "v_movies");
    assert!(res.is_err());
}
