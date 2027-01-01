use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::oscars::Oscar;
use crate::version_badges::{BadgeLanguages, BadgePrefs};

/// Languages TMDB reports for titles the user asked never to see.
pub const INDIAN_LANGUAGES: &[&str] = &[
    "hi", "ta", "te", "ml", "kn", "bn", "mr", "pa", "gu", "or", "as", "ur",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "TmdbFiltersRepr")]
pub struct TmdbFilters {
    pub min_rating_tenths: u8,
    pub min_votes: u32,
    pub min_popularity: u32,
    pub year_from: Option<u16>,
    pub year_to: Option<u16>,
    pub excluded_languages: BTreeSet<String>,
    pub excluded_genres: BTreeSet<u32>,
    pub unreleased: bool,
    pub never_in_italy: bool,
}

impl Default for TmdbFilters {
    fn default() -> Self {
        Self {
            min_rating_tenths: 0,
            min_votes: 20,
            min_popularity: 3,
            year_from: None,
            year_to: None,
            excluded_languages: INDIAN_LANGUAGES.iter().map(|c| c.to_string()).collect(),
            excluded_genres: BTreeSet::new(),
            unreleased: true,
            never_in_italy: true,
        }
    }
}

/// Deserializes both the current filter fields and the older `languages` and
/// `little_known` booleans.
#[derive(Deserialize, Default)]
#[serde(default)]
struct TmdbFiltersRepr {
    min_rating_tenths: Option<u8>,
    min_votes: Option<u32>,
    min_popularity: Option<u32>,
    year_from: Option<u16>,
    year_to: Option<u16>,
    excluded_languages: Option<BTreeSet<String>>,
    excluded_genres: Option<BTreeSet<u32>>,
    unreleased: Option<bool>,
    never_in_italy: Option<bool>,
    languages: Option<bool>,
    little_known: Option<bool>,
}

impl From<TmdbFiltersRepr> for TmdbFilters {
    fn from(r: TmdbFiltersRepr) -> Self {
        let d = TmdbFilters::default();
        let old_known = r.little_known == Some(false);
        Self {
            min_rating_tenths: r.min_rating_tenths.unwrap_or(d.min_rating_tenths),
            min_votes: r
                .min_votes
                .unwrap_or(if old_known { 0 } else { d.min_votes }),
            min_popularity: r
                .min_popularity
                .unwrap_or(if old_known { 0 } else { d.min_popularity }),
            year_from: r.year_from,
            year_to: r.year_to,
            excluded_languages: r.excluded_languages.unwrap_or(if r.languages == Some(false) {
                BTreeSet::new()
            } else {
                d.excluded_languages
            }),
            excluded_genres: r.excluded_genres.unwrap_or(d.excluded_genres),
            unreleased: r.unreleased.unwrap_or(d.unreleased),
            never_in_italy: r.never_in_italy.unwrap_or(d.never_in_italy),
        }
    }
}

/// Where typing a search looks: both sources, only TMDB, or only the AIOStreams instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "String", rename_all = "lowercase")]
pub enum SearchSource {
    #[default]
    Both,
    Tmdb,
    AioStreams,
}

impl From<String> for SearchSource {
    fn from(value: String) -> Self {
        match value.as_str() {
            "both" => SearchSource::Both,
            "tmdb" => SearchSource::Tmdb,
            "aiostreams" => SearchSource::AioStreams,
            _ => SearchSource::Both,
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
    #[serde(default)]
    pub search_source: SearchSource,
    #[serde(default)]
    pub badge_prefs: BadgePrefs,
    #[serde(default)]
    pub badge_languages: BadgeLanguages,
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
    /// Release of a film or first episode of a series, as YYYY-MM-DD; none on an episode card.
    pub release_date: Option<String>,
    pub directors: Vec<String>,
    /// The server says the series has ended; false also when it says nothing.
    pub series_ended: bool,
    pub poster_rgba: Option<ImageRgba>,
    pub resume_position_secs: Option<f64>,
    /// Series and episode numbers when this card is an episode.
    pub episode_of: Option<EpisodeOf>,
    /// What the catalog's awards text says; none when it names no Oscar.
    pub oscar_in_awards: Option<Oscar>,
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
    /// The server sent the `aiostreams` object for this version.
    #[serde(default)]
    pub from_aiostreams: bool,
    #[serde(default)]
    pub quality: Option<String>,
    #[serde(default)]
    pub editions: Vec<String>,
    /// Service id, e.g. "torbox".
    #[serde(default)]
    pub service: Option<String>,
    /// All visual tags as sent, same order and case.
    #[serde(default)]
    pub visual_tags: Vec<String>,
    /// All audio tags as sent, same order and case.
    #[serde(default)]
    pub audio_tags: Vec<String>,
    /// As sent: "probe", "indexer" or "addon".
    #[serde(default)]
    pub media_info_quality: Option<String>,
}

impl StreamVersion {
    /// AIOStreams also fills MediaStreams from the file name, so there only
    /// `media_info_quality == "probe"` proves the file was read.
    pub fn file_was_read(&self) -> bool {
        if self.from_aiostreams {
            self.media_info_quality
                .as_deref()
                .map(|q| q.trim().eq_ignore_ascii_case("probe"))
                .unwrap_or(false)
        } else {
            self.has_probed_media_streams
        }
    }

    /// Without server data the text comes from the title, so it is never certain.
    pub fn audio_langs_certain(&self) -> bool {
        !self.probed_audio_langs.is_empty() && self.file_was_read()
    }

    /// Without server data the text comes from the title, so it is never certain.
    pub fn sub_langs_certain(&self) -> bool {
        !self.probed_sub_langs.is_empty() && self.file_was_read()
    }

    /// Without server data the text comes from the title, so it is never certain.
    pub fn channels_certain(&self) -> bool {
        self.probed_audio_channels.is_some() && self.file_was_read()
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stream_version_old_json_list_deserializes_with_empty_new_fields() {
        let old = r#"[
            {
                "name":"Film 2024",
                "title":"Film 2024",
                "url":"http://example.test/stream",
                "resolution":"2160p",
                "video_codec":"Hevc",
                "audio_codec":"TrueHd",
                "dynamic_range":"DolbyVision",
                "dolby_atmos":true,
                "size_label":"10 GB",
                "is_cached":true,
                "probed_audio_langs":["ita"],
                "probed_sub_langs":["ita"],
                "probed_audio_channels":6,
                "has_probed_media_streams":true,
                "version_id":"v1",
                "release":"r1",
                "server_cached":true
            }
        ]"#;
        let list: Vec<StreamVersion> = serde_json::from_str(old).expect("old json list");
        assert_eq!(list.len(), 1);
        let v = &list[0];
        assert_eq!(v.name, "Film 2024");
        assert_eq!(v.title, "Film 2024");
        assert_eq!(v.url, "http://example.test/stream");
        assert_eq!(v.resolution.as_deref(), Some("2160p"));
        assert_eq!(v.video_codec, Some(VideoCodec::Hevc));
        assert_eq!(v.audio_codec, Some(AudioCodec::TrueHd));
        assert_eq!(v.dynamic_range, DynamicRange::DolbyVision);
        assert!(v.dolby_atmos);
        assert_eq!(v.size_label.as_deref(), Some("10 GB"));
        assert!(v.is_cached);
        assert_eq!(v.probed_audio_langs, vec!["ita"]);
        assert_eq!(v.probed_sub_langs, vec!["ita"]);
        assert_eq!(v.probed_audio_channels, Some(6));
        assert!(v.has_probed_media_streams);
        assert_eq!(v.version_id.as_deref(), Some("v1"));
        assert_eq!(v.release.as_deref(), Some("r1"));
        assert_eq!(v.server_cached, Some(true));
        assert!(!v.from_aiostreams);
        assert_eq!(v.quality, None);
        assert!(v.editions.is_empty());
        assert_eq!(v.service, None);
        assert!(v.visual_tags.is_empty());
        assert!(v.audio_tags.is_empty());
        assert_eq!(v.media_info_quality, None);
    }

    #[test]
    fn test_stream_version_new_fields_round_trip() {
        let v = StreamVersion {
            name: "Film 2024".to_string(),
            title: "Film 2024".to_string(),
            url: "http://example.test/stream".to_string(),
            resolution: Some("2160p".to_string()),
            video_codec: Some(VideoCodec::Hevc),
            audio_codec: Some(AudioCodec::TrueHd),
            dynamic_range: DynamicRange::DolbyVision,
            dolby_atmos: true,
            size_label: Some("10 GB".to_string()),
            is_cached: true,
            probed_audio_langs: vec!["ita".to_string()],
            probed_sub_langs: vec!["ita".to_string()],
            probed_audio_channels: Some(6),
            has_probed_media_streams: true,
            version_id: Some("v1".to_string()),
            release: Some("r1".to_string()),
            server_cached: Some(true),
            from_aiostreams: true,
            quality: Some("BluRay REMUX".to_string()),
            editions: vec!["Extended".to_string(), "IMAX".to_string()],
            service: Some("torbox".to_string()),
            visual_tags: vec!["DV".to_string(), "HDR10".to_string()],
            audio_tags: vec!["Atmos".to_string(), "TrueHD".to_string()],
            media_info_quality: Some("probe".to_string()),
        };
        let json = serde_json::to_string(&v).expect("serialize");
        let back: StreamVersion = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, v);
    }
}
