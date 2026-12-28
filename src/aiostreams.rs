use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use ureq::tls::{TlsConfig, TlsProvider};
use ureq::Agent;

use crate::types::{
    AioConfig, AudioCodec, CatalogItem, DynamicRange, ImageRgba, Manifest, Profile, StreamVersion,
    VideoCodec,
};

#[derive(Debug, Clone)]
pub struct AioStreamsClient {
    pub config: AioConfig,
    agent: Agent,
}

#[derive(Debug, Deserialize)]
struct ApiEnvelope<T> {
    #[serde(default)]
    success: Option<bool>,
    data: Option<T>,
    error: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct ProfilesPayload {
    #[serde(default)]
    profiles: Vec<ProfileDto>,
}

#[derive(Debug, Deserialize)]
struct ProfileDto {
    id: String,
    name: String,
    #[serde(default)]
    uuid: Option<String>,
    #[serde(default)]
    password: Option<String>,
    #[serde(default, alias = "avatarUrl", alias = "avatar")]
    avatar_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UserDto {
    #[serde(default)]
    uuid: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default, alias = "avatarUrl", alias = "avatar")]
    avatar_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CatalogResponseDto {
    #[serde(default)]
    metas: Vec<CatalogMetaDto>,
}

#[derive(Debug, Deserialize)]
struct CatalogMetaDto {
    id: String,
    #[serde(rename = "type")]
    media_type: String,
    name: String,
    #[serde(default)]
    poster: Option<String>,
    #[serde(default, rename = "posterShape")]
    poster_shape: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default, rename = "releaseInfo")]
    release_info: Option<String>,
    #[serde(default, rename = "imdbRating")]
    imdb_rating: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct StreamsResponseDto {
    #[serde(default)]
    streams: Vec<StreamDto>,
}

#[derive(Debug, Deserialize)]
struct StreamDto {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    url: Option<String>,
}

impl AioStreamsClient {
    pub fn new(mut config: AioConfig) -> Self {
        config.base_url = normalize_base_url(&config.base_url);
        let crypto = Arc::new(rustls_rustcrypto::provider());
        let agent = Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_recv_response(Some(Duration::from_secs(10)))
            .timeout_recv_body(Some(Duration::from_secs(10)))
            .tls_config(
                TlsConfig::builder()
                    .provider(TlsProvider::Rustls)
                    .unversioned_rustls_crypto_provider(crypto)
                    .build(),
            )
            .build()
            .new_agent();
        Self { config, agent }
    }

    pub fn fetch_profiles(&self) -> Result<Vec<Profile>, String> {
        let url = format!("{}/api/v1/profiles", self.config.base_url);
        match self.get_bytes(&url, true) {
            Ok(body) => {
                let mut profiles = parse_profiles_json(&body, &self.config)?;
                for profile in &mut profiles {
                    if let Some(ref avatar_url) = profile.avatar_url {
                        profile.avatar_rgba = self.fetch_image(avatar_url).ok();
                    }
                }
                Ok(profiles)
            }
            Err(HttpError::Status(404)) => self.fetch_fallback_profile(),
            Err(e) => Err(e.into_string()),
        }
    }

    pub fn fetch_manifest(&self) -> Result<Manifest, String> {
        let url = format!("{}{}/manifest.json", self.config.base_url, self.stremio_prefix());
        let body = self.get_bytes(&url, false).map_err(HttpError::into_string)?;
        serde_json::from_slice::<Manifest>(&body)
            .map_err(|e| format!("failed to parse manifest JSON: {e}"))
    }

    pub fn fetch_catalog(
        &self,
        media_type: &str,
        catalog_id: &str,
    ) -> Result<Vec<CatalogItem>, String> {
        let url = format!(
            "{}{}/catalog/{}/{}.json",
            self.config.base_url,
            self.stremio_prefix(),
            percent_encode(media_type),
            percent_encode(catalog_id),
        );
        let body = self.get_bytes(&url, false).map_err(HttpError::into_string)?;
        let dto: CatalogResponseDto = serde_json::from_slice(&body)
            .map_err(|e| format!("failed to parse catalog JSON: {e}"))?;
        Ok(dto
            .metas
            .into_iter()
            .map(|m| CatalogItem {
                id: m.id,
                media_type: m.media_type,
                name: m.name,
                poster: m.poster,
                poster_shape: m.poster_shape,
                description: m.description,
                release_info: m.release_info,
                imdb_rating: m.imdb_rating.and_then(|v| match v {
                    serde_json::Value::String(s) => Some(s),
                    serde_json::Value::Number(n) => Some(n.to_string()),
                    _ => None,
                }),
                poster_rgba: None,
            })
            .collect())
    }

    pub fn fetch_streams(
        &self,
        media_type: &str,
        item_id: &str,
    ) -> Result<Vec<StreamVersion>, String> {
        let url = format!(
            "{}{}/stream/{}/{}.json",
            self.config.base_url,
            self.stremio_prefix(),
            percent_encode(media_type),
            percent_encode(item_id),
        );
        let body = self.get_bytes(&url, false).map_err(HttpError::into_string)?;
        let dto: StreamsResponseDto = serde_json::from_slice(&body)
            .map_err(|e| format!("failed to parse streams JSON: {e}"))?;

        let mut out = Vec::new();
        for s in dto.streams {
            let Some(raw_url) = s.url.as_deref().map(str::trim).filter(|u| !u.is_empty()) else {
                continue;
            };
            if !raw_url.starts_with("http://")
                && !raw_url.starts_with("https://")
                && !(raw_url.starts_with('/') && !raw_url.starts_with("//"))
            {
                continue;
            }
            let resolved_url = self.resolve_url(raw_url);
            if !resolved_url.starts_with("http://") && !resolved_url.starts_with("https://") {
                continue;
            }
            let name = s.name.unwrap_or_default();
            let title = s.title.or(s.description).unwrap_or_default();
            out.push(parse_stream_metadata(&name, &title, &resolved_url));
        }
        Ok(out)
    }

    pub fn fetch_image(&self, url: &str) -> Result<ImageRgba, String> {
        let resolved = self.resolve_url(url);
        let bytes = self
            .get_bytes(&resolved, false)
            .map_err(HttpError::into_string)?;
        let img = image::load_from_memory(&bytes)
            .map_err(|e| format!("failed to decode image from {resolved}: {e}"))?;
        let rgba = img.to_rgba8();
        let (width, height) = rgba.dimensions();
        Ok(ImageRgba {
            width,
            height,
            pixels: rgba.into_raw(),
        })
    }

    pub fn parse_stream_metadata(name: &str, title: &str, url: &str) -> StreamVersion {
        parse_stream_metadata(name, title, url)
    }

    fn fetch_fallback_profile(&self) -> Result<Vec<Profile>, String> {
        let mut name = None;
        let mut avatar_url = None;
        let mut uuid = self.config.uuid.clone();
        let mut user_ok = false;
        let mut user_err: Option<String> = None;

        let user_url = format!("{}/api/v1/user", self.config.base_url);
        match self.get_bytes(&user_url, true) {
            Ok(body) => {
                if let Ok(env) = serde_json::from_slice::<ApiEnvelope<UserDto>>(&body) {
                    if env.success == Some(false) {
                        user_err = Some(format!("AIOStreams API error: {:?}", env.error));
                    } else if let Some(u) = env.data {
                        user_ok = true;
                        if let Some(u_uuid) = u.uuid {
                            uuid = u_uuid;
                        }
                        name = u.name.or(u.username);
                        avatar_url = u.avatar_url;
                    }
                }
                if !user_ok && user_err.is_none() {
                    if let Ok(u) = serde_json::from_slice::<UserDto>(&body) {
                        user_ok = true;
                        if let Some(u_uuid) = u.uuid {
                            uuid = u_uuid;
                        }
                        name = u.name.or(u.username);
                        avatar_url = u.avatar_url;
                    } else {
                        user_err = Some("failed to parse /api/v1/user JSON".to_string());
                    }
                }
            }
            Err(e) => {
                user_err = Some(e.into_string());
            }
        }

        let mut manifest_ok = false;
        let mut manifest_err: Option<String> = None;
        if name.is_none() || avatar_url.is_none() {
            match self.fetch_manifest() {
                Ok(manifest) => {
                    manifest_ok = true;
                    if name.is_none() {
                        name = Some(manifest.name);
                    }
                    if avatar_url.is_none() {
                        avatar_url = manifest.logo;
                    }
                }
                Err(e) => {
                    manifest_err = Some(e);
                }
            }
        }

        if !user_ok && !manifest_ok {
            let u_err = user_err.unwrap_or_else(|| "unknown error".to_string());
            let m_err = manifest_err.unwrap_or_else(|| "not requested".to_string());
            return Err(format!(
                "failed to fetch fallback profile (/api/v1/user: {u_err}; manifest: {m_err})"
            ));
        }

        let avatar_rgba = avatar_url
            .as_deref()
            .and_then(|u| self.fetch_image(u).ok());

        Ok(vec![Profile {
            id: self
                .config
                .active_profile_id
                .clone()
                .unwrap_or_else(|| "default".to_string()),
            name: name.unwrap_or_else(|| "Default Profile".to_string()),
            uuid,
            password: Some(self.config.password.clone()),
            avatar_url,
            avatar_rgba,
        }])
    }

    fn stremio_prefix(&self) -> String {
        format!(
            "/stremio/{}/{}",
            percent_encode(&self.config.uuid),
            percent_encode(&self.config.password)
        )
    }

    fn resolve_url(&self, raw: &str) -> String {
        let trimmed = raw.trim();
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            trimmed.to_string()
        } else if trimmed.starts_with('/') {
            format!("{}{}", self.config.base_url, trimmed)
        } else {
            format!("{}/{}", self.config.base_url, trimmed)
        }
    }

    fn basic_auth_header(&self) -> String {
        let raw = format!("{}:{}", self.config.uuid, self.config.password);
        format!("Basic {}", base64_encode(raw.as_bytes()))
    }

    fn get_bytes(&self, url: &str, with_auth: bool) -> Result<Vec<u8>, HttpError> {
        let mut req = self.agent.get(url);
        if with_auth {
            req = req.header("Authorization", &self.basic_auth_header());
        }
        match req.call() {
            Ok(resp) => resp
                .into_body()
                .read_to_vec()
                .map_err(|e| HttpError::Other(format!("failed reading response from {url}: {e}"))),
            Err(ureq::Error::StatusCode(code)) => Err(HttpError::Status(code)),
            Err(e) => Err(HttpError::Other(format!("HTTP request to {url} failed: {e}"))),
        }
    }
}

enum HttpError {
    Status(u16),
    Other(String),
}

impl HttpError {
    fn into_string(self) -> String {
        match self {
            HttpError::Status(code) => format!("HTTP error status {code}"),
            HttpError::Other(msg) => msg,
        }
    }
}

fn normalize_base_url(raw: &str) -> String {
    raw.trim().trim_end_matches('/').to_string()
}

fn parse_profiles_json(body: &[u8], config: &AioConfig) -> Result<Vec<Profile>, String> {
    if let Ok(env) = serde_json::from_slice::<ApiEnvelope<ProfilesPayload>>(body) {
        if env.success == Some(false) {
            return Err(format!("AIOStreams API error: {:?}", env.error));
        }
        if let Some(data) = env.data {
            return Ok(map_profile_dtos(data.profiles, config));
        }
    }
    if let Ok(env_vec) = serde_json::from_slice::<ApiEnvelope<Vec<ProfileDto>>>(body) {
        if env_vec.success == Some(false) {
            return Err(format!("AIOStreams API error: {:?}", env_vec.error));
        }
        if let Some(data) = env_vec.data {
            return Ok(map_profile_dtos(data, config));
        }
    }
    if let Ok(direct) = serde_json::from_slice::<ProfilesPayload>(body) {
        return Ok(map_profile_dtos(direct.profiles, config));
    }
    Err("failed to parse profiles response JSON".to_string())
}

fn map_profile_dtos(dtos: Vec<ProfileDto>, config: &AioConfig) -> Vec<Profile> {
    dtos.into_iter()
        .map(|p| Profile {
            id: p.id,
            name: p.name,
            uuid: p.uuid.unwrap_or_else(|| config.uuid.clone()),
            password: p.password,
            avatar_url: p.avatar_url,
            avatar_rgba: None,
        })
        .collect()
}

pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

pub fn percent_encode(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

pub fn parse_stream_metadata(name: &str, title: &str, url: &str) -> StreamVersion {
    let combined = format!("{name} {title}");
    let upper = combined.to_ascii_uppercase();

    let resolution = if contains_token(&upper, "2160P")
        || contains_token(&upper, "4K")
        || contains_token(&upper, "UHD")
    {
        Some("2160p".to_string())
    } else if contains_token(&upper, "1080P") || contains_token(&upper, "FHD") {
        Some("1080p".to_string())
    } else if contains_token(&upper, "720P") {
        Some("720p".to_string())
    } else if contains_token(&upper, "480P") {
        Some("480p".to_string())
    } else {
        None
    };

    let video_codec = if contains_token(&upper, "HEVC")
        || contains_token(&upper, "X265")
        || contains_token(&upper, "H265")
        || upper.contains("H.265")
    {
        Some(VideoCodec::Hevc)
    } else if contains_token(&upper, "AV1") {
        Some(VideoCodec::Av1)
    } else if contains_token(&upper, "VP9") {
        Some(VideoCodec::Vp9)
    } else if contains_token(&upper, "H264")
        || contains_token(&upper, "X264")
        || contains_token(&upper, "AVC")
        || upper.contains("H.264")
    {
        Some(VideoCodec::H264)
    } else {
        None
    };

    let dynamic_range = if upper.contains("DOLBY VISION")
        || contains_token(&upper, "DOVI")
        || contains_token(&upper, "DV")
    {
        DynamicRange::DolbyVision
    } else if upper.contains("HDR10+") {
        DynamicRange::Hdr10Plus
    } else if contains_token(&upper, "HDR10") || contains_token(&upper, "HDR") {
        DynamicRange::Hdr10
    } else if contains_token(&upper, "HLG") {
        DynamicRange::Hlg
    } else {
        DynamicRange::Sdr
    };

    let dolby_atmos = contains_token(&upper, "ATMOS") || contains_token(&upper, "JOC");

    let audio_codec = if contains_token(&upper, "TRUEHD") {
        Some(AudioCodec::TrueHd)
    } else if upper.contains("DD+")
        || upper.contains("DDP")
        || contains_token(&upper, "EAC3")
        || upper.contains("E-AC-3")
        || upper.contains("DOLBY DIGITAL PLUS")
    {
        Some(AudioCodec::Eac3)
    } else if contains_token(&upper, "AC3")
        || upper.contains("AC-3")
        || contains_token(&upper, "DD")
        || contains_token(&upper, "DD5.1")
        || upper.contains("DOLBY DIGITAL")
    {
        Some(AudioCodec::Ac3)
    } else if contains_token(&upper, "DTS") {
        Some(AudioCodec::Dts)
    } else if contains_token(&upper, "OPUS") {
        Some(AudioCodec::Opus)
    } else if contains_token(&upper, "FLAC") {
        Some(AudioCodec::Flac)
    } else if contains_token(&upper, "AAC") {
        Some(AudioCodec::Aac)
    } else {
        None
    };

    let size_label = extract_size_label(&combined);
    let is_cached = combined.contains('⚡')
        || contains_token(&upper, "CACHED")
        || upper.contains("[RD+]")
        || upper.contains("[AD+]")
        || upper.contains("[PM+]")
        || upper.contains("[TB+]");

    StreamVersion {
        name: name.to_string(),
        title: title.to_string(),
        url: url.to_string(),
        resolution,
        video_codec,
        audio_codec,
        dynamic_range,
        dolby_atmos,
        size_label,
        is_cached,
    }
}

fn contains_token(haystack: &str, token: &str) -> bool {
    let bytes = haystack.as_bytes();
    let t_bytes = token.as_bytes();
    if t_bytes.is_empty() || bytes.len() < t_bytes.len() {
        return false;
    }
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(token) {
        let idx = start + pos;
        let left_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        let right_idx = idx + t_bytes.len();
        let right_ok = right_idx == bytes.len() || !bytes[right_idx].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn extract_size_label(text: &str) -> Option<String> {
    let tokens: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || matches!(c, '|' | '[' | ']' | '(' | ')' | ','))
        .filter(|s| !s.is_empty())
        .collect();
    for (idx, tok) in tokens.iter().enumerate() {
        let up = tok.to_ascii_uppercase();
        for unit in ["TB", "TIB", "GB", "GIB", "MB", "MIB"] {
            if let Some(num) = up.strip_suffix(unit) {
                if is_numeric_size(num) {
                    return Some(format!("{num} {unit}"));
                }
            }
            if up == unit && idx > 0 && is_numeric_size(tokens[idx - 1]) {
                return Some(format!("{} {unit}", tokens[idx - 1]));
            }
        }
    }
    None
}

fn is_numeric_size(s: &str) -> bool {
    !s.is_empty()
        && s.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && s.bytes().any(|b| b.is_ascii_digit())
}
