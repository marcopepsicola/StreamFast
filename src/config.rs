use std::fs;
use std::path::PathBuf;

use crate::types::AioConfig;

pub fn config_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .map(|d| PathBuf::from(d).join("StreamFast").join("config.json"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|h| {
            PathBuf::from(h)
                .join("Library")
                .join("Application Support")
                .join("StreamFast")
                .join("config.json")
        })
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            Some(PathBuf::from(xdg).join("streamfast").join("config.json"))
        } else {
            std::env::var_os("HOME")
                .map(|h| PathBuf::from(h).join(".config").join("streamfast").join("config.json"))
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        None
    }
}

pub(crate) fn load_config_at(path: &std::path::Path) -> Option<AioConfig> {
    let bytes = fs::read(path).ok()?;
    let cfg: AioConfig = serde_json::from_slice(&bytes).ok()?;
    if cfg.base_url.trim().is_empty() {
        return None;
    }
    Some(cfg)
}

pub(crate) fn save_config_at(path: &std::path::Path, cfg: &AioConfig) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Errore creazione cartella config: {e}"))?;
    }
    let json = serde_json::to_vec_pretty(cfg)
        .map_err(|e| format!("Errore serializzazione config: {e}"))?;
    fs::write(path, json).map_err(|e| format!("Errore salvataggio config: {e}"))
}

pub fn load_config() -> Option<AioConfig> {
    load_config_at(&config_path()?)
}

pub fn save_config(cfg: &AioConfig) -> Result<(), String> {
    let path =
        config_path().ok_or_else(|| "Impossibile determinare la cartella config".to_string())?;
    save_config_at(&path, cfg)
}

pub fn clear_config() {
    if let Some(path) = config_path() {
        let _ = fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(1);

    #[test]
    fn test_config_roundtrip_and_empty_url_rejection() {
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!(
            "sf_cfg_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let path = dir.join("config.json");
        let cfg = AioConfig {
            base_url: "https://example.com/jellyfin".into(),
            uuid: "user1".into(),
            password: "pw".into(),
            active_profile_id: Some("prof1".into()),
            default_audio_lang: Some("IT".into()),
            default_sub_lang: Some("Nessuno".into()),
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
        save_config_at(&path, &cfg).unwrap();
        assert_eq!(load_config_at(&path), Some(cfg.clone()));

        let empty_cfg = AioConfig {
            base_url: "   ".into(),
            ..cfg
        };
        save_config_at(&path, &empty_cfg).unwrap();
        assert_eq!(load_config_at(&path), None);

        fs::write(&path, b"corrupt").unwrap();
        assert_eq!(load_config_at(&path), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_config_loads_old_tmdb_key_file_and_drops_it_on_save() {
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!(
            "sf_cfg_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let path = dir.join("config.json");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            &path,
            r#"{
                "base_url": "https://example.com/jellyfin",
                "uuid": "user2",
                "password": "pw2",
                "active_profile_id": "prof2",
                "tmdb_api_key": "tmdb-test",
                "default_volume": 35,
                "poster_labels_enabled": false
            }"#,
        )
        .unwrap();

        let first = load_config_at(&path).expect("config should load");
        assert_eq!(first.base_url, "https://example.com/jellyfin");
        assert_eq!(first.uuid, "user2");
        assert_eq!(first.password, "pw2");
        assert_eq!(first.active_profile_id.as_deref(), Some("prof2"));
        assert_eq!(first.poster_labels_enabled, Some(false));
        assert_eq!(first.default_volume, Some(35));

        save_config_at(&path, &first).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("tmdb_api_key"));
        assert!(!text.contains("tmdb-test"));
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["poster_labels_enabled"], serde_json::json!(false));
        assert_eq!(saved["default_volume"], serde_json::json!(35));
        assert_eq!(saved["uuid"], serde_json::json!("user2"));

        assert_eq!(load_config_at(&path), Some(first));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_prepare_ahead_loads_absent_as_none_and_roundtrips_false() {
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!(
            "sf_cfg_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let path = dir.join("config.json");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            &path,
            r#"{
                "base_url": "https://example.com/jellyfin",
                "uuid": "user3",
                "password": "pw3",
                "active_profile_id": "prof3"
            }"#,
        )
        .unwrap();

        let old = load_config_at(&path).expect("old config should load");
        assert_eq!(old.prepare_ahead, None);

        let saved = AioConfig {
            prepare_ahead: Some(false),
            ..old
        };
        save_config_at(&path, &saved).unwrap();
        let loaded = load_config_at(&path).expect("saved config should load");
        assert_eq!(loaded.prepare_ahead, Some(false));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"prepare_ahead\": false"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tmdb_filters_absent_gives_defaults_and_every_field_roundtrips() {
        use crate::types::TmdbFilters;
        use std::collections::BTreeSet;
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!(
            "sf_cfg_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let path = dir.join("config.json");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            &path,
            r#"{
                "base_url": "https://example.com/jellyfin",
                "uuid": "user4",
                "password": "pw4",
                "active_profile_id": "prof4"
            }"#,
        )
        .unwrap();

        let old = load_config_at(&path).expect("old config should load");
        assert_eq!(old.tmdb_filters, TmdbFilters::default());

        let changed = TmdbFilters {
            min_rating_tenths: 75,
            min_votes: 250,
            min_popularity: 40,
            year_from: Some(1990),
            year_to: Some(2024),
            excluded_languages: BTreeSet::from(["fr".to_string(), "de".to_string()]),
            excluded_genres: BTreeSet::from([27, 53]),
            unreleased: false,
            never_in_italy: false,
        };
        let saved = AioConfig {
            tmdb_filters: changed.clone(),
            ..old
        };
        save_config_at(&path, &saved).unwrap();
        let loaded = load_config_at(&path).expect("saved config should load");
        assert_eq!(loaded.tmdb_filters, changed);
        let text = fs::read_to_string(&path).unwrap();
        let saved_json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(
            saved_json["tmdb_filters"].get("languages").is_none(),
            "old tmdb languages key saved: {text}"
        );
        assert!(!text.contains("\"little_known\""));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_source_absent_and_unknown_load_both_and_all_values_roundtrip() {
        use crate::types::SearchSource;
        use crate::version_badges::{BadgeLanguages, BadgePrefs, LanguageList};
        use std::collections::BTreeSet;
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!(
            "sf_cfg_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let path = dir.join("config.json");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            &path,
            r#"{
                "base_url": "https://example.com/jellyfin",
                "uuid": "user5",
                "password": "pw5",
                "active_profile_id": "prof5"
            }"#,
        )
        .unwrap();
        let absent = load_config_at(&path).expect("old config should load");
        assert_eq!(absent.search_source, SearchSource::Both);
        assert_eq!(absent.base_url, "https://example.com/jellyfin");
        assert_eq!(absent.uuid, "user5");
        assert_eq!(absent.password, "pw5");
        assert_eq!(absent.active_profile_id.as_deref(), Some("prof5"));
        assert!(absent.badge_languages.hidden_audio.is_empty());
        assert!(absent.badge_languages.hidden_subtitles.is_empty());
        assert_eq!(absent.badge_languages, BadgeLanguages::default());

        fs::write(
            &path,
            r#"{
                "base_url": "https://example.com/jellyfin",
                "uuid": "user5",
                "password": "pw5",
                "active_profile_id": "prof5",
                "search_source": "qualcosa-di-strano"
            }"#,
        )
        .unwrap();
        let unknown = load_config_at(&path).expect("unknown source must not fail the config");
        assert_eq!(unknown.search_source, SearchSource::Both);

        for (source, serialized) in [
            (SearchSource::Both, "\"search_source\": \"both\""),
            (SearchSource::Tmdb, "\"search_source\": \"tmdb\""),
            (SearchSource::AioStreams, "\"search_source\": \"aiostreams\""),
        ] {
            let saved = AioConfig {
                search_source: source,
                ..unknown.clone()
            };
            save_config_at(&path, &saved).unwrap();
            let text = fs::read_to_string(&path).unwrap();
            assert!(text.contains(serialized), "saved text missing {serialized}: {text}");
            let loaded = load_config_at(&path).expect("saved config should load");
            assert_eq!(loaded.search_source, source);
        }

        // Badge preferences: without the field the default applies.
        assert_eq!(absent.badge_prefs, BadgePrefs::default());

        // A partial badge_prefs sets only the named groups and keeps the rest of
        // the config file.
        fs::write(
            &path,
            r#"{
                "base_url": "https://example.com/jellyfin",
                "uuid": "user5",
                "password": "pw5",
                "active_profile_id": "prof5",
                "default_volume": 35,
                "search_source": "tmdb",
                "badge_prefs": {"audio": true, "hdr": false}
            }"#,
        )
        .unwrap();
        let partial = load_config_at(&path).expect("partial badge prefs should load");
        assert_eq!(partial.default_volume, Some(35));
        assert_eq!(partial.search_source, SearchSource::Tmdb);
        assert_eq!(
            partial.badge_prefs,
            BadgePrefs {
                audio: true,
                hdr: false,
                ..BadgePrefs::default()
            }
        );

        // A choice different from the default round-trips through save and load.
        let changed = AioConfig {
            badge_prefs: BadgePrefs {
                source: true,
                service: true,
                hdr: false,
                ..BadgePrefs::default()
            },
            badge_languages: BadgeLanguages {
                hidden_audio: BTreeSet::from(["FR".to_string(), "OTHER".to_string()]),
                hidden_subtitles: BTreeSet::from(["DE".to_string(), "ES-419".to_string()]),
            },
            ..partial.clone()
        };
        save_config_at(&path, &changed).unwrap();
        let loaded = load_config_at(&path).expect("saved badge prefs should load");
        assert_eq!(loaded, changed);
        assert_ne!(loaded.badge_prefs, BadgePrefs::default());
        assert_ne!(loaded.badge_languages, BadgeLanguages::default());
        assert!(loaded.badge_languages.shows(LanguageList::Audio, "IT"));
        assert!(!loaded.badge_languages.shows(LanguageList::Audio, "FR"));
        assert!(loaded.badge_languages.shows(LanguageList::Subtitles, "FR"));
        assert!(!loaded.badge_languages.shows(LanguageList::Subtitles, "DE"));
        assert!(!loaded.badge_languages.shows(LanguageList::Subtitles, "ES-419"));
        assert!(loaded.badge_languages.shows(LanguageList::Subtitles, "ES"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_tmdb_filter_booleans_convert_to_values() {
        use crate::types::TmdbFilters;
        use std::collections::BTreeSet;
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!(
            "sf_cfg_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let path = dir.join("config.json");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            &path,
            r#"{
                "base_url": "https://example.com/jellyfin",
                "uuid": "user4",
                "password": "pw4",
                "active_profile_id": "prof4",
                "tmdb_filters": {
                    "languages": false,
                    "little_known": false,
                    "unreleased": false,
                    "never_in_italy": true
                }
            }"#,
        )
        .unwrap();
        let loaded = load_config_at(&path).expect("old filters should load");
        assert_eq!(
            loaded.tmdb_filters,
            TmdbFilters {
                min_votes: 0,
                min_popularity: 0,
                excluded_languages: BTreeSet::new(),
                unreleased: false,
                never_in_italy: true,
                ..TmdbFilters::default()
            }
        );

        fs::write(
            &path,
            r#"{
                "base_url": "https://example.com/jellyfin",
                "uuid": "user4",
                "password": "pw4",
                "active_profile_id": "prof4",
                "tmdb_filters": {
                    "languages": true,
                    "little_known": true,
                    "unreleased": true,
                    "never_in_italy": true
                }
            }"#,
        )
        .unwrap();
        let loaded = load_config_at(&path).expect("old all-true filters should load");
        assert_eq!(loaded.tmdb_filters, TmdbFilters::default());
        let _ = fs::remove_dir_all(&dir);
    }
}
