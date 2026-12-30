use std::borrow::Cow;

use ureq::http::Uri;

fn default_port(uri: &Uri) -> Option<u16> {
    if let Some(port) = uri.port_u16() {
        return Some(port);
    }
    match uri.scheme_str() {
        Some(s) if s.eq_ignore_ascii_case("http") => Some(80),
        Some(s) if s.eq_ignore_ascii_case("https") => Some(443),
        _ => None,
    }
}

/// Same scheme, host and port; unparseable or host-less addresses never match.
pub fn same_origin(a: &str, b: &str) -> bool {
    let (Ok(ua), Ok(ub)) = (a.parse::<Uri>(), b.parse::<Uri>()) else {
        return false;
    };
    let (Some(sa), Some(sb)) = (ua.scheme_str(), ub.scheme_str()) else {
        return false;
    };
    let (Some(ha), Some(hb)) = (ua.host(), ub.host()) else {
        return false;
    };
    if ha.is_empty() || hb.is_empty() {
        return false;
    }
    sa.eq_ignore_ascii_case(sb)
        && ha.eq_ignore_ascii_case(hb)
        && default_port(&ua) == default_port(&ub)
}

/// Like ureq's redirect handling: escape raw bytes but leave existing escapes alone.
fn encode_location(location: &str) -> Cow<'_, str> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let needs_escape = |b: u8| matches!(b, b' ' | b'"' | b'<' | b'>' | b'`' | 0x80..);
    let count = location.bytes().filter(|&b| needs_escape(b)).count();
    if count == 0 {
        return Cow::Borrowed(location);
    }

    let mut encoded = String::with_capacity(location.len() + 2 * count);
    let mut in_query = false;
    for b in location.bytes() {
        if in_query && b == b' ' {
            encoded.push('+');
        } else if needs_escape(b) {
            encoded.push('%');
            encoded.push(HEX[(b >> 4) as usize] as char);
            encoded.push(HEX[(b & 15) as usize] as char);
        } else {
            in_query |= b == b'?';
            encoded.push(b as char);
        }
    }
    Cow::Owned(encoded)
}

fn join_path(base_path: &str, path: &str) -> String {
    let (directory, relative) = match path.strip_prefix('/') {
        Some(rooted) => ("", rooted),
        None => (base_path.rsplit_once('/').map_or("", |(dir, _)| dir), path),
    };
    let mut segments: Vec<_> = directory.split('/').collect();

    for segment in relative.split('/') {
        match segment {
            "." => {}
            ".." => {
                // Parent references stop at the root.
                if segments.len() > 1 {
                    segments.pop();
                }
            }
            _ => segments.push(segment),
        }
    }

    if matches!(relative.rsplit('/').next(), Some("." | "..")) {
        segments.push("");
    }
    segments.join("/")
}

/// Absolute address a `Location` header points to, or `None` when it is empty,
/// malformed, or uses a scheme other than http/https.
pub fn resolve_location(base: &str, location: &str) -> Option<String> {
    let base_uri: Uri = base.parse().ok()?;
    if location.is_empty() {
        return None;
    }
    let reference = location.split('#').next().unwrap_or("");
    let reference = encode_location(reference);

    let absolute = if reference.starts_with("//") {
        let scheme = base_uri.scheme_str()?;
        let uri = format!("{scheme}:{reference}").parse::<Uri>().ok()?;
        if uri.host().is_none() {
            return None;
        }
        Some(uri)
    } else {
        reference.parse::<Uri>().ok().filter(|uri| {
            uri.scheme().is_some()
        })
    };

    if let Some(uri) = &absolute {
        let scheme = uri.scheme_str()?;
        if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
            return None;
        }
        if uri.host().is_none() {
            return None;
        }
    }

    // Only the path and query may be repaired; scheme and authority must be untouched.
    if let (Some(uri), Cow::Owned(encoded)) = (&absolute, &reference) {
        let target = uri.path_and_query()?;
        let prefix = encoded.strip_suffix(target.as_str()).unwrap_or(encoded);
        if !location.starts_with(prefix) {
            return None;
        }
    }

    let (path, query) = match &absolute {
        Some(uri) => (uri.path(), uri.query()),
        None => reference
            .split_once('?')
            .map_or((reference.as_ref(), None), |(p, q)| (p, Some(q))),
    };

    // A colon in the first relative segment indicates an unsupported or malformed scheme.
    if path.split('/').next().unwrap_or("").contains(':') {
        return None;
    }

    let base_path = if base_uri.path().is_empty() {
        "/"
    } else {
        base_uri.path()
    };
    let mut target = if path.is_empty() && query.is_some() {
        base_path.to_owned()
    } else {
        join_path(base_path, path)
    };
    if let Some(query) = query {
        target.push('?');
        target.push_str(query);
    }

    let mut parts = absolute.unwrap_or(base_uri).into_parts();
    parts.path_and_query = Some(target.parse().ok()?);
    let uri = Uri::from_parts(parts).ok()?;
    let scheme = uri.scheme_str()?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    Some(uri.to_string())
}

/// Removes every `api_key` / `ApiKey` (case-insensitive name) query parameter.
pub fn without_api_key(url: &str) -> String {
    let (head, fragment) = match url.split_once('#') {
        Some((head, fragment)) => (head, Some(fragment)),
        None => (url, None),
    };
    let Some((base, query)) = head.split_once('?') else {
        return url.to_string();
    };
    let mut kept: Vec<&str> = Vec::new();
    let mut removed = false;
    for part in query.split('&') {
        if part.is_empty() {
            continue;
        }
        let name = part.split_once('=').map_or(part, |(name, _)| name);
        if name.eq_ignore_ascii_case("api_key") || name.eq_ignore_ascii_case("ApiKey") {
            removed = true;
        } else {
            kept.push(part);
        }
    }
    if !removed {
        return url.to_string();
    }
    let mut out = base.to_string();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    if let Some(fragment) = fragment {
        out.push('#');
        out.push_str(fragment);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_same_origin_matches_scheme_host_and_effective_port() {
        assert!(same_origin("http://example.com/a", "http://example.com/b"));
        assert!(same_origin("https://example.com", "https://example.com:443/x"));
        assert!(same_origin("http://example.com:80/x", "http://example.com/y"));
        assert!(same_origin("https://EXAMPLE.com/x", "https://example.COM/y"));
        assert!(same_origin(
            "HTTPS://example.com/x",
            "https://example.com/y"
        ));
        assert!(same_origin(
            "http://127.0.0.1:8080/jellyfin",
            "http://127.0.0.1:8080/other"
        ));
    }

    #[test]
    fn test_same_origin_rejects_different_scheme_port_or_host() {
        assert!(!same_origin("http://example.com/x", "https://example.com/x"));
        assert!(!same_origin("https://example.com/x", "https://example.com:8443/x"));
        assert!(!same_origin("http://example.com:80/x", "http://example.com:81/x"));
        assert!(!same_origin("http://a.example/x", "http://b.example/x"));
        assert!(!same_origin(
            "http://127.0.0.1:8080/x",
            "http://127.0.0.1:8081/x"
        ));
    }

    #[test]
    fn test_same_origin_uses_parsed_host_not_userinfo() {
        assert!(!same_origin(
            "https://instance.example/x",
            "https://instance.example@evil.example/"
        ));
        assert!(same_origin(
            "https://evil.example/x",
            "https://instance.example@evil.example/"
        ));
    }

    #[test]
    fn test_same_origin_rejects_unparseable_or_hostless_addresses() {
        assert!(!same_origin("not a url", "not a url"));
        assert!(!same_origin("/relative", "/relative"));
        assert!(!same_origin("http://", "http://"));
        assert!(!same_origin("", ""));
        assert!(!same_origin("mailto:a@b.example", "mailto:a@b.example"));
        assert!(!same_origin("http://example.com/x", "not a url"));
    }

    #[test]
    fn test_resolve_location_absolute_and_network_path_references() {
        let base = "https://a.test/dir/start?old=1";
        assert_eq!(
            resolve_location(base, "http://other.test/c?x=1").as_deref(),
            Some("http://other.test/c?x=1")
        );
        assert_eq!(
            resolve_location(base, "https://other.test/c#frag").as_deref(),
            Some("https://other.test/c")
        );
        assert_eq!(
            resolve_location(base, "HTTP://OTHER.test/c").as_deref(),
            Some("http://OTHER.test/c")
        );
        assert_eq!(
            resolve_location(base, "//other.test:8443/a/../b?q=1").as_deref(),
            Some("https://other.test:8443/b?q=1")
        );
        assert_eq!(
            resolve_location(base, "//other.test?x=1").as_deref(),
            Some("https://other.test/?x=1")
        );
    }

    #[test]
    fn test_resolve_location_rooted_query_and_relative_references() {
        let base = "https://a.test/dir/start?old=1";
        assert_eq!(
            resolve_location(base, "/new/path?q=1").as_deref(),
            Some("https://a.test/new/path?q=1")
        );
        assert_eq!(
            resolve_location(base, "/x/../../y").as_deref(),
            Some("https://a.test/y")
        );
        assert_eq!(
            resolve_location(base, "?page=2").as_deref(),
            Some("https://a.test/dir/start?page=2")
        );
        assert_eq!(
            resolve_location(base, "?page=2#s").as_deref(),
            Some("https://a.test/dir/start?page=2")
        );
        assert_eq!(
            resolve_location(base, "sub/next").as_deref(),
            Some("https://a.test/dir/sub/next")
        );
        assert_eq!(
            resolve_location(base, "./sub/../next").as_deref(),
            Some("https://a.test/dir/next")
        );
        assert_eq!(
            resolve_location("https://a.test/dir/start", "..").as_deref(),
            Some("https://a.test/")
        );
        assert_eq!(
            resolve_location("https://a.test/dir/start", ".").as_deref(),
            Some("https://a.test/dir/")
        );
        assert_eq!(
            resolve_location("https://a.test", "next").as_deref(),
            Some("https://a.test/next")
        );
    }

    #[test]
    fn test_resolve_location_drops_fragments_and_encodes_raw_bytes() {
        let base = "https://a.test/start";
        assert_eq!(
            resolve_location(base, "/c#section").as_deref(),
            Some("https://a.test/c")
        );
        assert_eq!(
            resolve_location(base, "/My report.pdf").as_deref(),
            Some("https://a.test/My%20report.pdf")
        );
        assert_eq!(
            resolve_location(base, "/search?q=my report").as_deref(),
            Some("https://a.test/search?q=my+report")
        );
        assert_eq!(
            resolve_location(base, "/café?q=ü").as_deref(),
            Some("https://a.test/caf%C3%A9?q=%C3%BC")
        );
        assert_eq!(
            resolve_location(base, "/My%20caf%C3%A9?q=a+b").as_deref(),
            Some("https://a.test/My%20caf%C3%A9?q=a+b")
        );
    }

    #[test]
    fn test_resolve_location_rejects_empty_and_non_http_schemes() {
        let base = "https://a.test/start";
        assert_eq!(resolve_location(base, ""), None);
        assert_eq!(resolve_location(base, "ftp://b.test/x"), None);
        assert_eq!(resolve_location(base, "mailto:user@example.com"), None);
        assert_eq!(resolve_location(base, "http://"), None);
        assert_eq!(resolve_location(base, "http:/foo"), None);
        assert_eq!(resolve_location("ftp://a.test/start", "/x"), None);
    }

    #[test]
    fn test_without_api_key_removes_first_middle_last_and_alone() {
        assert_eq!(
            without_api_key("http://h/p?api_key=abc&a=1&b=2"),
            "http://h/p?a=1&b=2"
        );
        assert_eq!(
            without_api_key("http://h/p?a=1&api_key=abc&b=2"),
            "http://h/p?a=1&b=2"
        );
        assert_eq!(
            without_api_key("http://h/p?a=1&b=2&api_key=abc"),
            "http://h/p?a=1&b=2"
        );
        assert_eq!(without_api_key("http://h/p?api_key=abc"), "http://h/p");
        assert_eq!(
            without_api_key("http://h/p?api_key=abc&ApiKey=def&a=1"),
            "http://h/p?a=1"
        );
        assert_eq!(without_api_key("http://h/p?Apikey=abc"), "http://h/p");
    }

    #[test]
    fn test_without_api_key_leaves_names_absent_or_different_unchanged() {
        assert_eq!(without_api_key("http://h/p?a=1&b=2"), "http://h/p?a=1&b=2");
        assert_eq!(without_api_key("http://h/p"), "http://h/p");
        assert_eq!(
            without_api_key("http://h/p?my_api_key=1&api_keyx=2"),
            "http://h/p?my_api_key=1&api_keyx=2"
        );
        assert_eq!(
            without_api_key("http://h/p?a=1&api_key=abc&b=x%20y"),
            "http://h/p?a=1&b=x%20y"
        );
    }
}
