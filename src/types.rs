use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TmdbFilters {
    pub languages: bool,
    pub little_known: bool,
    pub unreleased: bool,
    pub never_in_italy: bool,
}

impl Default for TmdbFilters {
    fn default() -> Self {
        Self {
            languages: true,
            little_known: true,
            unreleased: true,
            never_in_italy: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AioConfig {
    pub base_url: String,
    pub uuid: String,
    pub password: String,
    pub active_profile_id: Option<String>,
    #[serde(default)]
    pub default_audio_lang: Option<String>,
    #[serde(default)]
    pub default_sub_lang: Option<String>,
    #[serde(default)]
    pub auto_play_first_stream: bool,
    #[serde(default)]
    pub top10_mode: Option<String>,
    #[serde(default)]
    pub top10_catalog_ids: Vec<String>,
    #[serde(default)]
    pub default_volume: Option<u8>,
    #[serde(default)]
    pub poster_labels_enabled: Option<bool>,
    #[serde(default)]
    pub prepare_ahead: Option<bool>,
    #[serde(default)]
    pub tmdb_filters: TmdbFilters,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageRgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub uuid: String,
    pub password: Option<String>,
    pub avatar_url: Option<String>,
    pub avatar_rgba: Option<ImageRgba>,
}

// Catalog holding both films and series.
pub const MIXED_MEDIA_TYPE: &str = "mixed";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogRef {
    #[serde(rename = "type")]
    pub media_type: String,
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    pub logo: Option<String>,
    #[serde(default)]
    pub types: Vec<String>,
    #[serde(default)]
    pub catalogs: Vec<CatalogRef>,
    // Catalogs that answer a text search (Stremio only; Jellyfin searches the whole server).
    #[serde(default)]
    pub search_catalogs: Vec<CatalogRef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Season {
    pub id: String,
    pub number: u32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Episode {
    pub id: String,
    pub season_number: u32,
    pub episode_number: u32,
    pub name: String,
    pub description: Option<String>,
    pub runtime_minutes: Option<u32>,
    pub image_url: Option<String>,
    pub premiere_date: Option<String>,
}

/// First unwatched episode of a series, as Jellyfin's NextUp reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextUp {
    pub episode_id: String,
    pub season: u32,
    pub number: u32,
    pub started: bool,
}

/// Series an episode card belongs to, with its season and episode numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpisodeOf {
    pub series_id: String,
    pub season: Option<u32>,
    pub number: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct CatalogItem {
    pub id: String,
    pub media_type: String,
    pub name: String,
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    /// Address of the title logo.
    pub logo: Option<String>,
    /// Landscape picture addresses to try in order; never the film or series poster.
    pub landscape: Vec<String>,
    pub poster_shape: Option<String>,
    pub description: Option<String>,
    pub release_info: Option<String>,
    pub imdb_rating: Option<String>,
    /// IMDb identifier reported by the catalog.
    pub imdb_id: Option<String>,
    /// TMDB identifier reported by the catalog.
    pub tmdb_id: Option<String>,
    pub progress_percent: Option<f32>,
    pub genres: Vec<String>,
    pub cast: Vec<String>,
    pub poster_rgba: Option<ImageRgba>,
    pub resume_position_secs: Option<f64>,
    /// Series and episode numbers when this card is an episode.
    pub episode_of: Option<EpisodeOf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum VideoCodec {
    H264,
    Hevc,
    Av1,
    Vp9,
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioCodec {
    Aac,
    Opus,
    Flac,
    Ac3,
    Eac3,
    TrueHd,
    Dts,
    Unknown(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DynamicRange {
    #[default]
    Sdr,
    Hdr10,
    Hdr10Plus,
    Hlg,
    DolbyVision,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamVersion {
    pub name: String,
    pub title: String,
    pub url: String,
    pub resolution: Option<String>,
    pub video_codec: Option<VideoCodec>,
    pub audio_codec: Option<AudioCodec>,
    pub dynamic_range: DynamicRange,
    pub dolby_atmos: bool,
    pub size_label: Option<String>,
    pub is_cached: bool,
    pub probed_audio_langs: Vec<String>,
    pub probed_sub_langs: Vec<String>,
    pub probed_audio_channels: Option<u32>,
    #[serde(default)]
    pub has_probed_media_streams: bool,
    #[serde(default)]
    pub version_id: Option<String>,
    #[serde(default)]
    pub release: Option<String>,
    /// What the server itself says about the cache; `None` when it says nothing.
    #[serde(default)]
    pub server_cached: Option<bool>,
}

/// Last-used version identity remembered for a profile and title.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LastVersion {
    #[serde(default)]
    pub version_id: Option<String>,
    #[serde(default)]
    pub release: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CodecCapabilities {
    pub backend_name: &'static str,
    pub h264: bool,
    pub hevc: bool,
    pub av1: bool,
    pub vp9: bool,
    pub aac: bool,
    pub opus: bool,
    pub flac: bool,
    pub dolby_digital_ac3: bool,
    pub dolby_digital_plus_eac3: bool,
    pub hdr10: bool,
    pub hlg: bool,
    pub dolby_vision: bool,
    pub dolby_atmos: bool,
    pub hdr_display_eligible: bool,
    pub hardware_accelerated: bool,
    pub details: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PlaybackState {
    #[default]
    Idle,
    Loading,
    Playing,
    Paused,
    Ended,
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MediaTrackInfo {
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub width: u32,
    pub height: u32,
    pub dynamic_range: DynamicRange,
    pub dolby_atmos: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlayerStatus {
    pub state: PlaybackState,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub tracks: MediaTrackInfo,
}
