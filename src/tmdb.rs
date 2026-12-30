use std::fmt;

#[derive(Clone, PartialEq, Eq)]
pub struct TmdbKey {
    api_key: Option<String>,
    access_token: Option<String>,
}

impl TmdbKey {
    pub fn api_key(&self) -> Option<&str> {
        self.api_key.as_deref()
    }

    pub fn access_token(&self) -> Option<&str> {
        self.access_token.as_deref()
    }
}

impl fmt::Debug for TmdbKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TmdbKey(..)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TmdbKeyState {
    NotRead,
    Present(TmdbKey),
    Missing,
    Unreadable,
}

pub fn from_user_answer(body: &[u8]) -> TmdbKeyState {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) else {
        return TmdbKeyState::Unreadable;
    };
    let Some(root) = value.as_object() else {
        return TmdbKeyState::Unreadable;
    };
    if root.get("success").and_then(|v| v.as_bool()) == Some(false) {
        return TmdbKeyState::Unreadable;
    }
    let Some(user_data) = root
        .get("data")
        .and_then(|d| d.as_object())
        .and_then(|d| d.get("userData"))
        .and_then(|u| u.as_object())
    else {
        return TmdbKeyState::Unreadable;
    };
    let field = |name: &str| -> Option<String> {
        user_data
            .get(name)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let api_key = field("tmdbApiKey");
    let access_token = field("tmdbAccessToken");
    if api_key.is_none() && access_token.is_none() {
        TmdbKeyState::Missing
    } else {
        TmdbKeyState::Present(TmdbKey {
            api_key,
            access_token,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::thread;
    use std::time::{Duration, Instant};

    use crate::aiostreams::AioStreamsClient;
    use crate::mock_jellyfin::{
        MockJellyfinServer, TmdbKeys, MOCK_TMDB_ACCESS_TOKEN, MOCK_TMDB_API_KEY,
    };
    use crate::types::AioConfig;

    fn parse(body: &str) -> TmdbKeyState {
        from_user_answer(body.as_bytes())
    }

    fn present_parts(state: &TmdbKeyState) -> (Option<&str>, Option<&str>) {
        match state {
            TmdbKeyState::Present(key) => (key.api_key(), key.access_token()),
            other => panic!("expected Present, got {other:?}"),
        }
    }

    #[test]
    fn parses_only_key_token_both() {
        let key = parse(r#"{"success":true,"data":{"userData":{"tmdbApiKey":"  key-1  "}}}"#);
        assert_eq!(present_parts(&key), (Some("key-1"), None));

        let token =
            parse(r#"{"success":true,"data":{"userData":{"tmdbAccessToken":" token-1 "}}}"#);
        assert_eq!(present_parts(&token), (None, Some("token-1")));

        let both = parse(
            r#"{"success":true,"data":{"userData":{"tmdbApiKey":"key-2","tmdbAccessToken":"token-2"}}}"#,
        );
        assert_eq!(present_parts(&both), (Some("key-2"), Some("token-2")));
    }

    #[test]
    fn missing_when_user_data_has_no_usable_key() {
        assert_eq!(parse(r#"{"success":true,"data":{"userData":{}}}"#), TmdbKeyState::Missing);
        assert_eq!(
            parse(r#"{"success":true,"data":{"userData":{"uuid":"u","name":"n"}}}"#),
            TmdbKeyState::Missing
        );
        assert_eq!(
            parse(r#"{"success":true,"data":{"userData":{"tmdbApiKey":"","tmdbAccessToken":"   "}}}"#),
            TmdbKeyState::Missing
        );
        assert_eq!(
            parse(r#"{"data":{"userData":{"tmdbApiKey":42,"tmdbAccessToken":null}}}"#),
            TmdbKeyState::Missing
        );
    }

    #[test]
    fn ignores_keys_outside_user_data() {
        assert_eq!(
            parse(r#"{"data":{"tmdbApiKey":"stray"}}"#),
            TmdbKeyState::Unreadable
        );
        assert_eq!(
            parse(r#"{"data":{"tmdbApiKey":"stray","userData":{}}}"#),
            TmdbKeyState::Missing
        );
        assert_eq!(
            parse(r#"{"tmdbApiKey":"stray","tmdbAccessToken":"stray","data":{"userData":{}}}"#),
            TmdbKeyState::Missing
        );
        assert_eq!(
            parse(r#"{"tmdbApiKey":"stray","data":{"userData":{"tmdbApiKey":""}}}"#),
            TmdbKeyState::Missing
        );
    }

    #[test]
    fn unreadable_when_shape_is_wrong_or_success_false() {
        for body in [
            "not json",
            "null",
            "[]",
            "{}",
            r#"{"data":"text"}"#,
            r#"{"data":{"userData":"text"}}"#,
            r#"{"data":{"userData":null}}"#,
            r#"{"data":{"userData":[]}}"#,
            r#"{"success":false,"data":{"userData":{"tmdbApiKey":"k"}}}"#,
            r#"{"success":false,"data":null}"#,
        ] {
            assert_eq!(parse(body), TmdbKeyState::Unreadable, "body: {body}");
        }
    }

    #[test]
    fn debug_never_prints_the_key() {
        let state = parse(
            r#"{"data":{"userData":{"tmdbApiKey":"invented-key-123","tmdbAccessToken":"invented-token-456"}}}"#,
        );
        let TmdbKeyState::Present(key) = &state else {
            panic!("expected Present");
        };
        assert_eq!(format!("{key:?}"), "TmdbKey(..)");
        let shown = format!("{state:?}");
        assert_eq!(shown, "Present(TmdbKey(..))");
        assert!(!shown.contains("invented-key-123"));
        assert!(!shown.contains("invented-token-456"));
    }

    fn client_config(base_url: String, uuid: &str, password: &str) -> AioConfig {
        AioConfig {
            base_url,
            uuid: uuid.to_string(),
            password: password.to_string(),
            active_profile_id: None,
            default_audio_lang: None,
            default_sub_lang: None,
            auto_play_first_stream: false,
            top10_mode: None,
            top10_catalog_ids: Vec::new(),
            default_volume: None,
            poster_labels_enabled: None,
        }
    }

    fn read_request_path(stream: &mut TcpStream) -> String {
        let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));
        let mut first = String::new();
        let _ = reader.read_line(&mut first);
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                break;
            }
        }
        first.split_whitespace().nth(1).unwrap_or("").to_string()
    }

    fn serve_once(status: &'static str, body: &'static str) -> (SocketAddr, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind listener");
        let addr = listener.local_addr().expect("local addr");
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let path = read_request_path(&mut stream);
            assert_eq!(path, "/api/v1/user");
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });
        (addr, handle)
    }

    fn fetch_from(addr: SocketAddr, uuid: &str, password: &str) -> TmdbKeyState {
        let client = AioStreamsClient::new(client_config(
            format!("http://{addr}"),
            uuid,
            password,
        ));
        client.fetch_tmdb_key()
    }

    #[test]
    fn client_against_mock_jellyfin_key_modes() {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        for (keys, expected) in [
            (TmdbKeys::None, TmdbKeyState::Missing),
            (
                TmdbKeys::ApiKey,
                TmdbKeyState::Present(TmdbKey {
                    api_key: Some(MOCK_TMDB_API_KEY.to_string()),
                    access_token: None,
                }),
            ),
            (
                TmdbKeys::AccessToken,
                TmdbKeyState::Present(TmdbKey {
                    api_key: None,
                    access_token: Some(MOCK_TMDB_ACCESS_TOKEN.to_string()),
                }),
            ),
            (
                TmdbKeys::Both,
                TmdbKeyState::Present(TmdbKey {
                    api_key: Some(MOCK_TMDB_API_KEY.to_string()),
                    access_token: Some(MOCK_TMDB_ACCESS_TOKEN.to_string()),
                }),
            ),
        ] {
            server.set_tmdb_keys(keys);
            let client = AioStreamsClient::new(server.default_config());
            assert_eq!(client.fetch_tmdb_key(), expected, "mode {keys:?}");
        }
    }

    #[test]
    fn client_wrong_password_is_unreadable() {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        server.set_tmdb_keys(TmdbKeys::Both);
        let mut cfg = server.default_config();
        cfg.password = "wrong-password".to_string();
        let client = AioStreamsClient::new(cfg);
        assert_eq!(client.fetch_tmdb_key(), TmdbKeyState::Unreadable);
    }

    #[test]
    fn client_http_errors_are_unreadable() {
        let (addr, handle) = serve_once("404 Not Found", r#"{"success":false}"#);
        assert_eq!(fetch_from(addr, "u", "p"), TmdbKeyState::Unreadable);
        handle.join().expect("404 listener");

        let (addr, handle) = serve_once("500 Internal Server Error", "server error");
        assert_eq!(fetch_from(addr, "u", "p"), TmdbKeyState::Unreadable);
        handle.join().expect("500 listener");
    }

    #[test]
    fn client_does_not_follow_redirect() {
        let trap = TcpListener::bind("127.0.0.1:0").expect("bind trap");
        trap.set_nonblocking(true).unwrap();
        let trap_addr = trap.local_addr().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind redirector");
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let path = read_request_path(&mut stream);
            assert_eq!(path, "/api/v1/user");
            let response = format!(
                "HTTP/1.1 302 Found\r\nLocation: http://{trap_addr}/steal\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });
        assert_eq!(
            fetch_from(addr, "u", "p"),
            TmdbKeyState::Unreadable
        );
        handle.join().expect("redirect listener");
        thread::sleep(Duration::from_millis(50));
        assert!(
            matches!(trap.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock),
            "redirect target must receive no request"
        );
    }

    #[test]
    fn client_connection_refused_is_unreadable() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("local addr");
        drop(listener);
        let start = Instant::now();
        assert_eq!(fetch_from(addr, "u", "p"), TmdbKeyState::Unreadable);
        assert!(start.elapsed() < Duration::from_secs(7), "refused took too long");
    }

    #[test]
    fn client_garbage_answer_is_unreadable() {
        let (addr, handle) = serve_once("200 OK", "not json at all");
        assert_eq!(fetch_from(addr, "u", "p"), TmdbKeyState::Unreadable);
        handle.join().expect("garbage listener");
    }
}
