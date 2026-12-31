//! Badge decisions for a stream version: which badges it has, in display order.

use crate::types::{AudioCodec, DynamicRange, StreamVersion, VideoCodec};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BadgeGroup {
    Languages,
    Subtitles,
    Resolution,
    Source,
    Hdr,
    Audio,
    Channels,
    Codec,
    Size,
    Service,
}

/// What the badge says; the drawing picks shape and colour from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BadgeKind {
    Language,
    Subtitle,
    MoreSubtitles,
    Uhd,
    Resolution,
    Remux,
    BluRay,
    WebDl,
    WebRip,
    Hdtv,
    Cam,
    OtherSource,
    Edition,
    DolbyVision,
    Hdr10Plus,
    Hdr10,
    Hdr,
    Hlg,
    Imax,
    ThreeD,
    Atmos,
    TrueHd,
    DtsX,
    DtsHdMa,
    Dts,
    DolbyDigitalPlus,
    DolbyDigital,
    OtherAudio,
    Channels,
    Codec,
    Size,
    Service,
    Cache,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionBadge {
    pub kind: BadgeKind,
    pub text: String,
    pub inferred: bool,
}

impl BadgeKind {
    pub fn group(self) -> BadgeGroup {
        match self {
            BadgeKind::Language => BadgeGroup::Languages,
            BadgeKind::Subtitle | BadgeKind::MoreSubtitles => BadgeGroup::Subtitles,
            BadgeKind::Uhd | BadgeKind::Resolution => BadgeGroup::Resolution,
            BadgeKind::Remux
            | BadgeKind::BluRay
            | BadgeKind::WebDl
            | BadgeKind::WebRip
            | BadgeKind::Hdtv
            | BadgeKind::Cam
            | BadgeKind::OtherSource
            | BadgeKind::Edition => BadgeGroup::Source,
            BadgeKind::DolbyVision
            | BadgeKind::Hdr10Plus
            | BadgeKind::Hdr10
            | BadgeKind::Hdr
            | BadgeKind::Hlg
            | BadgeKind::Imax
            | BadgeKind::ThreeD => BadgeGroup::Hdr,
            BadgeKind::Atmos
            | BadgeKind::TrueHd
            | BadgeKind::DtsX
            | BadgeKind::DtsHdMa
            | BadgeKind::Dts
            | BadgeKind::DolbyDigitalPlus
            | BadgeKind::DolbyDigital
            | BadgeKind::OtherAudio => BadgeGroup::Audio,
            BadgeKind::Channels => BadgeGroup::Channels,
            BadgeKind::Codec => BadgeGroup::Codec,
            BadgeKind::Size => BadgeGroup::Size,
            BadgeKind::Service | BadgeKind::Cache => BadgeGroup::Service,
        }
    }
}

impl VersionBadge {
    pub fn group(&self) -> BadgeGroup {
        self.kind.group()
    }

    pub fn label(&self) -> String {
        if self.inferred {
            format!("{}?", self.text)
        } else {
            self.text.clone()
        }
    }
}

fn push_badge(out: &mut Vec<VersionBadge>, kind: BadgeKind, text: &str, inferred: bool) {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() || text.eq_ignore_ascii_case("unknown") {
        return;
    }
    out.push(VersionBadge { kind, text, inferred });
}

fn has_words(words: &[&str], pattern: &[&str]) -> bool {
    !pattern.is_empty()
        && words.len() >= pattern.len()
        && words.windows(pattern.len()).any(|w| w == pattern)
}

/// Byte index just past the first whole-word year in 1900..=2099.
fn first_year_end(raw: &str) -> Option<usize> {
    let b = raw.as_bytes();
    let mut i = 0;
    while i + 4 <= b.len() {
        if b[i..i + 4].iter().all(|c| c.is_ascii_digit()) {
            let prev_ok = i == 0 || !b[i - 1].is_ascii_alphanumeric();
            let next_ok = i + 4 == b.len() || !b[i + 4].is_ascii_alphanumeric();
            if prev_ok && next_ok {
                if let Ok(year) = raw[i..i + 4].parse::<u32>() {
                    if (1900..=2099).contains(&year) {
                        return Some(i + 4);
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn title_words_after_year(raw: &str) -> Vec<String> {
    let Some(end) = first_year_end(raw) else {
        return Vec::new();
    };
    raw[end..]
        .to_ascii_uppercase()
        .chars()
        .map(|c| {
            if matches!(c, '.' | '_' | '-' | '\'' | '’') {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

fn raw_words_upper(raw: &str, punct: &[char]) -> Vec<String> {
    raw.to_ascii_uppercase()
        .chars()
        .map(|c| if punct.contains(&c) { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

fn is_dts_x(words: &[&str]) -> bool {
    words
        .windows(2)
        .any(|w| w[0] == "DTS" && w[1].len() == 1 && w[1].starts_with('X'))
}

fn source_from_quality(quality: &str) -> Option<(BadgeKind, &'static str)> {
    let norm = quality.trim().to_ascii_lowercase();
    match norm.as_str() {
        "bluray remux" | "dvd remux" => Some((BadgeKind::Remux, "REMUX")),
        "bluray" => Some((BadgeKind::BluRay, "BluRay")),
        "web-dl" => Some((BadgeKind::WebDl, "WEB-DL")),
        "webrip" => Some((BadgeKind::WebRip, "WEBRip")),
        "hdtv" => Some((BadgeKind::Hdtv, "HDTV")),
        "cam" => Some((BadgeKind::Cam, "CAM")),
        "ts" => Some((BadgeKind::Cam, "TS")),
        "tc" => Some((BadgeKind::Cam, "TC")),
        "scr" => Some((BadgeKind::Cam, "SCR")),
        "hdrip" => Some((BadgeKind::OtherSource, "HDRip")),
        "hc hd-rip" => Some((BadgeKind::OtherSource, "HC HD-Rip")),
        "dvdrip" => Some((BadgeKind::OtherSource, "DVDRip")),
        _ => None,
    }
}

fn source_from_title(raw: &str) -> Option<(BadgeKind, &'static str)> {
    let up = raw.to_ascii_uppercase();
    for (needle, label, kind) in [
        ("REMUX", "REMUX", BadgeKind::Remux),
        ("WEB-DL", "WEB-DL", BadgeKind::WebDl),
        ("WEBDL", "WEB-DL", BadgeKind::WebDl),
        ("WEBRIP", "WEBRip", BadgeKind::WebRip),
        ("BLURAY", "BluRay", BadgeKind::BluRay),
        ("BLU-RAY", "BluRay", BadgeKind::BluRay),
        ("BDRIP", "BDRip", BadgeKind::OtherSource),
    ] {
        if up.contains(needle) {
            return Some((kind, label));
        }
    }
    if up.contains("HDTV") {
        return Some((BadgeKind::Hdtv, "HDTV"));
    }
    if ["HDCAM", "HD-CAM", "CAMRIP", "HDTS", "TELESYNC"]
        .iter()
        .any(|needle| up.contains(needle))
    {
        return Some((BadgeKind::Cam, "CAM"));
    }
    if contains_word(raw, "CAM") {
        return Some((BadgeKind::Cam, "CAM"));
    }
    None
}

pub fn version_badges(stream: &StreamVersion, preferred_sub: &str) -> Vec<VersionBadge> {
    let raw = format!("{} {}", stream.name, stream.title);
    let read = stream.file_was_read();
    let mut out = Vec::new();

    // Languages.
    if !stream.probed_audio_langs.is_empty() {
        let inferred = !stream.audio_langs_certain();
        for lang in &stream.probed_audio_langs {
            push_badge(
                &mut out,
                BadgeKind::Language,
                crate::languages::badge_text(lang),
                inferred,
            );
        }
    } else if !read {
        let audio_slice = match find_sub_section_pos(&raw) {
            Some(pos) if pos > 0 => &raw[..pos],
            _ => raw.as_str(),
        };
        for lang in detect_languages(audio_slice) {
            push_badge(
                &mut out,
                BadgeKind::Language,
                crate::languages::badge_text(&lang),
                true,
            );
        }
    }

    // Subtitles.
    if !stream.probed_sub_langs.is_empty() {
        let inferred = !stream.sub_langs_certain();
        let (shown, extra) = prioritize_sub_langs(&stream.probed_sub_langs, preferred_sub);
        for lang in shown {
            let text = format!("SUB {}", crate::languages::badge_text(&lang));
            push_badge(&mut out, BadgeKind::Subtitle, &text, inferred);
        }
        if extra > 0 {
            push_badge(
                &mut out,
                BadgeKind::MoreSubtitles,
                &format!("+{extra}"),
                inferred,
            );
        }
    } else if !read {
        if let Some(sub_text) = find_sub_section(&raw) {
            let detected = detect_title_languages(sub_text, true);
            if detected.is_empty() {
                push_badge(&mut out, BadgeKind::Subtitle, "SUB", true);
            } else {
                for code in detected {
                    let text = format!("SUB {}", crate::languages::badge_text(&code));
                    push_badge(&mut out, BadgeKind::Subtitle, &text, true);
                }
            }
        }
    }

    // Resolution.
    if let Some(res) = &stream.resolution {
        let trimmed = res.trim();
        if trimmed.eq_ignore_ascii_case("2160p") {
            push_badge(&mut out, BadgeKind::Uhd, "4K UHD", false);
        } else {
            push_badge(&mut out, BadgeKind::Resolution, trimmed, false);
        }
    }

    // Source and editions.
    let source = stream
        .quality
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .and_then(source_from_quality)
        .or_else(|| source_from_title(&raw));
    if let Some((kind, label)) = source {
        push_badge(&mut out, kind, label, false);
    }

    let after_year = title_words_after_year(&raw);
    let after_year_words: Vec<&str> = after_year.iter().map(String::as_str).collect();
    let editions: Vec<String> = stream
        .editions
        .iter()
        .map(|e| e.trim().to_ascii_lowercase())
        .collect();
    if stream.from_aiostreams {
        let has_edition = |needle: &str| editions.iter().any(|e| e.contains(needle));
        if has_edition("extended") {
            push_badge(&mut out, BadgeKind::Edition, "EXTENDED", false);
        }
        if has_edition("director") {
            push_badge(&mut out, BadgeKind::Edition, "DIRECTOR'S CUT", false);
        }
        if has_edition("final cut") {
            push_badge(&mut out, BadgeKind::Edition, "FINAL CUT", false);
        }
        if has_edition("remaster") {
            push_badge(&mut out, BadgeKind::Edition, "REMASTERED", false);
        }
        if has_edition("unrated") {
            push_badge(&mut out, BadgeKind::Edition, "UNRATED", false);
        }
    } else {
        let in_title = |pattern: &[&str]| has_words(&after_year_words, pattern);
        if in_title(&["EXTENDED"]) {
            push_badge(&mut out, BadgeKind::Edition, "EXTENDED", false);
        }
        if in_title(&["DIRECTORS", "CUT"]) || in_title(&["DIRECTOR", "S", "CUT"]) {
            push_badge(&mut out, BadgeKind::Edition, "DIRECTOR'S CUT", false);
        }
        if in_title(&["FINAL", "CUT"]) {
            push_badge(&mut out, BadgeKind::Edition, "FINAL CUT", false);
        }
        if in_title(&["REMASTERED"]) {
            push_badge(&mut out, BadgeKind::Edition, "REMASTERED", false);
        }
        if in_title(&["UNRATED"]) {
            push_badge(&mut out, BadgeKind::Edition, "UNRATED", false);
        }
    }

    // HDR and visual formats.
    let vt: Vec<String> = stream
        .visual_tags
        .iter()
        .map(|t| {
            t.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_ascii_uppercase()
        })
        .collect();
    let has_vt = |name: &str| vt.iter().any(|t| t == name);
    let tag_dv = has_vt("DV") || has_vt("DV ONLY") || has_vt("HDR+DV");
    let dolby_vision = tag_dv || stream.dynamic_range == DynamicRange::DolbyVision;
    let tag_hdr10plus = has_vt("HDR10+") || has_vt("HDR10PLUS");
    let hdr10plus = tag_hdr10plus || stream.dynamic_range == DynamicRange::Hdr10Plus;
    let tag_hdr10 = has_vt("HDR10");
    let tag_hdr = has_vt("HDR") || has_vt("HDR ONLY") || has_vt("HDR+DV");
    let tag_hlg = has_vt("HLG");
    let hdr10 = !hdr10plus
        && (tag_hdr10
            || (stream.dynamic_range == DynamicRange::Hdr10 && !tag_hdr && !tag_hlg));
    let hdr = tag_hdr && !hdr10plus && !tag_hdr10 && !tag_hlg;
    let hlg = tag_hlg || stream.dynamic_range == DynamicRange::Hlg;

    if dolby_vision {
        push_badge(&mut out, BadgeKind::DolbyVision, "DOLBY VISION", false);
    }
    if hdr10plus {
        push_badge(&mut out, BadgeKind::Hdr10Plus, "HDR10+", false);
    }
    if hdr10 {
        push_badge(&mut out, BadgeKind::Hdr10, "HDR10", false);
    }
    if hdr {
        push_badge(&mut out, BadgeKind::Hdr, "HDR", false);
    }
    if hlg {
        push_badge(&mut out, BadgeKind::Hlg, "HLG", false);
    }
    let imax = has_vt("IMAX")
        || editions.iter().any(|e| e.contains("imax"))
        || (!stream.from_aiostreams && has_words(&after_year_words, &["IMAX"]));
    let three_d = has_vt("3D")
        || has_vt("H-OU")
        || has_vt("H-SBS")
        || (!stream.from_aiostreams && has_words(&after_year_words, &["3D"]));
    if imax {
        push_badge(&mut out, BadgeKind::Imax, "IMAX", false);
    }
    if three_d {
        push_badge(&mut out, BadgeKind::ThreeD, "3D", false);
    }

    // Audio.
    let at: Vec<String> = stream
        .audio_tags
        .iter()
        .map(|t| {
            t.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_ascii_uppercase()
        })
        .collect();
    let has_at = |name: &str| at.iter().any(|t| t == name);
    if stream.dolby_atmos || has_at("ATMOS") {
        push_badge(&mut out, BadgeKind::Atmos, "DOLBY ATMOS", false);
    }
    if let Some(ac) = &stream.audio_codec {
        match ac {
            AudioCodec::Eac3 => {
                push_badge(&mut out, BadgeKind::DolbyDigitalPlus, "DOLBY DIGITAL+", false)
            }
            AudioCodec::Ac3 => push_badge(&mut out, BadgeKind::DolbyDigital, "DD", false),
            AudioCodec::TrueHd => push_badge(&mut out, BadgeKind::TrueHd, "TrueHD", false),
            AudioCodec::Flac => push_badge(&mut out, BadgeKind::OtherAudio, "FLAC", false),
            AudioCodec::Opus => push_badge(&mut out, BadgeKind::OtherAudio, "Opus", false),
            AudioCodec::Aac => push_badge(&mut out, BadgeKind::OtherAudio, "AAC", false),
            AudioCodec::Unknown(s) => push_badge(&mut out, BadgeKind::OtherAudio, s, false),
            AudioCodec::Dts => {
                let (kind, text) = if has_at("DTS:X") {
                    (BadgeKind::DtsX, "DTS:X")
                } else if has_at("DTS-HD MA") {
                    (BadgeKind::DtsHdMa, "DTS-HD MA")
                } else if at.iter().any(|t| t.starts_with("DTS")) {
                    (BadgeKind::Dts, "DTS")
                } else {
                    let words = raw_words_upper(&raw, &['.', '_', '-', ':']);
                    let ws: Vec<&str> = words.iter().map(String::as_str).collect();
                    if is_dts_x(&ws) || has_words(&ws, &["DTSX"]) {
                        (BadgeKind::DtsX, "DTS:X")
                    } else if has_words(&ws, &["DTS", "HD", "MA"]) {
                        (BadgeKind::DtsHdMa, "DTS-HD MA")
                    } else {
                        (BadgeKind::Dts, "DTS")
                    }
                };
                push_badge(&mut out, kind, text, false);
            }
        }
    }

    // Channels.
    if let Some(ch) = stream.probed_audio_channels {
        let label = audio_channel_label(ch);
        if !label.is_empty() {
            push_badge(
                &mut out,
                BadgeKind::Channels,
                label,
                !stream.channels_certain(),
            );
        }
    } else if !read {
        if let Some(label) = detect_audio_channels_from_title(&raw) {
            push_badge(&mut out, BadgeKind::Channels, label, true);
        }
    }

    // Codec.
    if let Some(vc) = &stream.video_codec {
        push_badge(&mut out, BadgeKind::Codec, video_codec_label(vc), false);
    }

    // Size.
    if let Some(sz) = &stream.size_label {
        push_badge(&mut out, BadgeKind::Size, sz, false);
    }

    // Service and cache.
    if let Some(svc) = &stream.service {
        let id = svc.trim();
        let name = match id.to_ascii_lowercase().as_str() {
            "torbox" => "TorBox",
            "realdebrid" => "Real-Debrid",
            "alldebrid" => "AllDebrid",
            "premiumize" => "Premiumize",
            "debridlink" => "Debrid-Link",
            "offcloud" => "Offcloud",
            "putio" => "put.io",
            "easynews" => "Easynews",
            "easydebrid" => "EasyDebrid",
            "debrider" => "Debrider",
            "pikpak" => "PikPak",
            "seedr" => "Seedr",
            _ => id,
        };
        push_badge(&mut out, BadgeKind::Service, name, false);
    }
    if stream.server_cached.unwrap_or(stream.is_cached) {
        push_badge(&mut out, BadgeKind::Cache, "Cache", false);
    }

    out
}

pub(crate) fn audio_channel_label(ch: u32) -> &'static str {
    match ch {
        8 => "7.1",
        7 => "6.1",
        6 => "5.1",
        5 => "5.0",
        4 => "4.0",
        3 => "2.1",
        2 => "2.0",
        1 => "1.0",
        _ => "",
    }
}

pub(crate) fn prioritize_sub_langs(langs: &[String], preferred_sub: &str) -> (Vec<String>, usize) {
    let pref = crate::aiostreams::normalize_lang_code(preferred_sub);
    let mut ordered = Vec::with_capacity(langs.len());
    for wanted in [pref.as_str(), "IT", "EN"] {
        if wanted.is_empty() {
            continue;
        }
        for l in langs {
            if l.eq_ignore_ascii_case(wanted) && !ordered.iter().any(|x: &String| x == l) {
                ordered.push(l.clone());
            }
        }
        for l in langs {
            if crate::aiostreams::normalize_lang_code(l).eq_ignore_ascii_case(wanted)
                && !ordered.iter().any(|x: &String| x == l)
            {
                ordered.push(l.clone());
            }
        }
    }
    for l in langs {
        if !ordered.iter().any(|x| x == l) {
            ordered.push(l.clone());
        }
    }
    let extra = ordered.len().saturating_sub(4);
    ordered.truncate(4);
    (ordered, extra)
}

pub(crate) fn detect_audio_channels_from_title(raw: &str) -> Option<&'static str> {
    let upper = raw.to_ascii_uppercase();
    for (ch_str, canonical) in [("7.1", "7.1"), ("5.1", "5.1"), ("2.0", "2.0")] {
        let mut start = 0;
        while let Some(rel) = upper[start..].find(ch_str) {
            let idx = start + rel;
            let end = idx + ch_str.len();
            start = idx + 1;

            let before = &upper[..idx];
            let prev_char = before.chars().next_back();
            let left_delim = prev_char.is_none_or(|c| !c.is_ascii_alphanumeric());
            let left_codec_prefix = ["DD", "DDP", "DD+", "DTS", "AAC", "AC3", "EAC3"]
                .iter()
                .any(|pref| {
                    before.strip_suffix(pref).is_some_and(|head| {
                        head.chars().next_back().is_none_or(|c| !c.is_ascii_alphanumeric())
                    })
                });
            if !left_delim && !left_codec_prefix {
                continue;
            }

            let after = &upper[end..];
            let next_char = after.chars().next();
            if next_char.is_some_and(|c| c.is_ascii_digit() || c == '/') {
                continue;
            }
            let right_delim = next_char.is_none_or(|c| !c.is_ascii_alphanumeric());
            let right_ch = after.strip_prefix("CH").is_some_and(|tail| {
                tail.chars().next().is_none_or(|c| !c.is_ascii_alphanumeric())
            });
            if !right_delim && !right_ch {
                continue;
            }

            let after_trimmed = after
                .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '.' | '-' | '_'));
            let is_size_suffix = ["GB", "GIB", "MB", "MIB", "TB", "TIB", "KB", "KIB"]
                .iter()
                .any(|unit| {
                    after_trimmed.strip_prefix(unit).is_some_and(|tail| {
                        tail.chars().next().is_none_or(|c| !c.is_ascii_alphanumeric())
                    })
                });
            if is_size_suffix {
                continue;
            }

            let before_trimmed = before.trim_end_matches(|c: char| {
                c.is_whitespace() || matches!(c, '.' | '-' | '_' | ':' | '(' | '[')
            });
            let is_rating_prefix = ["IMDB", "RATING", "VOTO", "TMDB"].iter().any(|tag| {
                before_trimmed.strip_suffix(tag).is_some_and(|head| {
                    head.chars().next_back().is_none_or(|c| !c.is_ascii_alphanumeric())
                })
            });
            if is_rating_prefix {
                continue;
            }

            return Some(canonical);
        }
    }
    None
}

pub(crate) fn find_sub_section_pos(raw: &str) -> Option<usize> {
    let up = raw.to_ascii_uppercase();
    for tok in ["SUBITA", "SUBENG", "SUBSPA", "SUBESP", "SUBFRA", "SUBFRE", "SUBDEU", "SUBGER", "SUBJPN", "SUBJAP", "SUBS", "SUB"] {
        if let Some(pos) = find_word_pos(&up, tok) {
            return Some(pos);
        }
    }
    None
}

pub(crate) fn find_sub_section(raw: &str) -> Option<&str> {
    find_sub_section_pos(raw).map(|pos| &raw[pos..])
}

pub(crate) fn find_word_pos(haystack: &str, token: &str) -> Option<usize> {
    let bytes = haystack.as_bytes();
    let t_bytes = token.as_bytes();
    if t_bytes.is_empty() || bytes.len() < t_bytes.len() {
        return None;
    }
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(token) {
        let idx = start + pos;
        let left_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        let right_idx = idx + t_bytes.len();
        let right_ok = right_idx == bytes.len() || !bytes[right_idx].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return Some(idx);
        }
        start = idx + 1;
    }
    None
}

pub(crate) fn contains_word(haystack: &str, token: &str) -> bool {
    find_word_pos(haystack, token).is_some()
}

/// Matches a 2-letter ISO 639-1 tag only when explicitly tagged (bracketed,
/// pipe/bullet/slash/dot/hyphen/underscore-delimited uppercase token), avoiding
/// false positives on English/Romance words like "It (2017)" or "La Casa de Papel".
pub(crate) fn contains_explicit_lang_tag(text: &str, code2: &str) -> bool {
    let bytes = text.as_bytes();
    let c_bytes = code2.as_bytes();
    if c_bytes.len() != 2 || bytes.len() < 2 {
        return false;
    }
    let mut i = 0;
    while i + 2 <= bytes.len() {
        if bytes[i..i + 2] == *c_bytes {
            let prev = if i > 0 {
                text[..i].chars().next_back()
            } else {
                None
            };
            let next = text[i + 2..].chars().next();
            let prev_is_alnum = prev.is_some_and(|c| c.is_alphanumeric());
            let next_is_alnum = next.is_some_and(|c| c.is_alphanumeric());
            if !prev_is_alnum && !next_is_alnum {
                let is_bracketed = matches!(
                    (prev, next),
                    (Some('['), Some(']'))
                        | (Some('('), Some(')'))
                        | (Some('{'), Some('}'))
                );
                let is_delim_tag = matches!(
                    prev,
                    Some('.' | '-' | '_' | '|' | '/' | '·' | '•' | '[' | '(' | '+')
                ) || matches!(
                    next,
                    Some('.' | '-' | '_' | '|' | '/' | '·' | '•' | ']' | ')' | '+')
                );
                if is_bracketed || is_delim_tag {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

pub(crate) fn detect_languages(text: &str) -> Vec<String> {
    detect_title_languages(text, false)
}

/// Every whole-word match of `needle` in `lower` is blanked in place in both
/// strings (same byte length), so a region row (PT-BR, ES-419) consumes its
/// own phrase before the base row (PT, ES) is tested.
pub(crate) fn blank_word_matches(lower: &mut String, original: &mut String, needle: &str) {
    let mut from = 0;
    while from <= lower.len() {
        let Some(rel) = find_word_pos(&lower[from..], needle) else {
            break;
        };
        let idx = from + rel;
        let end = idx + needle.len();
        let spaces = " ".repeat(needle.len());
        lower.replace_range(idx..end, &spaces);
        original.replace_range(idx..end, &spaces);
        from = end;
    }
}

/// Language codes detected in a stream title, in `LANGUAGES` table order.
/// With `subs`, only spoken rows are considered and "sub<tag>" compounds match.
pub(crate) fn detect_title_languages(text: &str, subs: bool) -> Vec<String> {
    let mut original = text.to_string();
    let mut lower_bytes = text.to_ascii_lowercase().into_bytes();
    for b in &mut lower_bytes {
        if matches!(*b, b'.' | b'_' | b'-') {
            *b = b' ';
        }
    }
    let mut lower = String::from_utf8(lower_bytes).expect("ASCII replacements keep UTF-8 valid");
    let mut out = Vec::new();
    for row in crate::languages::LANGUAGES.iter() {
        if !row.in_title || (subs && !row.spoken) {
            continue;
        }
        let matched = (!subs && row.flags.iter().any(|f| original.contains(f)))
            || row.names.iter().any(|n| contains_word(&lower, n))
            || row.title_tags.iter().any(|t| contains_word(&lower, t))
            || (subs
                && row
                    .title_tags
                    .iter()
                    .any(|t| contains_word(&lower, &format!("sub{t}"))))
            || (!row.title_tags.is_empty()
                && contains_explicit_lang_tag(&original, row.code));
        if matched {
            out.push(row.code.to_string());
        }
        if row.code.contains('-') {
            for name in row.names {
                blank_word_matches(&mut lower, &mut original, name);
            }
        }
    }
    out
}

pub(crate) fn video_codec_label(vc: &VideoCodec) -> &str {
    match vc {
        VideoCodec::H264 => "AVC",
        VideoCodec::Hevc => "HEVC",
        VideoCodec::Av1 => "AV1",
        VideoCodec::Vp9 => "VP9",
        VideoCodec::Unknown(s) => s.as_str(),
    }
}
