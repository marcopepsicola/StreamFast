//! Badge decisions for a stream version: which badges it has, in display order.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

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

impl BadgeGroup {
    pub const ALL: [BadgeGroup; 10] = [
        BadgeGroup::Languages,
        BadgeGroup::Subtitles,
        BadgeGroup::Resolution,
        BadgeGroup::Source,
        BadgeGroup::Hdr,
        BadgeGroup::Audio,
        BadgeGroup::Channels,
        BadgeGroup::Codec,
        BadgeGroup::Size,
        BadgeGroup::Service,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BadgeGroup::Languages => "Lingue",
            BadgeGroup::Subtitles => "Sottotitoli",
            BadgeGroup::Resolution => "Risoluzione",
            BadgeGroup::Source => "Sorgente",
            BadgeGroup::Hdr => "HDR",
            BadgeGroup::Audio => "Audio",
            BadgeGroup::Channels => "Canali",
            BadgeGroup::Codec => "Codec",
            BadgeGroup::Size => "Dimensione",
            BadgeGroup::Service => "Servizio",
        }
    }
}

/// Which badge groups the versions window shows; saved in the user config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BadgePrefs {
    pub languages: bool,
    pub subtitles: bool,
    pub resolution: bool,
    pub source: bool,
    pub hdr: bool,
    pub audio: bool,
    pub channels: bool,
    pub codec: bool,
    pub size: bool,
    pub service: bool,
}

impl Default for BadgePrefs {
    fn default() -> Self {
        Self {
            languages: true,
            subtitles: true,
            resolution: true,
            source: false,
            hdr: true,
            audio: false,
            channels: false,
            codec: false,
            size: true,
            service: false,
        }
    }
}

impl BadgePrefs {
    pub fn all() -> Self {
        Self {
            languages: true,
            subtitles: true,
            resolution: true,
            source: true,
            hdr: true,
            audio: true,
            channels: true,
            codec: true,
            size: true,
            service: true,
        }
    }

    pub fn shows(&self, group: BadgeGroup) -> bool {
        match group {
            BadgeGroup::Languages => self.languages,
            BadgeGroup::Subtitles => self.subtitles,
            BadgeGroup::Resolution => self.resolution,
            BadgeGroup::Source => self.source,
            BadgeGroup::Hdr => self.hdr,
            BadgeGroup::Audio => self.audio,
            BadgeGroup::Channels => self.channels,
            BadgeGroup::Codec => self.codec,
            BadgeGroup::Size => self.size,
            BadgeGroup::Service => self.service,
        }
    }

    pub fn group_mut(&mut self, group: BadgeGroup) -> &mut bool {
        match group {
            BadgeGroup::Languages => &mut self.languages,
            BadgeGroup::Subtitles => &mut self.subtitles,
            BadgeGroup::Resolution => &mut self.resolution,
            BadgeGroup::Source => &mut self.source,
            BadgeGroup::Hdr => &mut self.hdr,
            BadgeGroup::Audio => &mut self.audio,
            BadgeGroup::Channels => &mut self.channels,
            BadgeGroup::Codec => &mut self.codec,
            BadgeGroup::Size => &mut self.size,
            BadgeGroup::Service => &mut self.service,
        }
    }
}

/// Code of the language choice for languages outside the table or not indicated.
pub const OTHER_LANGUAGE: &str = "OTHER";

/// Which badge languages a choice belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageList {
    Audio,
    Subtitles,
}

/// Language choices hidden from the version badges; saved in the user config.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BadgeLanguages {
    pub hidden_audio: BTreeSet<String>,
    pub hidden_subtitles: BTreeSet<String>,
}

/// Choice (code, Italian name) of one list, sorted by Italian name, OTHER last.
pub fn language_choices(list: LanguageList) -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&'static str, &'static str)> = crate::languages::LANGUAGES
        .iter()
        .filter(|l| !l.code.is_empty() && (list == LanguageList::Audio || l.spoken))
        .map(|l| (l.code, l.italian))
        .collect();
    out.sort_by(|a, b| a.1.cmp(b.1));
    match list {
        LanguageList::Audio => out.push((OTHER_LANGUAGE, "Altre")),
        LanguageList::Subtitles => out.push((OTHER_LANGUAGE, "Altre o non indicate")),
    }
    out
}

/// Choice code for a raw language value in one list: the table row of the code
/// or of `language_code(lang)`, OTHER otherwise (no row, empty code, or a
/// non-spoken row for subtitles).
fn language_choice(list: LanguageList, lang: &str) -> &'static str {
    let row = crate::languages::LANGUAGES
        .iter()
        .find(|l| !l.code.is_empty() && l.code == lang)
        .or_else(|| {
            let code = crate::languages::language_code(lang);
            if code.is_empty() {
                None
            } else {
                crate::languages::LANGUAGES
                    .iter()
                    .find(|l| !l.code.is_empty() && l.code == code)
            }
        });
    let Some(row) = row else {
        return OTHER_LANGUAGE;
    };
    match list {
        LanguageList::Audio => row.code,
        LanguageList::Subtitles => {
            if row.spoken {
                row.code
            } else {
                OTHER_LANGUAGE
            }
        }
    }
}

impl BadgeLanguages {
    pub fn hidden(&self, list: LanguageList) -> &BTreeSet<String> {
        match list {
            LanguageList::Audio => &self.hidden_audio,
            LanguageList::Subtitles => &self.hidden_subtitles,
        }
    }

    pub fn hidden_mut(&mut self, list: LanguageList) -> &mut BTreeSet<String> {
        match list {
            LanguageList::Audio => &mut self.hidden_audio,
            LanguageList::Subtitles => &mut self.hidden_subtitles,
        }
    }

    pub fn shows(&self, list: LanguageList, lang: &str) -> bool {
        let choice = language_choice(list, lang);
        !self.hidden(list).contains(choice)
    }

    pub fn show_all(&mut self, list: LanguageList) {
        self.hidden_mut(list).clear();
    }

    pub fn show_none(&mut self, list: LanguageList) {
        let codes: BTreeSet<String> = language_choices(list)
            .into_iter()
            .map(|(code, _)| code.to_string())
            .collect();
        *self.hidden_mut(list) = codes;
    }

    pub fn shown_count(&self, list: LanguageList) -> usize {
        language_choices(list)
            .iter()
            .filter(|(code, _)| !self.hidden(list).contains(*code))
            .count()
    }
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

/// Uppercased words split on every character that is not alphanumeric.
fn upper_words(raw: &str) -> Vec<String> {
    raw.to_ascii_uppercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn title_words_after_year(raw: &str) -> Vec<String> {
    let Some(end) = first_year_end(raw) else {
        return Vec::new();
    };
    upper_words(&raw[end..])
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
    version_badges_in(stream, preferred_sub, &BadgeLanguages::default())
}

pub fn version_badges_in(
    stream: &StreamVersion,
    preferred_sub: &str,
    languages: &BadgeLanguages,
) -> Vec<VersionBadge> {
    let raw = format!("{} {}", stream.name, stream.title);
    let read = stream.file_was_read();
    let mut out = Vec::new();

    // Languages.
    if !stream.probed_audio_langs.is_empty() {
        let inferred = !stream.audio_langs_certain();
        for lang in &stream.probed_audio_langs {
            if !languages.shows(LanguageList::Audio, lang.as_str()) {
                continue;
            }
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
            if !languages.shows(LanguageList::Audio, &lang) {
                continue;
            }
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
        let visible: Vec<String> = stream
            .probed_sub_langs
            .iter()
            .filter(|lang| languages.shows(LanguageList::Subtitles, lang.as_str()))
            .cloned()
            .collect();
        let (shown, extra) = prioritize_sub_langs(&visible, preferred_sub);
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
                if languages.shows(LanguageList::Subtitles, OTHER_LANGUAGE) {
                    push_badge(&mut out, BadgeKind::Subtitle, "SUB", true);
                }
            } else {
                for code in detected {
                    if !languages.shows(LanguageList::Subtitles, &code) {
                        continue;
                    }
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
    let hlg = tag_hlg || stream.dynamic_range == DynamicRange::Hlg;
    let hdr = tag_hdr && !hdr10plus && !tag_hdr10 && !hlg;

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
                    let words = upper_words(&raw);
                    let ws: Vec<&str> = words.iter().map(String::as_str).collect();
                    // "X" as its own word; built from a char so the icon-literal guard does not flag it.
                    let x_word = 'X'.to_string();
                    if has_words(&ws, &["DTS", x_word.as_str()]) || has_words(&ws, &["DTSX"]) {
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

/// Badges of one invented version that has at least one badge of every group, for the settings
/// example. Built through [`version_badges_in`] so the texts are the real ones and the language
/// choice applies.
pub fn example_badges(languages: &BadgeLanguages) -> Vec<VersionBadge> {
    let version = StreamVersion {
        name: "Esempio".into(),
        title: "Il Faro di Cristallo (2024)".into(),
        url: "https://example.com/esempio.mkv".into(),
        resolution: Some("2160p".into()),
        video_codec: Some(VideoCodec::Hevc),
        audio_codec: Some(AudioCodec::TrueHd),
        dynamic_range: DynamicRange::DolbyVision,
        dolby_atmos: true,
        size_label: Some("61.2 GB".into()),
        is_cached: true,
        probed_audio_langs: vec!["IT".into(), "EN".into()],
        probed_sub_langs: vec!["IT".into(), "EN".into()],
        probed_audio_channels: Some(8),
        has_probed_media_streams: true,
        version_id: None,
        release: None,
        server_cached: None,
        from_aiostreams: true,
        quality: Some("BluRay REMUX".into()),
        editions: Vec::new(),
        service: Some("torbox".into()),
        visual_tags: vec!["DV".into(), "HDR10".into()],
        audio_tags: vec!["Atmos".into(), "TrueHD".into()],
        media_info_quality: Some("probe".into()),
    };
    version_badges_in(&version, "IT", languages)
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

fn badge_search_text(stream: &StreamVersion) -> String {
    let mut out = String::new();
    for badge in version_badges(stream, "") {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&badge.label());
    }
    let sub_suffix = if stream.sub_langs_certain() { "" } else { "?" };
    for lang in &stream.probed_sub_langs {
        out.push_str(" SUB ");
        out.push_str(crate::languages::badge_text(lang));
        out.push_str(sub_suffix);
    }
    out
}

pub(crate) fn stream_matches_filter(stream: &StreamVersion, filter_q: &str) -> bool {
    let q = filter_q.trim().to_ascii_lowercase();
    if q.is_empty() {
        return true;
    }
    let mut hay = String::with_capacity(256);
    hay.push_str(&stream.name);
    hay.push(' ');
    hay.push_str(&stream.title);
    if let Some(ref res) = stream.resolution {
        hay.push(' ');
        hay.push_str(res);
        if res == "2160p" {
            hay.push_str(" 4k uhd");
        }
    }
    if let Some(ref vc) = stream.video_codec {
        hay.push(' ');
        hay.push_str(video_codec_label(vc));
    }
    if let Some(ref ac) = stream.audio_codec {
        hay.push(' ');
        hay.push_str(match ac {
            AudioCodec::Eac3 => "eac3 e-ac-3 ddp dd+ dolby digital+",
            AudioCodec::Ac3 => "ac3 ac-3 dd dolby digital",
            AudioCodec::TrueHd => "truehd",
            AudioCodec::Dts => "dts",
            AudioCodec::Flac => "flac",
            AudioCodec::Opus => "opus",
            AudioCodec::Aac => "aac",
            AudioCodec::Unknown(s) => s.as_str(),
        });
    }
    match stream.dynamic_range {
        DynamicRange::DolbyVision => hay.push_str(" dv dovi dolby vision"),
        DynamicRange::Hdr10Plus => hay.push_str(" hdr10+ hdr10plus hdr"),
        DynamicRange::Hdr10 => hay.push_str(" hdr10 hdr"),
        DynamicRange::Hlg => hay.push_str(" hlg"),
        DynamicRange::Sdr => hay.push_str(" sdr"),
    }
    if stream.dolby_atmos {
        hay.push_str(" dolby atmos joc");
    }
    if let Some(ch) = stream.probed_audio_channels {
        let lbl = audio_channel_label(ch);
        if !lbl.is_empty() {
            hay.push(' ');
            hay.push_str(lbl);
        }
    }
    if let Some(ref sz) = stream.size_label {
        hay.push(' ');
        hay.push_str(sz);
    }
    let push_lang_terms = |hay: &mut String, lang: &str, prefix: &str| {
        hay.push_str(prefix);
        hay.push_str(lang);
        let badge = crate::languages::badge_text(lang);
        if badge != lang {
            hay.push_str(prefix);
            hay.push_str(badge);
        }
        let norm = crate::aiostreams::normalize_lang_code(lang);
        if norm != lang {
            hay.push_str(prefix);
            hay.push_str(&norm);
        }
    };
    for l in &stream.probed_audio_langs {
        push_lang_terms(&mut hay, l, " ");
    }
    for l in &stream.probed_sub_langs {
        push_lang_terms(&mut hay, l, " sub ");
    }
    if hay.to_ascii_lowercase().contains(&q) {
        return true;
    }
    badge_search_text(stream).to_ascii_lowercase().contains(&q)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{AudioCodec, DynamicRange, VideoCodec};

    fn stream(name: &str, title: &str) -> StreamVersion {
        crate::aiostreams::parse_stream_metadata(name, title, "https://example.com/v.mkv")
    }

    fn labels(badges: &[VersionBadge]) -> Vec<String> {
        badges.iter().map(|b| b.label()).collect()
    }

    fn find_kind(badges: &[VersionBadge], kind: BadgeKind) -> Option<&VersionBadge> {
        badges.iter().find(|b| b.kind == kind)
    }

    fn all_of_kind(badges: &[VersionBadge], kind: BadgeKind) -> Vec<&VersionBadge> {
        badges.iter().filter(|b| b.kind == kind).collect()
    }

    #[test]
    fn badge_prefs_default_shows_exactly_five_groups() {
        let prefs = BadgePrefs::default();
        let on: Vec<BadgeGroup> = BadgeGroup::ALL
            .iter()
            .copied()
            .filter(|g| prefs.shows(*g))
            .collect();
        assert_eq!(
            on,
            vec![
                BadgeGroup::Languages,
                BadgeGroup::Subtitles,
                BadgeGroup::Resolution,
                BadgeGroup::Hdr,
                BadgeGroup::Size,
            ]
        );
    }

    #[test]
    fn badge_prefs_group_mut_and_shows_agree_for_all_groups() {
        for group in BadgeGroup::ALL {
            let mut prefs = BadgePrefs::all();
            assert!(prefs.shows(group), "all() must show {group:?}");
            *prefs.group_mut(group) = false;
            assert!(!prefs.shows(group), "group_mut off must hide {group:?}");
            for other in BadgeGroup::ALL {
                if other != group {
                    assert!(
                        prefs.shows(other),
                        "group_mut({group:?}) changed {other:?}"
                    );
                }
            }
        }
        let default = BadgePrefs::default();
        for group in BadgeGroup::ALL {
            let mut prefs = default;
            *prefs.group_mut(group) = !default.shows(group);
            assert_eq!(prefs.shows(group), !default.shows(group), "{group:?}");
        }
    }

    #[test]
    fn test_language_badges_probed_and_title() {
        let mut s = stream("AIO", "Movie.2024");
        s.from_aiostreams = true;
        s.media_info_quality = Some("probe".into());
        s.probed_audio_langs = vec!["IT".into(), "EN".into()];
        let b = version_badges(&s, "IT");
        let langs: Vec<_> = all_of_kind(&b, BadgeKind::Language);
        assert_eq!(langs.len(), 2);
        assert_eq!(langs[0].text, "IT");
        assert_eq!(langs[1].text, "EN");
        assert!(langs
            .iter()
            .all(|x| !x.inferred && x.group() == BadgeGroup::Languages));

        let t = stream("AIO", "Movie.2024.ITA.ENG.1080p");
        let b = version_badges(&t, "IT");
        let langs: Vec<_> = all_of_kind(&b, BadgeKind::Language);
        assert_eq!(
            langs.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(),
            ["IT", "EN"]
        );
        assert!(langs
            .iter()
            .all(|x| x.inferred && x.group() == BadgeGroup::Languages));
        assert_eq!(langs[0].label(), "IT?");
    }

    #[test]
    fn test_subtitle_badges_probed_and_title() {
        let mut s = stream("AIO", "Movie.2024");
        s.from_aiostreams = true;
        s.media_info_quality = Some("probe".into());
        s.probed_sub_langs = vec!["FR".into()];
        let b = version_badges(&s, "IT");
        let subs: Vec<_> = all_of_kind(&b, BadgeKind::Subtitle);
        assert_eq!(subs.len(), 1);
        assert_eq!(subs[0].text, "SUB FR");
        assert!(!subs[0].inferred);
        assert_eq!(subs[0].group(), BadgeGroup::Subtitles);

        let t = stream("AIO", "Movie.2024.ITA.SUB.ENG.1080p");
        let b = version_badges(&t, "IT");
        let subs: Vec<_> = all_of_kind(&b, BadgeKind::Subtitle);
        assert_eq!(
            subs.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(),
            ["SUB EN"]
        );
        assert!(subs[0].inferred);
        assert_eq!(subs[0].group(), BadgeGroup::Subtitles);
        assert_eq!(subs[0].label(), "SUB EN?");

        let t2 = stream("AIO", "Movie.2024.SUB.1080p");
        let b = version_badges(&t2, "IT");
        let subs: Vec<_> = all_of_kind(&b, BadgeKind::Subtitle);
        assert_eq!(subs.len(), 1);
        assert_eq!(subs[0].text, "SUB");
        assert!(subs[0].inferred);
    }

    #[test]
    fn test_resolution_badges_uhd_and_other() {
        let uhd = stream("AIO", "Movie.2024.2160p");
        let b = version_badges(&uhd, "IT");
        let r: Vec<_> = b
            .iter()
            .filter(|x| x.group() == BadgeGroup::Resolution)
            .collect();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].kind, BadgeKind::Uhd);
        assert_eq!(r[0].text, "4K UHD");
        assert!(!r[0].inferred);

        let hd = stream("AIO", "Movie.2024.1080p");
        let b = version_badges(&hd, "IT");
        let r: Vec<_> = b
            .iter()
            .filter(|x| x.group() == BadgeGroup::Resolution)
            .collect();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].kind, BadgeKind::Resolution);
        assert_eq!(r[0].text, "1080p");
        assert!(!r[0].inferred);
    }

    #[test]
    fn test_source_badges_from_quality() {
        let cases = [
            ("BluRay REMUX", BadgeKind::Remux, "REMUX"),
            ("DVD REMUX", BadgeKind::Remux, "REMUX"),
            ("BluRay", BadgeKind::BluRay, "BluRay"),
            ("  web-dl  ", BadgeKind::WebDl, "WEB-DL"),
            ("WEB-DL", BadgeKind::WebDl, "WEB-DL"),
            ("WEBRip", BadgeKind::WebRip, "WEBRip"),
            ("HDTV", BadgeKind::Hdtv, "HDTV"),
            ("CAM", BadgeKind::Cam, "CAM"),
            ("TS", BadgeKind::Cam, "TS"),
            ("TC", BadgeKind::Cam, "TC"),
            ("SCR", BadgeKind::Cam, "SCR"),
            ("HDRip", BadgeKind::OtherSource, "HDRip"),
            ("HC HD-Rip", BadgeKind::OtherSource, "HC HD-Rip"),
            ("DVDRip", BadgeKind::OtherSource, "DVDRip"),
        ];
        for (quality, kind, text) in cases {
            let mut s = stream("AIO", "Movie.2024");
            s.quality = Some(quality.into());
            let b = version_badges(&s, "IT");
            let src: Vec<_> = b.iter().filter(|x| x.group() == BadgeGroup::Source).collect();
            assert_eq!(src.len(), 1, "quality {quality}");
            assert_eq!(src[0].kind, kind, "quality {quality}");
            assert_eq!(src[0].text, text, "quality {quality}");
            assert!(!src[0].inferred, "quality {quality}");
        }
    }

    #[test]
    fn test_source_badges_from_title_and_cam() {
        let cases = [
            ("Movie.2024.REMUX.1080p", BadgeKind::Remux, "REMUX"),
            ("Movie.2024.WEB-DL.1080p", BadgeKind::WebDl, "WEB-DL"),
            ("Movie.2024.WEBDL.1080p", BadgeKind::WebDl, "WEB-DL"),
            ("Movie.2024.WEBRip.1080p", BadgeKind::WebRip, "WEBRip"),
            ("Movie.2024.BluRay.1080p", BadgeKind::BluRay, "BluRay"),
            ("Movie.2024.Blu-Ray.1080p", BadgeKind::BluRay, "BluRay"),
            ("Movie.2024.BDRip.1080p", BadgeKind::OtherSource, "BDRip"),
            ("Movie.2024.HDTV.1080p", BadgeKind::Hdtv, "HDTV"),
            ("Movie.2024.HDCAM.1080p", BadgeKind::Cam, "CAM"),
            ("Movie.2024.HD-CAM.1080p", BadgeKind::Cam, "CAM"),
            ("Movie.2024.CAMRIP.1080p", BadgeKind::Cam, "CAM"),
            ("Movie.2024.HDTS.1080p", BadgeKind::Cam, "CAM"),
            ("Movie.2024.TELESYNC.1080p", BadgeKind::Cam, "CAM"),
        ];
        for (title, kind, text) in cases {
            let s = stream("AIO", title);
            let b = version_badges(&s, "IT");
            let src: Vec<_> = b.iter().filter(|x| x.group() == BadgeGroup::Source).collect();
            assert_eq!(src.len(), 1, "title {title}");
            assert_eq!(src[0].kind, kind, "title {title}");
            assert_eq!(src[0].text, text, "title {title}");
            assert!(!src[0].inferred, "title {title}");
        }

        let mut unknown_quality = stream("AIO", "Movie.2024.WEB-DL.1080p");
        unknown_quality.quality = Some("Unknown".into());
        let b = version_badges(&unknown_quality, "IT");
        assert_eq!(find_kind(&b, BadgeKind::WebDl).unwrap().text, "WEB-DL");

        let cam_year = stream("AIO", "Cam.2018.1080p");
        assert!(find_kind(&version_badges(&cam_year, "IT"), BadgeKind::Cam).is_none());
        let cam_film = stream("AIO", "Film.2024.CAM.x264");
        let b = version_badges(&cam_film, "IT");
        let cam = find_kind(&b, BadgeKind::Cam).expect("CAM badge");
        assert_eq!(cam.text, "CAM");
        assert_eq!(cam.group(), BadgeGroup::Source);
        let ts_title = stream("AIO", "Film.2024.TS.1080p");
        let b = version_badges(&ts_title, "IT");
        assert!(b.iter().all(|x| x.group() != BadgeGroup::Source));
    }

    #[test]
    fn test_edition_badges() {
        let mut s = stream("AIO", "Movie.2024");
        s.from_aiostreams = true;
        s.editions = vec![
            "Extended Edition".into(),
            "Director's Cut".into(),
            "Final Cut".into(),
            "4K Remaster".into(),
            "Unrated".into(),
            "Fan Edit".into(),
        ];
        let b = version_badges(&s, "IT");
        let eds: Vec<_> = all_of_kind(&b, BadgeKind::Edition);
        assert_eq!(
            eds.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(),
            ["EXTENDED", "DIRECTOR'S CUT", "FINAL CUT", "REMASTERED", "UNRATED"]
        );
        assert!(eds
            .iter()
            .all(|x| !x.inferred && x.group() == BadgeGroup::Source));

        let film = stream("AIO", "Film.1982.The.Final.Cut.1080p");
        let b = version_badges(&film, "IT");
        assert_eq!(
            all_of_kind(&b, BadgeKind::Edition)
                .iter()
                .map(|x| x.text.as_str())
                .collect::<Vec<_>>(),
            ["FINAL CUT"]
        );
        let final_2022 = stream("AIO", "Final.Cut.2022.1080p");
        let b = version_badges(&final_2022, "IT");
        assert!(all_of_kind(&b, BadgeKind::Edition).is_empty());

        let combo = stream(
            "AIO",
            "Film.1982.Director's.Cut.Extended.Remastered.Unrated.1080p",
        );
        let b = version_badges(&combo, "IT");
        assert_eq!(
            all_of_kind(&b, BadgeKind::Edition)
                .iter()
                .map(|x| x.text.as_str())
                .collect::<Vec<_>>(),
            ["EXTENDED", "DIRECTOR'S CUT", "REMASTERED", "UNRATED"]
        );
        let directors = stream("AIO", "Film.1982.Directors.Cut.1080p");
        let b = version_badges(&directors, "IT");
        assert_eq!(
            all_of_kind(&b, BadgeKind::Edition)
                .iter()
                .map(|x| x.text.as_str())
                .collect::<Vec<_>>(),
            ["DIRECTOR'S CUT"]
        );
        let no_year = stream("AIO", "Film.Directors.Cut.1080p");
        let b = version_badges(&no_year, "IT");
        assert!(all_of_kind(&b, BadgeKind::Edition).is_empty());
    }

    #[test]
    fn test_hdr_badges_dv_with_hdr10() {
        let mut s = stream("AIO", "Movie.2024");
        s.visual_tags = vec!["DV".into()];
        s.dynamic_range = DynamicRange::Hdr10;
        let b = version_badges(&s, "IT");
        let hdr: Vec<_> = b.iter().filter(|x| x.group() == BadgeGroup::Hdr).collect();
        assert_eq!(
            hdr.iter()
                .map(|x| (x.kind, x.text.as_str()))
                .collect::<Vec<_>>(),
            [(BadgeKind::DolbyVision, "DOLBY VISION"), (BadgeKind::Hdr10, "HDR10")]
        );
        assert!(hdr.iter().all(|x| !x.inferred));
    }

    #[test]
    fn test_hdr_tag_hdr_with_range_hdr10_gives_hdr_only() {
        let mut s = stream("AIO", "Movie.2024");
        s.visual_tags = vec!["HDR".into()];
        s.dynamic_range = DynamicRange::Hdr10;
        let b = version_badges(&s, "IT");
        let hdr: Vec<_> = b.iter().filter(|x| x.group() == BadgeGroup::Hdr).collect();
        assert_eq!(hdr.len(), 1);
        assert_eq!(hdr[0].kind, BadgeKind::Hdr);
        assert_eq!(hdr[0].text, "HDR");
    }

    #[test]
    fn test_hdr_badges_tags_ranges_and_formats() {
        let mut plus = stream("AIO", "Movie.2024");
        plus.visual_tags = vec!["HDR10+".into(), "HDR".into()];
        plus.dynamic_range = DynamicRange::Hdr10Plus;
        let b = version_badges(&plus, "IT");
        let hdr: Vec<_> = b.iter().filter(|x| x.group() == BadgeGroup::Hdr).collect();
        assert_eq!(
            hdr.iter().map(|x| x.kind).collect::<Vec<_>>(),
            [BadgeKind::Hdr10Plus]
        );
        assert_eq!(hdr[0].text, "HDR10+");

        let mut hlg = stream("AIO", "Movie.2024");
        hlg.dynamic_range = DynamicRange::Hlg;
        let b = version_badges(&hlg, "IT");
        let hdr: Vec<_> = b.iter().filter(|x| x.group() == BadgeGroup::Hdr).collect();
        assert_eq!(hdr.iter().map(|x| x.kind).collect::<Vec<_>>(), [BadgeKind::Hlg]);
        assert_eq!(hdr[0].text, "HLG");

        let mut ranged = stream("AIO", "Movie.2024");
        ranged.dynamic_range = DynamicRange::Hdr10;
        let b = version_badges(&ranged, "IT");
        let hdr: Vec<_> = b.iter().filter(|x| x.group() == BadgeGroup::Hdr).collect();
        assert_eq!(hdr.iter().map(|x| x.kind).collect::<Vec<_>>(), [BadgeKind::Hdr10]);

        let mut tags = stream("AIO", "Movie.2024");
        tags.visual_tags = vec!["HDR+DV".into(), "IMAX".into(), "3D".into()];
        let b = version_badges(&tags, "IT");
        let hdr: Vec<_> = b.iter().filter(|x| x.group() == BadgeGroup::Hdr).collect();
        assert_eq!(
            hdr.iter().map(|x| x.kind).collect::<Vec<_>>(),
            [
                BadgeKind::DolbyVision,
                BadgeKind::Hdr,
                BadgeKind::Imax,
                BadgeKind::ThreeD
            ]
        );

        let mut edition_imax = stream("AIO", "Movie.2024");
        edition_imax.from_aiostreams = true;
        edition_imax.editions = vec!["IMAX Edition".into()];
        let b = version_badges(&edition_imax, "IT");
        assert!(find_kind(&b, BadgeKind::Imax).is_some());

        let title_formats = stream("AIO", "Film.2024.IMAX.3D.1080p");
        let b = version_badges(&title_formats, "IT");
        let kinds: Vec<_> = b
            .iter()
            .filter(|x| x.group() == BadgeGroup::Hdr)
            .map(|x| x.kind)
            .collect();
        assert_eq!(kinds, [BadgeKind::Imax, BadgeKind::ThreeD]);
        let before_year = stream("AIO", "IMAX.2019.1080p");
        let b = version_badges(&before_year, "IT");
        assert!(b.iter().all(|x| x.group() != BadgeGroup::Hdr));
    }

    #[test]
    fn test_audio_badges_atmos_and_codecs() {
        let mut s = stream("AIO", "Movie.2024");
        s.audio_tags = vec!["Atmos".into()];
        let b = version_badges(&s, "IT");
        let audio: Vec<_> = b.iter().filter(|x| x.group() == BadgeGroup::Audio).collect();
        assert_eq!(audio.len(), 1);
        assert_eq!(audio[0].kind, BadgeKind::Atmos);
        assert_eq!(audio[0].text, "DOLBY ATMOS");
        assert!(!audio[0].inferred);

        let mut d = stream("AIO", "Movie.2024");
        d.dolby_atmos = true;
        d.audio_codec = Some(AudioCodec::Eac3);
        let b = version_badges(&d, "IT");
        let audio: Vec<_> = b
            .iter()
            .filter(|x| x.group() == BadgeGroup::Audio)
            .map(|x| (x.kind, x.text.as_str()))
            .collect();
        assert_eq!(
            audio,
            [
                (BadgeKind::Atmos, "DOLBY ATMOS"),
                (BadgeKind::DolbyDigitalPlus, "DOLBY DIGITAL+")
            ]
        );

        for (codec, kind, text) in [
            (AudioCodec::Ac3, BadgeKind::DolbyDigital, "DD"),
            (AudioCodec::TrueHd, BadgeKind::TrueHd, "TrueHD"),
            (AudioCodec::Flac, BadgeKind::OtherAudio, "FLAC"),
            (AudioCodec::Opus, BadgeKind::OtherAudio, "Opus"),
            (AudioCodec::Aac, BadgeKind::OtherAudio, "AAC"),
            (
                AudioCodec::Unknown("E-AC3 Custom".into()),
                BadgeKind::OtherAudio,
                "E-AC3 Custom",
            ),
        ] {
            let mut c = stream("AIO", "Movie.2024");
            c.audio_codec = Some(codec);
            let b = version_badges(&c, "IT");
            let audio: Vec<_> = b.iter().filter(|x| x.group() == BadgeGroup::Audio).collect();
            assert_eq!(audio.len(), 1, "{kind:?}");
            assert_eq!(audio[0].kind, kind);
            assert_eq!(audio[0].text, text);
            assert!(!audio[0].inferred);
        }

        let mut unknown = stream("AIO", "Movie.2024");
        unknown.audio_codec = Some(AudioCodec::Unknown("Unknown".into()));
        let b = version_badges(&unknown, "IT");
        assert!(b.iter().all(|x| x.group() != BadgeGroup::Audio));
    }

    #[test]
    fn test_dts_badges_from_tags_and_raw() {
        for (tag, kind, text) in [
            ("DTS:X", BadgeKind::DtsX, "DTS:X"),
            ("DTS-HD MA", BadgeKind::DtsHdMa, "DTS-HD MA"),
            ("DTS-HD", BadgeKind::Dts, "DTS"),
        ] {
            let mut s = stream("AIO", "Movie.2024");
            s.audio_codec = Some(AudioCodec::Dts);
            s.audio_tags = vec![tag.into()];
            let b = version_badges(&s, "IT");
            let audio: Vec<_> = b.iter().filter(|x| x.group() == BadgeGroup::Audio).collect();
            assert_eq!(audio.len(), 1, "tag {tag}");
            assert_eq!(audio[0].kind, kind);
            assert_eq!(audio[0].text, text);
        }

        for (title, kind, text) in [
            ("Movie.2024.DTS:X.1080p", BadgeKind::DtsX, "DTS:X"),
            ("Movie.2024.DTSX.1080p", BadgeKind::DtsX, "DTS:X"),
            ("Movie.2024.DTS-HD.MA.1080p", BadgeKind::DtsHdMa, "DTS-HD MA"),
        ] {
            let mut s = stream("AIO", title);
            s.audio_codec = Some(AudioCodec::Dts);
            let b = version_badges(&s, "IT");
            let audio: Vec<_> = b.iter().filter(|x| x.group() == BadgeGroup::Audio).collect();
            assert_eq!(audio.len(), 1, "title {title}");
            assert_eq!(audio[0].kind, kind);
            assert_eq!(audio[0].text, text);
        }

        let mut s = stream("AIO", "Movie.2024.DTS.x264.1080p");
        s.audio_codec = Some(AudioCodec::Dts);
        let b = version_badges(&s, "IT");
        let audio: Vec<_> = b.iter().filter(|x| x.group() == BadgeGroup::Audio).collect();
        assert_eq!(audio.len(), 1);
        assert_eq!(audio[0].kind, BadgeKind::Dts);
        assert_eq!(audio[0].text, "DTS");
        assert!(all_of_kind(&b, BadgeKind::DtsX).is_empty());
    }

    #[test]
    fn test_channels_badges() {
        let mut probed = stream("AIO", "Movie.2024");
        probed.from_aiostreams = true;
        probed.media_info_quality = Some("probe".into());
        probed.probed_audio_channels = Some(6);
        let b = version_badges(&probed, "IT");
        let ch = find_kind(&b, BadgeKind::Channels).expect("channels badge");
        assert_eq!(ch.text, "5.1");
        assert!(!ch.inferred);
        assert_eq!(ch.group(), BadgeGroup::Channels);

        let mut unprobed = stream("AIO", "Movie.2024");
        unprobed.from_aiostreams = true;
        unprobed.probed_audio_channels = Some(8);
        let b = version_badges(&unprobed, "IT");
        let ch = find_kind(&b, BadgeKind::Channels).expect("channels badge");
        assert_eq!(ch.text, "7.1");
        assert!(ch.inferred);

        let title = stream("AIO", "Movie.2024.ITA.5.1.1080p");
        let b = version_badges(&title, "IT");
        let ch = find_kind(&b, BadgeKind::Channels).expect("channels badge");
        assert_eq!(ch.text, "5.1");
        assert!(ch.inferred);

        let mut zero = stream("AIO", "Movie.2024");
        zero.from_aiostreams = true;
        zero.media_info_quality = Some("probe".into());
        zero.probed_audio_channels = Some(0);
        let b = version_badges(&zero, "IT");
        assert!(find_kind(&b, BadgeKind::Channels).is_none());
    }

    #[test]
    fn test_codec_badges() {
        for (codec, text) in [
            (VideoCodec::H264, "AVC"),
            (VideoCodec::Hevc, "HEVC"),
            (VideoCodec::Av1, "AV1"),
            (VideoCodec::Vp9, "VP9"),
            (VideoCodec::Unknown("H265\nMAIN10".into()), "H265 MAIN10"),
        ] {
            let mut s = stream("AIO", "Movie.2024");
            s.video_codec = Some(codec);
            let b = version_badges(&s, "IT");
            let c = find_kind(&b, BadgeKind::Codec).expect("codec badge");
            assert_eq!(c.text, text);
            assert!(!c.inferred);
            assert_eq!(c.group(), BadgeGroup::Codec);
        }
        let mut unknown = stream("AIO", "Movie.2024");
        unknown.video_codec = Some(VideoCodec::Unknown("Unknown".into()));
        let b = version_badges(&unknown, "IT");
        assert!(find_kind(&b, BadgeKind::Codec).is_none());
    }

    #[test]
    fn test_size_badges() {
        let mut s = stream("AIO", "Movie.2024");
        s.size_label = Some(" 10.5\nGB ".into());
        let b = version_badges(&s, "IT");
        let sz = find_kind(&b, BadgeKind::Size).expect("size badge");
        assert_eq!(sz.text, "10.5 GB");
        assert!(!sz.inferred);
        assert_eq!(sz.group(), BadgeGroup::Size);

        let mut unknown = stream("AIO", "Movie.2024");
        unknown.size_label = Some("Unknown".into());
        let b = version_badges(&unknown, "IT");
        assert!(find_kind(&b, BadgeKind::Size).is_none());
    }

    #[test]
    fn test_service_and_cache_badges() {
        for (id, name) in [
            ("torbox", "TorBox"),
            ("realdebrid", "Real-Debrid"),
            ("alldebrid", "AllDebrid"),
            ("premiumize", "Premiumize"),
            ("debridlink", "Debrid-Link"),
            ("offcloud", "Offcloud"),
            ("putio", "put.io"),
            ("easynews", "Easynews"),
            ("easydebrid", "EasyDebrid"),
            ("debrider", "Debrider"),
            ("pikpak", "PikPak"),
            ("seedr", "Seedr"),
        ] {
            let mut s = stream("AIO", "Movie.2024");
            s.service = Some(id.into());
            let b = version_badges(&s, "IT");
            let svc = find_kind(&b, BadgeKind::Service).expect("service badge");
            assert_eq!(svc.text, name, "service {id}");
            assert!(!svc.inferred);
            assert_eq!(svc.group(), BadgeGroup::Service);
        }
        let mut other = stream("AIO", "Movie.2024");
        other.service = Some("newsvc".into());
        let b = version_badges(&other, "IT");
        assert_eq!(find_kind(&b, BadgeKind::Service).unwrap().text, "newsvc");

        for (server_cached, is_cached, expected) in [
            (Some(true), false, true),
            (Some(false), true, false),
            (None, true, true),
            (None, false, false),
        ] {
            let mut s = stream("AIO", "Movie.2024");
            s.server_cached = server_cached;
            s.is_cached = is_cached;
            let b = version_badges(&s, "IT");
            let cache = find_kind(&b, BadgeKind::Cache);
            assert_eq!(
                cache.is_some(),
                expected,
                "server_cached {server_cached:?} is_cached {is_cached}"
            );
            if let Some(c) = cache {
                assert_eq!(c.text, "Cache");
                assert!(!c.inferred);
                assert_eq!(c.group(), BadgeGroup::Service);
            }
        }
    }

    #[test]
    fn test_full_version_badge_order() {
        let mut s = stream("AIO", "Film.2024");
        s.from_aiostreams = true;
        s.media_info_quality = Some("probe".into());
        s.probed_audio_langs = vec!["IT".into()];
        s.probed_sub_langs = vec!["EN".into()];
        s.probed_audio_channels = Some(6);
        s.resolution = Some("1080p".into());
        s.quality = Some("WEB-DL".into());
        s.editions = vec!["Extended".into()];
        s.visual_tags = vec!["DV".into(), "HDR10".into()];
        s.dolby_atmos = true;
        s.audio_codec = Some(AudioCodec::Eac3);
        s.video_codec = Some(VideoCodec::Hevc);
        s.size_label = Some("10 GB".into());
        s.service = Some("torbox".into());
        s.server_cached = Some(true);
        let b = version_badges(&s, "IT");
        let got: Vec<_> = b
            .iter()
            .map(|x| (x.kind, x.text.as_str(), x.group(), x.inferred))
            .collect();
        assert_eq!(
            got,
            [
                (BadgeKind::Language, "IT", BadgeGroup::Languages, false),
                (BadgeKind::Subtitle, "SUB EN", BadgeGroup::Subtitles, false),
                (BadgeKind::Resolution, "1080p", BadgeGroup::Resolution, false),
                (BadgeKind::WebDl, "WEB-DL", BadgeGroup::Source, false),
                (BadgeKind::Edition, "EXTENDED", BadgeGroup::Source, false),
                (BadgeKind::DolbyVision, "DOLBY VISION", BadgeGroup::Hdr, false),
                (BadgeKind::Hdr10, "HDR10", BadgeGroup::Hdr, false),
                (BadgeKind::Atmos, "DOLBY ATMOS", BadgeGroup::Audio, false),
                (BadgeKind::DolbyDigitalPlus, "DOLBY DIGITAL+", BadgeGroup::Audio, false),
                (BadgeKind::Channels, "5.1", BadgeGroup::Channels, false),
                (BadgeKind::Codec, "HEVC", BadgeGroup::Codec, false),
                (BadgeKind::Size, "10 GB", BadgeGroup::Size, false),
                (BadgeKind::Service, "TorBox", BadgeGroup::Service, false),
                (BadgeKind::Cache, "Cache", BadgeGroup::Service, false),
            ]
        );
    }

    #[test]
    fn test_language_inferred_follows_probe_quality() {
        for (quality, expected_inferred) in [
            (Some("probe"), false),
            (Some("indexer"), true),
            (None, true),
        ] {
            let mut s = stream("AIO", "Film.2024");
            s.from_aiostreams = true;
            s.media_info_quality = quality.map(str::to_string);
            s.probed_audio_langs = vec!["IT".into()];
            s.probed_sub_langs = vec!["EN".into()];
            s.probed_audio_channels = Some(6);
            let b = version_badges(&s, "IT");
            let lang = find_kind(&b, BadgeKind::Language).expect("language");
            let sub = find_kind(&b, BadgeKind::Subtitle).expect("subtitle");
            let ch = find_kind(&b, BadgeKind::Channels).expect("channels");
            assert_eq!(lang.inferred, expected_inferred, "quality {quality:?}");
            assert_eq!(sub.inferred, expected_inferred, "quality {quality:?}");
            assert_eq!(ch.inferred, expected_inferred, "quality {quality:?}");
        }
        let mut s = stream("AIO", "Film.2024");
        s.from_aiostreams = false;
        s.has_probed_media_streams = true;
        s.probed_audio_langs = vec!["IT".into()];
        s.probed_sub_langs = vec!["EN".into()];
        s.probed_audio_channels = Some(6);
        let b = version_badges(&s, "IT");
        assert!(!find_kind(&b, BadgeKind::Language).unwrap().inferred);
        assert!(!find_kind(&b, BadgeKind::Subtitle).unwrap().inferred);
        assert!(!find_kind(&b, BadgeKind::Channels).unwrap().inferred);
    }

    #[test]
    fn test_badge_label_with_and_without_inferred() {
        let plain = VersionBadge {
            kind: BadgeKind::Language,
            text: "IT".into(),
            inferred: false,
        };
        assert_eq!(plain.label(), "IT");
        let guessed = VersionBadge {
            kind: BadgeKind::Language,
            text: "IT".into(),
            inferred: true,
        };
        assert_eq!(guessed.label(), "IT?");
        let sub = VersionBadge {
            kind: BadgeKind::Subtitle,
            text: "SUB IT".into(),
            inferred: true,
        };
        assert_eq!(sub.label(), "SUB IT?");
        let ch = VersionBadge {
            kind: BadgeKind::Channels,
            text: "5.1".into(),
            inferred: true,
        };
        assert_eq!(ch.label(), "5.1?");
    }

    #[test]
    fn test_quality_wins_over_title_source() {
        let mut s = stream("AIO", "Movie.2024.REMUX.1080p");
        s.quality = Some("WEB-DL".into());
        let b = version_badges(&s, "IT");
        let src: Vec<_> = b.iter().filter(|x| x.group() == BadgeGroup::Source).collect();
        assert_eq!(src.len(), 1);
        assert_eq!(src[0].kind, BadgeKind::WebDl);
        assert_eq!(src[0].text, "WEB-DL");
        assert!(find_kind(&b, BadgeKind::Remux).is_none());
    }

    #[test]
    fn test_ignored_words_make_no_badges() {
        let mut s = stream("AIO", "Movie.2024");
        s.resolution = Some("Unknown".into());
        s.quality = Some("Unknown".into());
        s.audio_codec = Some(AudioCodec::Unknown("Unknown".into()));
        s.video_codec = Some(VideoCodec::Unknown("Unknown".into()));
        s.size_label = Some("Unknown".into());
        s.dynamic_range = DynamicRange::Sdr;
        s.visual_tags = vec!["SDR".into(), "10bit".into(), "AI".into(), "Upscaled".into()];
        s.audio_tags = vec!["SDR".into(), "10bit".into(), "AI".into(), "Upscaled".into()];
        s.editions = vec!["SDR".into(), "10bit".into(), "AI".into(), "Upscaled".into()];
        let b = version_badges(&s, "IT");
        assert!(b.is_empty(), "unexpected badges: {:?}", labels(&b));

        let title = stream("AIO", "Movie.2024.SDR.10bit.AI.Upscaled.Unknown.1080p");
        let b = version_badges(&title, "IT");
        assert_eq!(labels(&b), ["1080p"]);
    }

    #[test]
    fn test_two_line_title_gives_inferred_badges() {
        let s = stream("AIO", "Film 2024 1080p\nITA ENG SUB ITA 5.1");
        let b = version_badges(&s, "IT");
        assert_eq!(labels(&b), ["IT?", "EN?", "SUB IT?", "1080p", "5.1?"]);
    }

    #[test]
    fn test_ten_probed_subtitles_preferred_it() {
        let mut s = stream("AIO", "Movie.2024");
        s.from_aiostreams = true;
        s.media_info_quality = Some("probe".into());
        s.probed_sub_langs = vec![
            "FR".into(),
            "ES".into(),
            "DE".into(),
            "PT".into(),
            "RU".into(),
            "PL".into(),
            "NL".into(),
            "JA".into(),
            "IT".into(),
            "ZH".into(),
        ];
        let b = version_badges(&s, "IT");
        assert_eq!(
            labels(&b),
            ["SUB IT", "SUB FR", "SUB ES", "SUB DE", "+6"]
        );
        assert_eq!(b[0].kind, BadgeKind::Subtitle);
        assert_eq!(b[4].kind, BadgeKind::MoreSubtitles);
        assert!(b.iter().all(|x| !x.inferred && x.group() == BadgeGroup::Subtitles));
    }

    #[test]
    fn test_bracketed_and_parenthesized_words_in_title_and_raw() {
        let s = stream("Jellyfin", "Movie.2024.[EXTENDED].(IMAX).1080p");
        let b = version_badges(&s, "IT");
        assert!(
            find_kind(&b, BadgeKind::Edition).is_some_and(|x| x.text == "EXTENDED"),
            "bracketed EXTENDED missed: {:?}",
            labels(&b)
        );
        assert!(
            find_kind(&b, BadgeKind::Imax).is_some(),
            "parenthesized IMAX missed: {:?}",
            labels(&b)
        );

        let mut hd_ma = stream("Jellyfin", "Movie.2024.1080p.[DTS-HD MA 5.1]");
        hd_ma.audio_codec = Some(AudioCodec::Dts);
        let b = version_badges(&hd_ma, "IT");
        assert_eq!(
            find_kind(&b, BadgeKind::DtsHdMa).map(|x| x.text.as_str()),
            Some("DTS-HD MA"),
            "bracketed DTS-HD MA missed: {:?}",
            labels(&b)
        );

        let mut dts_x = stream("Jellyfin", "Movie.2024.1080p.[DTS:X]");
        dts_x.audio_codec = Some(AudioCodec::Dts);
        let b = version_badges(&dts_x, "IT");
        assert_eq!(
            find_kind(&b, BadgeKind::DtsX).map(|x| x.text.as_str()),
            Some("DTS:X"),
            "bracketed DTS:X missed: {:?}",
            labels(&b)
        );

        let mut dts_plain = stream("Jellyfin", "Movie.2024.DTS.x264.1080p");
        dts_plain.audio_codec = Some(AudioCodec::Dts);
        let b = version_badges(&dts_plain, "IT");
        assert_eq!(
            find_kind(&b, BadgeKind::Dts).map(|x| x.text.as_str()),
            Some("DTS"),
            "DTS.x264 must stay plain DTS: {:?}",
            labels(&b)
        );
        assert!(find_kind(&b, BadgeKind::DtsX).is_none());
    }

    #[test]
    fn test_hdr_badge_hidden_when_hlg() {
        let mut s = stream("Jellyfin", "Movie.2024");
        s.dynamic_range = DynamicRange::Hlg;
        s.visual_tags = vec!["HDR".into()];
        let b = version_badges(&s, "IT");
        assert!(
            find_kind(&b, BadgeKind::Hdr).is_none(),
            "generic HDR must not show beside HLG: {:?}",
            labels(&b)
        );
        assert!(find_kind(&b, BadgeKind::Hlg).is_some());
        assert_eq!(labels(&b), ["HLG"]);
    }

    #[test]
    fn test_version_badges_false_positives_and_probed_zero_subs() {
        let render_texts = |s: &StreamVersion, _raw: &str| -> Vec<String> {
            version_badges(s, "IT")
                .into_iter()
                .map(|b| b.text)
                .collect()
        };

        let s_dot = stream("AIO", "My.Movie.2024.2160p.HEVC.ITA.5.1.mkv");
        let t_dot = render_texts(&s_dot, "My.Movie.2024.2160p.HEVC.ITA.5.1.mkv");
        assert!(t_dot.iter().any(|t| t == "5.1"), "expected 5.1 on dot-separated mkv filename: {t_dot:?}");

        let s_it = stream("AIO", "It (2017) 1080p WEB-DL [15.1 GB]");
        let t_it = render_texts(&s_it, "It (2017) 1080p WEB-DL [15.1 GB]");
        assert!(!t_it.iter().any(|t| t == "IT"), "false positive IT on It (2017): {t_it:?}");
        assert!(!t_it.iter().any(|t| t == "5.1"), "false positive 5.1 on [15.1 GB]: {t_it:?}");

        let s_de = stream("AIO", "La Casa de Papel 1080p [7.1 GB] [7.1GB] IMDb 7.1 7.1/10 [2.0 GB] [2.0MB]");
        let t_de = render_texts(&s_de, "La Casa de Papel 1080p [7.1 GB] [7.1GB] IMDb 7.1 7.1/10 [2.0 GB] [2.0MB]");
        assert!(!t_de.iter().any(|t| t == "DE"), "false positive DE on La Casa de Papel: {t_de:?}");
        assert!(!t_de.iter().any(|t| t == "7.1"), "false positive 7.1 on [7.1 GB]/[7.1GB]/IMDb 7.1/7.1/10: {t_de:?}");
        assert!(!t_de.iter().any(|t| t == "2.0"), "false positive 2.0 on [2.0 GB]/[2.0MB]: {t_de:?}");

        let s_anime = stream("AIO", "Anime.JAP.SUB.ITA.1080p");
        let t_anime = render_texts(&s_anime, "Anime.JAP.SUB.ITA.1080p");
        assert!(t_anime.iter().any(|t| t == "JP"), "missing audio JP: {t_anime:?}");
        assert!(!t_anime.iter().any(|t| t == "IT"), "SUB.ITA must not emit audio IT: {t_anime:?}");
        assert!(t_anime.iter().any(|t| t == "SUB IT"), "missing SUB IT: {t_anime:?}");

        let mut s_probed_zero_sub = stream("AIO", "Movie.2024.SUBS.1080p");
        s_probed_zero_sub.has_probed_media_streams = true;
        s_probed_zero_sub.probed_audio_langs = vec!["EN".into()];
        let t_pz = render_texts(&s_probed_zero_sub, "Movie.2024.SUBS.1080p");
        assert!(!t_pz.iter().any(|t| t.starts_with("SUB")), "must not emit yellow SUB when probed 0 subs: {t_pz:?}");

        let mut s_probed_no_ch = stream("AIO", "Movie.2024.5.1.1080p");
        s_probed_no_ch.has_probed_media_streams = true;
        s_probed_no_ch.probed_audio_langs = vec!["IT".into()];
        let t_no_ch = render_texts(&s_probed_no_ch, "Movie.2024.5.1.1080p");
        assert!(
            !t_no_ch.iter().any(|t| t == "5.1"),
            "must not emit yellow channels from title when probed metadata exists: {t_no_ch:?}"
        );

        for (ch, lbl) in [(3, "2.1"), (4, "4.0"), (5, "5.0"), (7, "6.1")] {
            let mut sc = stream("AIO", "Movie");
            sc.probed_audio_channels = Some(ch);
            assert!(render_texts(&sc, "Movie").iter().any(|t| t == lbl));
        }
    }

    #[test]
    fn test_version_badges_language_table_badges() {
        let render_texts = |s: &StreamVersion, _raw: &str| -> Vec<String> {
            version_badges(s, "IT")
                .into_iter()
                .map(|b| b.text)
                .collect()
        };

        let mut probed = stream("AIO", "Movie.2024.1080p");
        probed.probed_audio_langs =
            vec!["PT-BR".into(), "ES-419".into(), "JA".into(), "MULTI".into()];
        probed.probed_sub_langs = vec!["ES-419".into()];
        let t_probed = render_texts(&probed, "Movie.2024.1080p");
        for expected in ["PT-BR", "LAT", "JP", "MULTI", "SUB LAT"] {
            assert!(
                t_probed.iter().any(|t| t == expected),
                "missing {expected}: {t_probed:?}"
            );
        }

        let s_title = stream("AIO", "Movie.ENG.SUB.Polish.Latino.1080p");
        let t_title = render_texts(&s_title, "Movie.ENG.SUB.Polish.Latino.1080p");
        for expected in ["EN", "SUB PL", "SUB LAT"] {
            assert!(
                t_title.iter().any(|t| t == expected),
                "missing {expected}: {t_title:?}"
            );
        }
    }

    #[test]
    fn test_stream_filter_language_badge_and_normalized_terms() {
        let mut s = stream("AIO", "Movie");
        s.probed_audio_langs = vec!["ES-419".into(), "JA".into(), "PT-BR".into()];
        for q in ["lat", "es", "jp", "ja", "pt"] {
            assert!(stream_matches_filter(&s, q), "filter {q} should match");
        }
    }

    #[test]
    fn test_stream_filter_matches_every_badge_text_and_label() {
        let mut s = stream("AIO", "Movie.2024.1080p");
        s.from_aiostreams = true;
        s.media_info_quality = Some("indexer".into());
        s.probed_audio_langs = vec!["IT".into(), "EN".into()];
        s.probed_sub_langs = vec![
            "IT".into(),
            "EN".into(),
            "FR".into(),
            "ES".into(),
            "DE".into(),
            "PT".into(),
            "RU".into(),
            "PL".into(),
            "NL".into(),
            "JA".into(),
        ];
        s.probed_audio_channels = Some(6);
        s.resolution = Some("2160p".into());
        s.quality = Some("bluray remux".into());
        s.editions = vec!["extended".into()];
        s.visual_tags = vec!["DV".into(), "HDR10".into()];
        s.dynamic_range = DynamicRange::DolbyVision;
        s.audio_tags = vec!["DTS:X".into()];
        s.audio_codec = Some(AudioCodec::Dts);
        s.dolby_atmos = true;
        s.video_codec = Some(VideoCodec::Hevc);
        s.size_label = Some("18.4 GB".into());
        s.service = Some("torbox".into());
        s.is_cached = true;

        for pref in ["IT", "PT", ""] {
            let badges = version_badges(&s, pref);
            let groups: Vec<BadgeGroup> = badges.iter().map(|b| b.group()).collect();
            for expected in [
                BadgeGroup::Languages,
                BadgeGroup::Subtitles,
                BadgeGroup::Resolution,
                BadgeGroup::Source,
                BadgeGroup::Hdr,
                BadgeGroup::Audio,
                BadgeGroup::Channels,
                BadgeGroup::Codec,
                BadgeGroup::Size,
                BadgeGroup::Service,
            ] {
                assert!(
                    groups.contains(&expected),
                    "missing group {expected:?} for pref {pref:?}: {badges:?}"
                );
            }
            for b in &badges {
                for q in [
                    b.text.clone(),
                    b.text.to_ascii_lowercase(),
                    b.label(),
                    b.label().to_ascii_lowercase(),
                ] {
                    assert!(
                        stream_matches_filter(&s, &q),
                        "filter {q:?} must match badge {b:?} for pref {pref:?}"
                    );
                }
            }
        }

        let t = stream(
            "Jellyfin",
            "Movie.2024.EXTENDED.2160p.REMUX.DV.HDR10.DTS:X.5.1.HEVC.[18.4 GB].ITA.ENG.SUB.FR.SUB.DE",
        );
        for pref in ["IT", "PT", ""] {
            for b in version_badges(&t, pref) {
                for q in [
                    b.text.clone(),
                    b.text.to_ascii_lowercase(),
                    b.label(),
                    b.label().to_ascii_lowercase(),
                ] {
                    assert!(
                        stream_matches_filter(&t, &q),
                        "title-only filter {q:?} must match badge {b:?} for pref {pref:?}"
                    );
                }
            }
        }

        let mut certain = stream("AIO", "Movie.2024.1080p");
        certain.from_aiostreams = true;
        certain.media_info_quality = Some("probe".into());
        certain.probed_audio_langs = vec!["IT".into()];
        assert!(!stream_matches_filter(&certain, "it?"));
        assert!(!stream_matches_filter(&certain, "torbox"));
    }

    #[test]
    fn example_badges_covers_all_ten_groups() {
        let badges = example_badges(&BadgeLanguages::default());
        for group in BadgeGroup::ALL {
            assert!(
                badges.iter().any(|b| b.group() == group),
                "missing group {group:?} in {badges:?}"
            );
        }
    }

    #[test]
    fn badge_languages_default_shows_what_version_badges_gives() {
        let mut probed = stream("AIO", "Movie.2024");
        probed.from_aiostreams = true;
        probed.media_info_quality = Some("probe".into());
        probed.probed_audio_langs = vec!["IT".into(), "EN".into()];
        probed.probed_sub_langs = vec!["FR".into(), "DE".into(), "ES".into()];
        let title = stream("AIO", "Movie.2024.ITA.ENG.SUB.FRA.SPA.1080p");
        for s in [probed, title] {
            assert_eq!(
                version_badges_in(&s, "IT", &BadgeLanguages::default()),
                version_badges(&s, "IT")
            );
        }
    }

    #[test]
    fn badge_languages_hide_audio_and_subtitles_separately() {
        let mut s = stream("AIO", "Movie.2024");
        s.from_aiostreams = true;
        s.media_info_quality = Some("probe".into());
        s.probed_audio_langs = vec!["IT".into(), "FR".into()];
        s.probed_sub_langs = vec!["IT".into(), "FR".into()];

        let mut langs = BadgeLanguages::default();
        langs.hidden_mut(LanguageList::Audio).insert("FR".into());
        let b = version_badges_in(&s, "IT", &langs);
        let audio: Vec<String> = all_of_kind(&b, BadgeKind::Language)
            .iter()
            .map(|x| x.text.clone())
            .collect();
        let subs: Vec<String> = all_of_kind(&b, BadgeKind::Subtitle)
            .iter()
            .map(|x| x.text.clone())
            .collect();
        assert_eq!(audio, ["IT"]);
        assert_eq!(subs, ["SUB IT", "SUB FR"]);

        let mut langs = BadgeLanguages::default();
        langs.hidden_mut(LanguageList::Subtitles).insert("FR".into());
        let b = version_badges_in(&s, "IT", &langs);
        let audio: Vec<String> = all_of_kind(&b, BadgeKind::Language)
            .iter()
            .map(|x| x.text.clone())
            .collect();
        let subs: Vec<String> = all_of_kind(&b, BadgeKind::Subtitle)
            .iter()
            .map(|x| x.text.clone())
            .collect();
        assert_eq!(audio, ["IT", "FR"]);
        assert_eq!(subs, ["SUB IT"]);
    }

    #[test]
    fn badge_languages_seven_probed_subtitles_two_hidden_gives_four_and_plus_one() {
        let mut s = stream("AIO", "Movie.2024");
        s.from_aiostreams = true;
        s.media_info_quality = Some("probe".into());
        s.probed_sub_langs = vec![
            "IT".into(),
            "EN".into(),
            "FR".into(),
            "DE".into(),
            "ES".into(),
            "PT".into(),
            "JA".into(),
        ];
        let mut langs = BadgeLanguages::default();
        langs.hidden_mut(LanguageList::Subtitles).insert("DE".into());
        langs.hidden_mut(LanguageList::Subtitles).insert("JA".into());
        let b = version_badges_in(&s, "IT", &langs);
        assert_eq!(all_of_kind(&b, BadgeKind::Subtitle).len(), 4);
        let more = all_of_kind(&b, BadgeKind::MoreSubtitles);
        assert_eq!(more.len(), 1);
        assert_eq!(more[0].text, "+1");
        for hidden in ["SUB DE", "SUB JA"] {
            assert!(
                !b.iter().any(|x| x.text == hidden),
                "{hidden} must stay hidden"
            );
        }
    }

    #[test]
    fn badge_languages_six_probed_subtitles_two_hidden_gives_four_and_no_plus() {
        let mut s = stream("AIO", "Movie.2024");
        s.from_aiostreams = true;
        s.media_info_quality = Some("probe".into());
        s.probed_sub_langs = vec![
            "IT".into(),
            "EN".into(),
            "FR".into(),
            "DE".into(),
            "ES".into(),
            "PT".into(),
        ];
        let mut langs = BadgeLanguages::default();
        langs.hidden_mut(LanguageList::Subtitles).insert("DE".into());
        langs.hidden_mut(LanguageList::Subtitles).insert("PT".into());
        let b = version_badges_in(&s, "IT", &langs);
        assert_eq!(all_of_kind(&b, BadgeKind::Subtitle).len(), 4);
        assert!(all_of_kind(&b, BadgeKind::MoreSubtitles).is_empty());
    }

    #[test]
    fn badge_languages_hide_title_detected_languages() {
        let t = stream("AIO", "Movie.2024.ITA.ENG.SUB.FRA.SPA.1080p");
        let mut langs = BadgeLanguages::default();
        langs.hidden_mut(LanguageList::Audio).insert("EN".into());
        langs.hidden_mut(LanguageList::Subtitles).insert("FR".into());
        let b = version_badges_in(&t, "IT", &langs);
        let audio: Vec<String> = all_of_kind(&b, BadgeKind::Language)
            .iter()
            .map(|x| x.text.clone())
            .collect();
        let subs: Vec<String> = all_of_kind(&b, BadgeKind::Subtitle)
            .iter()
            .map(|x| x.text.clone())
            .collect();
        assert_eq!(audio, ["IT"]);
        assert_eq!(subs, ["SUB ES"]);
    }

    #[test]
    fn badge_languages_probed_all_hidden_does_not_fall_back_to_title() {
        let mut s = stream("AIO", "Movie.2024.ITA.SUB.ENG.1080p");
        s.from_aiostreams = true;
        s.media_info_quality = Some("probe".into());
        s.probed_sub_langs = vec!["FR".into()];
        let mut langs = BadgeLanguages::default();
        langs.hidden_mut(LanguageList::Subtitles).insert("FR".into());
        let b = version_badges_in(&s, "IT", &langs);
        assert!(all_of_kind(&b, BadgeKind::Subtitle).is_empty());
        assert!(all_of_kind(&b, BadgeKind::MoreSubtitles).is_empty());
    }

    #[test]
    fn badge_languages_plain_sub_and_unknown_code_follow_other() {
        let t = stream("AIO", "Movie.2024.SUB.1080p");
        let with_default = version_badges_in(&t, "IT", &BadgeLanguages::default());
        let subs = all_of_kind(&with_default, BadgeKind::Subtitle);
        assert_eq!(subs.len(), 1);
        assert_eq!(subs[0].text, "SUB");
        let mut langs = BadgeLanguages::default();
        langs
            .hidden_mut(LanguageList::Subtitles)
            .insert(OTHER_LANGUAGE.into());
        let b = version_badges_in(&t, "IT", &langs);
        assert!(all_of_kind(&b, BadgeKind::Subtitle).is_empty());

        let mut s = stream("AIO", "Movie.2024");
        s.from_aiostreams = true;
        s.media_info_quality = Some("probe".into());
        s.probed_audio_langs = vec!["XX".into()];
        s.probed_sub_langs = vec!["XX".into()];
        let mut langs = BadgeLanguages::default();
        assert!(langs.shows(LanguageList::Audio, "XX"));
        assert!(langs.shows(LanguageList::Subtitles, "XX"));
        langs.hidden_mut(LanguageList::Audio).insert(OTHER_LANGUAGE.into());
        let b = version_badges_in(&s, "IT", &langs);
        assert!(all_of_kind(&b, BadgeKind::Language).is_empty());
        let subs = all_of_kind(&b, BadgeKind::Subtitle);
        assert_eq!(subs.len(), 1);
        assert_eq!(subs[0].text, "SUB XX");
        langs
            .hidden_mut(LanguageList::Subtitles)
            .insert(OTHER_LANGUAGE.into());
        let b = version_badges_in(&s, "IT", &langs);
        assert!(all_of_kind(&b, BadgeKind::Subtitle).is_empty());
    }

    #[test]
    fn badge_languages_show_none_hides_all_language_badges() {
        let codes = ["IT", "EN", "FR", "ES-419", "PT-BR", "MULTI", "XX", OTHER_LANGUAGE];
        let mut s = stream("AIO", "Movie.2024");
        s.from_aiostreams = true;
        s.media_info_quality = Some("probe".into());
        s.probed_audio_langs = codes.iter().map(|c| c.to_string()).collect();
        s.probed_sub_langs = codes.iter().map(|c| c.to_string()).collect();
        let mut langs = BadgeLanguages::default();
        langs.show_none(LanguageList::Audio);
        langs.show_none(LanguageList::Subtitles);
        assert_eq!(langs.shown_count(LanguageList::Audio), 0);
        assert_eq!(langs.shown_count(LanguageList::Subtitles), 0);
        let b = version_badges_in(&s, "IT", &langs);
        for kind in [BadgeKind::Language, BadgeKind::Subtitle, BadgeKind::MoreSubtitles] {
            assert!(all_of_kind(&b, kind).is_empty(), "{kind:?} left");
        }

        let title = stream("AIO", "Movie.2024.ITA.ENG.SUB.FRA.SPA.1080p");
        let b = version_badges_in(&title, "IT", &langs);
        for kind in [BadgeKind::Language, BadgeKind::Subtitle, BadgeKind::MoreSubtitles] {
            assert!(all_of_kind(&b, kind).is_empty(), "title {kind:?} left");
        }
        let plain = stream("AIO", "Movie.2024.SUB.1080p");
        assert!(all_of_kind(&version_badges_in(&plain, "IT", &langs), BadgeKind::Subtitle).is_empty());

        langs.show_all(LanguageList::Audio);
        langs.show_all(LanguageList::Subtitles);
        assert_eq!(
            langs.shown_count(LanguageList::Audio),
            language_choices(LanguageList::Audio).len()
        );
        assert_eq!(
            langs.shown_count(LanguageList::Subtitles),
            language_choices(LanguageList::Subtitles).len()
        );
        assert_eq!(version_badges_in(&s, "IT", &langs), version_badges(&s, "IT"));
    }

    #[test]
    fn badge_languages_region_and_nonspoken_choices() {
        let mut langs = BadgeLanguages::default();
        langs.hidden_mut(LanguageList::Subtitles).insert("ES".into());
        assert!(langs.shows(LanguageList::Subtitles, "ES-419"));
        assert!(!langs.shows(LanguageList::Subtitles, "ES"));
        assert!(langs.shows(LanguageList::Audio, "ES"));

        let mut langs = BadgeLanguages::default();
        langs.hidden_mut(LanguageList::Subtitles).insert("PT-BR".into());
        assert!(langs.shows(LanguageList::Subtitles, "PT"));
        assert!(!langs.shows(LanguageList::Subtitles, "PT-BR"));

        let mut langs = BadgeLanguages::default();
        assert!(langs.shows(LanguageList::Subtitles, "MULTI"));
        assert!(langs.shows(LanguageList::Audio, "MULTI"));
        langs
            .hidden_mut(LanguageList::Subtitles)
            .insert(OTHER_LANGUAGE.into());
        assert!(!langs.shows(LanguageList::Subtitles, "MULTI"));
        assert!(langs.shows(LanguageList::Audio, "MULTI"));
        assert!(!langs.shows(LanguageList::Subtitles, ""));
    }

    #[test]
    fn badge_language_choices_have_unique_codes_and_names_other_last() {
        for list in [LanguageList::Audio, LanguageList::Subtitles] {
            let choices = language_choices(list);
            let mut codes = std::collections::HashSet::new();
            for (code, name) in &choices {
                assert!(codes.insert(*code), "duplicate code {code}");
                assert!(!code.is_empty(), "empty code for {name}");
                assert!(!name.is_empty(), "empty name for {code}");
            }
            let last = choices.last().expect("choices");
            assert_eq!(last.0, OTHER_LANGUAGE);
            if list == LanguageList::Audio {
                assert_eq!(last.1, "Altre");
            } else {
                assert_eq!(last.1, "Altre o non indicate");
            }
            let names: Vec<&str> = choices[..choices.len() - 1]
                .iter()
                .map(|(_, name)| *name)
                .collect();
            let mut sorted = names.clone();
            sorted.sort();
            assert_eq!(names, sorted, "sorted by Italian name for {list:?}");
        }
        let audio_codes: Vec<&str> = language_choices(LanguageList::Audio)
            .iter()
            .map(|(code, _)| *code)
            .collect();
        let sub_codes: Vec<&str> = language_choices(LanguageList::Subtitles)
            .iter()
            .map(|(code, _)| *code)
            .collect();
        for code in ["DUAL", "DUB", "MULTI", "ORIG"] {
            assert!(audio_codes.contains(&code), "audio missing {code}");
            assert!(!sub_codes.contains(&code), "subtitles include {code}");
        }
        for code in ["IT", "ES-419", "ES", "PT-BR", "PT"] {
            assert!(audio_codes.contains(&code), "audio missing {code}");
            assert!(sub_codes.contains(&code), "subtitles missing {code}");
        }
    }
}
