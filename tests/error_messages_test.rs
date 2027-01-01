use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use streamfast::aiostreams::{percent_encode, AioStreamsClient};
use streamfast::types::{AioConfig, CatalogRef, Season};

const UUID: &str = "uuid-segreto/1";
const PASSWORD: &str = "pass segreta&9";

fn config(base_url: String) -> AioConfig {
    AioConfig {
        base_url,
        uuid: UUID.to_string(),
        password: PASSWORD.to_string(),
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
    }
}

fn stremio_client(addr: SocketAddr) -> AioStreamsClient {
    AioStreamsClient::new(config(format!("http://{addr}")))
}

fn jellyfin_client(addr: SocketAddr) -> AioStreamsClient {
    AioStreamsClient::new(config(format!("http://{addr}/jellyfin")))
}

fn serve_raw(respond: impl Fn(&str) -> Vec<u8> + Send + 'static) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("local addr");
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else {
                break;
            };
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
            let Ok(read_half) = stream.try_clone() else {
                continue;
            };
            let mut reader = BufReader::new(read_half);
            let mut req_line = String::new();
            if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
                continue;
            }
            let mut content_length = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(':') {
                    if name.eq_ignore_ascii_case("content-length") {
                        content_length = value.trim().parse().unwrap_or(0);
                    }
                }
            }
            if content_length > 0 {
                let mut body = vec![0u8; content_length];
                let _ = reader.read_exact(&mut body);
            }
            let path = req_line.split_whitespace().nth(1).unwrap_or("/");
            let response = respond(path);
            let _ = stream.write_all(&response);
            let _ = stream.flush();
        }
    });
    addr
}

fn serve(respond: impl Fn(&str) -> (&'static str, String) + Send + 'static) -> SocketAddr {
    serve_raw(move |path| {
        let (status, body) = respond(path);
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    })
}

fn stremio_errors(client: &AioStreamsClient) -> Vec<(&'static str, String)> {
    let catalogs = vec![CatalogRef {
        media_type: "movie".to_string(),
        id: "top".to_string(),
        name: "Top".to_string(),
    }];
    let season = Season {
        id: "s1".to_string(),
        number: 1,
        name: "Stagione 1".to_string(),
    };
    thread::scope(|scope| {
        let profiles = scope.spawn(|| {
            (
                "fetch_profiles",
                client.fetch_profiles().expect_err("fetch_profiles must fail"),
            )
        });
        let manifest = scope.spawn(|| {
            (
                "fetch_manifest",
                client.fetch_manifest().expect_err("fetch_manifest must fail"),
            )
        });
        let catalog = scope.spawn(|| {
            (
                "fetch_catalog",
                client.fetch_catalog("movie", "cat").expect_err("fetch_catalog must fail"),
            )
        });
        let search = scope.spawn(|| {
            (
                "search",
                client.search("q", &catalogs).expect_err("search must fail"),
            )
        });
        let seasons = scope.spawn(|| {
            (
                "fetch_seasons",
                client.fetch_seasons("tt1").expect_err("fetch_seasons must fail"),
            )
        });
        let episodes = scope.spawn(|| {
            (
                "fetch_episodes",
                client
                    .fetch_episodes("tt1", &season)
                    .expect_err("fetch_episodes must fail"),
            )
        });
        let streams = scope.spawn(|| {
            (
                "fetch_streams",
                client.fetch_streams("movie", "tt1").expect_err("fetch_streams must fail"),
            )
        });
        vec![
            profiles.join().expect("join"),
            manifest.join().expect("join"),
            catalog.join().expect("join"),
            search.join().expect("join"),
            seasons.join().expect("join"),
            episodes.join().expect("join"),
            streams.join().expect("join"),
        ]
    })
}

fn jellyfin_errors(client: &AioStreamsClient) -> Vec<(&'static str, String)> {
    let catalogs = vec![CatalogRef {
        media_type: "movie".to_string(),
        id: "top".to_string(),
        name: "Top".to_string(),
    }];
    let season = Season {
        id: "s1".to_string(),
        number: 1,
        name: "Stagione 1".to_string(),
    };
    thread::scope(|scope| {
        let manifest = scope.spawn(|| {
            (
                "fetch_manifest",
                client.fetch_manifest().expect_err("fetch_manifest must fail"),
            )
        });
        let catalog = scope.spawn(|| {
            (
                "fetch_catalog",
                client.fetch_catalog("movie", "cat").expect_err("fetch_catalog must fail"),
            )
        });
        let search = scope.spawn(|| {
            (
                "search",
                client.search("q", &catalogs).expect_err("search must fail"),
            )
        });
        let resume = scope.spawn(|| {
            (
                "fetch_continue_watching",
                client
                    .fetch_continue_watching(None)
                    .expect_err("fetch_continue_watching must fail"),
            )
        });
        let seasons = scope.spawn(|| {
            (
                "fetch_seasons",
                client.fetch_seasons("s1").expect_err("fetch_seasons must fail"),
            )
        });
        let episodes = scope.spawn(|| {
            (
                "fetch_episodes",
                client
                    .fetch_episodes("s1", &season)
                    .expect_err("fetch_episodes must fail"),
            )
        });
        let streams = scope.spawn(|| {
            (
                "fetch_streams",
                client.fetch_streams("movie", "i1").expect_err("fetch_streams must fail"),
            )
        });
        vec![
            manifest.join().expect("join"),
            catalog.join().expect("join"),
            search.join().expect("join"),
            resume.join().expect("join"),
            seasons.join().expect("join"),
            episodes.join().expect("join"),
            streams.join().expect("join"),
        ]
    })
}

fn jellyfin_action_errors(client: &AioStreamsClient) -> Vec<(&'static str, String)> {
    thread::scope(|scope| {
        let favorite = scope.spawn(|| {
            (
                "set_favorite",
                client.set_favorite(None, "item", true).expect_err("set_favorite must fail"),
            )
        });
        let played = scope.spawn(|| {
            (
                "set_played",
                client.set_played(None, "item", true).expect_err("set_played must fail"),
            )
        });
        let likes = scope.spawn(|| {
            (
                "set_rating_likes(Some(true))",
                client
                    .set_rating_likes(None, "item", Some(true))
                    .expect_err("set_rating_likes(Some) must fail"),
            )
        });
        let no_likes = scope.spawn(|| {
            (
                "set_rating_likes(None)",
                client
                    .set_rating_likes(None, "item", None)
                    .expect_err("set_rating_likes(None) must fail"),
            )
        });
        let resume = scope.spawn(|| {
            (
                "remove_from_continue_watching",
                client
                    .remove_from_continue_watching(None, "item")
                    .expect_err("remove_from_continue_watching must fail"),
            )
        });
        let started = scope.spawn(|| {
            (
                "report_playback_started",
                client
                    .report_playback_started("item", 10.0, 100.0)
                    .expect_err("report_playback_started must fail"),
            )
        });
        let progress = scope.spawn(|| {
            (
                "report_playback_progress",
                client
                    .report_playback_progress("item", 20.0, 100.0, false)
                    .expect_err("report_playback_progress must fail"),
            )
        });
        vec![
            favorite.join().expect("join"),
            played.join().expect("join"),
            likes.join().expect("join"),
            no_likes.join().expect("join"),
            resume.join().expect("join"),
            started.join().expect("join"),
            progress.join().expect("join"),
        ]
    })
}

fn check(errors: &[(&'static str, String)], addr: SocketAddr, expected: &str) {
    assert!(!errors.is_empty(), "expected at least one error");
    let forbidden = [
        "127.0.0.1".to_string(),
        addr.port().to_string(),
        "http".to_string(),
        UUID.to_string(),
        PASSWORD.to_string(),
        percent_encode(UUID),
        percent_encode(PASSWORD),
    ];
    for (label, msg) in errors {
        assert_eq!(msg, expected, "{label}: unexpected message");
        for needle in &forbidden {
            assert!(
                !msg.contains(needle),
                "{label}: message leaks {needle:?}: {msg:?}"
            );
        }
    }
}

fn failure_server(status: &'static str, login_ok: bool, json_string_body: bool) -> SocketAddr {
    let cell = Arc::new(OnceLock::new());
    let cell_in = cell.clone();
    let addr = serve(move |path| {
        let addr = cell_in.get().copied().expect("server address set");
        if login_ok && path.ends_with("/Users/AuthenticateByName") {
            (
                "200 OK",
                r#"{"AccessToken":"tok","User":{"Id":"u1","Name":"Prova"}}"#.to_string(),
            )
        } else if json_string_body {
            ("200 OK", format!("\"{addr} {UUID} {PASSWORD}\""))
        } else {
            (status, format!("{addr} {UUID} {PASSWORD}"))
        }
    });
    cell.set(addr).unwrap();
    addr
}

#[test]
fn test_server_down_gives_an_italian_message_without_secrets() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().unwrap();
    drop(listener);

    let stremio = stremio_client(addr);
    let jellyfin = jellyfin_client(addr);
    let errors = thread::scope(|scope| {
        let stremio_handle = scope.spawn(|| stremio_errors(&stremio));
        let jellyfin_handle = scope.spawn(|| jellyfin_errors(&jellyfin));
        let actions_handle = scope.spawn(|| jellyfin_action_errors(&jellyfin));
        let profiles_handle = scope.spawn(|| {
            vec![(
                "fetch_profiles",
                jellyfin
                    .fetch_profiles()
                    .expect_err("jellyfin fetch_profiles must fail"),
            )]
        });
        let mut errors = stremio_handle.join().expect("join");
        errors.extend(jellyfin_handle.join().expect("join"));
        errors.extend(actions_handle.join().expect("join"));
        errors.extend(profiles_handle.join().expect("join"));
        errors
    });
    check(
        &errors,
        addr,
        "Il server non risponde. Controlla l'indirizzo, la connessione e che il server sia acceso.",
    );
}

#[test]
fn test_code_500_gives_an_italian_message_without_secrets() {
    let addr = failure_server("500 Internal Server Error", true, false);
    let stremio = stremio_client(addr);
    let jellyfin = jellyfin_client(addr);

    let mut errors = stremio_errors(&stremio);
    errors.extend(jellyfin_errors(&jellyfin));
    errors.extend(jellyfin_action_errors(&jellyfin));
    check(
        &errors,
        addr,
        "Il server ha un problema (codice 500). Riprova tra poco.",
    );
}

#[test]
fn test_access_refused_gives_an_italian_message_without_secrets() {
    for (status, expected) in [
        (
            "401 Unauthorized",
            "Accesso rifiutato dal server (codice 401). Controlla UUID e password.",
        ),
        (
            "403 Forbidden",
            "Accesso rifiutato dal server (codice 403). Controlla UUID e password.",
        ),
    ] {
        let addr = failure_server(status, true, false);
        let stremio = stremio_client(addr);
        let jellyfin = jellyfin_client(addr);

        let mut errors = stremio_errors(&stremio);
        errors.extend(jellyfin_errors(&jellyfin));
        errors.extend(jellyfin_action_errors(&jellyfin));
        check(&errors, addr, expected);
    }

    let addr = failure_server("401 Unauthorized", false, false);
    let jellyfin = jellyfin_client(addr);
    let err = jellyfin
        .fetch_manifest()
        .expect_err("jellyfin login 401 must fail");
    check(
        &[("fetch_manifest", err)],
        addr,
        "Accesso rifiutato dal server (codice 401). Controlla UUID e password.",
    );
}

#[test]
fn test_unreadable_answer_gives_an_italian_message_without_secrets() {
    let addr = failure_server("200 OK", true, true);
    let stremio = stremio_client(addr);
    let jellyfin = jellyfin_client(addr);

    let mut errors = stremio_errors(&stremio);
    errors.extend(jellyfin_errors(&jellyfin));
    check(
        &errors,
        addr,
        "Il server ha dato una risposta illeggibile.",
    );

    let addr = failure_server("200 OK", false, true);
    let jellyfin = jellyfin_client(addr);
    let err = jellyfin
        .fetch_manifest()
        .expect_err("unreadable jellyfin login must fail");
    check(
        &[("fetch_manifest", err)],
        addr,
        "Il server ha dato una risposta illeggibile.",
    );
}

#[test]
fn test_error_field_of_the_server_is_not_copied() {
    let cell = Arc::new(OnceLock::new());
    let cell_in = cell.clone();
    let addr = serve(move |path| {
        let addr = cell_in.get().copied().expect("server address set");
        assert!(path.ends_with("/api/v1/profiles"), "unexpected path {path}");
        (
            "200 OK",
            format!(
                "{{\"success\":false,\"error\":{{\"message\":\"{addr} {UUID} {PASSWORD}\"}}}}"
            ),
        )
    });
    cell.set(addr).unwrap();

    let client = stremio_client(addr);
    let err = client
        .fetch_profiles()
        .expect_err("profiles with success=false must fail");
    check(
        &[("fetch_profiles", err)],
        addr,
        "Il server ha rifiutato la richiesta.",
    );
}

#[test]
fn test_fallback_profile_reports_one_cause() {
    for (user_status, manifest_status, expected) in [
        (
            "404 Not Found",
            "401 Unauthorized",
            "Accesso rifiutato dal server (codice 401). Controlla UUID e password.",
        ),
        (
            "500 Internal Server Error",
            "401 Unauthorized",
            "Il server ha un problema (codice 500). Riprova tra poco.",
        ),
    ] {
        let cell = Arc::new(OnceLock::new());
        let cell_in = cell.clone();
        let addr = serve(move |path| {
            let addr = cell_in.get().copied().expect("server address set");
            let body = format!("{addr} {UUID} {PASSWORD}");
            if path.ends_with("/api/v1/profiles") {
                ("404 Not Found", body)
            } else if path.ends_with("/api/v1/user") {
                (user_status, body)
            } else if path.ends_with("/manifest.json") {
                (manifest_status, body)
            } else {
                ("500 Internal Server Error", body)
            }
        });
        cell.set(addr).unwrap();

        let client = stremio_client(addr);
        let err = client
            .fetch_profiles()
            .expect_err("fallback profile must fail");
        check(&[("fetch_profiles", err)], addr, expected);
    }
}

#[test]
fn test_progress_report_timeout_gives_an_italian_message_without_address() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("local addr");
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else {
                break;
            };
            let Ok(read_half) = stream.try_clone() else {
                continue;
            };
            let mut reader = BufReader::new(read_half);
            let mut req_line = String::new();
            if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
                continue;
            }
            let path = req_line
                .split_whitespace()
                .nth(1)
                .unwrap_or("/")
                .to_string();
            let mut content_length = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(':') {
                    if name.eq_ignore_ascii_case("content-length") {
                        content_length = value.trim().parse().unwrap_or(0);
                    }
                }
            }
            if content_length > 0 {
                let mut body = vec![0u8; content_length];
                let _ = reader.read_exact(&mut body);
            }
            if path.ends_with("/Users/AuthenticateByName") {
                let body = r#"{"AccessToken":"tok","User":{"Id":"u1","Name":"Prova"}}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            } else {
                // Accept the request and never answer until the client gives up.
                let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                let mut buf = [0u8; 64];
                while matches!(stream.read(&mut buf), Ok(n) if n > 0) {}
            }
        }
    });

    let client = jellyfin_client(addr);
    let start = Instant::now();
    let err = client
        .report_playback_progress("item", 10.0, 100.0, true)
        .expect_err("progress report must time out");
    let elapsed = start.elapsed();
    assert!(elapsed < Duration::from_secs(7), "took {elapsed:?}");
    check(
        &[("report_playback_progress", err)],
        addr,
        "Il server non risponde. Controlla l'indirizzo, la connessione e che il server sia acceso.",
    );
}

#[test]
fn test_interrupted_answer_gives_an_italian_message_without_secrets() {
    let cell = Arc::new(OnceLock::new());
    let cell_in = cell.clone();
    let addr = serve_raw(move |path| {
        let addr = cell_in.get().copied().expect("server address set");
        assert!(path.ends_with("/manifest.json"), "unexpected path {path}");
        let body = format!("{{\"id\":\"{addr} {UUID} {PASSWORD}\"");
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len() + 100
        );
        let mut out = header.into_bytes();
        out.extend_from_slice(body.as_bytes());
        out
    });
    cell.set(addr).unwrap();

    let client = stremio_client(addr);
    let err = client
        .fetch_manifest()
        .expect_err("interrupted manifest must fail");
    check(
        &[("fetch_manifest", err)],
        addr,
        "La risposta del server si è interrotta. Riprova.",
    );
}
