//! Academy Award facts for a title: the catalog's awards text when it names an Oscar,
//! otherwise the list `assets/oscars.txt` built into the app. Pure: no network or files.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::tmdb_search::valid_imdb_id;
use crate::types::CatalogItem;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Oscar {
    Winner,
    Nominee,
}

/// What the awards text says, when it names an Oscar: "won N oscar(s)" or
/// "nominated for N oscar(s)", N > 0. A win beats a nomination.
pub fn from_awards_text(text: &str) -> Option<Oscar> {
    let tokens: Vec<String> = text
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .collect();
    let mut winner = false;
    let mut nominee = false;
    for i in 0..tokens.len() {
        if tokens[i] == "won" && count_and_oscar(&tokens, i + 1) {
            winner = true;
        }
        if tokens[i] == "nominated"
            && tokens.get(i + 1).map(String::as_str) == Some("for")
            && count_and_oscar(&tokens, i + 2)
        {
            nominee = true;
        }
    }
    if winner {
        Some(Oscar::Winner)
    } else if nominee {
        Some(Oscar::Nominee)
    } else {
        None
    }
}

fn count_and_oscar(tokens: &[String], start: usize) -> bool {
    let Some(count) = tokens.get(start) else {
        return false;
    };
    if count.is_empty()
        || !count.bytes().all(|b| b.is_ascii_digit())
        || count.parse::<u64>().map_or(true, |n| n == 0)
    {
        return false;
    }
    let Some(word) = tokens.get(start + 1) else {
        return false;
    };
    oscar_followed_ok(word, tokens.get(start + 2).map(String::as_str))
}

/// "Oscar(s)" is a whole word, followed by the end of the text, punctuation, "&" or "and".
fn oscar_followed_ok(token: &str, next: Option<&str>) -> bool {
    let Some(begin) = token.find(|c: char| c.is_ascii_alphanumeric()) else {
        return false;
    };
    let word = &token[begin..];
    let mut rest = None;
    for form in ["oscars", "oscar"] {
        if let Some(after) = word.strip_prefix(form) {
            if after
                .chars()
                .next()
                .map_or(true, |c| !c.is_ascii_alphanumeric())
            {
                rest = Some(after);
                break;
            }
        }
    }
    let Some(rest) = rest else {
        return false;
    };
    if let Some(c) = rest.chars().next() {
        return !c.is_ascii_alphanumeric();
    }
    match next {
        None => true,
        Some(next) => {
            if next == "and" {
                return true;
            }
            next.chars()
                .next()
                .is_some_and(|c| !c.is_ascii_alphanumeric())
        }
    }
}

/// The list entry for an IMDb id, or None when the id is not valid or not listed.
pub fn from_list(imdb_id: &str) -> Option<Oscar> {
    if !valid_imdb_id(imdb_id) {
        return None;
    }
    let digits = imdb_id.strip_prefix("tt")?;
    let key = digits.parse::<u64>().ok()?;
    static LIST: OnceLock<HashMap<u64, Oscar>> = OnceLock::new();
    LIST.get_or_init(parse_list).get(&key).copied()
}

fn parse_list() -> HashMap<u64, Oscar> {
    include_str!("../assets/oscars.txt")
        .lines()
        .filter_map(parse_list_line)
        .collect()
}

fn parse_list_line(line: &str) -> Option<(u64, Oscar)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let mut parts = line.split_whitespace();
    let id = parts.next()?;
    let mark = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let digits = id.strip_prefix("tt")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let key = digits.parse::<u64>().ok()?;
    let oscar = match mark {
        "W" => Oscar::Winner,
        "N" => Oscar::Nominee,
        _ => return None,
    };
    Some((key, oscar))
}

/// The Oscar fact of a card: episode cards have none, the awards text wins over the
/// list, and the list is looked up by imdb_id or, when that is missing or not valid,
/// by id (the Stremio catalogs put the tt id there).
pub fn of(item: &CatalogItem) -> Option<Oscar> {
    if item.episode_of.is_some() {
        return None;
    }
    if let Some(oscar) = item.oscar_in_awards {
        return Some(oscar);
    }
    match item.imdb_id.as_deref() {
        Some(imdb_id) if valid_imdb_id(imdb_id) => from_list(imdb_id),
        _ => from_list(&item.id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::EpisodeOf;

    #[test]
    fn awards_text_names_winner_and_nominee() {
        assert_eq!(from_awards_text("Won 1 Oscar"), Some(Oscar::Winner));
        assert_eq!(from_awards_text("Won 2 Oscars"), Some(Oscar::Winner));
        assert_eq!(
            from_awards_text("Nominated for 1 Oscar"),
            Some(Oscar::Nominee)
        );
        assert_eq!(
            from_awards_text("Nominated for 2 Oscars"),
            Some(Oscar::Nominee)
        );
        assert_eq!(
            from_awards_text("Won 6 Oscars. 177 wins & 299 nominations total"),
            Some(Oscar::Winner)
        );
        assert_eq!(
            from_awards_text("Nominated for 7 Oscars. 21 wins & 43 nominations total"),
            Some(Oscar::Nominee)
        );
        assert_eq!(
            from_awards_text("  WON   3   OSCARS  "),
            Some(Oscar::Winner)
        );
        assert_eq!(
            from_awards_text("Won 1 Oscar. Nominated for 2 Oscars."),
            Some(Oscar::Winner)
        );
        assert_eq!(
            from_awards_text("Won 2 Oscars and 1 BAFTA Award"),
            Some(Oscar::Winner)
        );
        assert_eq!(
            from_awards_text("Won 2 Oscars & 1 BAFTA Award"),
            Some(Oscar::Winner)
        );
    }

    #[test]
    fn awards_text_without_an_oscar_is_none() {
        assert_eq!(from_awards_text("Won 1 Oscar Micheaux Award"), None);
        assert_eq!(from_awards_text("Won 1 BAFTA Award"), None);
        assert_eq!(from_awards_text("Nominated for 2 Golden Globes"), None);
        assert_eq!(
            from_awards_text("Won 3 Primetime Emmys. 21 wins & 43 nominations total"),
            None
        );
        assert_eq!(from_awards_text("Won 0 Oscars"), None);
        assert_eq!(from_awards_text("N/A"), None);
        assert_eq!(from_awards_text(""), None);
    }

    #[test]
    fn list_lines_are_valid_unique_and_in_order() {
        let text = include_str!("../assets/oscars.txt");
        let mut prev: Option<u64> = None;
        let mut winners = 0usize;
        let mut nominees = 0usize;
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let (key, oscar) = parse_list_line(trimmed).expect("valid list line");
            if let Some(prev) = prev {
                assert!(key > prev, "ids out of order at {trimmed}");
            }
            prev = Some(key);
            match oscar {
                Oscar::Winner => winners += 1,
                Oscar::Nominee => nominees += 1,
            }
        }
        assert!(winners > 1300, "only {winners} winners");
        assert!(nominees > 3500, "only {nominees} nominees");
    }

    #[test]
    fn list_knows_winners_nominees_and_none() {
        for id in [
            "tt0068646",
            "tt0109830",
            "tt0133093",
            "tt1375666",
            "tt6751668",
            "tt0076759",
            "tt0092099",
            "tt1517268",
            "tt15398776",
            "tt28607951",
        ] {
            assert_eq!(from_list(id), Some(Oscar::Winner), "{id}");
        }
        for id in ["tt0111161", "tt0137523", "tt0050083", "tt0119282"] {
            assert_eq!(from_list(id), Some(Oscar::Nominee), "{id}");
        }
        for id in [
            "tt0050307",
            "tt27367464",
            "",
            "tt",
            "nm0000001",
            "tt99999999999999999999999",
        ] {
            assert_eq!(from_list(id), None, "{id}");
        }
    }

    #[test]
    fn of_prefers_awards_text_then_list_then_id() {
        let mut item = CatalogItem::default();
        item.imdb_id = Some("tt0068646".to_string());
        assert_eq!(of(&item), Some(Oscar::Winner));
        item.oscar_in_awards = Some(Oscar::Nominee);
        assert_eq!(of(&item), Some(Oscar::Nominee));

        let mut text_without_oscar = CatalogItem {
            imdb_id: Some("tt0068646".to_string()),
            ..CatalogItem::default()
        };
        text_without_oscar.oscar_in_awards = from_awards_text("Won 1 BAFTA Award");
        assert_eq!(of(&text_without_oscar), Some(Oscar::Winner));

        let by_id = CatalogItem {
            id: "tt0068646".to_string(),
            ..CatalogItem::default()
        };
        assert_eq!(of(&by_id), Some(Oscar::Winner));

        let invalid_imdb = CatalogItem {
            id: "tt0068646".to_string(),
            imdb_id: Some("nm0000001".to_string()),
            ..CatalogItem::default()
        };
        assert_eq!(of(&invalid_imdb), Some(Oscar::Winner));

        let episode = CatalogItem {
            id: "tt0068646".to_string(),
            imdb_id: Some("tt0068646".to_string()),
            oscar_in_awards: Some(Oscar::Winner),
            episode_of: Some(EpisodeOf {
                series_id: "s".to_string(),
                season: Some(1),
                number: Some(1),
            }),
            ..CatalogItem::default()
        };
        assert_eq!(of(&episode), None);
    }
}
