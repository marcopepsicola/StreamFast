//! Player menu entries built from raw tracks: one entry per language, best track picked.

use std::cmp::Ordering;
use std::collections::HashMap;

use super::TrackOption;
use crate::aiostreams::normalize_lang_code;
use crate::languages::{language_code, LANGUAGES};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackEntry {
    /// Track to play when the entry is picked (the best one for the entry).
    pub id: i64,
    pub label: String,
    pub selected: bool,
    pub track_ids: Vec<i64>,
}

/// Extra languages not in the AIOStreams table: aliases, canonical key, Italian name.
const EXTRA_LANGUAGES: &[(&[&str], &str, &str)] = &[
    (&["CAT", "CA"], "CAT", "Catalano"),
    (&["FIL", "TL", "TGL"], "FIL", "Filippino"),
    (&["ISL", "ICE", "IS"], "ISL", "Islandese"),
    (&["EUS", "BAQ", "EU"], "EUS", "Basco"),
    (&["GLG", "GL"], "GLG", "Galiziano"),
    (&["URD", "UR"], "URD", "Urdu"),
    (&["MKD", "MAC", "MK"], "MKD", "Macedone"),
    (&["SQI", "ALB", "SQ"], "SQI", "Albanese"),
    (&["BOS", "BS"], "BOS", "Bosniaco"),
    (&["KAT", "GEO", "KA"], "KAT", "Georgiano"),
    (&["HYE", "ARM", "HY"], "HYE", "Armeno"),
    (&["AZE", "AZ"], "AZE", "Azero"),
    (&["KAZ", "KK"], "KAZ", "Kazako"),
    (&["BEL", "BE"], "BEL", "Bielorusso"),
    (&["GLE", "GA"], "GLE", "Irlandese"),
    (&["CYM", "WEL", "CY"], "CYM", "Gallese"),
    (&["LAT", "LA"], "LAT", "Latino"),
    (&["AFR", "AF"], "AFR", "Afrikaans"),
    (&["SWA", "SW"], "SWA", "Swahili"),
    (&["KHM", "KM"], "KHM", "Khmer"),
    (&["LAO", "LO"], "LAO", "Lao"),
    (&["MYA", "BUR", "MY"], "MYA", "Birmano"),
    (&["MON", "MN"], "MON", "Mongolo"),
    (&["NEP", "NE"], "NEP", "Nepalese"),
    (&["SIN", "SI"], "SIN", "Singalese"),
    (&["CMN", "ZH"], "ZH", "Cinese"),
    (&["YUE"], "YUE", "Cantonese"),
];

const UNKNOWN_LANGUAGE: &str = "Lingua sconosciuta";

/// Canonical language key and Italian name for a track, from its `lang` tag only.
fn language_for(track: &TrackOption) -> Option<(&'static str, &'static str)> {
    let code = language_code(&track.lang);
    if code.is_empty() {
        return None;
    }
    if let Some(row) = LANGUAGES.iter().find(|l| l.code == code.as_str()) {
        return if row.spoken {
            Some((row.code, row.italian))
        } else {
            None
        };
    }
    EXTRA_LANGUAGES
        .iter()
        .find(|entry| entry.0.contains(&code.as_str()))
        .map(|entry| (entry.1, entry.2))
}

fn is_commentary(track: &TrackOption) -> bool {
    if track.commentary || track.visual_impaired {
        return true;
    }
    let title = track.title.to_lowercase();
    [
        "comment",
        "kommentar",
        "comentari",
        "comentár",
        "audiodescri",
        "audio descri",
        "descriptive",
    ]
    .iter()
    .any(|needle| title.contains(needle))
}

/// Lower rank is better.
fn codec_rank(track: &TrackOption) -> u8 {
    let codec = track.codec.trim().to_lowercase();
    if codec == "dts" {
        let descriptor = format!("{} {}", track.codec_profile, track.title).to_lowercase();
        if ["dts-hd ma", "dts:x", "dts-x"]
            .iter()
            .any(|needle| descriptor.contains(needle))
        {
            return 0;
        }
        if ["dts-hd hra", "dts-hd"]
            .iter()
            .any(|needle| descriptor.contains(needle))
        {
            return 1;
        }
    }
    match codec.as_str() {
        "truehd" | "mlp" | "flac" | "alac" => 0,
        codec if codec.starts_with("pcm") => 0,
        "eac3" => 2,
        "dts" => 3,
        "ac3" => 4,
        "opus" => 5,
        "aac" => 6,
        "vorbis" => 7,
        _ => 8,
    }
}

fn title_says_forced(title: &str) -> bool {
    let lower = title.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let has_full_word = words
        .iter()
        .any(|word| matches!(*word, "full" | "dialogue" | "dialog" | "dialogues"));
    for (i, word) in words.iter().enumerate() {
        if word.starts_with("forced") || word.starts_with("forzat") || word.starts_with("forcé") {
            let prev = if i > 0 { words[i - 1] } else { "" };
            if !matches!(prev, "non" | "not" | "no") {
                return true;
            }
        }
        if *word == "signs" && !has_full_word {
            return true;
        }
    }
    false
}

fn is_sdh(track: &TrackOption) -> bool {
    if track.hearing_impaired {
        return true;
    }
    let lower = track.title.to_lowercase();
    let words = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    let word_match = words.clone().any(|word| matches!(word, "sdh" | "cc"));
    word_match || lower.contains("hearing") || lower.contains("non udenti")
}

fn is_forced(track: &TrackOption) -> bool {
    if title_says_forced(&track.title) {
        true
    } else if is_sdh(track) {
        false
    } else {
        track.forced
    }
}

fn audio_cmp(a: &TrackOption, b: &TrackOption) -> Ordering {
    is_commentary(a)
        .cmp(&is_commentary(b))
        .then_with(|| b.channels.cmp(&a.channels))
        .then_with(|| codec_rank(a).cmp(&codec_rank(b)))
        .then_with(|| b.default.cmp(&a.default))
}

fn best_audio_index(tracks: &[TrackOption], indices: &[usize]) -> usize {
    let mut best = indices[0];
    for &index in &indices[1..] {
        if audio_cmp(&tracks[index], &tracks[best]) == Ordering::Less {
            best = index;
        }
    }
    best
}

fn sub_full_cmp(a: &TrackOption, b: &TrackOption) -> Ordering {
    is_commentary(a)
        .cmp(&is_commentary(b))
        .then_with(|| is_sdh(a).cmp(&is_sdh(b)))
        .then_with(|| b.default.cmp(&a.default))
}

fn best_sub_full_index(tracks: &[TrackOption], indices: &[usize]) -> usize {
    let mut best = indices[0];
    for &index in &indices[1..] {
        if sub_full_cmp(&tracks[index], &tracks[best]) == Ordering::Less {
            best = index;
        }
    }
    best
}

fn best_sub_forced_index(tracks: &[TrackOption], indices: &[usize]) -> usize {
    let mut best = indices[0];
    for &index in &indices[1..] {
        if tracks[index].default && !tracks[best].default {
            best = index;
        }
    }
    best
}

pub fn audio_entries(tracks: &[TrackOption]) -> Vec<TrackEntry> {
    let mut groups: Vec<(&'static str, Vec<usize>)> = Vec::new();
    let mut group_of: HashMap<&'static str, usize> = HashMap::new();
    let mut unknown: Vec<usize> = Vec::new();
    for (index, track) in tracks.iter().enumerate() {
        match language_for(track) {
            Some((key, _)) => {
                if let Some(&group) = group_of.get(key) {
                    groups[group].1.push(index);
                } else {
                    group_of.insert(key, groups.len());
                    groups.push((key, vec![index]));
                }
            }
            None => unknown.push(index),
        }
    }
    let mut entries = Vec::new();
    for (key, indices) in &groups {
        let name = language_name(key);
        let best = best_audio_index(tracks, indices);
        entries.push(TrackEntry {
            id: tracks[best].id,
            label: name.to_string(),
            selected: indices
                .iter()
                .any(|&index| tracks[index].selected),
            track_ids: indices.iter().map(|&index| tracks[index].id).collect(),
        });
    }
    let unknown_total = unknown.len();
    for (position, index) in unknown.iter().enumerate() {
        let label = if unknown_total > 1 {
            format!("{UNKNOWN_LANGUAGE} {}", position + 1)
        } else {
            UNKNOWN_LANGUAGE.to_string()
        };
        entries.push(TrackEntry {
            id: tracks[*index].id,
            label,
            selected: tracks[*index].selected,
            track_ids: vec![tracks[*index].id],
        });
    }
    entries
}

fn language_name(key: &str) -> &'static str {
    if let Some(row) = LANGUAGES.iter().find(|l| l.code == key) {
        return row.italian;
    }
    EXTRA_LANGUAGES
        .iter()
        .find(|entry| entry.1 == key)
        .map(|entry| entry.2)
        .unwrap_or(UNKNOWN_LANGUAGE)
}

pub fn sub_entries(tracks: &[TrackOption]) -> Vec<TrackEntry> {
    struct Group {
        key: &'static str,
        full: Vec<usize>,
        forced: Vec<usize>,
    }
    let mut groups: Vec<Group> = Vec::new();
    let mut group_of: HashMap<&'static str, usize> = HashMap::new();
    let mut unknown: Vec<(usize, bool)> = Vec::new();
    for (index, track) in tracks.iter().enumerate() {
        let forced = is_forced(track);
        match language_for(track) {
            Some((key, _)) => {
                let group = if let Some(&group) = group_of.get(key) {
                    group
                } else {
                    let group = groups.len();
                    group_of.insert(key, group);
                    groups.push(Group {
                        key,
                        full: Vec::new(),
                        forced: Vec::new(),
                    });
                    group
                };
                if forced {
                    groups[group].forced.push(index);
                } else {
                    groups[group].full.push(index);
                }
            }
            None => unknown.push((index, forced)),
        }
    }
    let mut entries = Vec::new();
    for group in &groups {
        let name = language_name(group.key);
        if !group.full.is_empty() {
            let best = best_sub_full_index(tracks, &group.full);
            entries.push(TrackEntry {
                id: tracks[best].id,
                label: name.to_string(),
                selected: group
                    .full
                    .iter()
                    .any(|&index| tracks[index].selected),
                track_ids: group.full.iter().map(|&index| tracks[index].id).collect(),
            });
        }
        if !group.forced.is_empty() {
            let best = best_sub_forced_index(tracks, &group.forced);
            entries.push(TrackEntry {
                id: tracks[best].id,
                label: format!("{name} (forzati)"),
                selected: group
                    .forced
                    .iter()
                    .any(|&index| tracks[index].selected),
                track_ids: group
                    .forced
                    .iter()
                    .map(|&index| tracks[index].id)
                    .collect(),
            });
        }
    }
    let full_total = unknown.iter().filter(|(_, forced)| !*forced).count();
    let forced_total = unknown.iter().filter(|(_, forced)| *forced).count();
    let mut full_seen = 0usize;
    let mut forced_seen = 0usize;
    for &(index, forced) in &unknown {
        let label = if forced {
            forced_seen += 1;
            if forced_total > 1 {
                format!("{UNKNOWN_LANGUAGE} {} (forzati)", forced_seen)
            } else {
                format!("{UNKNOWN_LANGUAGE} (forzati)")
            }
        } else {
            full_seen += 1;
            if full_total > 1 {
                format!("{UNKNOWN_LANGUAGE} {}", full_seen)
            } else {
                UNKNOWN_LANGUAGE.to_string()
            }
        };
        entries.push(TrackEntry {
            id: tracks[index].id,
            label,
            selected: tracks[index].selected,
            track_ids: vec![tracks[index].id],
        });
    }
    entries
}

fn title_matches_language(title: &str, target: &str) -> bool {
    title
        .split(|c: char| matches!(c, '·' | '-' | '_' | '/' | ' ' | '(' | ')' | '[' | ']' | ','))
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .any(|token| normalize_lang_code(token) == target)
}

/// Best track of the language entry of the first candidate for `target`.
fn candidate_language<'a>(tracks: &'a [TrackOption], target: &str) -> Option<(Option<&'static str>, usize)> {
    let first = tracks
        .iter()
        .position(|track| normalize_lang_code(&track.lang) == target)?;
    Some((language_for(&tracks[first]).map(|(key, _)| key), first))
}

pub fn preferred_audio(tracks: &[TrackOption], lang: &str) -> Option<i64> {
    let target = normalize_lang_code(lang);
    if target.is_empty() {
        return None;
    }
    if let Some((key, first)) = candidate_language(tracks, &target) {
        return Some(match key {
            Some(key) => {
                let indices: Vec<usize> = tracks
                    .iter()
                    .enumerate()
                    .filter(|(_, track)| language_for(track).is_some_and(|(k, _)| k == key))
                    .map(|(index, _)| index)
                    .collect();
                let best = best_audio_index(tracks, &indices);
                tracks[best].id
            }
            None => tracks[first].id,
        });
    }
    let matches: Vec<usize> = tracks
        .iter()
        .enumerate()
        .filter(|(_, track)| {
            !is_commentary(track) && title_matches_language(&track.title, &target)
        })
        .map(|(index, _)| index)
        .collect();
    if matches.is_empty() {
        return None;
    }
    let best = best_audio_index(tracks, &matches);
    Some(tracks[best].id)
}

pub fn preferred_sub(tracks: &[TrackOption], lang: &str) -> Option<i64> {
    let target = normalize_lang_code(lang);
    if target.is_empty() {
        return None;
    }
    if let Some((key, first)) = candidate_language(tracks, &target) {
        return Some(match key {
            Some(key) => {
                let indices: Vec<usize> = tracks
                    .iter()
                    .enumerate()
                    .filter(|(_, track)| language_for(track).is_some_and(|(k, _)| k == key))
                    .map(|(index, _)| index)
                    .collect();
                let full: Vec<usize> = indices
                    .iter()
                    .copied()
                    .filter(|&index| !is_forced(&tracks[index]))
                    .collect();
                let best = if !full.is_empty() {
                    best_sub_full_index(tracks, &full)
                } else {
                    best_sub_forced_index(tracks, &indices)
                };
                tracks[best].id
            }
            None => tracks[first].id,
        });
    }
    let matches: Vec<usize> = tracks
        .iter()
        .enumerate()
        .filter(|(_, track)| {
            !is_commentary(track) && title_matches_language(&track.title, &target)
        })
        .map(|(index, _)| index)
        .collect();
    if matches.is_empty() {
        return None;
    }
    let full: Vec<usize> = matches
        .iter()
        .copied()
        .filter(|&index| !is_forced(&tracks[index]))
        .collect();
    let best = if !full.is_empty() {
        best_sub_full_index(tracks, &full)
    } else {
        best_sub_forced_index(tracks, &matches)
    };
    Some(tracks[best].id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn audio(id: i64, lang: &str, codec: &str, channels: i64) -> TrackOption {
        TrackOption {
            id,
            lang: lang.to_string(),
            codec: codec.to_string(),
            channels,
            ..Default::default()
        }
    }

    fn sub(id: i64, lang: &str, title: &str) -> TrackOption {
        TrackOption {
            id,
            lang: lang.to_string(),
            title: title.to_string(),
            codec: "subrip".to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn test_audio_71_aac_beats_51_truehd() {
        let tracks = vec![
            audio(1, "ita", "truehd", 6),
            audio(2, "ita", "aac", 8),
        ];
        let entries = audio_entries(&tracks);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].label, "Italiano");
        assert_eq!(entries[0].id, 2);
    }

    fn best_is_first(a: TrackOption, b: TrackOption, what: &str) {
        let tracks = vec![a, b];
        assert_eq!(audio_entries(&tracks)[0].id, 1, "{what}");
    }

    #[test]
    fn test_audio_codec_rank_at_equal_channels() {
        let pairs: &[(&str, &str, &str, &str, &str)] = &[
            ("truehd", "", "ac3", "", "truehd beats ac3"),
            ("dts", "DTS-HD MA", "eac3", "", "DTS-HD MA profile beats eac3"),
            ("dts", "DTS-HD HRA", "eac3", "", "DTS-HD HRA beats eac3"),
            ("dts", "DTS-HD", "eac3", "", "plain DTS-HD beats eac3"),
            ("eac3", "", "dts", "", "eac3 beats plain dts"),
            ("dts", "", "ac3", "", "plain dts beats ac3"),
            ("ac3", "", "opus", "", "ac3 beats opus"),
            ("opus", "", "aac", "", "opus beats aac"),
            ("aac", "", "vorbis", "", "aac beats vorbis"),
            ("vorbis", "", "mp3", "", "vorbis beats mp3"),
        ];
        for (a_codec, a_profile, b_codec, b_profile, what) in pairs {
            let mut a = audio(1, "ita", a_codec, 6);
            a.codec_profile = a_profile.to_string();
            let mut b = audio(2, "ita", b_codec, 6);
            b.codec_profile = b_profile.to_string();
            best_is_first(a, b, what);
        }
        let mut ma_by_title = audio(1, "ita", "dts", 6);
        ma_by_title.title = "DTS-HD MA 5.1".to_string();
        best_is_first(ma_by_title, audio(2, "ita", "eac3", 6), "DTS-HD MA title beats eac3");
        let mut dts_x = audio(1, "ita", "dts", 6);
        dts_x.codec_profile = "DTS:X".to_string();
        best_is_first(dts_x, audio(2, "ita", "eac3", 6), "DTS:X beats eac3");
        for (codec, what) in [
            ("truehd", "truehd"),
            ("mlp", "mlp"),
            ("flac", "flac"),
            ("alac", "alac"),
            ("pcm_s24le", "pcm"),
        ] {
            best_is_first(
                audio(1, "ita", codec, 6),
                audio(2, "ita", "ac3", 6),
                &format!("{what} beats ac3"),
            );
        }
    }

    #[test]
    fn test_audio_commentary_with_more_channels_loses_and_alone_keeps_entry() {
        let mut comment = audio(2, "ita", "aac", 8);
        comment.title = "Director's Commentary".to_string();
        let tracks = vec![audio(1, "ita", "ac3", 2), comment];
        let entries = audio_entries(&tracks);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, 1);
        assert_eq!(entries[0].track_ids, vec![1, 2]);

        let mut flagged = audio(4, "eng", "truehd", 8);
        flagged.commentary = true;
        let only_commentary = vec![flagged];
        let entries = audio_entries(&only_commentary);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].label, "Inglese");
        assert_eq!(entries[0].id, 4);
    }

    #[test]
    fn test_commentary_detection_by_flag_and_title() {
        let mut flagged = audio(1, "ita", "aac", 8);
        flagged.commentary = true;
        let mut impaired = audio(2, "ita", "aac", 8);
        impaired.visual_impaired = true;
        let titles = [
            "Portuguese commentary",
            "Kommentar des Regisseurs",
            "Comentarios del director",
            "Comentário do diretor",
            "Audiodescrizione italiana",
            "Audio Description",
            "Descriptive track",
        ];
        for title in titles {
            let mut t = audio(3, "ita", "aac", 8);
            t.title = title.to_string();
            assert!(is_commentary(&t), "title {title:?} must be commentary");
        }
        assert!(is_commentary(&flagged));
        assert!(is_commentary(&impaired));
    }

    #[test]
    fn test_audio_description_with_more_channels_loses() {
        let mut described = audio(2, "ita", "aac", 8);
        described.title = "Audiodescrizione".to_string();
        let entries = audio_entries(&[audio(1, "ita", "ac3", 2), described]);
        assert_eq!(entries[0].id, 1);
        let mut flagged = audio(4, "eng", "aac", 8);
        flagged.visual_impaired = true;
        let entries = audio_entries(&[audio(3, "eng", "ac3", 2), flagged]);
        assert_eq!(entries[0].id, 3);
    }

    #[test]
    fn test_labels_contain_no_codec_or_title_text() {
        let mut first = audio(1, "ita", "ac3", 6);
        first.title = "DTS-HD MA 5.1".to_string();
        let mut second = audio(2, "eng", "truehd", 8);
        second.title = "TrueHD Atmos".to_string();
        let tracks = vec![first, second];
        let entries = audio_entries(&tracks);
        assert_eq!(
            entries.iter().map(|e| e.label.as_str()).collect::<Vec<_>>(),
            vec!["Italiano", "Inglese"]
        );
        for entry in &entries {
            let lower = entry.label.to_lowercase();
            for needle in ["ac3", "truehd", "dts", "5.1", "atmos", "hd ma"] {
                assert!(!lower.contains(needle), "label {} contains {needle}", entry.label);
            }
        }
    }

    #[test]
    fn test_subtitles_full_and_forced_are_separate_entries() {
        let mut forced = sub(2, "ita", "");
        forced.forced = true;
        let tracks = vec![sub(1, "ita", ""), forced];
        let entries = sub_entries(&tracks);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].label, "Italiano");
        assert_eq!(entries[0].id, 1);
        assert_eq!(entries[0].track_ids, vec![1]);
        assert_eq!(entries[1].label, "Italiano (forzati)");
        assert_eq!(entries[1].id, 2);
        assert_eq!(entries[1].track_ids, vec![2]);
    }

    #[test]
    fn test_forced_classification_by_flag_and_title() {
        let cases = [
            (sub(1, "ita", ""), false, "plain full"),
            (sub(2, "ita", "Forced"), true, "title forced"),
            (sub(3, "ita", "Non forced"), false, "non forced"),
            (sub(4, "ita", "Signs & Songs"), true, "signs"),
            (sub(5, "ita", "Full + Signs"), false, "full signs"),
            (sub(6, "ita", "Not Forced"), false, "not forced"),
            (sub(7, "ita", "Forzato"), true, "forzato"),
            (sub(8, "ita", "Forcé"), true, "force accent"),
        ];
        for (track, expected, what) in cases {
            assert_eq!(is_forced(&track), expected, "{what}");
        }
        let mut flag = sub(9, "ita", "");
        flag.forced = true;
        assert!(is_forced(&flag));
        let tracks = vec![
            sub(1, "ita", ""),
            {
                let mut t = sub(2, "ita", "");
                t.forced = true;
                t
            },
        ];
        let entries = sub_entries(&tracks);
        assert_eq!(entries[0].id, 1);
        assert_eq!(entries[1].id, 2);
    }

    #[test]
    fn test_sdh_is_full_even_with_forced_flag_and_loses_to_plain_full() {
        let mut sdh_forced = sub(1, "ita", "SDH");
        sdh_forced.forced = true;
        assert!(!is_forced(&sdh_forced));
        let plain = sub(2, "ita", "");
        let entries = sub_entries(&[sdh_forced, plain]);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].label, "Italiano");
        assert_eq!(entries[0].id, 2);
        assert_eq!(entries[0].track_ids, vec![1, 2]);

        let mut impaired_flag = sub(3, "eng", "");
        impaired_flag.hearing_impaired = true;
        assert!(!is_forced(&impaired_flag));
        for title in ["SDH", "CC", "For hearing impaired", "Non udenti"] {
            let t = sub(4, "fra", title);
            assert!(!is_forced(&t), "title {title:?} must be full SDH");
        }
        let sdh_default = {
            let mut t = sub(10, "spa", "SDH");
            t.default = true;
            t
        };
        let plain_after = sub(11, "spa", "");
        assert_eq!(
            sub_entries(&[sdh_default, plain_after])[0].id,
            11,
            "a plain full track beats an SDH one even with default set"
        );
    }

    #[test]
    fn test_unknown_language_entries_are_numbered_and_never_grouped() {
        let tracks = vec![
            audio(1, "und", "aac", 2),
            audio(2, "", "aac", 2),
            audio(3, "xyz", "aac", 2),
            audio(4, "ita", "ac3", 2),
        ];
        let entries = audio_entries(&tracks);
        assert_eq!(
            entries.iter().map(|e| e.label.as_str()).collect::<Vec<_>>(),
            vec![
                "Italiano",
                "Lingua sconosciuta 1",
                "Lingua sconosciuta 2",
                "Lingua sconosciuta 3"
            ]
        );
        let mut ids: Vec<i64> = entries.iter().flat_map(|e| e.track_ids.clone()).collect();
        ids.sort_unstable();
        assert_eq!(ids, vec![1, 2, 3, 4]);
        assert_eq!(entries[1].id, 1);
        assert_eq!(entries[2].id, 2);
        assert_eq!(entries[3].id, 3);

        let single = audio_entries(&[audio(5, "und", "aac", 2)]);
        assert_eq!(single[0].label, "Lingua sconosciuta");

        let subs = vec![
            sub(1, "ita", ""),
            {
                let mut t = sub(2, "ita", "");
                t.forced = true;
                t
            },
            sub(3, "", ""),
            sub(4, "und", ""),
            {
                let mut t = sub(5, "xyz", "");
                t.forced = true;
                t
            },
            {
                let mut t = sub(6, "", "");
                t.forced = true;
                t
            },
        ];
        let entries = sub_entries(&subs);
        assert_eq!(
            entries.iter().map(|e| e.label.as_str()).collect::<Vec<_>>(),
            vec![
                "Italiano",
                "Italiano (forzati)",
                "Lingua sconosciuta 1",
                "Lingua sconosciuta 2",
                "Lingua sconosciuta 1 (forzati)",
                "Lingua sconosciuta 2 (forzati)"
            ]
        );
        let mut ids: Vec<i64> = entries.iter().flat_map(|e| e.track_ids.clone()).collect();
        ids.sort_unstable();
        assert_eq!(ids, vec![1, 2, 3, 4, 5, 6]);

        let single_full = sub_entries(&[sub(7, "", "")]);
        assert_eq!(single_full[0].label, "Lingua sconosciuta");
        let mut single_forced = sub(8, "", "");
        single_forced.forced = true;
        let single_forced = sub_entries(&[single_forced]);
        assert_eq!(single_forced[0].label, "Lingua sconosciuta (forzati)");
    }

    #[test]
    fn test_cat_and_ca_are_one_catalano_entry() {
        let tracks = vec![audio(1, "cat", "aac", 2), audio(2, "ca", "ac3", 6)];
        let entries = audio_entries(&tracks);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].label, "Catalano");
        assert_eq!(entries[0].id, 2);
        assert_eq!(entries[0].track_ids, vec![1, 2]);

        let zh = vec![audio(1, "cmn", "aac", 2), audio(2, "zh", "ac3", 6)];
        let entries = audio_entries(&zh);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].label, "Cinese");
        assert_eq!(entries[0].track_ids, vec![1, 2]);

        let fil = vec![audio(1, "fil", "aac", 2), audio(2, "tl", "aac", 2)];
        assert_eq!(audio_entries(&fil)[0].label, "Filippino");
        assert_eq!(audio_entries(&fil).len(), 1);
        let yue = audio_entries(&[audio(1, "yue", "aac", 2)]);
        assert_eq!(yue[0].label, "Cantonese");
    }

    #[test]
    fn test_pt_br_and_pt_are_separate_entries() {
        let tracks = vec![
            audio(1, "pt-BR", "ac3", 6),
            audio(2, "pt", "ac3", 6),
        ];
        let entries = audio_entries(&tracks);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].label, "Portoghese (Brasile)");
        assert_eq!(entries[0].id, 1);
        assert_eq!(entries[1].label, "Portoghese");
        assert_eq!(entries[1].id, 2);
    }

    #[test]
    fn test_selected_non_best_track_selects_its_entry() {
        let mut selected = audio(2, "ita", "ac3", 6);
        selected.selected = true;
        let tracks = vec![audio(1, "ita", "truehd", 8), selected];
        let entries = audio_entries(&tracks);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, 1);
        assert!(entries[0].selected);
        assert_eq!(entries[0].track_ids, vec![1, 2]);

        let mut selected_sub = sub(2, "ita", "SDH");
        selected_sub.selected = true;
        let sub_tracks = vec![sub(1, "ita", ""), selected_sub];
        let entries = sub_entries(&sub_tracks);
        assert_eq!(entries[0].id, 1);
        assert!(entries[0].selected);
    }

    #[test]
    fn test_preferred_audio_best_track() {
        let tracks = vec![
            audio(1, "ita", "aac", 2),
            audio(2, "ita", "truehd", 8),
            audio(3, "eng", "ac3", 2),
        ];
        assert_eq!(preferred_audio(&tracks, "IT"), Some(2));
        assert_eq!(preferred_audio(&tracks, "EN"), Some(3));
    }

    #[test]
    fn test_preferred_sub_full_before_forced_even_if_forced_first() {
        let mut forced = sub(1, "ita", "");
        forced.forced = true;
        let tracks = vec![forced, sub(2, "ita", "")];
        assert_eq!(preferred_sub(&tracks, "IT"), Some(2));
    }

    #[test]
    fn test_preferred_sub_forced_when_alone() {
        let mut forced = sub(1, "ita", "");
        forced.forced = true;
        assert_eq!(preferred_sub(&[forced], "IT"), Some(1));
    }

    #[test]
    fn test_preferred_pt_finds_pt_br_and_es_finds_es_419() {
        let tracks = vec![
            audio(1, "pt-BR", "ac3", 6),
            audio(2, "pt", "ac3", 6),
            audio(3, "es-419", "ac3", 6),
            audio(4, "es", "ac3", 6),
        ];
        assert_eq!(preferred_audio(&tracks, "PT"), Some(1));
        assert_eq!(preferred_audio(&tracks, "ES"), Some(3));
        let subs = vec![sub(1, "pt-BR", ""), sub(2, "pt", "")];
        assert_eq!(preferred_sub(&subs, "PT"), Some(1));
    }

    #[test]
    fn test_preferred_title_fallback() {
        let tracks = vec![
            {
                let mut t = audio(1, "eng", "aac", 8);
                t.title = "Italian Commentary".to_string();
                t
            },
            audio(2, "eng", "aac", 2),
            {
                let mut t = audio(3, "eng", "ac3", 2);
                t.title = "Italian Stereo".to_string();
                t
            },
            {
                let mut t = audio(4, "eng", "truehd", 8);
                t.title = "Italian TrueHD".to_string();
                t
            },
        ];
        assert_eq!(preferred_audio(&tracks, "IT"), Some(4));

        let subs = vec![
            {
                let mut t = sub(1, "eng", "Italian");
                t.forced = true;
                t
            },
            sub(2, "eng", "Italian"),
        ];
        assert_eq!(preferred_sub(&subs, "IT"), Some(2));
    }

    #[test]
    fn test_preferred_none() {
        let tracks = vec![audio(1, "ita", "aac", 2)];
        assert_eq!(preferred_audio(&tracks, ""), None);
        let subs = vec![sub(1, "ita", "")];
        assert_eq!(preferred_sub(&subs, ""), None);
        assert_eq!(preferred_audio(&tracks, "JA"), None);
        assert_eq!(preferred_sub(&subs, "JA"), None);
    }
}
