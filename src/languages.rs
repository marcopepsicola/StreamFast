// Language table for the AIOStreams names, app codes, badge texts and detection hints.

pub struct Language {
    pub name: &'static str,
    pub code: &'static str,
    pub badge: &'static str,
    pub tags: &'static [&'static str],
    pub names: &'static [&'static str],
    pub title_tags: &'static [&'static str],
    pub flags: &'static [&'static str],
    pub in_title: bool,
    pub spoken: bool,
}

pub const LANGUAGES: [Language; 53] = [
    Language {
        name: "Italian",
        code: "IT",
        badge: "IT",
        tags: &["ita", "it"],
        names: &["italian", "italiano"],
        title_tags: &["ita"],
        flags: &["🇮🇹"],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "English",
        code: "EN",
        badge: "EN",
        tags: &["eng", "en"],
        names: &["english", "inglese"],
        title_tags: &["eng"],
        flags: &["🇬🇧", "🇺🇸"],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Latino",
        code: "ES-419",
        badge: "LAT",
        tags: &["es-419"],
        names: &[
            // Longer phrases first: the title search blanks each match, so
            // "spanish latino" must be consumed before "latino".
            "spanish latino",
            "spagnolo latino",
            "spanish (latin america)",
            "es 419",
            "latino",
        ],
        title_tags: &[],
        flags: &["🇲🇽"],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Spanish",
        code: "ES",
        badge: "ES",
        tags: &["spa", "esp", "es"],
        names: &["spanish", "spagnolo", "español"],
        title_tags: &["spa", "esp"],
        flags: &["🇪🇸"],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "French",
        code: "FR",
        badge: "FR",
        tags: &["fra", "fre", "fr"],
        names: &["french", "francese", "français"],
        title_tags: &["fra", "fre"],
        flags: &["🇫🇷"],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "German",
        code: "DE",
        badge: "DE",
        tags: &["deu", "ger", "de"],
        names: &["german", "tedesco", "deutsch"],
        title_tags: &["deu", "ger"],
        flags: &["🇩🇪"],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Japanese",
        code: "JA",
        badge: "JP",
        tags: &["jpn", "jap", "ja"],
        names: &["japanese", "giapponese"],
        title_tags: &["jpn", "jap"],
        flags: &["🇯🇵"],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Portuguese (Brazil)",
        code: "PT-BR",
        badge: "PT-BR",
        tags: &["pt-br", "por-br"],
        names: &[
            "portuguese (brazil)",
            "portoghese (brasile)",
            "portuguese brazil",
            "brazilian portuguese",
            "pt br",
        ],
        title_tags: &[],
        flags: &["🇧🇷"],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Portuguese",
        code: "PT",
        badge: "PT",
        tags: &["por", "pt"],
        names: &["portuguese", "portoghese", "português"],
        title_tags: &["por"],
        flags: &["🇵🇹"],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Russian",
        code: "RU",
        badge: "RU",
        tags: &["rus", "ru"],
        names: &["russian", "russo"],
        title_tags: &["rus"],
        flags: &["🇷🇺"],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Korean",
        code: "KO",
        badge: "KO",
        tags: &["kor", "ko"],
        names: &["korean", "coreano"],
        title_tags: &["kor"],
        flags: &["🇰🇷"],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Chinese",
        code: "ZH",
        badge: "ZH",
        tags: &["chi", "zho", "zh"],
        names: &["chinese", "mandarin", "cinese"],
        title_tags: &["chi", "zho"],
        flags: &["🇨🇳"],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Polish",
        code: "PL",
        badge: "PL",
        tags: &["pol", "pl"],
        names: &["polish", "polacco"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Dutch",
        code: "NL",
        badge: "NL",
        tags: &["nld", "dut", "nl"],
        names: &["dutch", "olandese"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Turkish",
        code: "TR",
        badge: "TR",
        tags: &["tur", "tr"],
        names: &["turkish", "turco"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Arabic",
        code: "AR",
        badge: "AR",
        tags: &["ara", "ar"],
        names: &["arabic", "arabo"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Hindi",
        code: "HI",
        badge: "HI",
        tags: &["hin", "hi"],
        names: &["hindi"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Swedish",
        code: "SV",
        badge: "SV",
        tags: &["swe", "sv"],
        names: &["swedish", "svedese"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Danish",
        code: "DA",
        badge: "DA",
        tags: &["dan", "da"],
        names: &["danish", "danese"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Finnish",
        code: "FI",
        badge: "FI",
        tags: &["fin", "fi"],
        names: &["finnish", "finlandese"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Norwegian",
        code: "NO",
        badge: "NO",
        tags: &["nor", "nob", "nno", "no", "nb", "nn"],
        names: &["norwegian", "norvegese"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Greek",
        code: "EL",
        badge: "EL",
        tags: &["ell", "gre", "el"],
        names: &["greek", "greco"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Hebrew",
        code: "HE",
        badge: "HE",
        tags: &["heb", "he", "iw"],
        names: &["hebrew", "ebraico"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Ukrainian",
        code: "UK",
        badge: "UK",
        tags: &["ukr", "uk"],
        names: &["ukrainian", "ucraino"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Czech",
        code: "CS",
        badge: "CS",
        tags: &["ces", "cze", "cs"],
        names: &["czech", "ceco"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Romanian",
        code: "RO",
        badge: "RO",
        tags: &["ron", "rum", "ro"],
        names: &["romanian", "rumeno"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Hungarian",
        code: "HU",
        badge: "HU",
        tags: &["hun", "hu"],
        names: &["hungarian", "ungherese"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Bengali",
        code: "BN",
        badge: "BN",
        tags: &["ben", "bn"],
        names: &["bengali", "bengalese"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Punjabi",
        code: "PA",
        badge: "PA",
        tags: &["pan", "pa"],
        names: &["punjabi"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Marathi",
        code: "MR",
        badge: "MR",
        tags: &["mar", "mr"],
        names: &["marathi"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Gujarati",
        code: "GU",
        badge: "GU",
        tags: &["guj", "gu"],
        names: &["gujarati"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Tamil",
        code: "TA",
        badge: "TA",
        tags: &["tam", "ta"],
        names: &["tamil"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Telugu",
        code: "TE",
        badge: "TE",
        tags: &["tel", "te"],
        names: &["telugu"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Kannada",
        code: "KN",
        badge: "KN",
        tags: &["kan", "kn"],
        names: &["kannada"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Malayalam",
        code: "ML",
        badge: "ML",
        tags: &["mal", "ml"],
        names: &["malayalam"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Thai",
        code: "TH",
        badge: "TH",
        tags: &["tha", "th"],
        names: &["thai", "thailandese"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Vietnamese",
        code: "VI",
        badge: "VI",
        tags: &["vie", "vi"],
        names: &["vietnamese", "vietnamita"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Indonesian",
        code: "ID",
        badge: "ID",
        tags: &["ind", "id"],
        names: &["indonesian", "indonesiano"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Persian",
        code: "FA",
        badge: "FA",
        tags: &["fas", "per", "fa"],
        names: &["persian", "persiano", "farsi"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Lithuanian",
        code: "LT",
        badge: "LT",
        tags: &["lit", "lt"],
        names: &["lithuanian", "lituano"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Latvian",
        code: "LV",
        badge: "LV",
        tags: &["lav", "lv"],
        names: &["latvian", "lettone"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Estonian",
        code: "ET",
        badge: "ET",
        tags: &["est", "et"],
        names: &["estonian", "estone"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Slovak",
        code: "SK",
        badge: "SK",
        tags: &["slk", "slo", "sk"],
        names: &["slovak", "slovacco"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Bulgarian",
        code: "BG",
        badge: "BG",
        tags: &["bul", "bg"],
        names: &["bulgarian", "bulgaro"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Serbian",
        code: "SR",
        badge: "SR",
        tags: &["srp", "scc", "sr"],
        names: &["serbian", "serbo"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Croatian",
        code: "HR",
        badge: "HR",
        tags: &["hrv", "scr", "hr"],
        names: &["croatian", "croato"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Slovenian",
        code: "SL",
        badge: "SL",
        tags: &["slv", "sl"],
        names: &["slovenian", "sloveno"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Malay",
        code: "MS",
        badge: "MS",
        tags: &["msa", "may", "ms"],
        names: &["malay", "malese"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: true,
    },
    Language {
        name: "Dual Audio",
        code: "DUAL",
        badge: "DUAL",
        tags: &["dual"],
        names: &["dual audio"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: false,
    },
    Language {
        name: "Dubbed",
        code: "DUB",
        badge: "DUB",
        tags: &["dub"],
        names: &["dubbed"],
        title_tags: &[],
        flags: &[],
        in_title: true,
        spoken: false,
    },
    Language {
        name: "Multi",
        code: "MULTI",
        badge: "MULTI",
        tags: &[],
        names: &["multi"],
        title_tags: &[],
        flags: &[],
        in_title: false,
        spoken: false,
    },
    Language {
        name: "Original",
        code: "ORIG",
        badge: "ORIG",
        tags: &["orig"],
        names: &["original"],
        title_tags: &[],
        flags: &[],
        in_title: false,
        spoken: false,
    },
    Language {
        name: "Unknown",
        code: "",
        badge: "",
        tags: &[],
        names: &["unknown"],
        title_tags: &[],
        flags: &[],
        in_title: false,
        spoken: false,
    },
];

/// Code kept for a version: the app code when the raw value matches a language
/// tag or name, otherwise the base token in ASCII uppercase letters (not truncated).
pub fn language_code(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_matches(|c: char| matches!(c, '.' | ',' | ';' | ':'))
        .to_lowercase();
    if matches!(
        trimmed.as_str(),
        "" | "und" | "unk" | "unknown" | "none" | "n/a" | "na" | "zxx" | "mis" | "mul"
    ) {
        return String::new();
    }
    let normalized = trimmed.replace('_', "-");
    if let Some(row) = LANGUAGES.iter().find(|l| {
        l.tags.contains(&normalized.as_str()) || l.names.contains(&normalized.as_str())
    }) {
        return row.code.to_string();
    }
    let base = normalized
        .split(|c: char| matches!(c, '-' | ' ' | '/'))
        .next()
        .unwrap_or("")
        .trim_matches(|c: char| matches!(c, '.' | ',' | ';' | ':'));
    if let Some(row) = LANGUAGES
        .iter()
        .find(|l| l.tags.contains(&base) || l.names.contains(&base))
    {
        return row.code.to_string();
    }
    base.chars()
        .filter(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_uppercase()
}

/// Badge text for a code: the row badge, or the code itself when unknown.
pub fn badge_text(code: &str) -> &str {
    LANGUAGES
        .iter()
        .find(|l| l.code == code)
        .map(|l| l.badge)
        .unwrap_or(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    // Hand-written copy of the AIOStreams table: (name, code, badge).
    const HAND: [(&str, &str, &str); 53] = [
        ("Italian", "IT", "IT"),
        ("English", "EN", "EN"),
        ("Latino", "ES-419", "LAT"),
        ("Spanish", "ES", "ES"),
        ("French", "FR", "FR"),
        ("German", "DE", "DE"),
        ("Japanese", "JA", "JP"),
        ("Portuguese (Brazil)", "PT-BR", "PT-BR"),
        ("Portuguese", "PT", "PT"),
        ("Russian", "RU", "RU"),
        ("Korean", "KO", "KO"),
        ("Chinese", "ZH", "ZH"),
        ("Polish", "PL", "PL"),
        ("Dutch", "NL", "NL"),
        ("Turkish", "TR", "TR"),
        ("Arabic", "AR", "AR"),
        ("Hindi", "HI", "HI"),
        ("Swedish", "SV", "SV"),
        ("Danish", "DA", "DA"),
        ("Finnish", "FI", "FI"),
        ("Norwegian", "NO", "NO"),
        ("Greek", "EL", "EL"),
        ("Hebrew", "HE", "HE"),
        ("Ukrainian", "UK", "UK"),
        ("Czech", "CS", "CS"),
        ("Romanian", "RO", "RO"),
        ("Hungarian", "HU", "HU"),
        ("Bengali", "BN", "BN"),
        ("Punjabi", "PA", "PA"),
        ("Marathi", "MR", "MR"),
        ("Gujarati", "GU", "GU"),
        ("Tamil", "TA", "TA"),
        ("Telugu", "TE", "TE"),
        ("Kannada", "KN", "KN"),
        ("Malayalam", "ML", "ML"),
        ("Thai", "TH", "TH"),
        ("Vietnamese", "VI", "VI"),
        ("Indonesian", "ID", "ID"),
        ("Persian", "FA", "FA"),
        ("Lithuanian", "LT", "LT"),
        ("Latvian", "LV", "LV"),
        ("Estonian", "ET", "ET"),
        ("Slovak", "SK", "SK"),
        ("Bulgarian", "BG", "BG"),
        ("Serbian", "SR", "SR"),
        ("Croatian", "HR", "HR"),
        ("Slovenian", "SL", "SL"),
        ("Malay", "MS", "MS"),
        ("Dual Audio", "DUAL", "DUAL"),
        ("Dubbed", "DUB", "DUB"),
        ("Multi", "MULTI", "MULTI"),
        ("Original", "ORIG", "ORIG"),
        ("Unknown", "", ""),
    ];

    #[test]
    fn test_table_matches_hand_written_list() {
        assert_eq!(LANGUAGES.len(), 53);
        assert_eq!(HAND.len(), 53);
        for (name, code, badge) in HAND {
            let matching: Vec<_> = LANGUAGES.iter().filter(|l| l.name == name).collect();
            assert_eq!(matching.len(), 1, "name {name} must appear once in LANGUAGES");
            assert_eq!(matching[0].code, code, "code for {name}");
            assert_eq!(matching[0].badge, badge, "badge for {name}");
            assert_eq!(language_code(name), code, "language_code({name})");
            assert_eq!(badge_text(code), badge, "badge_text({code})");
        }
        for row in &LANGUAGES {
            let in_hand = HAND.iter().filter(|(n, _, _)| *n == row.name).count();
            assert_eq!(in_hand, 1, "LANGUAGES name {} must appear once in HAND", row.name);
        }
    }

    #[test]
    fn test_unique_codes_badges_and_tokens() {
        let mut codes = HashSet::new();
        let mut badges = HashSet::new();
        for row in &LANGUAGES {
            assert!(codes.insert(row.code), "duplicate code {}", row.code);
            if !row.badge.is_empty() {
                assert!(badges.insert(row.badge), "duplicate badge {}", row.badge);
            }
        }
        let mut seen = HashSet::new();
        for row in &LANGUAGES {
            for value in row.tags.iter().chain(row.names.iter()) {
                assert!(
                    seen.insert(*value),
                    "token {value} appears in more than one row"
                );
            }
        }
    }

    #[test]
    fn test_code_round_trip_and_case_insensitive_names() {
        for row in &LANGUAGES {
            if !row.code.is_empty() {
                assert_eq!(language_code(row.code), row.code, "round trip {}", row.code);
            }
            assert_eq!(
                language_code(&row.name.to_lowercase()),
                language_code(&row.name.to_uppercase()),
                "case of {}",
                row.name
            );
            assert_eq!(language_code(&row.name.to_lowercase()), row.code);
        }
    }

    #[test]
    fn test_language_code_examples() {
        assert_eq!(language_code("pt-BR"), "PT-BR");
        assert_eq!(language_code("Portuguese (Brazil)"), "PT-BR");
        assert_eq!(language_code("Latino"), "ES-419");
        assert_eq!(language_code("es-419"), "ES-419");
        assert_eq!(language_code("Dual Audio"), "DUAL");
        assert_eq!(language_code("Multi"), "MULTI");
        assert_eq!(language_code("es-ES"), "ES");
        assert_eq!(language_code("isl"), "ISL");
        assert_eq!(language_code("Klingon"), "KLINGON");
    }
}
