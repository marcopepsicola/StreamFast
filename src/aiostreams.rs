use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use ureq::tls::{TlsConfig, TlsProvider};
use ureq::Agent;

use crate::image_cache::ImageCache;
use crate::languages::language_code;
use crate::types::{
    AioConfig, AudioCodec, CatalogItem, CatalogRef, DynamicRange, Episode, EpisodeOf, ImageRgba,
    Manifest, NextUp, Profile, Season, StreamVersion, VideoCodec, MIXED_MEDIA_TYPE,
};
use crate::tmdb::{from_user_answer, TmdbKeyState};
use crate::web_address::{resolve_location, same_origin, without_api_key};

const MAX_OPEN_SEARCHES: usize = 4;
const JF_MAX_REDIRECTS: usize = 5;
const JF_REDIRECT_BODY_LIMIT: u64 = 64 * 1024;
const PROFILE_ACCESS_ERROR: &str = "Impossibile accedere al profilo.";
const WATCHED_MOVIES_LIMIT: usize = 100;

// Reads a JSON value and falls back to Default on an unexpected shape: one odd field
// loses the field, never the list.
fn lenient<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

fn decode_image_rgba(bytes: &[u8]) -> Result<ImageRgba, String> {
    let img = image::load_from_memory(bytes).map_err(|_| "Immagine illeggibile.".to_string())?;
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(ImageRgba {
        width,
        height,
        pixels: rgba.into_raw(),
    })
}

#[derive(Debug, Clone)]
struct JellyfinSession {
    access_token: String,
    user_id: String,
    user_name: String,
    avatar_tag: Option<String>,
}

pub struct ResumeList {
    pub items: Vec<CatalogItem>,
    pub positions: HashMap<String, f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ItemMarks {
    pub favorite: bool,
    pub voted: bool,
}

#[derive(Debug, Clone)]
pub struct AioStreamsClient {
    pub config: AioConfig,
    agent: Agent,
    is_jellyfin: bool,
    jf_session: Arc<Mutex<Option<JellyfinSession>>>,
    profile_tokens: Arc<Mutex<std::collections::HashMap<String, JellyfinSession>>>,
    image_cache: Option<Arc<ImageCache>>,
}

#[derive(Debug, Deserialize)]
struct ApiEnvelope<T> {
    #[serde(default)]
    success: Option<bool>,
    data: Option<T>,
    // Never surfaced: the server's error text can contain address, uuid or password.
    #[allow(dead_code)]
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
struct ManifestDto {
    id: String,
    name: String,
    version: String,
    description: Option<String>,
    logo: Option<String>,
    #[serde(default)]
    types: Vec<String>,
    #[serde(default)]
    catalogs: Vec<CatalogDto>,
}

#[derive(Debug, Deserialize)]
struct CatalogDto {
    #[serde(rename = "type")]
    media_type: String,
    id: String,
    name: String,
    #[serde(default)]
    extra: Option<Vec<ExtraDto>>,
    #[serde(default, rename = "extraSupported")]
    extra_supported: Option<Vec<String>>,
    #[serde(default, rename = "extraRequired")]
    extra_required: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct ExtraDto {
    name: String,
    #[serde(default, rename = "isRequired")]
    is_required: Option<bool>,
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
    #[serde(default, deserialize_with = "lenient")]
    poster: Option<String>,
    #[serde(default, rename = "posterShape", deserialize_with = "lenient")]
    poster_shape: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    description: Option<String>,
    #[serde(default, rename = "releaseInfo", deserialize_with = "lenient")]
    release_info: Option<String>,
    #[serde(default, rename = "imdbRating", deserialize_with = "lenient")]
    imdb_rating: Option<serde_json::Value>,
    #[serde(default, deserialize_with = "lenient")]
    logo: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    background: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    awards: Option<String>,
    #[serde(default, rename = "landscapePoster", deserialize_with = "lenient")]
    landscape_poster: Option<String>,
}

#[derive(Debug, Deserialize)]
struct StreamsResponseDto {
    #[serde(default)]
    streams: Vec<StreamDto>,
}

#[derive(Debug, Deserialize, Default)]
struct StreamBehaviorHints {
    #[serde(default, rename = "videoSize")]
    video_size: Option<u64>,
    #[serde(default)]
    filename: Option<String>,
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
    #[serde(default, rename = "behaviorHints")]
    behavior_hints: Option<StreamBehaviorHints>,
}

#[derive(Debug, Deserialize)]
struct StremioMetaEnvelope {
    #[serde(default)]
    meta: Option<StremioMetaDto>,
}

#[derive(Debug, Deserialize)]
struct StremioMetaDto {
    #[serde(default)]
    videos: Vec<StremioVideoDto>,
}

#[derive(Debug, Deserialize)]
struct StremioVideoDto {
    id: String,
    #[serde(default)]
    season: Option<u32>,
    #[serde(default)]
    episode: Option<u32>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    overview: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    thumbnail: Option<String>,
}

#[derive(Debug, Deserialize)]
struct JfAuthResponse {
    #[serde(rename = "AccessToken")]
    access_token: String,
    #[serde(rename = "User")]
    user: JfUser,
}

#[derive(Debug, Deserialize)]
struct JfUser {
    #[serde(rename = "Id")]
    id: String,
    #[serde(rename = "Name")]
    name: String,
    #[serde(default, rename = "PrimaryImageTag")]
    primary_image_tag: Option<String>,
}

#[derive(Debug, Deserialize)]
struct JfItemsEnvelope {
    #[serde(default, rename = "Items", deserialize_with = "deserialize_jf_items")]
    items: Vec<JfItem>,
}

// An item that does not parse (no usable Id) is skipped; the others stay.
// An Items that is not an array is still an error.
fn deserialize_jf_items<'de, D>(d: D) -> Result<Vec<JfItem>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(d)?;
    let serde_json::Value::Array(items) = value else {
        return Err(serde::de::Error::custom("Items must be an array"));
    };
    Ok(items
        .into_iter()
        .filter_map(|v| serde_json::from_value::<JfItem>(v).ok())
        .filter(|it| !it.id.is_empty())
        .collect())
}

#[derive(Debug, Deserialize)]
struct JfUserData {
    #[serde(default, rename = "PlayedPercentage", deserialize_with = "lenient")]
    played_percentage: Option<f32>,
    #[serde(default, rename = "PlaybackPositionTicks", deserialize_with = "lenient")]
    playback_position_ticks: Option<f64>,
    #[serde(default, rename = "Played", deserialize_with = "lenient")]
    played: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
struct JfUserItemData {
    #[serde(default, rename = "IsFavorite", deserialize_with = "lenient")]
    is_favorite: bool,
    #[serde(default, rename = "Likes", deserialize_with = "lenient")]
    likes: Option<bool>,
    #[serde(default, rename = "Rating", deserialize_with = "lenient")]
    rating: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct JfPerson {
    #[serde(default, rename = "Name", deserialize_with = "lenient")]
    name: String,
    #[serde(default, rename = "Type", deserialize_with = "lenient")]
    role_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct JfItem {
    #[serde(rename = "Id")]
    id: String,
    #[serde(default, rename = "Name", deserialize_with = "lenient")]
    name: String,
    #[serde(default, rename = "Type", deserialize_with = "lenient")]
    item_type: Option<String>,
    #[serde(default, rename = "CollectionType", deserialize_with = "lenient")]
    collection_type: Option<String>,
    #[serde(default, rename = "Overview", deserialize_with = "lenient")]
    overview: Option<String>,
    #[serde(default, rename = "ProductionYear", deserialize_with = "lenient")]
    production_year: Option<u32>,
    #[serde(default, rename = "CommunityRating", deserialize_with = "lenient")]
    community_rating: Option<f32>,
    #[serde(default, rename = "ImageTags")]
    image_tags: Option<serde_json::Value>,
    #[serde(default, rename = "BackdropImageTags", deserialize_with = "lenient")]
    backdrop_image_tags: Vec<String>,
    #[serde(default, rename = "UserData", deserialize_with = "lenient")]
    user_data: Option<JfUserData>,
    #[serde(default, rename = "Genres", deserialize_with = "lenient")]
    genres: Vec<String>,
    #[serde(default, rename = "People", deserialize_with = "lenient")]
    people: Vec<JfPerson>,
    #[serde(default, rename = "IndexNumber", deserialize_with = "lenient")]
    index_number: Option<u32>,
    #[serde(default, rename = "ParentIndexNumber", deserialize_with = "lenient")]
    parent_index_number: Option<u32>,
    #[serde(default, rename = "SeriesId", deserialize_with = "lenient")]
    series_id: Option<String>,
    #[serde(default, rename = "SeriesName", deserialize_with = "lenient")]
    series_name: Option<String>,
    #[serde(default, rename = "RunTimeTicks", deserialize_with = "lenient")]
    run_time_ticks: Option<u64>,
    #[serde(default, rename = "PremiereDate", deserialize_with = "lenient")]
    premiere_date: Option<String>,
    #[serde(default, rename = "Status", deserialize_with = "lenient")]
    status: Option<String>,
    #[serde(default, rename = "ParentLogoItemId", deserialize_with = "lenient")]
    parent_logo_item_id: Option<String>,
    #[serde(default, rename = "ParentLogoImageTag", deserialize_with = "lenient")]
    parent_logo_image_tag: Option<String>,
    #[serde(default, rename = "ParentThumbItemId", deserialize_with = "lenient")]
    parent_thumb_item_id: Option<String>,
    #[serde(default, rename = "ParentThumbImageTag", deserialize_with = "lenient")]
    parent_thumb_image_tag: Option<String>,
    #[serde(default, rename = "ParentBackdropItemId", deserialize_with = "lenient")]
    parent_backdrop_item_id: Option<String>,
    #[serde(default, rename = "ParentBackdropImageTags", deserialize_with = "lenient")]
    parent_backdrop_image_tags: Vec<String>,
    #[serde(default, rename = "ProviderIds")]
    provider_ids: Option<serde_json::Value>,
    // A Value on purpose: JfItem is used for every item, and an unexpected shape must not break the list.
    #[serde(default)]
    aiostreams: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct JfPlaybackInfoResponse {
    #[serde(default, rename = "MediaSources")]
    media_sources: Vec<JfMediaSource>,
}

#[derive(Debug, Deserialize)]
struct JfMediaSource {
    #[serde(default, rename = "Id")]
    id: Option<String>,
    #[serde(default, rename = "Name")]
    name: Option<String>,
    #[serde(default, rename = "Path")]
    path: Option<String>,
    #[serde(default, rename = "DirectStreamUrl")]
    direct_stream_url: Option<String>,
    #[serde(default, rename = "Container")]
    container: Option<String>,
    #[serde(default, rename = "Size")]
    size: Option<u64>,
    #[serde(default, rename = "MediaStreams")]
    media_streams: Vec<JfMediaStream>,
    #[serde(default, rename = "aiostreams")]
    aiostreams: Option<JfAioMeta>,
}

#[derive(Debug, Default, Deserialize)]
struct JfAioMeta {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    release: Option<String>,
    #[serde(default)]
    resolution: Option<String>,
    #[serde(default)]
    encode: Option<String>,
    #[serde(default, rename = "visualTags")]
    visual_tags: Vec<String>,
    #[serde(default, rename = "audioTags")]
    audio_tags: Vec<String>,
    #[serde(default, rename = "audioChannels")]
    audio_channels: Vec<String>,
    #[serde(default)]
    languages: Vec<String>,
    #[serde(default)]
    cached: Option<bool>,
    #[serde(default, deserialize_with = "lenient")]
    quality: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    editions: Vec<String>,
    #[serde(default, deserialize_with = "lenient")]
    service: Option<String>,
    #[serde(default, rename = "mediaInfoQuality", deserialize_with = "lenient")]
    media_info_quality: Option<String>,
}

#[derive(Debug, Deserialize)]
struct JfMediaStream {
    #[serde(default, rename = "Type")]
    stream_type: Option<String>,
    #[serde(default, rename = "Codec")]
    codec: Option<String>,
    #[serde(default, rename = "Language")]
    language: Option<String>,
    #[serde(default, rename = "Channels")]
    channels: Option<u32>,
    #[serde(default, rename = "ChannelLayout")]
    channel_layout: Option<String>,
    #[serde(default, rename = "IsDefault")]
    is_default: Option<bool>,
    #[serde(default, rename = "Width")]
    width: Option<u32>,
    #[serde(default, rename = "Height")]
    height: Option<u32>,
    #[serde(default, rename = "VideoRange")]
    video_range: Option<String>,
    #[serde(default, rename = "VideoRangeType")]
    video_range_type: Option<String>,
    #[serde(default, rename = "Profile")]
    profile: Option<String>,
    #[serde(default, rename = "AudioSpatialFormat")]
    audio_spatial_format: Option<String>,
    #[serde(default, rename = "Title")]
    title: Option<String>,
    #[serde(default, rename = "DisplayTitle")]
    display_title: Option<String>,
}

const JF_AUTH_HEADER: &str = concat!(
    "MediaBrowser Client=\"StreamFast\", Device=\"Desktop\", DeviceId=\"streamfast-desktop\", Version=\"",
    env!("CARGO_PKG_VERSION"),
    "\""
);

/// Width asked for an item's Primary (poster) picture in catalog and search lists.
const POSTER_REQUEST_W: u32 = 500; // was 300

/// True when the address is a `/Items/<id>/Images/Primary` request with `maxWidth=300` or
/// `maxWidth=500` (300 addresses are still saved in lists on disk).
fn is_primary_poster(url: &str) -> bool {
    let Ok(uri) = url.parse::<ureq::http::Uri>() else {
        return false;
    };
    let segments: Vec<&str> = uri.path().split('/').filter(|s| !s.is_empty()).collect();
    let n = segments.len();
    if n < 4
        || segments[n - 4] != "Items"
        || segments[n - 3].is_empty()
        || segments[n - 2] != "Images"
        || segments[n - 1] != "Primary"
    {
        return false;
    }
    let Some(query) = uri.query() else {
        return false;
    };
    query.split('&').any(|part| {
        let Some((name, value)) = part.split_once('=') else {
            return false;
        };
        name.eq_ignore_ascii_case("maxWidth")
            && matches!(value.parse::<u32>().ok(), Some(300) | Some(500))
    })
}

/// True for a segment `original`, or `w<number>` over 500 followed by the end or `_`.
fn segment_is_large(segment: &str) -> bool {
    if segment == "original" {
        return true;
    }
    let Some(rest) = segment.strip_prefix('w') else {
        return false;
    };
    let digits = match rest.split_once('_') {
        Some((digits, _)) => digits,
        None => rest,
    };
    !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
        && digits.parse::<u64>().is_ok_and(|n| n > 500)
}

/// Address to ask instead of `redirect_url` when a primary poster request at `maxWidth=300`
/// or `maxWidth=500` is redirected to another origin under `/t/p/<segment>/<file>` with a
/// large segment: the same address with `w500` in place of the segment. `None` when it stays
/// as it is.
fn smaller_poster_redirect(start_url: &str, redirect_url: &str) -> Option<String> {
    if !is_primary_poster(start_url) || same_origin(start_url, redirect_url) {
        return None;
    }
    let uri: ureq::http::Uri = redirect_url.parse().ok()?;
    let path = uri.path();
    let rest = path.strip_prefix("/t/p/")?;
    let (segment, file) = rest.split_once('/')?;
    if segment.is_empty() || file.is_empty() || file.contains('/') || !segment_is_large(segment) {
        return None;
    }
    let at = redirect_url.find(path)?;
    let new_path = format!("/t/p/w500/{file}");
    let mut out = String::with_capacity(redirect_url.len());
    out.push_str(&redirect_url[..at]);
    out.push_str(&new_path);
    out.push_str(&redirect_url[at + path.len()..]);
    Some(out)
}

pub(crate) fn new_agent() -> Agent {
    let crypto = Arc::new(rustls_rustcrypto::provider());
    Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(4)))
        .timeout_recv_response(Some(Duration::from_secs(8)))
        .timeout_recv_body(Some(Duration::from_secs(8)))
        // ureq keeps 3 idle connections per host for 15 s by default, so with more
        // downloads than that most pictures pay a new TLS handshake.
        .max_idle_connections_per_host(10)
        .max_idle_connections(24)
        .max_idle_age(Duration::from_secs(60))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::Rustls)
                .unversioned_rustls_crypto_provider(crypto)
                .build(),
        )
        .build()
        .new_agent()
}

impl AioStreamsClient {
    pub fn new(mut config: AioConfig) -> Self {
        let (normalized, is_jellyfin) = normalize_config_url(&mut config);
        config.base_url = normalized;
        let agent = new_agent();
        Self {
            config,
            agent,
            is_jellyfin,
            jf_session: Arc::new(Mutex::new(None)),
            profile_tokens: Arc::new(Mutex::new(std::collections::HashMap::new())),
            image_cache: None,
        }
    }

    pub fn with_image_cache(mut self, cache: Option<Arc<ImageCache>>) -> Self {
        self.image_cache = cache;
        self
    }

    pub fn is_jellyfin(&self) -> bool {
        self.is_jellyfin
    }

    pub fn fetch_profiles(&self) -> Result<Vec<Profile>, String> {
        if self.is_jellyfin {
            return self.jf_fetch_profiles();
        }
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
        if self.is_jellyfin {
            return self.jf_fetch_manifest();
        }
        let url = format!("{}{}/manifest.json", self.config.base_url, self.stremio_prefix());
        let body = self.get_bytes(&url, false).map_err(HttpError::into_string)?;
        let dto: ManifestDto = parse_json(&body)?;
        let mut catalogs = Vec::new();
        let mut search_catalogs = Vec::new();
        for cat in dto.catalogs {
            let media_type_lower = cat.media_type.to_ascii_lowercase();
            if media_type_lower == "tv" || media_type_lower == "channel" {
                continue;
            }
            let extra = cat.extra.unwrap_or_default();
            let accepts_search = extra.iter().any(|e| e.name == "search")
                || cat
                    .extra_supported
                    .as_deref()
                    .unwrap_or(&[])
                    .iter()
                    .any(|n| n == "search")
                || cat
                    .extra_required
                    .as_deref()
                    .unwrap_or(&[])
                    .iter()
                    .any(|n| n == "search");
            let mut required: Vec<String> = extra
                .iter()
                .filter(|e| e.is_required == Some(true))
                .map(|e| e.name.clone())
                .collect();
            if let Some(req) = cat.extra_required.as_deref() {
                required.extend(req.iter().cloned());
            }
            let catalog_ref = CatalogRef {
                media_type: cat.media_type,
                id: cat.id,
                name: cat.name,
            };
            if required.is_empty() {
                catalogs.push(catalog_ref.clone());
            }
            if accepts_search && required.iter().all(|r| r == "search") {
                search_catalogs.push(catalog_ref);
            }
        }
        Ok(Manifest {
            id: dto.id,
            name: dto.name,
            version: dto.version,
            description: dto.description,
            logo: dto.logo,
            types: dto.types,
            catalogs,
            search_catalogs,
        })
    }

    // Shorter than the 5 s the app waits at exit, because the closing report waits for the open one.
    const PROGRESS_TIMEOUT: Duration = Duration::from_secs(4);

    pub fn report_playback_stopped(
        &self,
        item_id: &str,
        position_secs: f64,
        duration_secs: f64,
    ) -> Result<(), String> {
        self.report_playback(
            "/Sessions/Playing/Stopped",
            item_id,
            position_secs,
            duration_secs,
            None,
            None,
        )
    }

    pub fn report_playback_started(
        &self,
        item_id: &str,
        position_secs: f64,
        duration_secs: f64,
    ) -> Result<(), String> {
        self.report_playback(
            "/Sessions/Playing",
            item_id,
            position_secs,
            duration_secs,
            Some(false),
            Some(Self::PROGRESS_TIMEOUT),
        )
    }

    pub fn report_playback_progress(
        &self,
        item_id: &str,
        position_secs: f64,
        duration_secs: f64,
        paused: bool,
    ) -> Result<(), String> {
        self.report_playback(
            "/Sessions/Playing/Progress",
            item_id,
            position_secs,
            duration_secs,
            Some(paused),
            Some(Self::PROGRESS_TIMEOUT),
        )
    }

    fn report_playback(
        &self,
        route: &str,
        item_id: &str,
        position_secs: f64,
        duration_secs: f64,
        paused: Option<bool>,
        timeout: Option<Duration>,
    ) -> Result<(), String> {
        if !self.is_jellyfin || !position_secs.is_finite() || position_secs < 1.0 {
            return Ok(());
        }
        let sess = self.jf_session_for_profile_strict(self.config.active_profile_id.as_deref())?;
        let url = format!("{}{}", self.config.base_url, route);
        let ticks = (position_secs.max(0.0) * 10_000_000.0) as u64;
        let mut payload = serde_json::json!({
            "ItemId": item_id,
            "PositionTicks": ticks,
        });
        if duration_secs.is_finite() && duration_secs > 0.0 {
            let runtime_ticks = (duration_secs * 10_000_000.0) as u64;
            if let Some(obj) = payload.as_object_mut() {
                obj.insert("RunTimeTicks".to_string(), serde_json::json!(runtime_ticks));
            }
        }
        if let Some(paused) = paused {
            if let Some(obj) = payload.as_object_mut() {
                obj.insert("IsPaused".to_string(), serde_json::json!(paused));
            }
        }
        let body = serde_json::to_vec(&payload)
            .map_err(|_| "Impossibile preparare la richiesta.".to_string())?;
        let config = self.agent.post(&url).config().max_redirects(0);
        let req = match timeout {
            Some(t) => config.timeout_global(Some(t)).build(),
            None => config.build(),
        };
        let resp = req
            .header("Content-Type", "application/json")
            .header("Authorization", JF_AUTH_HEADER)
            .header("X-Emby-Authorization", JF_AUTH_HEADER)
            .header("X-Emby-Token", &sess.access_token)
            .send(&body[..])
            .map_err(|e| HttpError::from_ureq(e).into_string())?;
        ensure_not_redirect(&resp).map_err(HttpError::into_string)
    }

    pub fn set_favorite(
        &self,
        profile_id: Option<&str>,
        item_id: &str,
        favorite: bool,
    ) -> Result<(), String> {
        if !self.is_jellyfin {
            return Ok(());
        }
        let sess = self.jf_session_for_profile(profile_id)?;
        let url = format!(
            "{}/UserFavoriteItems/{}",
            self.config.base_url,
            percent_encode(item_id),
        );
        self.jf_empty_action(&url, &sess.access_token, favorite)
    }

    pub fn set_played(
        &self,
        profile_id: Option<&str>,
        item_id: &str,
        played: bool,
    ) -> Result<(), String> {
        if !self.is_jellyfin {
            return Ok(());
        }
        let sess = self.jf_session_for_profile(profile_id)?;
        let url = format!(
            "{}/UserPlayedItems/{}",
            self.config.base_url,
            percent_encode(item_id),
        );
        self.jf_empty_action(&url, &sess.access_token, played)
    }

    pub fn set_rating_likes(
        &self,
        profile_id: Option<&str>,
        item_id: &str,
        likes: Option<bool>,
    ) -> Result<(), String> {
        if !self.is_jellyfin {
            return Ok(());
        }
        let sess = self.jf_session_for_profile(profile_id)?;
        match likes {
            Some(v) => {
                let url = format!(
                    "{}/UserItems/{}/Rating?Likes={}",
                    self.config.base_url,
                    percent_encode(item_id),
                    if v { "true" } else { "false" },
                );
                self.jf_empty_action(&url, &sess.access_token, true)
            }
            None => {
                let url = format!(
                    "{}/UserItems/{}/Rating",
                    self.config.base_url,
                    percent_encode(item_id),
                );
                self.jf_empty_action(&url, &sess.access_token, false)
            }
        }
    }

    pub fn fetch_item_marks(
        &self,
        profile_id: Option<&str>,
        item_id: &str,
    ) -> Result<ItemMarks, String> {
        if !self.is_jellyfin {
            return Ok(ItemMarks::default());
        }
        let sess = self.jf_session_for_profile_strict(profile_id)?;
        let url = format!(
            "{}/UserItems/{}/UserData",
            self.config.base_url,
            percent_encode(item_id),
        );
        let body = self
            .jf_get_bytes(&url, Some(&sess.access_token))
            .map_err(HttpError::into_string)?;
        let data: JfUserItemData = parse_json(&body)?;
        Ok(ItemMarks {
            favorite: data.is_favorite,
            voted: data.likes.is_some() || data.rating.is_some(),
        })
    }

    pub fn remove_from_continue_watching(
        &self,
        profile_id: Option<&str>,
        item_id: &str,
    ) -> Result<(), String> {
        if !self.is_jellyfin {
            return Ok(());
        }
        let sess = self.jf_session_for_profile(profile_id)?;
        let url = format!(
            "{}/UserItems/{}/UserData",
            self.config.base_url,
            percent_encode(item_id),
        );
        let payload = serde_json::json!({
            "PlaybackPositionTicks": 0,
            "Played": false,
        });
        let body = serde_json::to_vec(&payload)
            .map_err(|_| "Impossibile preparare la richiesta.".to_string())?;
        let resp = self
            .agent
            .post(&url)
            .config()
            .max_redirects(0)
            .build()
            .header("Content-Type", "application/json")
            .header("Authorization", JF_AUTH_HEADER)
            .header("X-Emby-Authorization", JF_AUTH_HEADER)
            .header("X-Emby-Token", &sess.access_token)
            .send(&body[..])
            .map_err(|e| HttpError::from_ureq(e).into_string())?;
        ensure_not_redirect(&resp).map_err(HttpError::into_string)
    }

    fn jf_empty_action(&self, url: &str, token: &str, is_post: bool) -> Result<(), String> {
        let res = if is_post {
            self.agent
                .post(url)
                .config()
                .max_redirects(0)
                .build()
                .header("Authorization", JF_AUTH_HEADER)
                .header("X-Emby-Authorization", JF_AUTH_HEADER)
                .header("X-Emby-Token", token)
                .send(b"" as &[u8])
        } else {
            self.agent
                .delete(url)
                .config()
                .max_redirects(0)
                .build()
                .header("Authorization", JF_AUTH_HEADER)
                .header("X-Emby-Authorization", JF_AUTH_HEADER)
                .header("X-Emby-Token", token)
                .call()
        };
        match res {
            Ok(resp) => ensure_not_redirect(&resp).map_err(HttpError::into_string),
            Err(e) => Err(HttpError::from_ureq(e).into_string()),
        }
    }

    pub fn fetch_resume_list(&self, profile_id: Option<&str>) -> Result<ResumeList, String> {
        if !self.is_jellyfin {
            return Ok(ResumeList {
                items: Vec::new(),
                positions: HashMap::new(),
            });
        }
        let sess = self.jf_session_for_profile(profile_id)?;
        let uid = profile_id
            .filter(|s| !s.is_empty())
            .unwrap_or(&sess.user_id);
        let url = format!(
            "{}/Users/{}/Items/Resume?Recursive=true&IncludeItemTypes=Movie,Episode,Series&Fields=Overview,CommunityRating,ProductionYear,ImageTags,BackdropImageTags,Genres,People,ProviderIds,PremiereDate&Limit=20",
            self.config.base_url,
            percent_encode(uid),
        );
        let body = self
            .jf_get_bytes(&url, Some(&sess.access_token))
            .map_err(HttpError::into_string)?;
        let env: JfItemsEnvelope = parse_json(&body)?;
        let mut seen_series = std::collections::HashSet::new();
        let mut items = Vec::new();
        let mut positions = HashMap::new();
        for it in env.items {
            if let Some(secs) = it
                .user_data
                .as_ref()
                .and_then(|ud| ud.playback_position_ticks)
                .filter(|&ticks| ticks > 0.0)
                .map(|ticks| ticks / 10_000_000.0)
            {
                positions.insert(it.id.clone(), secs);
            }
            if it.item_type.as_deref() == Some("Episode") {
                let series_key = it
                    .series_id
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .or_else(|| it.series_name.as_deref().filter(|s| !s.is_empty()))
                    .map(|s| s.to_ascii_lowercase());
                if let Some(key) = series_key {
                    if !seen_series.insert(key) {
                        continue;
                    }
                }
            }
            let ep_label = if it.item_type.as_deref() == Some("Episode") {
                let s_name = it.series_name.as_deref().filter(|s| !s.is_empty());
                match (s_name, it.parent_index_number, it.index_number) {
                    (Some(sn), Some(s), Some(e)) => Some(format!("{sn} · S{s}E{e}")),
                    (Some(sn), _, Some(e)) => Some(format!("{sn} · E{e}")),
                    (Some(sn), _, _) => Some(format!("{sn} · {}", it.name)),
                    _ => None,
                }
            } else {
                None
            };
            let mut item = self.jf_map_item(it, "movie", 560, 85);
            if let Some(lbl) = ep_label {
                item.name = lbl;
            }
            items.push(item);
        }
        Ok(ResumeList { items, positions })
    }

    /// Films the profile has watched, newest played first, at most `WATCHED_MOVIES_LIMIT`.
    pub fn fetch_watched_movies(
        &self,
        profile_id: Option<&str>,
    ) -> Result<Vec<CatalogItem>, String> {
        if !self.is_jellyfin {
            return Ok(Vec::new());
        }
        // Strict on purpose: the fallback session is the main account, and one profile's
        // watched people must never come from another profile's session.
        let sess = self.jf_session_for_profile_strict(profile_id)?;
        let uid = profile_id
            .filter(|s| !s.is_empty())
            .unwrap_or(&sess.user_id);
        let url = format!(
            "{}/Users/{}/Items?Filters=IsPlayed&SortBy=DatePlayed&SortOrder=Descending&Recursive=true&IncludeItemTypes=Movie&Fields=People,ProviderIds&Limit={}",
            self.config.base_url,
            percent_encode(uid),
            WATCHED_MOVIES_LIMIT,
        );
        let body = self
            .jf_get_bytes(&url, Some(&sess.access_token))
            .map_err(HttpError::into_string)?;
        let env: JfItemsEnvelope = parse_json(&body)?;
        let items = env
            .items
            .into_iter()
            .filter(|it| it.item_type.as_deref() == Some("Movie"))
            // A server that ignores the filter must not make every film look watched.
            .filter(|it| {
                !matches!(
                    it.user_data.as_ref().and_then(|ud| ud.played),
                    Some(false)
                )
            })
            .take(WATCHED_MOVIES_LIMIT)
            .map(|it| self.jf_map_item(it, "movie", 560, 85))
            .collect();
        Ok(items)
    }

    /// First episode up next for a series; `Ok(None)` when there is none or it does not belong to the series.
    pub fn fetch_next_up(
        &self,
        series_id: &str,
        profile_id: Option<&str>,
    ) -> Result<Option<NextUp>, String> {
        if !self.is_jellyfin {
            return Ok(None);
        }
        let sess = self.jf_session_for_profile(profile_id)?;
        let uid = profile_id
            .filter(|s| !s.is_empty())
            .unwrap_or(&sess.user_id);
        let url = format!(
            "{}/Shows/NextUp?SeriesId={}&UserId={}&Limit=1",
            self.config.base_url,
            percent_encode(series_id),
            percent_encode(uid),
        );
        let body = self
            .jf_get_bytes(&url, Some(&sess.access_token))
            .map_err(HttpError::into_string)?;
        let env: JfItemsEnvelope = parse_json(&body)?;
        let Some(it) = env.items.into_iter().next() else {
            return Ok(None);
        };
        let Some(season) = it.parent_index_number else {
            return Ok(None);
        };
        let Some(number) = it.index_number else {
            return Ok(None);
        };
        let Some(item_series) = it.series_id.as_deref() else {
            return Ok(None);
        };
        if !item_series.eq_ignore_ascii_case(series_id) {
            return Ok(None);
        }
        let started = it
            .user_data
            .as_ref()
            .and_then(|ud| ud.playback_position_ticks)
            .is_some_and(|ticks| ticks > 0.0);
        Ok(Some(NextUp {
            episode_id: it.id,
            season,
            number,
            started,
        }))
    }

    pub fn fetch_continue_watching(&self, profile_id: Option<&str>) -> Result<Vec<CatalogItem>, String> {
        self.fetch_resume_list(profile_id).map(|l| l.items)
    }

    pub fn search(&self, query: &str, catalogs: &[CatalogRef]) -> Result<Vec<CatalogItem>, String> {
        self.search_while(query, catalogs, &|| true)
    }

    pub fn search_while(
        &self,
        query: &str,
        catalogs: &[CatalogRef],
        wanted: &(dyn Fn() -> bool + Sync),
    ) -> Result<Vec<CatalogItem>, String> {
        self.search_each(query, catalogs, wanted, &|_: &[CatalogItem]| {})
    }

    /// Like `search_while`, also handing each successful non-empty catalog answer to
    /// `on_answer` from the worker right after it arrives.
    pub fn search_each(
        &self,
        query: &str,
        catalogs: &[CatalogRef],
        wanted: &(dyn Fn() -> bool + Sync),
        on_answer: &(dyn Fn(&[CatalogItem]) + Sync),
    ) -> Result<Vec<CatalogItem>, String> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        if self.is_jellyfin {
            let items = self.jf_search(q)?;
            if !items.is_empty() {
                on_answer(&items);
            }
            return Ok(items);
        }
        let answers = Mutex::new(Vec::with_capacity(catalogs.len()));
        let next = AtomicUsize::new(0);
        let workers = MAX_OPEN_SEARCHES.min(catalogs.len());
        std::thread::scope(|s| {
            for _ in 0..workers {
                s.spawn(|| loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    if index >= catalogs.len() || !wanted() {
                        break;
                    }
                    let res = self.search_catalog(q, &catalogs[index]);
                    if let Ok(items) = &res {
                        if !items.is_empty() {
                            on_answer(items);
                        }
                    }
                    answers.lock().unwrap().push((index, res));
                });
            }
        });
        let mut answers = answers.into_inner().unwrap();
        answers.sort_by_key(|(index, _)| *index);
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut last_err = None;
        for (_, res) in answers {
            match res {
                Ok(items) => {
                    for item in items {
                        if seen.insert(item.id.clone()) {
                            out.push(item);
                        }
                    }
                }
                Err(e) => {
                    if last_err.is_none() {
                        last_err = Some(e);
                    }
                }
            }
        }
        if out.is_empty() {
            if let Some(e) = last_err {
                return Err(e);
            }
        }
        Ok(out)
    }

    fn search_catalog(
        &self,
        query: &str,
        cat: &CatalogRef,
    ) -> Result<Vec<CatalogItem>, String> {
        let url = format!(
            "{}{}/catalog/{}/{}/search={}.json",
            self.config.base_url,
            self.stremio_prefix(),
            percent_encode(&cat.media_type),
            percent_encode(&cat.id),
            percent_encode(query),
        );
        let body = self.get_bytes(&url, false).map_err(HttpError::into_string)?;
        let dto: CatalogResponseDto = parse_json(&body)?;
        Ok(dto
            .metas
            .into_iter()
            .map(catalog_item_from_meta)
            .collect())
    }

    pub fn fetch_catalog(
        &self,
        media_type: &str,
        catalog_id: &str,
    ) -> Result<Vec<CatalogItem>, String> {
        self.fetch_catalog_page(media_type, catalog_id, 0)
    }

    pub fn fetch_catalog_page(
        &self,
        media_type: &str,
        catalog_id: &str,
        start: usize,
    ) -> Result<Vec<CatalogItem>, String> {
        if self.is_jellyfin {
            return self.jf_fetch_catalog(media_type, catalog_id, start);
        }
        let url = if start == 0 {
            format!(
                "{}{}/catalog/{}/{}.json",
                self.config.base_url,
                self.stremio_prefix(),
                percent_encode(media_type),
                percent_encode(catalog_id),
            )
        } else {
            format!(
                "{}{}/catalog/{}/{}/skip={}.json",
                self.config.base_url,
                self.stremio_prefix(),
                percent_encode(media_type),
                percent_encode(catalog_id),
                start,
            )
        };
        let body = match self.get_bytes(&url, false) {
            Ok(body) => body,
            Err(HttpError::Status(404)) if start > 0 => return Ok(Vec::new()),
            Err(e) => return Err(e.into_string()),
        };
        let dto: CatalogResponseDto = parse_json(&body)?;
        Ok(dto
            .metas
            .into_iter()
            .map(catalog_item_from_meta)
            .collect())
    }

    pub fn fetch_streams(
        &self,
        media_type: &str,
        item_id: &str,
    ) -> Result<Vec<StreamVersion>, String> {
        if self.is_jellyfin {
            return self.jf_fetch_streams(item_id);
        }
        let url = format!(
            "{}{}/stream/{}/{}.json",
            self.config.base_url,
            self.stremio_prefix(),
            percent_encode(media_type),
            percent_encode(item_id),
        );
        let body = self.get_bytes(&url, false).map_err(HttpError::into_string)?;
        let dto: StreamsResponseDto = parse_json(&body)?;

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
            let raw_title = match (
                s.title.as_deref().map(str::trim).filter(|t| !t.is_empty()),
                s.description
                    .as_deref()
                    .map(str::trim)
                    .filter(|d| !d.is_empty()),
            ) {
                (Some(t), Some(d)) if !t.eq_ignore_ascii_case(d) && !t.contains(d) => {
                    format!("{t}\n{d}")
                }
                (Some(t), _) => t.to_string(),
                (None, Some(d)) => d.to_string(),
                (None, None) => String::new(),
            };
            let hints = s.behavior_hints.as_ref();
            let filename = hints
                .and_then(|h| h.filename.as_deref())
                .map(str::trim)
                .filter(|f| !f.is_empty());
            let mut title = if raw_title.is_empty() {
                filename.unwrap_or("").to_string()
            } else {
                raw_title
            };
            if let Some(fn_str) = filename {
                if !title.to_ascii_lowercase().contains(&fn_str.to_ascii_lowercase()) {
                    title = format!("{title}\n{fn_str}");
                }
            }
            let mut parsed = parse_stream_metadata(&name, &title, &resolved_url);
            parsed.title = title;
            if parsed.size_label.is_none() {
                if let Some(sz) = hints.and_then(|h| h.video_size).filter(|&b| b > 0) {
                    parsed.size_label = Some(format_byte_size(sz));
                }
            }
            out.push(parsed);
        }
        Ok(out)
    }

    pub fn fetch_seasons(&self, series_id: &str) -> Result<Vec<Season>, String> {
        if self.is_jellyfin {
            return self.jf_fetch_seasons(series_id);
        }
        let meta = self.stremio_fetch_meta_videos(series_id)?;
        let mut nums: Vec<u32> = meta
            .iter()
            .filter_map(|v| v.season)
            .collect();
        nums.sort_unstable();
        nums.dedup();
        Ok(nums
            .into_iter()
            .map(|n| Season {
                id: format!("season:{n}"),
                number: n,
                name: if n == 0 {
                    "Speciali".to_string()
                } else {
                    format!("Stagione {n}")
                },
            })
            .collect())
    }

    pub fn fetch_episodes(
        &self,
        series_id: &str,
        season: &Season,
    ) -> Result<Vec<Episode>, String> {
        if self.is_jellyfin {
            return self.jf_fetch_episodes(series_id, &season.id, season.number);
        }
        let meta = self.stremio_fetch_meta_videos(series_id)?;
        Ok(meta
            .into_iter()
            .filter(|v| v.season == Some(season.number))
            .map(|v| Episode {
                id: v.id,
                season_number: season.number,
                episode_number: v.episode.unwrap_or(0),
                name: v.title.or(v.name).unwrap_or_else(|| "Episodio".to_string()),
                description: v.overview.or(v.description),
                runtime_minutes: None,
                image_url: v.thumbnail,
                premiere_date: None,
            })
            .collect())
    }

    fn stremio_fetch_meta_videos(&self, series_id: &str) -> Result<Vec<StremioVideoDto>, String> {
        let url = format!(
            "{}{}/meta/series/{}.json",
            self.config.base_url,
            self.stremio_prefix(),
            percent_encode(series_id),
        );
        let body = self.get_bytes(&url, false).map_err(HttpError::into_string)?;
        let dto: StremioMetaEnvelope = parse_json(&body)?;
        Ok(dto.meta.map(|m| m.videos).unwrap_or_default())
    }

    pub fn fetch_provider_ids(&self, item_id: &str) -> (Option<String>, Option<String>) {
        if !self.is_jellyfin {
            return (None, None);
        }
        let Ok(sess) = self.jf_ensure_session() else {
            return (None, None);
        };
        let url = format!(
            "{}/Users/{}/Items/{}?Fields=ProviderIds",
            self.config.base_url,
            percent_encode(&sess.user_id),
            percent_encode(item_id),
        );
        let Ok(body) = self.jf_get_bytes(&url, Some(&sess.access_token)) else {
            return (None, None);
        };
        let Ok(item) = parse_json::<JfItem>(&body) else {
            return (None, None);
        };
        (
            jf_provider_id(item.provider_ids.as_ref(), "Tmdb"),
            jf_provider_id(item.provider_ids.as_ref(), "Imdb"),
        )
    }

    fn jf_fetch_seasons(&self, series_id: &str) -> Result<Vec<Season>, String> {
        let sess = self.jf_ensure_session()?;
        let url = format!(
            "{}/Shows/{}/Seasons?UserId={}",
            self.config.base_url,
            percent_encode(series_id),
            percent_encode(&sess.user_id),
        );
        let body = self
            .jf_get_bytes(&url, Some(&sess.access_token))
            .map_err(HttpError::into_string)?;
        let env: JfItemsEnvelope = parse_json(&body)?;
        Ok(env
            .items
            .into_iter()
            .enumerate()
            .map(|(idx, it)| {
                let num = it.index_number.unwrap_or((idx + 1) as u32);
                Season {
                    id: it.id,
                    number: num,
                    name: if it.name.is_empty() {
                        format!("Stagione {num}")
                    } else {
                        it.name
                    },
                }
            })
            .collect())
    }

    fn jf_fetch_episodes(
        &self,
        series_id: &str,
        season_id: &str,
        fallback_season_num: u32,
    ) -> Result<Vec<Episode>, String> {
        let sess = self.jf_ensure_session()?;
        let url = format!(
            "{}/Shows/{}/Episodes?SeasonId={}&UserId={}&Fields=Overview,RunTimeTicks,ImageTags,PremiereDate",
            self.config.base_url,
            percent_encode(series_id),
            percent_encode(season_id),
            percent_encode(&sess.user_id),
        );
        let body = self
            .jf_get_bytes(&url, Some(&sess.access_token))
            .map_err(HttpError::into_string)?;
        let env: JfItemsEnvelope = parse_json(&body)?;
        Ok(env
            .items
            .into_iter()
            .enumerate()
            .map(|(idx, it)| {
                let ep_num = it.index_number.unwrap_or((idx + 1) as u32);
                let s_num = it.parent_index_number.unwrap_or(fallback_season_num);
                let runtime_minutes = it
                    .run_time_ticks
                    .filter(|&t| t > 0)
                    .map(|t| (t / 600_000_000) as u32)
                    .filter(|&m| m > 0);
                let own_primary = jf_image_tag(it.image_tags.as_ref(), "Primary");
                let image_url = Some(self.jf_image_address(&it.id, "Primary", own_primary, 360, 75));
                let premiere_date = it.premiere_date.as_deref().and_then(format_iso_date_it);
                Episode {
                    id: it.id,
                    season_number: s_num,
                    episode_number: ep_num,
                    name: if it.name.is_empty() {
                        format!("Episodio {ep_num}")
                    } else {
                        it.name
                    },
                    description: it.overview,
                    runtime_minutes,
                    image_url,
                    premiere_date,
                }
            })
            .collect())
    }

    fn resolve_image_url(&self, url: &str) -> String {
        let resolved = self.resolve_url(url);
        if same_origin(&self.config.base_url, &resolved) {
            without_api_key(&resolved)
        } else {
            resolved
        }
    }

    /// Looks only in the disk cache: no network request and no session needed.
    pub fn cached_image(&self, url: &str) -> Option<ImageRgba> {
        let resolved = self.resolve_image_url(url);
        let cache = self.image_cache.as_ref()?;
        let cached = cache.load(&resolved)?;
        decode_image_rgba(&cached).ok()
    }

    pub fn fetch_image(&self, url: &str) -> Result<ImageRgba, String> {
        let resolved = self.resolve_image_url(url);
        if let Some(cache) = &self.image_cache {
            if let Some(cached) = cache.load(&resolved) {
                if let Ok(rgba) = decode_image_rgba(&cached) {
                    return Ok(rgba);
                }
            }
        }
        let ticket = self.image_cache.as_ref().map(|c| c.ticket()).unwrap_or(0);
        let fetched = self.fetch_image_network(&resolved)?;
        let rgba = decode_image_rgba(&fetched)?;
        if let Some(cache) = &self.image_cache {
            cache.save(&resolved, &fetched, ticket);
        }
        Ok(rgba)
    }

    fn fetch_image_network(&self, resolved: &str) -> Result<Vec<u8>, String> {
        if self.is_jellyfin {
            let token = self
                .jf_session
                .lock()
                .unwrap()
                .as_ref()
                .map(|s| s.access_token.clone());
            self.jf_get_image_bytes(resolved, token.as_deref())
                .map_err(HttpError::into_string)
        } else {
            self.get_bytes(resolved, false)
                .map_err(HttpError::into_string)
        }
    }

    fn jf_ensure_session(&self) -> Result<JellyfinSession, String> {
        if let Some(sess) = self.jf_session.lock().unwrap().clone() {
            return Ok(sess);
        }
        let url = format!("{}/Users/AuthenticateByName", self.config.base_url);
        let payload = serde_json::json!({
            "Username": self.config.uuid,
            "Pw": self.config.password,
        });
        let body = serde_json::to_vec(&payload)
            .map_err(|_| "Impossibile preparare la richiesta.".to_string())?;
        let resp = self
            .agent
            .post(&url)
            .config()
            .max_redirects(0)
            .build()
            .header("Content-Type", "application/json")
            .header("Authorization", JF_AUTH_HEADER)
            .header("X-Emby-Authorization", JF_AUTH_HEADER)
            .send(&body[..])
            .map_err(|e| HttpError::from_ureq(e).into_string())?;
        ensure_not_redirect(&resp).map_err(HttpError::into_string)?;
        let bytes = resp
            .into_body()
            .read_to_vec()
            .map_err(|_| HttpError::Interrupted.into_string())?;
        let auth: JfAuthResponse = parse_json(&bytes)?;
        let sess = JellyfinSession {
            access_token: auth.access_token,
            user_id: auth.user.id,
            user_name: auth.user.name,
            avatar_tag: auth.user.primary_image_tag,
        };
        *self.jf_session.lock().unwrap() = Some(sess.clone());
        Ok(sess)
    }

    fn jf_session_for_profile(&self, profile_id: Option<&str>) -> Result<JellyfinSession, String> {
        let base = self.jf_ensure_session()?;
        match self.jf_profile_session(profile_id, base.clone()) {
            Ok(sess) => Ok(sess),
            Err(_) => Ok(base),
        }
    }

    fn jf_session_for_profile_strict(
        &self,
        profile_id: Option<&str>,
    ) -> Result<JellyfinSession, String> {
        let base = self.jf_ensure_session()?;
        self.jf_profile_session(profile_id, base)
    }

    /// A token for another profile; no fallback to the base session.
    fn jf_profile_session(
        &self,
        profile_id: Option<&str>,
        base: JellyfinSession,
    ) -> Result<JellyfinSession, String> {
        let Some(target) = profile_id.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(base);
        };
        if target.eq_ignore_ascii_case(&base.user_id) {
            return Ok(base);
        }
        let cache_key = target.to_ascii_lowercase();
        if let Some(cached) = self.profile_tokens.lock().unwrap().get(&cache_key).cloned() {
            return Ok(cached);
        }
        let url = format!("{}/AIOStreams/Token", self.config.base_url);
        let payload = serde_json::json!({
            "UserId": target,
            "Pw": "",
        });
        let body = serde_json::to_vec(&payload)
            .map_err(|_| PROFILE_ACCESS_ERROR.to_string())?;
        let resp = self
            .agent
            .post(&url)
            .config()
            .max_redirects(0)
            .build()
            .header("Content-Type", "application/json")
            .header("Authorization", JF_AUTH_HEADER)
            .header("X-Emby-Authorization", JF_AUTH_HEADER)
            .header("X-Emby-Token", &base.access_token)
            .send(&body[..])
            .map_err(|_| PROFILE_ACCESS_ERROR.to_string())?;
        ensure_not_redirect(&resp).map_err(|_| PROFILE_ACCESS_ERROR.to_string())?;
        let bytes = resp
            .into_body()
            .read_to_vec()
            .map_err(|_| PROFILE_ACCESS_ERROR.to_string())?;
        let auth: JfAuthResponse = serde_json::from_slice(&bytes)
            .map_err(|_| PROFILE_ACCESS_ERROR.to_string())?;
        let switched = JellyfinSession {
            access_token: auth.access_token,
            user_id: auth.user.id,
            user_name: auth.user.name,
            avatar_tag: auth.user.primary_image_tag,
        };
        self.profile_tokens
            .lock()
            .unwrap()
            .insert(cache_key, switched.clone());
        Ok(switched)
    }

    pub fn can_report_for(&self, profile_id: &str) -> bool {
        self.is_jellyfin
            && self.config.active_profile_id.as_deref() == Some(profile_id)
            && self
                .jf_session_for_profile_strict(Some(profile_id))
                .is_ok()
    }

    fn jf_get_bytes(&self, url: &str, token: Option<&str>) -> Result<Vec<u8>, HttpError> {
        self.jf_get_following(url, token, false, false)
    }

    fn jf_get_image_bytes(&self, url: &str, token: Option<&str>) -> Result<Vec<u8>, HttpError> {
        self.jf_get_following(url, token, true, false)
    }

    fn jf_get_following(
        &self,
        start: &str,
        token: Option<&str>,
        smaller_poster: bool,
        require_success: bool,
    ) -> Result<Vec<u8>, HttpError> {
        let mut current = start.to_string();
        for hop in 0..=JF_MAX_REDIRECTS {
            let same = same_origin(&self.config.base_url, &current);
            let req = self.agent.get(&current).config().max_redirects(0).build();
            let req = if same {
                let req = req
                    .header("Authorization", JF_AUTH_HEADER)
                    .header("X-Emby-Authorization", JF_AUTH_HEADER);
                match token {
                    Some(tok) => req.header("X-Emby-Token", tok),
                    None => req,
                }
            } else {
                req
            };
            let resp = req.call().map_err(HttpError::from_ureq)?;
            let code = resp.status().as_u16();
            if (300..400).contains(&code) {
                if !matches!(code, 301 | 302 | 303 | 307 | 308) || hop == JF_MAX_REDIRECTS {
                    return Err(HttpError::Unreadable);
                }
                let location = resp
                    .headers()
                    .get("location")
                    .and_then(|v| std::str::from_utf8(v.as_bytes()).ok())
                    .and_then(|v| resolve_location(&current, v));
                // Drain the redirect body so the connection can be reused.
                let _ = resp
                    .into_body()
                    .into_with_config()
                    .limit(JF_REDIRECT_BODY_LIMIT)
                    .read_to_vec();
                let location = location.ok_or(HttpError::Unreadable)?;
                if smaller_poster && hop == 0 {
                    if let Some(address) = smaller_poster_redirect(start, &location) {
                        if let Ok(bytes) =
                            self.jf_get_following(&address, token, false, true)
                        {
                            return Ok(bytes);
                        }
                    }
                }
                current = location;
                continue;
            }
            if require_success && !(200..300).contains(&code) {
                return Err(HttpError::Status(code));
            }
            return resp
                .into_body()
                .read_to_vec()
                .map_err(|_| HttpError::Interrupted);
        }
        Err(HttpError::Unreadable)
    }

    fn jf_fetch_profiles(&self) -> Result<Vec<Profile>, String> {
        let sess = self.jf_ensure_session()?;
        let users_url = format!("{}/Users", self.config.base_url);
        let users = match self.jf_get_bytes(&users_url, Some(&sess.access_token)) {
            Ok(bytes) => serde_json::from_slice::<Vec<JfUser>>(&bytes).unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        let list = if users.is_empty() {
            vec![JfUser {
                id: sess.user_id.clone(),
                name: sess.user_name.clone(),
                primary_image_tag: sess.avatar_tag.clone(),
            }]
        } else {
            users
        };
        let mut out = Vec::with_capacity(list.len());
        let mut urls = Vec::with_capacity(list.len());
        for u in &list {
            let avatar_url = u.primary_image_tag.as_ref().map(|tag| {
                format!(
                    "{}/Users/{}/Images/Primary?tag={}&maxWidth=160&quality=80",
                    self.config.base_url,
                    percent_encode(&u.id),
                    percent_encode(tag),
                )
            });
            urls.push(avatar_url);
        }
        // Fetch all profile avatars in parallel so startup isn't blocked by sequential HTTP calls
        let avatars: Vec<Option<ImageRgba>> = std::thread::scope(|s| {
            let handles: Vec<_> = urls
                .iter()
                .map(|opt_url| {
                    let u = opt_url.clone();
                    s.spawn(move || u.as_deref().and_then(|url| self.fetch_image(url).ok()))
                })
                .collect();
            handles.into_iter().map(|h| h.join().ok().flatten()).collect()
        });
        for (u, (avatar_url, avatar_rgba)) in list.into_iter().zip(urls.into_iter().zip(avatars)) {
            out.push(Profile {
                id: u.id,
                name: u.name,
                uuid: self.config.uuid.clone(),
                password: Some(self.config.password.clone()),
                avatar_url,
                avatar_rgba,
            });
        }
        Ok(out)
    }

    fn jf_fetch_manifest(&self) -> Result<Manifest, String> {
        let sess = self.jf_ensure_session()?;
        let url = format!(
            "{}/Users/{}/Views",
            self.config.base_url,
            percent_encode(&sess.user_id)
        );
        let body = self
            .jf_get_bytes(&url, Some(&sess.access_token))
            .map_err(HttpError::into_string)?;
        let env: JfItemsEnvelope = parse_json(&body)?;
        let catalogs = env
            .items
            .into_iter()
            .filter(|it| {
                it.aiostreams
                    .as_ref()
                    .and_then(|v| v.get("genreRequired"))
                    .and_then(|v| v.as_bool())
                    != Some(true)
            })
            .filter_map(|it| {
                let collection_type = it.collection_type.as_deref().map(str::to_ascii_lowercase);
                let media_type = match collection_type.as_deref() {
                    Some("livetv") => return None,
                    Some("tvshows") | Some("series") => "series",
                    Some("movies") | Some("movie") => "movie",
                    _ => MIXED_MEDIA_TYPE,
                };
                Some(CatalogRef {
                    media_type: media_type.to_string(),
                    id: it.id,
                    name: it.name,
                })
            })
            .collect();
        Ok(Manifest {
            id: "aiostreams.jellyfin".to_string(),
            name: "AIOStreams (Jellyfin)".to_string(),
            version: "1.0.0".to_string(),
            description: None,
            logo: None,
            types: vec!["movie".to_string(), "series".to_string()],
            catalogs,
            search_catalogs: Vec::new(),
        })
    }

    fn jf_search(&self, query: &str) -> Result<Vec<CatalogItem>, String> {
        let sess = self.jf_ensure_session()?;
        let url = format!(
            "{}/Users/{}/Items?SearchTerm={}&Recursive=true&IncludeItemTypes=Movie,Series&Fields=Overview,CommunityRating,ProductionYear,ImageTags,BackdropImageTags,Genres,People,ProviderIds,PremiereDate&Limit=40",
            self.config.base_url,
            percent_encode(&sess.user_id),
            percent_encode(query),
        );
        let body = self
            .jf_get_bytes(&url, Some(&sess.access_token))
            .map_err(HttpError::into_string)?;
        let env: JfItemsEnvelope = parse_json(&body)?;
        Ok(env
            .items
            .into_iter()
            .map(|it| self.jf_map_item(it, "movie", POSTER_REQUEST_W, 78))
            .collect())
    }

    // `{base}/Items/{id}/Images/{kind}?tag={tag}&maxWidth={w}&quality={q}`, tag left out when absent.
    fn jf_image_address(
        &self,
        id: &str,
        kind: &str,
        tag: Option<&str>,
        width: u32,
        quality: u32,
    ) -> String {
        let mut url = format!(
            "{}/Items/{}/Images/{}?",
            self.config.base_url,
            percent_encode(id),
            kind,
        );
        if let Some(tag) = tag.filter(|t| !t.is_empty()) {
            url.push_str(&format!("tag={}&", percent_encode(tag)));
        }
        url.push_str(&format!("maxWidth={width}&quality={quality}"));
        url
    }

    fn jf_map_item(
        &self,
        it: JfItem,
        fallback_type: &str,
        poster_width: u32,
        poster_quality: u32,
    ) -> CatalogItem {
        let image_tags = it.image_tags.as_ref();
        let own_primary = jf_image_tag(image_tags, "Primary");
        let own_logo = jf_image_tag(image_tags, "Logo");
        let own_thumb = jf_image_tag(image_tags, "Thumb");
        let is_episode = it.item_type.as_deref() == Some("Episode");
        let series_id = it.series_id.as_deref();
        let poster = Some(self.jf_image_address(
            &it.id,
            "Primary",
            own_primary,
            poster_width,
            poster_quality,
        ));
        let own_backdrop = it
            .backdrop_image_tags
            .iter()
            .find(|t| !t.is_empty())
            .map(|tag| (it.id.as_str(), tag.as_str()));
        let parent_backdrop = it
            .parent_backdrop_image_tags
            .iter()
            .find(|t| !t.is_empty())
            .and_then(|tag| {
                jf_parent_target(it.parent_backdrop_item_id.as_deref(), series_id, tag)
            });
        let backdrop_target = if is_episode {
            parent_backdrop.or(own_backdrop)
        } else {
            own_backdrop
        };
        let backdrop = backdrop_target
            .map(|(id, tag)| self.jf_image_address(id, "Backdrop/0", Some(tag), 1280, 78));
        let own_logo_address =
            own_logo.map(|tag| self.jf_image_address(&it.id, "Logo", Some(tag), 500, 90));
        let parent_logo = it
            .parent_logo_image_tag
            .as_deref()
            .filter(|t| !t.is_empty())
            .and_then(|tag| {
                let (id, tag) = jf_parent_target(it.parent_logo_item_id.as_deref(), series_id, tag)?;
                Some(self.jf_image_address(id, "Logo", Some(tag), 500, 90))
            });
        let logo = if is_episode {
            parent_logo.or(own_logo_address)
        } else {
            own_logo_address
        };
        let mut landscape = Vec::new();
        if is_episode {
            landscape.push(self.jf_image_address(&it.id, "Primary", own_primary, 560, 85));
            if let Some(tag) = it
                .parent_thumb_image_tag
                .as_deref()
                .filter(|t| !t.is_empty())
            {
                if let Some((id, tag)) =
                    jf_parent_target(it.parent_thumb_item_id.as_deref(), series_id, tag)
                {
                    landscape.push(self.jf_image_address(id, "Thumb", Some(tag), 560, 85));
                }
            }
        } else if let Some(tag) = own_thumb {
            landscape.push(self.jf_image_address(&it.id, "Thumb", Some(tag), 560, 85));
        }
        // Card size: the 1280 px backdrop is for the banner and the title page.
        if let Some((id, tag)) = backdrop_target {
            landscape.push(self.jf_image_address(id, "Backdrop/0", Some(tag), 560, 85));
        }
        let imdb_id = jf_provider_id(it.provider_ids.as_ref(), "Imdb");
        let tmdb_id = jf_provider_id(it.provider_ids.as_ref(), "Tmdb");
        let item_media_type = match it.item_type.as_deref() {
            Some("Series") => "series".to_string(),
            Some("Movie") => "movie".to_string(),
            _ => fallback_type.to_string(),
        };
        let progress_percent = it
            .user_data
            .as_ref()
            .and_then(|ud| ud.played_percentage)
            .filter(|&p| p > 0.5 && p < 99.5);
        let resume_position_secs = it
            .user_data
            .as_ref()
            .and_then(|ud| ud.playback_position_ticks)
            .filter(|&ticks| ticks > 0.0)
            .map(|ticks| ticks / 10_000_000.0);
        let directors: Vec<String> = it
            .people
            .iter()
            .filter(|p| p.role_type.as_deref() == Some("Director"))
            .map(|p| p.name.trim())
            .filter(|name| !name.is_empty())
            .take(5)
            .map(str::to_string)
            .collect();
        let cast: Vec<String> = it
            .people
            .into_iter()
            .filter(|p| {
                !p.name.is_empty()
                    && matches!(p.role_type.as_deref(), Some("Actor") | None)
            })
            .take(5)
            .map(|p| p.name)
            .collect();
        let release_date = if is_episode {
            None
        } else {
            it.premiere_date
                .as_deref()
                .and_then(|s| s.get(..10))
                .filter(|head| crate::tmdb_titles::days_between(head, head).is_some())
                .map(str::to_string)
        };
        let series_ended = it.item_type.as_deref() == Some("Series")
            && it
                .status
                .as_deref()
                .map(|s| s.eq_ignore_ascii_case("Ended"))
                .unwrap_or(false);
        let episode_of = is_episode.then(|| EpisodeOf {
            series_id: it.series_id.clone().unwrap_or_default(),
            season: it.parent_index_number,
            number: it.index_number,
        });
        CatalogItem {
            id: it.id,
            media_type: item_media_type,
            name: it.name,
            poster,
            backdrop,
            logo,
            landscape,
            poster_shape: Some("poster".to_string()),
            description: it.overview,
            release_info: it.production_year.map(|y| y.to_string()),
            imdb_rating: it.community_rating.map(|r| format!("{r:.1}")),
            imdb_id,
            tmdb_id,
            progress_percent,
            genres: it.genres.into_iter().take(4).collect(),
            cast,
            release_date,
            directors,
            series_ended,
            poster_rgba: None,
            resume_position_secs,
            episode_of,
            // AIOStreams' Jellyfin API sends no awards.
            oscar_in_awards: None,
        }
    }

    fn jf_fetch_catalog(
        &self,
        media_type: &str,
        catalog_id: &str,
        start: usize,
    ) -> Result<Vec<CatalogItem>, String> {
        let sess = self.jf_ensure_session()?;
        let mut url = format!(
            "{}/Users/{}/Items?ParentId={}&Recursive=true&IncludeItemTypes=Movie,Series&Fields=Overview,CommunityRating,ProductionYear,ImageTags,BackdropImageTags,Genres,People,ProviderIds,PremiereDate&Limit=60",
            self.config.base_url,
            percent_encode(&sess.user_id),
            percent_encode(catalog_id),
        );
        if start > 0 {
            url.push_str(&format!("&StartIndex={start}"));
        }
        let body = match self.jf_get_bytes(&url, Some(&sess.access_token)) {
            Ok(body) => body,
            Err(HttpError::Status(404)) if start > 0 => return Ok(Vec::new()),
            Err(e) => return Err(e.into_string()),
        };
        let env: JfItemsEnvelope = parse_json(&body)?;
        let fallback_type = if media_type == MIXED_MEDIA_TYPE {
            "movie"
        } else {
            media_type
        };
        Ok(env
            .items
            .into_iter()
            .map(|it| self.jf_map_item(it, fallback_type, POSTER_REQUEST_W, 78))
            .collect())
    }

    fn jf_fetch_streams(&self, item_id: &str) -> Result<Vec<StreamVersion>, String> {
        let sess = self.jf_ensure_session()?;
        let url = format!(
            "{}/Items/{}/PlaybackInfo?UserId={}",
            self.config.base_url,
            percent_encode(item_id),
            percent_encode(&sess.user_id),
        );
        let resp = self
            .agent
            .post(&url)
            .config()
            .max_redirects(0)
            .build()
            .header("Content-Type", "application/json")
            .header("Authorization", JF_AUTH_HEADER)
            .header("X-Emby-Authorization", JF_AUTH_HEADER)
            .header("X-Emby-Token", &sess.access_token)
            .send(b"{}" as &[u8])
            .map_err(|e| HttpError::from_ureq(e).into_string())?;
        ensure_not_redirect(&resp).map_err(HttpError::into_string)?;
        let bytes = resp
            .into_body()
            .read_to_vec()
            .map_err(|_| HttpError::Interrupted.into_string())?;
        let info: JfPlaybackInfoResponse = parse_json(&bytes)?;

        let mut out = Vec::new();
        for ms in info.media_sources {
            let ms_id = ms.id.unwrap_or_else(|| item_id.to_string());
            let raw_url = if let Some(direct) = ms.direct_stream_url.filter(|s| !s.is_empty()) {
                self.resolve_url(&direct)
            } else if let Some(path) = ms.path.filter(|p| p.starts_with("http://") || p.starts_with("https://")) {
                path
            } else {
                let container = ms.container.as_deref().unwrap_or("mkv");
                format!(
                    "{}/Videos/{}/stream.{}?MediaSourceId={}&Static=true&api_key={}",
                    self.config.base_url,
                    percent_encode(item_id),
                    percent_encode(container),
                    percent_encode(&ms_id),
                    percent_encode(&sess.access_token),
                )
            };
            let title = ms.name.unwrap_or_else(|| "Stream".to_string());
            let mut parsed = parse_stream_metadata(&title, &title, &raw_url);
            if let Some(ref aio) = ms.aiostreams {
                parsed.from_aiostreams = true;
                parsed.quality = aio.quality.clone().filter(|s| !s.is_empty());
                parsed.editions = aio
                    .editions
                    .iter()
                    .filter(|s| !s.is_empty())
                    .cloned()
                    .collect();
                parsed.service = aio.service.clone().filter(|s| !s.is_empty());
                parsed.visual_tags = aio.visual_tags.clone();
                parsed.audio_tags = aio.audio_tags.clone();
                parsed.media_info_quality =
                    aio.media_info_quality.clone().filter(|s| !s.is_empty());
                parsed.version_id = aio.id.clone().filter(|s| !s.is_empty());
                parsed.release = aio.release.clone().filter(|s| !s.is_empty());
                parsed.server_cached = aio.cached;
                if let Some(res) = aio.resolution.as_deref().filter(|s| !s.is_empty()) {
                    parsed.resolution = Some(res.to_string());
                }
                if let Some(enc) = aio.encode.as_deref().map(|s| s.to_ascii_lowercase()) {
                    parsed.video_codec = match enc.as_str() {
                        "hevc" | "h265" | "x265" => Some(VideoCodec::Hevc),
                        "h264" | "avc" | "x264" => Some(VideoCodec::H264),
                        "av1" => Some(VideoCodec::Av1),
                        "vp9" => Some(VideoCodec::Vp9),
                        other if !other.is_empty() => Some(VideoCodec::Unknown(other.to_string())),
                        _ => parsed.video_codec,
                    };
                }
                for vt in &aio.visual_tags {
                    let u = vt.to_ascii_uppercase();
                    if u.contains("DV") || u.contains("DOVI") || u.contains("DOLBY VISION") {
                        parsed.dynamic_range = DynamicRange::DolbyVision;
                        break;
                    } else if u.contains("HDR10+") || u.contains("HDR10PLUS") {
                        parsed.dynamic_range = DynamicRange::Hdr10Plus;
                    } else if u.contains("HDR") && parsed.dynamic_range == DynamicRange::Sdr {
                        parsed.dynamic_range = DynamicRange::Hdr10;
                    } else if u.contains("HLG") && parsed.dynamic_range == DynamicRange::Sdr {
                        parsed.dynamic_range = DynamicRange::Hlg;
                    }
                }
                for at in &aio.audio_tags {
                    let u = at.to_ascii_uppercase();
                    if u.contains("ATMOS") {
                        parsed.dolby_atmos = true;
                    }
                    if parsed.audio_codec.is_none() {
                        parsed.audio_codec = if u.contains("TRUEHD") {
                            Some(AudioCodec::TrueHd)
                        } else if u.contains("DD+") || u.contains("EAC3") || u.contains("E-AC-3") {
                            Some(AudioCodec::Eac3)
                        } else if u.contains("DD") || u.contains("AC3") || u.contains("AC-3") {
                            Some(AudioCodec::Ac3)
                        } else if u.contains("DTS") {
                            Some(AudioCodec::Dts)
                        } else if u.contains("FLAC") {
                            Some(AudioCodec::Flac)
                        } else if u.contains("OPUS") {
                            Some(AudioCodec::Opus)
                        } else if u.contains("AAC") {
                            Some(AudioCodec::Aac)
                        } else {
                            None
                        };
                    }
                }
                if parsed.probed_audio_channels.is_none() {
                    for ch in &aio.audio_channels {
                        if let Some(n) = channels_from_layout(ch) {
                            parsed.probed_audio_channels = Some(n);
                            break;
                        }
                    }
                }
                if parsed.probed_audio_langs.is_empty() && !aio.languages.is_empty() {
                    for lang in &aio.languages {
                        let code = language_code(lang);
                        if !code.is_empty() && !parsed.probed_audio_langs.contains(&code) {
                            parsed.probed_audio_langs.push(code);
                        }
                    }
                }
            }
            let mut saw_probed_video = false;
            let mut saw_probed_audio = false;
            let mut saw_probed_subtitle = false;
            let mut best_audio_rank: Option<(u32, bool)> = None;
            let mut best_audio_codec: Option<AudioCodec> = None;
            let mut best_audio_channels: Option<u32> = None;
            for s in &ms.media_streams {
                let stype = s
                    .stream_type
                    .as_deref()
                    .map(|t| t.trim().to_ascii_lowercase());
                match stype.as_deref() {
                    Some("video") if !saw_probed_video => {
                        let codec_lower = s
                            .codec
                            .as_deref()
                            .map(|c| c.trim().to_ascii_lowercase())
                            .unwrap_or_default();
                        // Skip embedded cover art / attached image streams.
                        if matches!(
                            codec_lower.as_str(),
                            "mjpeg" | "jpeg" | "png" | "bmp" | "webp" | "gif" | "mjp" | "tiff"
                        ) {
                            continue;
                        }
                        saw_probed_video = true;
                        let w = s.width.unwrap_or(0);
                        let h = s.height.unwrap_or(0);
                        parsed.resolution = if w > 0 || h > 0 {
                            Some(if w >= 3400 || h >= 1800 {
                                "2160p".to_string()
                            } else if w >= 1700 || h >= 900 {
                                "1080p".to_string()
                            } else if w >= 1100 || h >= 600 {
                                "720p".to_string()
                            } else if h > 0 {
                                format!("{h}p")
                            } else {
                                format!("{w}w")
                            })
                        } else {
                            None
                        };
                        parsed.video_codec = if !codec_lower.is_empty() {
                            Some(match codec_lower.as_str() {
                                "hevc" | "h265" | "hvc1" | "hev1" => VideoCodec::Hevc,
                                "h264" | "avc" | "avc1" => VideoCodec::H264,
                                "av1" | "av01" => VideoCodec::Av1,
                                "vp9" | "vp09" => VideoCodec::Vp9,
                                other => VideoCodec::Unknown(other.to_string()),
                            })
                        } else {
                            None
                        };
                        let raw_vr = format!(
                            "{} {}",
                            s.video_range_type.as_deref().unwrap_or(""),
                            s.video_range.as_deref().unwrap_or("")
                        )
                        .to_ascii_uppercase();
                        let vr_clean = raw_vr.replace("DOVIINVALID", "");
                        parsed.dynamic_range = if vr_clean.contains("DOVI")
                            || vr_clean.contains("DOLBY")
                        {
                            DynamicRange::DolbyVision
                        } else if vr_clean.contains("HDR10PLUS") || vr_clean.contains("HDR10+") {
                            DynamicRange::Hdr10Plus
                        } else if vr_clean.contains("HDR") {
                            DynamicRange::Hdr10
                        } else if vr_clean.contains("HLG") {
                            DynamicRange::Hlg
                        } else {
                            DynamicRange::Sdr
                        };
                    }
                    Some("audio") => {
                        if !saw_probed_audio {
                            // Probed audio tracks are authoritative: drop title-inferred Atmos.
                            parsed.dolby_atmos = false;
                        }
                        saw_probed_audio = true;
                        let lang_code = s
                            .language
                            .as_deref()
                            .map(language_code)
                            .filter(|c| !c.is_empty())
                            .or_else(|| {
                                extract_lang_from_stream_label(
                                    s.display_title.as_deref().unwrap_or(""),
                                    s.title.as_deref().unwrap_or(""),
                                )
                            });
                        if let Some(code) = lang_code {
                            if !parsed.probed_audio_langs.contains(&code) {
                                parsed.probed_audio_langs.push(code);
                            }
                        }
                        let ch = s
                            .channels
                            .filter(|&c| c > 0)
                            .or_else(|| {
                                s.channel_layout
                                    .as_deref()
                                    .and_then(channels_from_layout)
                            });
                        let ch_val = ch.unwrap_or(0);
                        let is_def = s.is_default.unwrap_or(false);
                        let rank = (ch_val, is_def);
                        let parsed_codec = s.codec.as_deref().and_then(|c| {
                            let cl = c.trim().to_ascii_lowercase();
                            if cl.is_empty() {
                                None
                            } else {
                                Some(match cl.as_str() {
                                    "eac3" | "ec-3" | "e-ac-3" => AudioCodec::Eac3,
                                    "ac3" | "ac-3" => AudioCodec::Ac3,
                                    "truehd" | "mlp" => AudioCodec::TrueHd,
                                    "dts" | "dca" => AudioCodec::Dts,
                                    "opus" => AudioCodec::Opus,
                                    "flac" => AudioCodec::Flac,
                                    "aac" => AudioCodec::Aac,
                                    other => AudioCodec::Unknown(other.to_string()),
                                })
                            }
                        });
                        if best_audio_rank.map_or(true, |prev| rank > prev) {
                            best_audio_rank = Some(rank);
                            best_audio_codec = parsed_codec;
                            best_audio_channels = (ch_val > 0).then_some(ch_val);
                        }
                        let combined_audio = format!(
                            "{} {} {} {}",
                            s.title.as_deref().unwrap_or(""),
                            s.display_title.as_deref().unwrap_or(""),
                            s.profile.as_deref().unwrap_or(""),
                            s.audio_spatial_format.as_deref().unwrap_or(""),
                        )
                        .to_ascii_uppercase();
                        if combined_audio.contains("ATMOS") || combined_audio.contains("JOC") {
                            parsed.dolby_atmos = true;
                        }
                    }
                    Some("subtitle") => {
                        saw_probed_subtitle = true;
                        let lang_code = s
                            .language
                            .as_deref()
                            .map(language_code)
                            .filter(|c| !c.is_empty())
                            .or_else(|| {
                                extract_lang_from_stream_label(
                                    s.display_title.as_deref().unwrap_or(""),
                                    s.title.as_deref().unwrap_or(""),
                                )
                            });
                        if let Some(code) = lang_code {
                            if !parsed.probed_sub_langs.contains(&code) {
                                parsed.probed_sub_langs.push(code);
                            }
                        }
                    }
                    _ => {}
                }
            }
            parsed.has_probed_media_streams =
                saw_probed_video || saw_probed_audio || saw_probed_subtitle;
            if saw_probed_audio {
                parsed.audio_codec = best_audio_codec;
                if let Some(ch) = best_audio_channels {
                    parsed.probed_audio_channels = Some(ch);
                }
            }
            if let Some(sz) = ms.size.filter(|&b| b > 0) {
                // Real MediaSource size overrides any size token inferred from the title.
                parsed.size_label = Some(format_byte_size(sz));
            }
            out.push(parsed);
        }
        Ok(out)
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
                        user_err = Some(HttpError::Refused.into_string());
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
                        user_err = Some(HttpError::Unreadable.into_string());
                    }
                }
            }
            Err(HttpError::Status(404)) => {
                // This server has no such page: the manifest's error is the useful one.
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
            return Err(user_err
                .or(manifest_err)
                .unwrap_or_else(|| HttpError::Unreadable.into_string()));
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
                .map_err(|_| HttpError::Interrupted),
            Err(e) => Err(HttpError::from_ureq(e)),
        }
    }

    /// Asks an AIOStreams playback or proxy address, the server's own `/Videos/` address or
    /// any other http(s) address to resolve and cache its link, without following the
    /// redirect and without reading the body. Carries no address or text.
    pub fn prepare_stream(&self, url: &str, cancelled: &AtomicBool) -> PrepareOutcome {
        let mut current = url.to_string();
        for hop in 0..3 {
            if cancelled.load(Ordering::Relaxed) {
                return PrepareOutcome::Cancelled;
            }
            let Some(kind) = address_kind(&self.config.base_url, &current) else {
                return if hop == 0 {
                    PrepareOutcome::NotOurs
                } else {
                    PrepareOutcome::Failed
                };
            };
            let req = self
                .agent
                .get(&current)
                .config()
                .max_redirects(0)
                .max_redirects_will_error(false)
                .timeout_global(Some(Duration::from_secs(20)))
                .build()
                .header("Range", "bytes=0-0");
            let resp = match req.call() {
                Ok(resp) => resp,
                Err(_) => return PrepareOutcome::Failed,
            };
            let status = resp.status().as_u16();
            if (200..300).contains(&status) {
                return PrepareOutcome::Ready;
            }
            if (300..400).contains(&status) {
                let location = resp
                    .headers()
                    .get("location")
                    .and_then(|v| std::str::from_utf8(v.as_bytes()).ok())
                    .and_then(|raw| {
                        resolve_location(&current, raw).map(|resolved| (raw.to_string(), resolved))
                    });
                drop(resp);
                let static_clip = location.as_ref().map_or(false, |(raw, resolved)| {
                    path_contains(resolved, "/static/") || path_contains(raw, "/static/")
                });
                match kind {
                    AddressKind::Playback | AddressKind::Proxy => {
                        return if static_clip {
                            PrepareOutcome::Failed
                        } else {
                            PrepareOutcome::Ready
                        };
                    }
                    AddressKind::Other => return PrepareOutcome::Ready,
                    AddressKind::Server => {
                        if static_clip {
                            return PrepareOutcome::Failed;
                        }
                        let Some((_, next)) = location else {
                            return PrepareOutcome::Ready;
                        };
                        if hop == 2 {
                            return PrepareOutcome::Failed;
                        }
                        current = next;
                    }
                }
                continue;
            }
            return PrepareOutcome::Failed;
        }
        PrepareOutcome::Failed
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressKind {
    Playback,
    Proxy,
    Server,
    Other,
}

/// Classifies an http/https address: AIOStreams' playback or proxy path, the server's own
/// `/Videos/` path, or any other address (such as an external add-on's). `None` when not http(s).
pub fn address_kind(base_url: &str, url: &str) -> Option<AddressKind> {
    let uri = url.parse::<ureq::http::Uri>().ok()?;
    let scheme = uri.scheme_str()?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let host = uri.host()?;
    if host.is_empty() {
        return None;
    }
    let path = uri.path();
    if path.contains("/api/v1/debrid/playback/") {
        Some(AddressKind::Playback)
    } else if path.contains("/api/v1/proxy/") {
        Some(AddressKind::Proxy)
    } else if same_origin(base_url, url) && path.contains("/Videos/") {
        Some(AddressKind::Server)
    } else {
        Some(AddressKind::Other)
    }
}

fn path_contains(url: &str, needle: &str) -> bool {
    url.parse::<ureq::http::Uri>()
        .map_or(false, |uri| uri.path().contains(needle))
}

/// True when the server said it is cached, else the title's own badge.
pub fn ready_on_server(version: &StreamVersion) -> bool {
    version.server_cached.unwrap_or(version.is_cached)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrepareOutcome {
    Ready,
    NotOurs,
    Cancelled,
    Failed,
}

// Carries only a kind, never server or client text: such text can include
// the url, the uuid or the password.
enum HttpError {
    Status(u16),
    Unreachable,
    Interrupted,
    Unreadable,
    Refused,
}

const REFUSED_401: &str =
    "Accesso rifiutato dal server (codice 401). Controlla UUID e password.";
const REFUSED_403: &str =
    "Accesso rifiutato dal server (codice 403). Controlla UUID e password.";
const REFUSED_GENERIC: &str = "Il server ha rifiutato la richiesta.";

/// True when the server refused the credentials or the request itself.
pub fn is_refused(err: &str) -> bool {
    err == REFUSED_401 || err == REFUSED_403 || err == REFUSED_GENERIC
}

impl HttpError {
    fn into_string(self) -> String {
        match self {
            HttpError::Status(401) => REFUSED_401.to_string(),
            HttpError::Status(403) => REFUSED_403.to_string(),
            HttpError::Status(404) => {
                "Il server non ha trovato il contenuto richiesto (codice 404).".to_string()
            }
            HttpError::Status(code @ 500..=599) => {
                format!("Il server ha un problema (codice {code}). Riprova tra poco.")
            }
            HttpError::Status(code) => {
                format!("Il server ha risposto con un errore (codice {code}).")
            }
            HttpError::Unreachable => {
                "Il server non risponde. Controlla l'indirizzo, la connessione e che il server sia acceso."
                    .to_string()
            }
            HttpError::Interrupted => {
                "La risposta del server si è interrotta. Riprova.".to_string()
            }
            HttpError::Unreadable => "Il server ha dato una risposta illeggibile.".to_string(),
            HttpError::Refused => REFUSED_GENERIC.to_string(),
        }
    }

    fn from_ureq(e: ureq::Error) -> Self {
        match e {
            ureq::Error::StatusCode(code) => HttpError::Status(code),
            _ => HttpError::Unreachable,
        }
    }
}

fn ensure_not_redirect(resp: &ureq::http::Response<ureq::Body>) -> Result<(), HttpError> {
    let code = resp.status().as_u16();
    if (300..400).contains(&code) {
        Err(HttpError::Status(code))
    } else {
        Ok(())
    }
}

fn parse_json<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, String> {
    serde_json::from_slice(body).map_err(|_| HttpError::Unreadable.into_string())
}

fn jf_image_tag<'a>(image_tags: Option<&'a serde_json::Value>, kind: &str) -> Option<&'a str> {
    image_tags
        .and_then(|v| v.get(kind))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
}

// A parent tag belongs to the parent id, or to SeriesId when the Parent*ItemId is missing;
// with neither there is no address, and the item's own id is never paired with a parent tag.
fn jf_parent_target<'a>(
    parent_id: Option<&'a str>,
    series_id: Option<&'a str>,
    tag: &'a str,
) -> Option<(&'a str, &'a str)> {
    let id = parent_id
        .filter(|s| !s.is_empty())
        .or_else(|| series_id.filter(|s| !s.is_empty()))?;
    Some((id, tag))
}

fn jf_provider_id(provider_ids: Option<&serde_json::Value>, key: &str) -> Option<String> {
    match provider_ids?.get(key)? {
        serde_json::Value::String(s) if !s.is_empty() => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn catalog_item_from_meta(m: CatalogMetaDto) -> CatalogItem {
    let logo = m.logo.filter(|s| !s.is_empty());
    let background = m.background.filter(|s| !s.is_empty());
    let mut landscape = Vec::new();
    if let Some(url) = m.landscape_poster.filter(|s| !s.is_empty()) {
        landscape.push(url);
    }
    if let Some(url) = &background {
        landscape.push(url.clone());
    }
    CatalogItem {
        id: m.id,
        media_type: m.media_type,
        name: m.name,
        poster: m.poster,
        backdrop: background,
        logo,
        landscape,
        poster_shape: m.poster_shape,
        description: m.description,
        release_info: m.release_info,
        imdb_rating: m.imdb_rating.and_then(|v| match v {
            serde_json::Value::String(s) => Some(s),
            serde_json::Value::Number(n) => Some(n.to_string()),
            _ => None,
        }),
        imdb_id: None,
        tmdb_id: None,
        progress_percent: None,
        genres: Vec::new(),
        cast: Vec::new(),
        release_date: None,
        directors: Vec::new(),
        series_ended: false,
        poster_rgba: None,
        resume_position_secs: None,
        episode_of: None,
        oscar_in_awards: m
            .awards
            .as_deref()
            .and_then(crate::oscars::from_awards_text),
    }
}

fn normalize_config_url(config: &mut AioConfig) -> (String, bool) {
    let trimmed = config.base_url.trim().trim_end_matches('/');
    // Handle pasted full Stremio manifest URL: https://host/stremio/<uuid>/<pass>/manifest.json
    if let Some(pos) = trimmed.find("/stremio/") {
        let root = &trimmed[..pos];
        let rest = &trimmed[pos + "/stremio/".len()..];
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() >= 2 {
            if config.uuid.trim().is_empty() {
                config.uuid = parts[0].to_string();
            }
            if config.password.trim().is_empty() {
                config.password = parts[1].to_string();
            }
        }
        return (root.to_string(), false);
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with("/jellyfin") {
        return (trimmed.to_string(), true);
    }
    (trimmed.to_string(), false)
}

fn parse_profiles_json(body: &[u8], config: &AioConfig) -> Result<Vec<Profile>, String> {
    if let Ok(env) = serde_json::from_slice::<ApiEnvelope<ProfilesPayload>>(body) {
        if env.success == Some(false) {
            return Err(HttpError::Refused.into_string());
        }
        if let Some(data) = env.data {
            return Ok(map_profile_dtos(data.profiles, config));
        }
    }
    if let Ok(env_vec) = serde_json::from_slice::<ApiEnvelope<Vec<ProfileDto>>>(body) {
        if env_vec.success == Some(false) {
            return Err(HttpError::Refused.into_string());
        }
        if let Some(data) = env_vec.data {
            return Ok(map_profile_dtos(data, config));
        }
    }
    if let Ok(direct) = serde_json::from_slice::<ProfilesPayload>(body) {
        return Ok(map_profile_dtos(direct.profiles, config));
    }
    Err(HttpError::Unreadable.into_string())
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
    } else if contains_ddp_token(&upper)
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
        probed_audio_langs: Vec::new(),
        probed_sub_langs: Vec::new(),
        probed_audio_channels: None,
        has_probed_media_streams: false,
        version_id: None,
        release: None,
        server_cached: None,
        from_aiostreams: false,
        quality: None,
        editions: Vec::new(),
        service: None,
        visual_tags: Vec::new(),
        audio_tags: Vec::new(),
        media_info_quality: None,
    }
}

/// Player language code: used to choose the track and compare with the settings.
pub fn normalize_lang_code(raw: &str) -> String {
    match language_code(raw).as_str() {
        "PT-BR" => "PT".to_string(),
        "ES-419" => "ES".to_string(),
        other => other.to_string(),
    }
}

fn extract_lang_from_stream_label(display_title: &str, title: &str) -> Option<String> {
    let combined = format!("{display_title} {title}");
    let lower = combined.to_lowercase();
    for (code, tokens) in [
        ("PT-BR", &["portuguese (brazil)", "pt-br"][..]),
        ("ES-419", &["latino"][..]),
        ("IT", &["italian", "italiano", "ita"][..]),
        ("EN", &["english", "inglese", "eng"][..]),
        ("ES", &["spanish", "spagnolo", "español", "spa", "esp"][..]),
        ("FR", &["french", "francese", "français", "fra", "fre"][..]),
        (
            "DE",
            &["german", "deutsch", "tedesco", "deu", "ger"][..],
        ),
        ("JA", &["japanese", "giapponese", "jpn", "jap"][..]),
        (
            "PT",
            &["portuguese", "portoghese", "português", "por"][..],
        ),
        ("RU", &["russian", "russo", "rus"][..]),
        ("KO", &["korean", "coreano", "kor"][..]),
        ("ZH", &["chinese", "mandarin", "cinese", "chi", "zho"][..]),
        ("PL", &["polish", "polacco", "pol"][..]),
        ("NL", &["dutch", "olandese", "nld", "dut"][..]),
        ("TR", &["turkish", "turco", "tur"][..]),
        ("AR", &["arabic", "arabo", "ara"][..]),
        ("HI", &["hindi", "hin"][..]),
    ] {
        if tokens.iter().any(|t| contains_token_unicode(&lower, t)) {
            return Some(code.to_string());
        }
    }
    None
}

fn contains_token_unicode(haystack: &str, token: &str) -> bool {
    if token.is_empty() || haystack.len() < token.len() {
        return false;
    }
    let mut start = 0;
    while let Some(rel) = haystack[start..].find(token) {
        let idx = start + rel;
        let end = idx + token.len();
        let left_ok = haystack[..idx]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let right_ok = haystack[end..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric());
        if left_ok && right_ok {
            return true;
        }
        let step = haystack[idx..]
            .chars()
            .next()
            .map(char::len_utf8)
            .unwrap_or(1);
        start = idx + step;
    }
    false
}

fn format_byte_size(bytes: u64) -> String {
    let gb = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    if gb >= 1.0 {
        format!("{gb:.1} GB")
    } else {
        format!("{:.0} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn channels_from_layout(layout: &str) -> Option<u32> {
    let l = layout.trim().to_ascii_lowercase();
    if l.contains("7.1") {
        Some(8)
    } else if l.contains("6.1") {
        Some(7)
    } else if l.contains("5.1") {
        Some(6)
    } else if l.contains("5.0") {
        Some(5)
    } else if l.contains("4.0") || l.contains("quad") {
        Some(4)
    } else if l.contains("2.1") {
        Some(3)
    } else if l.contains("stereo") || l.contains("2.0") {
        Some(2)
    } else if l.contains("mono") || l.contains("1.0") {
        Some(1)
    } else {
        None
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

fn contains_ddp_token(haystack_upper: &str) -> bool {
    let bytes = haystack_upper.as_bytes();
    for token in ["DD+", "DDP"] {
        let t_bytes = token.as_bytes();
        if bytes.len() < t_bytes.len() {
            continue;
        }
        let mut start = 0;
        while let Some(pos) = haystack_upper[start..].find(token) {
            let idx = start + pos;
            let left_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
            let right_idx = idx + t_bytes.len();
            // Allow end, delimiter, or digit channels (e.g. DDP5.1, DD+5.1, DDP2.0),
            // while rejecting words like "ODDP", "ADD+", or "DDPA".
            let right_ok = right_idx == bytes.len() || !bytes[right_idx].is_ascii_alphabetic();
            if left_ok && right_ok {
                return true;
            }
            start = idx + 1;
        }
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

fn format_iso_date_it(raw: &str) -> Option<String> {
    let date = raw.trim().get(..10)?;
    let mut parts = date.split('-');
    let y = parts.next()?;
    let m = parts.next()?;
    let d = parts.next()?;
    if y.len() == 4 && m.len() == 2 && d.len() == 2 {
        Some(format!("{d}/{m}/{y}"))
    } else {
        None
    }
}

fn instance_origin(base_url: &str) -> String {
    let trimmed = base_url.trim_end_matches('/');
    if let Some(scheme_end) = trimmed.find("://").map(|i| i + 3) {
        if let Some(rel) = trimmed[scheme_end..].find('/') {
            let idx = scheme_end + rel;
            let tail = &trimmed[idx..];
            if tail == "/jellyfin" || tail.starts_with("/jellyfin/") {
                return trimmed[..idx].to_string();
            }
        }
    }
    trimmed.to_string()
}

impl AioStreamsClient {
    pub fn fetch_tmdb_key(&self) -> TmdbKeyState {
        let origin = instance_origin(&self.config.base_url);
        let url = format!("{}/api/v1/user", origin);
        let auth = self.basic_auth_header();
        let req = self
            .agent
            .get(&url)
            .config()
            .max_redirects(0)
            .build()
            .header("Authorization", &auth);
        let Ok(resp) = req.call() else {
            return TmdbKeyState::Unreadable;
        };
        if resp.status().as_u16() != 200 {
            return TmdbKeyState::Unreadable;
        }
        let Ok(body) = resp.into_body().read_to_vec() else {
            return TmdbKeyState::Unreadable;
        };
        from_user_answer(&body)
    }
}

#[cfg(test)]
mod aio_tmdb_tests {
    use super::*;

    #[test]
    fn instance_origin_strips_jellyfin_suffix() {
        assert_eq!(instance_origin("https://example.com"), "https://example.com");
        assert_eq!(instance_origin("https://example.com/"), "https://example.com");
        assert_eq!(
            instance_origin("https://example.com/jellyfin"),
            "https://example.com"
        );
        assert_eq!(
            instance_origin("https://example.com/jellyfin/"),
            "https://example.com"
        );
        assert_eq!(
            instance_origin("https://example.com/jellyfin/foo"),
            "https://example.com"
        );
        assert_eq!(
            instance_origin("https://example.com/jellyfinfoo"),
            "https://example.com/jellyfinfoo"
        );
    }
}

#[cfg(test)]
mod catalog_page_client_tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    fn serve(
        responses: Vec<(&'static str, &'static str)>,
    ) -> (String, Arc<Mutex<Vec<String>>>, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_worker = Arc::clone(&seen);
        let handle = thread::spawn(move || {
            for (status, body) in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                {
                    let mut reader = BufReader::new(&stream);
                    let mut request_line = String::new();
                    let _ = reader.read_line(&mut request_line);
                    if let Some(target) = request_line.split_whitespace().nth(1) {
                        seen_worker.lock().unwrap().push(target.to_string());
                    }
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                            break;
                        }
                    }
                }
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        (format!("http://{addr}"), seen, handle)
    }

    fn stremio_client(base_url: &str) -> AioStreamsClient {
        AioStreamsClient::new(AioConfig {
            base_url: base_url.to_string(),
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
        })
    }

    #[test]
    fn test_stremio_catalog_address_with_and_without_start() {
        let (base, seen, handle) = serve(vec![
            ("200 OK", r#"{"metas":[]}"#),
            ("200 OK", r#"{"metas":[]}"#),
        ]);
        let client = stremio_client(&base);
        client.fetch_catalog("movie", "top").expect("first page");
        client
            .fetch_catalog_page("movie", "top", 60)
            .expect("later page");
        handle.join().expect("join server");
        let targets = seen.lock().unwrap().clone();
        assert_eq!(
            targets,
            vec![
                "/stremio/u1/p1/catalog/movie/top.json".to_string(),
                "/stremio/u1/p1/catalog/movie/top/skip=60.json".to_string(),
            ]
        );
    }

    #[test]
    fn test_stremio_404_past_the_first_page_is_empty_and_first_page_is_error() {
        let (base, seen, handle) = serve(vec![("404 Not Found", r#"{"error":"none"}"#)]);
        let client = stremio_client(&base);
        let later = client.fetch_catalog_page("movie", "paged", 60);
        handle.join().expect("join server");
        assert_eq!(later, Ok(Vec::new()));
        assert_eq!(
            seen.lock().unwrap().clone(),
            vec!["/stremio/u1/p1/catalog/movie/paged/skip=60.json".to_string()]
        );

        let (base, _seen, handle) = serve(vec![("404 Not Found", r#"{"error":"none"}"#)]);
        let client = stremio_client(&base);
        let first = client.fetch_catalog("movie", "paged");
        handle.join().expect("join server");
        assert!(first.is_err(), "first page 404 must stay an error");
    }

    #[test]
    fn test_jellyfin_catalog_address_with_and_without_start() {
        let server = crate::mock_jellyfin::MockJellyfinServer::start().expect("mock jellyfin");
        server.set_catalog_size(200);
        let client = AioStreamsClient::new(server.default_config());
        let id = "catalogo-film-01";
        client.fetch_catalog("movie", id).expect("first page");
        client
            .fetch_catalog_page("movie", id, 60)
            .expect("later page");
        let targets: Vec<String> = server
            .requests()
            .into_iter()
            .map(|r| r.target)
            .filter(|t| t.contains(&format!("ParentId={id}")))
            .collect();
        assert_eq!(targets.len(), 2, "targets: {targets:?}");
        assert!(
            targets[0].ends_with("&Limit=60") && !targets[0].contains("StartIndex"),
            "first address changed: {}",
            targets[0]
        );
        assert!(
            targets[1].ends_with("&Limit=60&StartIndex=60"),
            "later address: {}",
            targets[1]
        );
    }

    fn jellyfin_client(base: &str) -> AioStreamsClient {
        let mut config = AioConfig {
            base_url: format!("{base}/jellyfin"),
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
        };
        let (normalized, is_jellyfin) = normalize_config_url(&mut config);
        config.base_url = normalized;
        assert!(is_jellyfin);
        let client = AioStreamsClient::new(config);
        *client.jf_session.lock().unwrap() = Some(JellyfinSession {
            access_token: "tok".to_string(),
            user_id: "user-1".to_string(),
            user_name: "User".to_string(),
            avatar_tag: None,
        });
        client
    }

    #[test]
    fn test_jellyfin_watched_movies_address_parse_and_played_filter() {
        let (base, seen, handle) = serve(vec![(
            "200 OK",
            r#"{"Items":[
                {"Id":"m1","Name":"Film Uno","Type":"Movie","ProviderIds":{"Imdb":"tt1","Tmdb":"10"},"People":[{"Name":"Bea","Type":"Director"},{"Name":"Alice","Type":"Actor"}],"UserData":{"Played":true}},
                {"Id":"m2","Name":"Film Non Visto","Type":"Movie","UserData":{"Played":false}},
                {"Id":"s1","Name":"Serie","Type":"Series","UserData":{"Played":true}},
                {"Id":"m3","Name":"Film Senza Stato","Type":"Movie"}
            ]}"#,
        )]);
        let client = jellyfin_client(&base);
        let got = client.fetch_watched_movies(None).expect("watched movies");
        handle.join().expect("join server");
        assert_eq!(
            seen.lock().unwrap().clone(),
            vec![
                "/jellyfin/Users/user-1/Items?Filters=IsPlayed&SortBy=DatePlayed&SortOrder=Descending&Recursive=true&IncludeItemTypes=Movie&Fields=People,ProviderIds&Limit=100".to_string()
            ]
        );
        assert_eq!(
            got.iter().map(|it| it.id.as_str()).collect::<Vec<_>>(),
            vec!["m1", "m3"]
        );
        assert_eq!(got[0].media_type, "movie");
        assert_eq!(got[0].imdb_id.as_deref(), Some("tt1"));
        assert_eq!(got[0].tmdb_id.as_deref(), Some("10"));
        assert_eq!(got[0].directors, vec!["Bea".to_string()]);
        assert_eq!(got[0].cast, vec!["Alice".to_string()]);

        let (base, seen, handle) = serve(vec![]);
        let stremio = stremio_client(&base);
        assert_eq!(stremio.fetch_watched_movies(None), Ok(Vec::new()));
        handle.join().expect("join server");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn test_jellyfin_next_up_address_and_not_jellyfin_is_none_without_request() {
        let (base, seen, handle) = serve(vec![]);
        let stremio = stremio_client(&base);
        assert_eq!(stremio.fetch_next_up("ser/1", None), Ok(None));
        handle.join().expect("join server");
        assert!(seen.lock().unwrap().is_empty(), "no request for Stremio");

        let (base, seen, handle) = serve(vec![(
            "200 OK",
            r#"{"Items":[{"Id":"ep-3","ParentIndexNumber":1,"IndexNumber":3,"SeriesId":"SER/1","UserData":{"PlaybackPositionTicks":12000000000}}]}"#,
        )]);
        let client = jellyfin_client(&base);
        let got = client.fetch_next_up("ser/1", None).expect("next up");
        handle.join().expect("join server");
        assert_eq!(
            got,
            Some(NextUp {
                episode_id: "ep-3".into(),
                season: 1,
                number: 3,
                started: true,
            })
        );
        let targets = seen.lock().unwrap().clone();
        assert_eq!(
            targets,
            vec!["/jellyfin/Shows/NextUp?SeriesId=ser%2F1&UserId=user-1&Limit=1".to_string()]
        );
    }

    #[test]
    fn test_jellyfin_next_up_none_cases() {
        let cases: [(&'static str, &'static str); 4] = [
            ("empty list", r#"{"Items":[]}"#),
            (
                "missing season",
                r#"{"Items":[{"Id":"e1","IndexNumber":3,"SeriesId":"s1"}]}"#,
            ),
            (
                "missing number",
                r#"{"Items":[{"Id":"e1","ParentIndexNumber":1,"SeriesId":"s1"}]}"#,
            ),
            (
                "other series",
                r#"{"Items":[{"Id":"e1","ParentIndexNumber":1,"IndexNumber":3,"SeriesId":"s2"}]}"#,
            ),
        ];
        for (label, body) in cases {
            let (base, _seen, handle) = serve(vec![("200 OK", body)]);
            let client = jellyfin_client(&base);
            let got = client.fetch_next_up("s1", None);
            handle.join().expect("join server");
            assert_eq!(got, Ok(None), "{label}");
        }
        // The series id ignores ASCII case; no ticks means not started.
        let (base, _seen, handle) = serve(vec![(
            "200 OK",
            r#"{"Items":[{"Id":"e1","ParentIndexNumber":2,"IndexNumber":4,"SeriesId":"S-1"}]}"#,
        )]);
        let client = jellyfin_client(&base);
        let got = client.fetch_next_up("s-1", None);
        handle.join().expect("join server");
        assert_eq!(
            got,
            Ok(Some(NextUp {
                episode_id: "e1".into(),
                season: 2,
                number: 4,
                started: false,
            }))
        );
    }

    #[test]
    fn test_jellyfin_404_past_the_first_page_is_empty() {
        let (base, seen, handle) = serve(vec![("404 Not Found", r#"{"error":"none"}"#)]);
        let mut config = AioConfig {
            base_url: format!("{base}/jellyfin"),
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
        };
        let (normalized, is_jellyfin) = normalize_config_url(&mut config);
        config.base_url = normalized;
        assert!(is_jellyfin);
        let client = AioStreamsClient::new(config);
        *client.jf_session.lock().unwrap() = Some(JellyfinSession {
            access_token: "tok".to_string(),
            user_id: "user".to_string(),
            user_name: "User".to_string(),
            avatar_tag: None,
        });
        let later = client.fetch_catalog_page("movie", "paged", 60);
        handle.join().expect("join server");
        assert_eq!(later, Ok(Vec::new()));
        let targets = seen.lock().unwrap().clone();
        assert_eq!(targets.len(), 1);
        assert!(
            targets[0].contains("ParentId=paged") && targets[0].ends_with("&Limit=60&StartIndex=60"),
            "target: {}",
            targets[0]
        );
    }
}

#[cfg(test)]
mod poster_size_tests {
    use super::*;
    use crate::image_fit::shrink_to_fit;
    use crate::mock_jellyfin::{MockHost, MockJellyfinServer, MOVIE_LOGO_WIDE};
    use crate::posters::{ImageKind, MAX_OPEN_IMAGES};
    use crate::types::ImageRgba;
    use std::io::{BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    use std::sync::Barrier;
    use std::thread;

    const PRIMARY_300: &str =
        "http://instance.local:8096/Items/item1/Images/Primary?maxWidth=300&quality=78";
    const PRIMARY_500: &str =
        "http://instance.local:8096/Items/item1/Images/Primary?maxWidth=500&quality=78";

    fn redirect(segment: &str) -> String {
        format!("https://images.example/t/p/{segment}/poster_abc.png")
    }

    #[test]
    fn test_smaller_poster_redirect_rewrites_large_segments() {
        for primary in [PRIMARY_300, PRIMARY_500] {
            for segment in [
                "original",
                "w1000",
                "w1000_and_h1500_face",
                "w600_and_h900_bestv2",
            ] {
                assert_eq!(
                    smaller_poster_redirect(primary, &redirect(segment)),
                    Some(redirect("w500")),
                    "segment {segment} should be asked at w500 from {primary}"
                );
            }
            let with_query =
                format!("{}?tag=abc&k=v", redirect("w1000_and_h1500_face"));
            assert_eq!(
                smaller_poster_redirect(primary, &with_query),
                Some(format!("{}?tag=abc&k=v", redirect("w500"))),
                "the rest of the address must stay untouched"
            );
        }
    }

    #[test]
    fn test_smaller_poster_redirect_leaves_small_or_other_addresses() {
        for primary in [PRIMARY_300, PRIMARY_500] {
            for segment in [
                "w500",
                "w342",
                "w600x",
                "h900",
                "w",
                "w500_and_h750_face",
            ] {
                assert_eq!(
                    smaller_poster_redirect(primary, &redirect(segment)),
                    None,
                    "segment {segment} must stay untouched"
                );
            }
            // Same origin.
            let same_origin_url =
                "http://instance.local:8096/t/p/w1000_and_h1500_face/poster_abc.png";
            assert_eq!(
                smaller_poster_redirect(primary, same_origin_url),
                None
            );
            // Other paths.
            for other in [
                "https://images.example/other/w1000_and_h1500_face/poster_abc.png",
                "https://images.example/t/p/w1000_and_h1500_face/extra/poster_abc.png",
                "https://images.example/t/p/w1000_and_h1500_face/",
            ] {
                assert_eq!(
                    smaller_poster_redirect(primary, other),
                    None,
                    "path {other} must stay untouched"
                );
            }
        }
        // Not a Primary poster at maxWidth=300 or 500.
        for primary in [PRIMARY_300, PRIMARY_500] {
            let backdrop = primary.replace("/Primary?", "/Backdrop?");
            assert_eq!(
                smaller_poster_redirect(&backdrop, &redirect("w1000_and_h1500_face")),
                None
            );
        }
        let primary_400 = PRIMARY_300.replace("maxWidth=300", "maxWidth=400");
        assert_eq!(
            smaller_poster_redirect(&primary_400, &redirect("w1000_and_h1500_face")),
            None
        );
        let primary_no_width = "http://instance.local:8096/Items/item1/Images/Primary?quality=78";
        assert_eq!(
            smaller_poster_redirect(primary_no_width, &redirect("w1000_and_h1500_face")),
            None
        );
    }

    #[test]
    fn test_poster_of_wide_logo_item_is_asked_at_w500_and_backdrop_untouched() {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        server.set_poster_segment("w1000_and_h1500_face");
        let client = AioStreamsClient::new(server.default_config());
        for width in [300, 500] {
            server.clear_requests();
            let poster_url = format!(
                "{}/Items/{}/Images/Primary?maxWidth={width}&quality=78",
                server.base_url(),
                MOVIE_LOGO_WIDE
            );
            let image = client.fetch_image(&poster_url).expect("poster");
            assert!(image.width > 0 && image.height > 0);
            let image_targets: Vec<String> = server
                .requests()
                .into_iter()
                .filter(|r| r.host == MockHost::Images)
                .map(|r| r.target)
                .collect();
            assert_eq!(
                image_targets.len(),
                1,
                "poster requests at {width}: {image_targets:?}"
            );
            assert!(
                image_targets[0].starts_with("/t/p/w500/"),
                "poster at {width} was not asked at w500: {}",
                image_targets[0]
            );
        }

        server.clear_requests();
        let backdrop_url = format!(
            "{}/Items/{}/Images/Backdrop?maxWidth=1280&quality=80",
            server.base_url(),
            MOVIE_LOGO_WIDE
        );
        let backdrop = client.fetch_image(&backdrop_url).expect("backdrop");
        assert!(backdrop.width > 0 && backdrop.height > 0);
        let image_targets: Vec<String> = server
            .requests()
            .into_iter()
            .filter(|r| r.host == MockHost::Images)
            .map(|r| r.target)
            .collect();
        assert_eq!(
            image_targets.len(),
            1,
            "backdrop requests: {image_targets:?}"
        );
        assert!(
            image_targets[0].starts_with("/t/p/w960/"),
            "backdrop segment changed: {}",
            image_targets[0]
        );
    }

    #[test]
    fn test_poster_falls_back_to_original_segment_when_w500_fails() {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        server.set_poster_segment("w1000_and_h1500_face");
        server.set_w500_images_404(true);
        let client = AioStreamsClient::new(server.default_config());
        for width in [300, 500] {
            server.clear_requests();
            let poster_url = format!(
                "{}/Items/{}/Images/Primary?maxWidth={width}&quality=78",
                server.base_url(),
                MOVIE_LOGO_WIDE
            );
            let image = client.fetch_image(&poster_url).expect("fallback poster");
            assert!(image.width > 0 && image.height > 0);
            let image_targets: Vec<String> = server
                .requests()
                .into_iter()
                .filter(|r| r.host == MockHost::Images)
                .map(|r| r.target)
                .collect();
            assert_eq!(
                image_targets.len(),
                2,
                "fallback requests at {width}: {image_targets:?}"
            );
            assert!(
                image_targets[0].starts_with("/t/p/w500/"),
                "first request should be w500: {}",
                image_targets[0]
            );
            assert!(
                image_targets[1].starts_with("/t/p/w1000_and_h1500_face/"),
                "fallback should ask the original: {}",
                image_targets[1]
            );
            assert_eq!(
                image_targets[1].rsplit('/').next(),
                image_targets[0].rsplit('/').next(),
                "fallback should ask the same file"
            );
        }
    }

    #[test]
    fn test_mapped_poster_address_asks_500_and_500x750_shrinks_to_460x690() {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        let client = AioStreamsClient::new(server.default_config());
        let manifest = client.fetch_manifest().expect("manifest");

        let catalog = client
            .fetch_catalog(&manifest.catalogs[0].media_type, &manifest.catalogs[0].id)
            .expect("catalog");
        let catalog_poster = catalog
            .iter()
            .find_map(|item| item.poster.as_deref())
            .expect("catalog poster");
        assert!(
            catalog_poster.contains("maxWidth=500&quality=78"),
            "catalog poster address: {catalog_poster}"
        );

        let title = catalog[0].name.clone();
        let search = client.search(&title, &manifest.catalogs).expect("search");
        let search_posters: Vec<&str> = search
            .iter()
            .filter_map(|item| item.poster.as_deref())
            .collect();
        assert!(!search_posters.is_empty(), "search returned no posters");
        assert!(
            search_posters
                .iter()
                .all(|p| p.contains("maxWidth=500&quality=78")),
            "search poster addresses: {search_posters:?}"
        );

        let picture = ImageRgba {
            width: 500,
            height: 750,
            pixels: vec![255u8; 500 * 750 * 4],
        };
        let kept = shrink_to_fit(picture, ImageKind::Poster.max_size());
        assert_eq!((kept.width, kept.height), (460, 690));
    }

    fn serve_keep_alive(stream: TcpStream) {
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        let Ok(read_half) = stream.try_clone() else {
            return;
        };
        let mut reader = BufReader::new(read_half);
        let mut writer = stream;
        loop {
            let mut request_line = String::new();
            match reader.read_line(&mut request_line) {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
            if request_line.trim().is_empty() {
                return;
            }
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => return,
                    Ok(_) if line.trim().is_empty() => break,
                    Ok(_) => {}
                }
            }
            let response =
                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: 1\r\nConnection: keep-alive\r\n\r\nx";
            if writer
                .write_all(response.as_bytes())
                .and_then(|_| writer.flush())
                .is_err()
            {
                return;
            }
        }
    }

    #[test]
    fn test_poster_downloads_keep_connections_within_the_limit() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind keep-alive server");
        listener.set_nonblocking(true).expect("nonblocking listener");
        let addr = listener.local_addr().expect("local addr");
        let accepted = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let accepted_worker = Arc::clone(&accepted);
        let stop_worker = Arc::clone(&stop);
        let server_thread = thread::spawn(move || {
            while !stop_worker.load(std::sync::atomic::Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        accepted_worker.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                        thread::spawn(move || serve_keep_alive(stream));
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(1));
                    }
                    Err(_) => break,
                }
            }
        });
        let agent = Arc::new(new_agent());
        let barrier = Arc::new(Barrier::new(10));
        let url = format!("http://{addr}/image.png");
        let mut workers = Vec::new();
        for _ in 0..10 {
            let agent = Arc::clone(&agent);
            let barrier = Arc::clone(&barrier);
            let url = url.clone();
            workers.push(thread::spawn(move || {
                for _ in 0..3 {
                    barrier.wait();
                    let resp = agent.get(&url).call().expect("GET image");
                    assert_eq!(resp.status().as_u16(), 200);
                    let body = resp.into_body().read_to_vec().expect("body");
                    assert_eq!(body, b"x");
                }
            }));
        }
        for worker in workers {
            worker.join().expect("download thread");
        }
        drop(agent);
        stop.store(true, std::sync::atomic::Ordering::Release);
        server_thread.join().expect("keep-alive server");
        let count = accepted.load(std::sync::atomic::Ordering::Acquire);
        assert!(count > 0, "no connection was accepted");
        assert!(
            count <= MAX_OPEN_IMAGES,
            "30 poster downloads opened {count} connections (limit {MAX_OPEN_IMAGES})"
        );
    }
}

#[cfg(test)]
mod prepare_stream_tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicBool;
    use std::thread;

    fn client(base: &str) -> AioStreamsClient {
        AioStreamsClient::new(AioConfig {
            base_url: base.to_string(),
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
        })
    }

    fn read_request(stream: &mut std::net::TcpStream) -> String {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            let n = stream.read(&mut chunk).unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
            if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    fn respond(stream: &mut std::net::TcpStream, status: &str, location: Option<&str>) {
        let mut resp = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n");
        if let Some(loc) = location {
            resp.push_str(&format!("Location: {loc}\r\n"));
        }
        resp.push_str("\r\n");
        let _ = stream.write_all(resp.as_bytes());
        let _ = stream.flush();
    }

    fn serve(
        responses: Vec<(&'static str, Option<String>)>,
    ) -> (String, Arc<Mutex<Vec<String>>>, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_worker = Arc::clone(&seen);
        let handle = thread::spawn(move || {
            for (status, location) in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let req = read_request(&mut stream);
                seen_worker.lock().unwrap().push(req);
                respond(&mut stream, status, location.as_deref());
            }
        });
        (format!("http://{addr}"), seen, handle)
    }

    fn assert_no_connection(listener: &TcpListener, label: &str) {
        thread::sleep(Duration::from_millis(50));
        match listener.accept() {
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
            Ok(_) => panic!("{label}: listener received a connection"),
            Err(err) => panic!("{label}: unexpected accept error: {err}"),
        }
    }

    #[test]
    fn test_prepare_playback_307_to_second_listener_is_ready_and_never_contacts_it() {
        let trap = TcpListener::bind("127.0.0.1:0").unwrap();
        trap.set_nonblocking(true).unwrap();
        let trap_addr = trap.local_addr().unwrap();
        let location = format!("http://{trap_addr}/resolved/video.mp4");
        let (base, seen, handle) = serve(vec![("307 Temporary Redirect", Some(location))]);
        let cancelled = AtomicBool::new(false);
        let url = format!("{base}/api/v1/debrid/playback/abc123");
        assert_eq!(
            client(&base).prepare_stream(&url, &cancelled),
            PrepareOutcome::Ready
        );
        handle.join().unwrap();
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_no_connection(&trap, "second listener");
    }

    #[test]
    fn test_prepare_playback_307_to_static_error_clip_is_failed() {
        let (base, _, handle) = serve(vec![(
            "307 Temporary Redirect",
            Some("/static/x.mp4".to_string()),
        )]);
        let cancelled = AtomicBool::new(false);
        let url = format!("{base}/api/v1/debrid/playback/abc");
        assert_eq!(
            client(&base).prepare_stream(&url, &cancelled),
            PrepareOutcome::Failed
        );
        handle.join().unwrap();
    }

    #[test]
    fn test_prepare_non_http_address_is_not_ours_without_a_request() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let cancelled = AtomicBool::new(false);
        let ftp = format!("ftp://{addr}/video.mkv");
        assert_eq!(
            client(&base).prepare_stream(&ftp, &cancelled),
            PrepareOutcome::NotOurs
        );
        let relative = "/api/v1/debrid/playback/abc";
        assert_eq!(
            client(&base).prepare_stream(relative, &cancelled),
            PrepareOutcome::NotOurs
        );
        assert_no_connection(&listener, "not ours");
    }

    #[test]
    fn test_address_kind_classifies_each_kind_and_rejects_non_http() {
        let base = "http://server.test:8080";
        assert_eq!(
            address_kind(base, "http://server.test:8080/api/v1/debrid/playback/a/b"),
            Some(AddressKind::Playback)
        );
        assert_eq!(
            address_kind(base, "https://elsewhere.test/api/v1/debrid/playback/x?y=1"),
            Some(AddressKind::Playback)
        );
        assert_eq!(
            address_kind(base, "https://elsewhere.test/api/v1/proxy/a/b"),
            Some(AddressKind::Proxy)
        );
        assert_eq!(
            address_kind(base, "http://server.test:8080/Videos/item/stream"),
            Some(AddressKind::Server)
        );
        assert_eq!(
            address_kind(base, "http://other.test/external/video.mkv"),
            Some(AddressKind::Other)
        );
        assert_eq!(
            address_kind(base, "http://server.test:8080/something/else"),
            Some(AddressKind::Other)
        );
        assert_eq!(address_kind(base, "ftp://server.test:8080/Videos/x"), None);
        assert_eq!(address_kind(base, "mailto:a@b.test"), None);
        assert_eq!(address_kind(base, "/api/v1/debrid/playback/x"), None);
    }

    #[test]
    fn test_prepare_proxy_206_is_ready_with_one_request() {
        let (base, seen, handle) = serve(vec![("206 Partial Content", None)]);
        let cancelled = AtomicBool::new(false);
        let url = format!("{base}/api/v1/proxy/abc/def");
        assert_eq!(
            client(&base).prepare_stream(&url, &cancelled),
            PrepareOutcome::Ready
        );
        handle.join().unwrap();
        let requests = seen.lock().unwrap().clone();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].starts_with("GET /api/v1/proxy/abc/def HTTP/1.1"));
    }

    #[test]
    fn test_prepare_proxy_redirect_to_static_is_failed() {
        let (base, seen, handle) = serve(vec![(
            "307 Temporary Redirect",
            Some("/static/error.mp4".to_string()),
        )]);
        let cancelled = AtomicBool::new(false);
        let url = format!("{base}/api/v1/proxy/abc");
        assert_eq!(
            client(&base).prepare_stream(&url, &cancelled),
            PrepareOutcome::Failed
        );
        handle.join().unwrap();
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn test_prepare_other_302_to_second_listener_is_ready_and_never_contacts_it() {
        let trap = TcpListener::bind("127.0.0.1:0").unwrap();
        trap.set_nonblocking(true).unwrap();
        let trap_addr = trap.local_addr().unwrap();
        let location = format!("http://{trap_addr}/video.mkv");
        let (base, seen, handle) = serve(vec![("302 Found", Some(location))]);
        let cancelled = AtomicBool::new(false);
        let url = format!("{base}/external/video.mkv");
        assert_eq!(
            client("http://127.0.0.1:1").prepare_stream(&url, &cancelled),
            PrepareOutcome::Ready
        );
        handle.join().unwrap();
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_no_connection(&trap, "second listener");
    }

    #[test]
    fn test_prepare_other_206_is_ready() {
        let (base, seen, handle) = serve(vec![("206 Partial Content", None)]);
        let cancelled = AtomicBool::new(false);
        let url = format!("{base}/external/video.mkv");
        assert_eq!(
            client("http://127.0.0.1:1").prepare_stream(&url, &cancelled),
            PrepareOutcome::Ready
        );
        handle.join().unwrap();
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn test_prepare_other_500_is_failed() {
        let (base, seen, handle) = serve(vec![("500 Internal Server Error", None)]);
        let cancelled = AtomicBool::new(false);
        let url = format!("{base}/external/video.mkv");
        assert_eq!(
            client("http://127.0.0.1:1").prepare_stream(&url, &cancelled),
            PrepareOutcome::Failed
        );
        handle.join().unwrap();
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn test_prepare_other_request_has_range_and_no_credentials() {
        let (base, seen, handle) = serve(vec![("206 Partial Content", None)]);
        let cancelled = AtomicBool::new(false);
        let url = format!("{base}/external/video.mkv?token=secret");
        assert_eq!(
            client("http://127.0.0.1:1").prepare_stream(&url, &cancelled),
            PrepareOutcome::Ready
        );
        handle.join().unwrap();
        let requests = seen.lock().unwrap().clone();
        assert_eq!(requests.len(), 1);
        let request = requests[0].to_ascii_lowercase();
        assert!(request.starts_with("get /external/video.mkv?token=secret http/1.1"));
        assert!(
            request.lines().any(|l| l == "range: bytes=0-0"),
            "missing Range header: {request}"
        );
        assert!(
            !request.lines().any(|l| l.starts_with("authorization:")),
            "request carried Authorization: {request}"
        );
        assert!(
            !request.contains("u1") && !request.contains("p1"),
            "request carried uuid or password: {request}"
        );
    }

    #[test]
    fn test_prepare_videos_redirect_to_other_host_makes_two_requests_and_is_ready() {
        let (other_base, other_seen, other_handle) = serve(vec![("206 Partial Content", None)]);
        let location = format!("{other_base}/external/video.mkv");
        let (base, seen, handle) = serve(vec![("302 Found", Some(location))]);
        let cancelled = AtomicBool::new(false);
        let url = format!("{base}/Videos/item/stream.mkv");
        assert_eq!(
            client(&base).prepare_stream(&url, &cancelled),
            PrepareOutcome::Ready
        );
        handle.join().unwrap();
        other_handle.join().unwrap();
        let requests = seen.lock().unwrap().clone();
        let other_requests = other_seen.lock().unwrap().clone();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].starts_with("GET /Videos/item/stream.mkv HTTP/1.1"));
        assert_eq!(other_requests.len(), 1);
        assert!(other_requests[0].starts_with("GET /external/video.mkv HTTP/1.1"));
    }

    #[test]
    fn test_prepare_videos_redirect_to_static_is_failed_with_one_request() {
        let (base, seen, handle) = serve(vec![(
            "302 Found",
            Some("/static/error.mp4".to_string()),
        )]);
        let cancelled = AtomicBool::new(false);
        let url = format!("{base}/Videos/item/stream.mkv");
        assert_eq!(
            client(&base).prepare_stream(&url, &cancelled),
            PrepareOutcome::Failed
        );
        handle.join().unwrap();
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn test_prepare_videos_redirect_to_playback_makes_two_requests_and_is_ready() {
        let (base, seen, handle) = serve(vec![
            (
                "302 Found",
                Some("/api/v1/debrid/playback/xyz".to_string()),
            ),
            (
                "307 Temporary Redirect",
                Some("https://cdn.example/elsewhere".to_string()),
            ),
        ]);
        let cancelled = AtomicBool::new(false);
        let url = format!("{base}/Videos/item/stream.mkv");
        assert_eq!(
            client(&base).prepare_stream(&url, &cancelled),
            PrepareOutcome::Ready
        );
        handle.join().unwrap();
        let requests = seen.lock().unwrap().clone();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].starts_with("GET /Videos/item/stream.mkv HTTP/1.1"));
        assert!(requests[1].starts_with("GET /api/v1/debrid/playback/xyz HTTP/1.1"));
    }

    #[test]
    fn test_prepare_cancelled_sends_no_request() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let cancelled = AtomicBool::new(true);
        let url = format!("{base}/api/v1/debrid/playback/abc");
        assert_eq!(
            client(&base).prepare_stream(&url, &cancelled),
            PrepareOutcome::Cancelled
        );
        assert_no_connection(&listener, "cancelled");
    }

    #[test]
    fn test_prepare_request_has_range_and_no_auth_headers() {
        let (base, seen, handle) = serve(vec![("200 OK", None)]);
        let cancelled = AtomicBool::new(false);
        let url = format!("{base}/api/v1/debrid/playback/abc?token=secret");
        assert_eq!(
            client(&base).prepare_stream(&url, &cancelled),
            PrepareOutcome::Ready
        );
        handle.join().unwrap();
        let requests = seen.lock().unwrap().clone();
        assert_eq!(requests.len(), 1);
        let request = requests[0].to_ascii_lowercase();
        assert!(request.starts_with("get /api/v1/debrid/playback/abc?token=secret http/1.1"));
        assert!(
            request.lines().any(|l| l == "range: bytes=0-0"),
            "missing Range header: {request}"
        );
        assert!(
            !request.lines().any(|l| l.starts_with("authorization:")),
            "request carried Authorization: {request}"
        );
        assert!(
            !request.lines().any(|l| l.starts_with("x-emby-token:")),
            "request carried X-Emby-Token: {request}"
        );
    }

    #[test]
    fn test_ready_on_server_prefers_server_cached_over_badge() {
        let mut version = parse_stream_metadata("CACHED", "CACHED", "http://h/v.mp4");
        assert!(version.is_cached);
        assert!(ready_on_server(&version));
        version.server_cached = Some(false);
        assert!(!ready_on_server(&version));
        version.is_cached = false;
        version.server_cached = None;
        assert!(!ready_on_server(&version));
        version.server_cached = Some(true);
        assert!(ready_on_server(&version));
    }
}

#[cfg(test)]
mod catalog_meta_awards_tests {
    use super::*;
    use crate::oscars::Oscar;

    fn items(json: &str) -> Vec<CatalogItem> {
        let dto: CatalogResponseDto = serde_json::from_str(json).expect("meta list");
        dto.metas.into_iter().map(catalog_item_from_meta).collect()
    }

    #[test]
    fn meta_awards_text_fills_the_oscar_field() {
        let list = items(
            r#"{"metas":[
                {"id":"a","type":"movie","name":"A","awards":"Won 2 Oscars. 10 wins & 12 nominations total"},
                {"id":"b","type":"movie","name":"B","awards":"Nominated for 1 Oscar"}
            ]}"#,
        );
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].oscar_in_awards, Some(Oscar::Winner));
        assert_eq!(list[1].oscar_in_awards, Some(Oscar::Nominee));
    }

    #[test]
    fn meta_awards_null_missing_or_number_keeps_the_list() {
        let list = items(
            r#"{"metas":[
                {"id":"a","type":"movie","name":"A","awards":null},
                {"id":"b","type":"movie","name":"B"},
                {"id":"c","type":"movie","name":"C","awards":7},
                {"id":"d","type":"movie","name":"D","awards":"Won 1 BAFTA Award"}
            ]}"#,
        );
        assert_eq!(list.len(), 4);
        for item in &list {
            assert_eq!(item.oscar_in_awards, None, "item {}", item.id);
        }
    }
}
