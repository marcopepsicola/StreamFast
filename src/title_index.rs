use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::cache::{self, CachedCatalogItem};
use crate::types::CatalogItem;

const MAX_TITLES: usize = 5000;
const TRIM_TITLES: usize = 4500;
const MAX_SEARCHES: usize = 200;
const FRESH_FOR: Duration = Duration::from_secs(10 * 60);

/// Lowercase, plain-Latin folding used for matching titles and queries.
pub fn fold(text: &str) -> String {
    let lowered = text.trim().to_lowercase();
    let mut out = String::with_capacity(lowered.len());
    let mut pending_space = false;
    for ch in lowered.chars() {
        if ch.is_whitespace() {
            pending_space = !out.is_empty();
            continue;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        match ch {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => out.push('a'),
            'ç' | 'č' | 'ć' => out.push('c'),
            'è' | 'é' | 'ê' | 'ë' | 'ē' => out.push('e'),
            'ì' | 'í' | 'î' | 'ï' => out.push('i'),
            'ñ' => out.push('n'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => out.push('o'),
            'ù' | 'ú' | 'û' | 'ü' => out.push('u'),
            'ý' | 'ÿ' => out.push('y'),
            'š' => out.push('s'),
            'ž' => out.push('z'),
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            '’' => out.push('\''),
            other => out.push(other),
        }
    }
    out
}

/// Key identifying one owner's title index file; it is only ever hashed.
pub fn owner_key(base_url: &str, uuid: &str, profile_id: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    format!("{base}\n{}\n{}", uuid.trim(), profile_id.trim())
}

struct Entry {
    folded: String,
    item: CatalogItem,
}

struct Search {
    query: String,
    ids: Vec<String>,
    /// When this search was answered in this run; `None` for searches loaded from disk.
    at: Option<Instant>,
}

/// Titles and past searches of one owner, kept in memory for the search page.
#[derive(Default)]
pub struct TitleIndex {
    titles: Vec<Entry>,
    by_id: HashMap<String, usize>,
    searches: Vec<Search>,
    dirty: bool,
}

impl TitleIndex {
    /// Adds or updates titles, skipping episodes and unusable entries.
    pub fn add(&mut self, items: &[CatalogItem]) {
        for item in items {
            let Some(folded) = filter_ok(item) else {
                continue;
            };
            let copy = stored_copy(item);
            if self.upsert(copy, folded) {
                self.dirty = true;
            }
        }
        if self.titles.len() > MAX_TITLES {
            self.trim_oldest();
        }
    }

    /// Adds the titles of another index, leaving searches and the other state alone.
    pub fn absorb(&mut self, other: TitleIndex) {
        let items: Vec<CatalogItem> = other
            .titles
            .into_iter()
            .map(|entry| entry.item)
            .collect();
        self.add(&items);
    }

    /// Titles whose folded name matches the query: prefixes first, then contains.
    pub fn matches(&self, query: &str, limit: usize) -> Vec<CatalogItem> {
        let q = fold(query);
        if q.is_empty() || limit == 0 {
            return Vec::new();
        }
        let mut prefix: Vec<&Entry> = Vec::new();
        let mut contains: Vec<&Entry> = Vec::new();
        for entry in &self.titles {
            if entry.folded.starts_with(&q) {
                prefix.push(entry);
            } else if entry.folded.contains(&q) {
                contains.push(entry);
            }
        }
        prefix.sort_unstable_by(|a, b| compare_entries(a, b));
        contains.sort_unstable_by(|a, b| compare_entries(a, b));
        prefix
            .into_iter()
            .chain(contains)
            .take(limit)
            .map(|entry| entry.item.clone())
            .collect()
    }

    /// Remembers the full id list an answered search gave, by folded query.
    pub fn remember(&mut self, query: &str, ids: Vec<String>, now: Instant) {
        let q = fold(query);
        if let Some(pos) = self.searches.iter().position(|s| s.query == q) {
            let old = self.searches.remove(pos);
            if old.ids != ids {
                self.dirty = true;
            }
            self.searches.push(Search { query: q, ids, at: Some(now) });
        } else {
            self.dirty = true;
            self.searches.push(Search { query: q, ids, at: Some(now) });
        }
        if self.searches.len() > MAX_SEARCHES {
            let excess = self.searches.len() - MAX_SEARCHES;
            self.searches.drain(..excess);
        }
    }

    /// Titles of a remembered search in its order, skipping ids no longer indexed.
    pub fn past(&self, query: &str) -> Option<Vec<CatalogItem>> {
        let q = fold(query);
        let search = self.searches.iter().find(|s| s.query == q)?;
        Some(
            search
                .ids
                .iter()
                .filter_map(|id| {
                    self.by_id
                        .get(id)
                        .and_then(|&pos| self.titles.get(pos))
                        .map(|entry| entry.item.clone())
                })
                .collect(),
        )
    }

    /// True when the search was remembered in this run less than ten minutes ago.
    pub fn is_fresh(&self, query: &str, now: Instant) -> bool {
        let q = fold(query);
        let Some(search) = self.searches.iter().find(|s| s.query == q) else {
            return false;
        };
        match search.at {
            Some(at) => now.saturating_duration_since(at) < FRESH_FOR,
            None => false,
        }
    }

    /// True when a title with this id is indexed.
    pub fn contains_id(&self, id: &str) -> bool {
        self.by_id.contains_key(id)
    }

    /// True when an indexed title has an id in the packed Jellyfin layout.
    pub fn has_packed_id(&self) -> bool {
        self.titles
            .iter()
            .any(|entry| crate::tmdb_titles::is_packed_id(&entry.item.id))
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn len(&self) -> usize {
        self.titles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.titles.is_empty()
    }

    /// Owned copy to be serialized and written by another thread; clears the dirty flag.
    pub fn snapshot(&mut self) -> Snapshot {
        self.dirty = false;
        let titles = self
            .titles
            .iter()
            .map(|entry| {
                let mut item = entry.item.clone();
                scrub_image_urls(&mut item);
                CachedCatalogItem::from(&item)
            })
            .collect();
        let searches = self
            .searches
            .iter()
            .map(|search| CachedSearch {
                query: search.query.clone(),
                ids: search.ids.clone(),
            })
            .collect();
        Snapshot {
            payload: CachedTitleIndex { titles, searches },
        }
    }

    fn upsert(&mut self, mut item: CatalogItem, folded: String) -> bool {
        if let Some(&pos) = self.by_id.get(&item.id) {
            let entry = &mut self.titles[pos];
            if item.poster.is_none() {
                item.poster = entry.item.poster.clone();
            }
            if entry.item != item || entry.folded != folded {
                entry.item = item;
                entry.folded = folded;
                true
            } else {
                false
            }
        } else {
            self.by_id.insert(item.id.clone(), self.titles.len());
            self.titles.push(Entry { folded, item });
            true
        }
    }

    fn trim_oldest(&mut self) {
        let excess = self.titles.len().saturating_sub(TRIM_TITLES);
        if excess > 0 {
            self.titles.drain(..excess);
        }
        self.by_id.clear();
        for (pos, entry) in self.titles.iter().enumerate() {
            self.by_id.insert(entry.item.id.clone(), pos);
        }
    }
}

/// Owned, `Send` copy of the index for writing off the UI thread.
pub struct Snapshot {
    payload: CachedTitleIndex,
}

impl Snapshot {
    /// Serializes and writes this snapshot to `<dir>/titles/<hash_key(owner)>.json`.
    pub fn save_in(&self, dir: &Path, owner: &str) {
        let path = index_path(dir, owner);
        if let Ok(json) = serde_json::to_vec(&self.payload) {
            let _ = cache::write_file_atomic(&path, &json);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedTitleIndex {
    titles: Vec<CachedCatalogItem>,
    searches: Vec<CachedSearch>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedSearch {
    query: String,
    ids: Vec<String>,
}

/// Loads one owner's index; a missing or broken file gives an empty, clean index.
pub fn load_in(dir: &Path, owner: &str) -> TitleIndex {
    let path = index_path(dir, owner);
    let Ok(bytes) = fs::read(&path) else {
        return TitleIndex::default();
    };
    let Ok(payload) = serde_json::from_slice::<CachedTitleIndex>(&bytes) else {
        let _ = fs::remove_file(&path);
        return TitleIndex::default();
    };
    let mut index = TitleIndex::default();
    let mut changed = false;
    for cached in payload.titles {
        let mut item = CatalogItem::from(cached);
        if scrub_image_urls(&mut item) {
            changed = true;
        }
        if let Some(folded) = filter_ok(&item) {
            let copy = stored_copy(&item);
            index.upsert(copy, folded);
        }
    }
    if index.titles.len() > MAX_TITLES {
        index.trim_oldest();
    }
    for search in payload.searches {
        let query = fold(&search.query);
        if let Some(pos) = index.searches.iter().position(|s| s.query == query) {
            index.searches.remove(pos);
        }
        index.searches.push(Search {
            query,
            ids: search.ids,
            at: None,
        });
    }
    if index.searches.len() > MAX_SEARCHES {
        let excess = index.searches.len() - MAX_SEARCHES;
        index.searches.drain(..excess);
    }
    index.dirty = false;
    if changed {
        let snapshot = index.snapshot();
        snapshot.save_in(dir, owner);
    }
    index
}

/// Removes the whole `titles` folder under `dir`.
pub fn clear_in(dir: &Path) {
    let _ = fs::remove_dir_all(dir.join("titles"));
}

fn index_path(dir: &Path, owner: &str) -> PathBuf {
    dir.join("titles")
        .join(format!("{}.json", cache::hash_key(owner)))
}

fn filter_ok(item: &CatalogItem) -> Option<String> {
    if item.episode_of.is_some()
        || item.media_type.eq_ignore_ascii_case("episode")
        || item.id.is_empty()
    {
        return None;
    }
    let folded = fold(&item.name);
    if folded.is_empty() {
        None
    } else {
        Some(folded)
    }
}

fn stored_copy(item: &CatalogItem) -> CatalogItem {
    let mut copy = item.clone();
    copy.poster_rgba = None;
    copy.progress_percent = None;
    copy.resume_position_secs = None;
    copy
}

fn compare_entries(a: &Entry, b: &Entry) -> Ordering {
    a.folded
        .chars()
        .count()
        .cmp(&b.folded.chars().count())
        .then_with(|| a.folded.cmp(&b.folded))
        .then_with(|| a.item.id.cmp(&b.item.id))
}

pub(crate) fn scrub_url(url: Option<String>) -> Option<String> {
    let url = cache::saved_image_url(url)?;
    if has_sensitive_query(&url) || has_userinfo(&url) || is_ratingposterdb(&url) {
        None
    } else {
        Some(url)
    }
}

fn scrub_image_urls(item: &mut CatalogItem) -> bool {
    let mut changed = false;
    let poster = scrub_url(item.poster.clone());
    if poster != item.poster {
        item.poster = poster;
        changed = true;
    }
    let backdrop = scrub_url(item.backdrop.clone());
    if backdrop != item.backdrop {
        item.backdrop = backdrop;
        changed = true;
    }
    let logo = scrub_url(item.logo.clone());
    if logo != item.logo {
        item.logo = logo;
        changed = true;
    }
    let landscape: Vec<String> = item
        .landscape
        .iter()
        .filter_map(|url| scrub_url(Some(url.clone())))
        .collect();
    if landscape != item.landscape {
        item.landscape = landscape;
        changed = true;
    }
    changed
}

fn has_sensitive_query(url: &str) -> bool {
    let head = url.split('#').next().unwrap_or(url);
    let Some((_, query)) = head.split_once('?') else {
        return false;
    };
    const WORDS: [&str; 6] = [
        "key",
        "token",
        "auth",
        "password",
        "secret",
        "ratingposterdb",
    ];
    let decoded = percent_decode(query);
    let lower = decoded.to_ascii_lowercase();
    WORDS.iter().any(|word| lower.contains(word))
}

/// Decodes `%XX` escapes so an encoded address inside a value is searched too.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn authority(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    Some(
        rest.split(|c| c == '/' || c == '?' || c == '#')
            .next()
            .unwrap_or(""),
    )
}

fn has_userinfo(url: &str) -> bool {
    authority(url).map_or(false, |a| a.contains('@'))
}

fn is_ratingposterdb(url: &str) -> bool {
    let Some(a) = authority(url) else {
        return false;
    };
    let host_port = a.rsplit_once('@').map_or(a, |(_, host)| host);
    let host = host_port
        .split(':')
        .next()
        .unwrap_or(host_port)
        .to_ascii_lowercase();
    host == "ratingposterdb.com" || host.ends_with(".ratingposterdb.com")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{EpisodeOf, ImageRgba};
    use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

    static SEQ: AtomicU64 = AtomicU64::new(1);

    fn temp_dir(name: &str) -> PathBuf {
        let base = std::env::var_os("STREAMFAST_TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let d = base.join(format!(
            "sf_title_index_{name}_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, AtomicOrdering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn item(id: &str, name: &str) -> CatalogItem {
        CatalogItem {
            id: id.into(),
            media_type: "movie".into(),
            name: name.into(),
            ..Default::default()
        }
    }

    fn ids(items: &[CatalogItem]) -> Vec<&str> {
        items.iter().map(|t| t.id.as_str()).collect()
    }

    #[test]
    fn owner_key_trims_parts_and_strips_a_trailing_slash() {
        assert_eq!(
            owner_key("  https://base.example/  ", "  uuid-1 ", " profile-1 "),
            "https://base.example\nuuid-1\nprofile-1"
        );
        assert_eq!(
            owner_key("https://base.example", "u", "p"),
            owner_key("https://base.example/", "u", "p")
        );
    }

    #[test]
    fn fold_maps_accents_case_apostrophes_and_whitespace() {
        assert_eq!(fold("  ÀVATAR   ÉLÈVE  "), "avatar eleve");
        assert_eq!(fold("Straße"), "strasse");
        assert_eq!(fold("Cœur Ægir"), "coeur aegir");
        assert_eq!(fold("ČĆŠŽÑÒÓÔÕÖØÙÚÛÜÝŸ"), "ccsznoooooouuuuyy");
        assert_eq!(fold("L’Été"), "l'ete");
        assert_eq!(fold(" \t\n "), "");
        assert_eq!(fold("a\u{00a0}\u{00a0}b"), "a b");
    }

    #[test]
    fn prefix_group_comes_before_contains_group_in_a_fixed_order() {
        let items = vec![
            item("p1", "Alba"),
            item("p2", "Al"),
            item("p3", "Alba"),
            item("c1", "Palma"),
            item("c2", "Sala"),
            item("n1", "Bella"),
        ];
        let mut forward = TitleIndex::default();
        forward.add(&items);
        let mut reversed = TitleIndex::default();
        let mut back = items.clone();
        back.reverse();
        reversed.add(&back);
        let expected = ["p2", "p1", "p3", "c2", "c1"];
        assert_eq!(ids(&forward.matches("AL", 10)), expected);
        assert_eq!(ids(&reversed.matches("al", 10)), expected);
    }

    #[test]
    fn matches_folds_accents_and_case_and_apostrophes() {
        let mut index = TitleIndex::default();
        index.add(&[
            item("e1", "Élève"),
            item("e2", "elephant"),
            item("e3", "L’Été"),
        ]);
        assert_eq!(ids(&index.matches("ELEVE", 10)), ["e1"]);
        assert_eq!(ids(&index.matches("él", 10)), ["e1", "e2"]);
        assert_eq!(ids(&index.matches("l'ete", 10)), ["e3"]);
        assert_eq!(ids(&index.matches("L’ÉTÉ", 10)), ["e3"]);
    }

    #[test]
    fn matches_respects_limit_and_empty_query() {
        let mut index = TitleIndex::default();
        index.add(&[
            item("a1", "Alpha"),
            item("a2", "Alps"),
            item("a3", "Alba"),
            item("a4", "Al"),
        ]);
        assert!(index.matches("", 10).is_empty());
        assert!(index.matches("   ", 10).is_empty());
        assert!(index.matches("al", 0).is_empty());
        assert_eq!(ids(&index.matches("al", 2)), ["a4", "a3"]);
        assert_eq!(ids(&index.matches("al", 3)), ["a4", "a3", "a2"]);
    }

    #[test]
    fn add_updates_in_place_and_keeps_the_old_poster() {
        let mut index = TitleIndex::default();
        let mut first = item("m1", "Old Name");
        first.poster = Some("https://clean.example/old.jpg".into());
        first.description = Some("old".into());
        index.add(&[first]);

        let mut second = item("m1", "New Name");
        second.description = Some("new".into());
        second.progress_percent = Some(50.0);
        second.resume_position_secs = Some(12.0);
        second.poster_rgba = Some(ImageRgba {
            width: 1,
            height: 1,
            pixels: vec![0; 4],
        });
        index.add(&[second]);
        assert_eq!(index.len(), 1);
        let found = index.matches("new", 10);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "New Name");
        assert_eq!(
            found[0].poster.as_deref(),
            Some("https://clean.example/old.jpg")
        );
        assert_eq!(found[0].description.as_deref(), Some("new"));
        assert_eq!(found[0].progress_percent, None);
        assert_eq!(found[0].resume_position_secs, None);
        assert!(found[0].poster_rgba.is_none());
        assert!(index.matches("old", 10).is_empty());

        let mut newer = item("m1", "New Name");
        newer.description = Some("new".into());
        newer.poster = Some("https://clean.example/replaced.jpg".into());
        index.add(&[newer]);
        assert_eq!(
            index.matches("new", 10)[0].poster.as_deref(),
            Some("https://clean.example/replaced.jpg")
        );
    }

    #[test]
    fn add_is_dirty_only_when_something_changed() {
        let mut index = TitleIndex::default();
        assert!(!index.is_dirty());
        let first = item("m1", "Title One");
        index.add(&[first.clone()]);
        assert!(index.is_dirty());
        let _ = index.snapshot();
        assert!(!index.is_dirty());
        index.add(&[first.clone()]);
        assert!(!index.is_dirty());
        let mut changed = first;
        changed.description = Some("changed".into());
        index.add(&[changed]);
        assert!(index.is_dirty());
        let _ = index.snapshot();
        assert!(!index.is_dirty());
        let mut ep = item("e1", "Pilot");
        ep.episode_of = Some(EpisodeOf {
            series_id: "s1".into(),
            season: Some(1),
            number: Some(1),
        });
        index.add(&[ep]);
        assert!(!index.is_dirty());
        assert_eq!(index.len(), 1);
    }

    #[test]
    fn add_skips_episodes_and_items_without_id_or_name() {
        let mut index = TitleIndex::default();
        assert!(index.is_empty());
        assert_eq!(index.len(), 0);
        let mut by_flag = item("m1", "Episode By Flag");
        by_flag.episode_of = Some(EpisodeOf {
            series_id: "s".into(),
            season: None,
            number: None,
        });
        let mut upper = item("m2", "Episode Upper");
        upper.media_type = "Episode".into();
        let mut lower = item("m3", "Episode Lower");
        lower.media_type = "episode".into();
        let no_id = item("", "No Id");
        let no_name = item("m4", "   ");
        let good = item("m5", "Kept");
        index.add(&[by_flag, upper, lower, no_id, no_name, good]);
        assert_eq!(index.len(), 1);
        assert!(!index.is_empty());
        assert_eq!(ids(&index.matches("kept", 10)), ["m5"]);
    }

    #[test]
    fn add_cap_drops_the_oldest_arrivals_to_4500() {
        let mut index = TitleIndex::default();
        let batch: Vec<CatalogItem> = (0..5000)
            .map(|i| item(&format!("id-{i}"), &format!("Title {i:04}")))
            .collect();
        index.add(&batch);
        assert_eq!(index.len(), 5000);
        index.add(&[item("id-5000", "Title 5000")]);
        assert_eq!(index.len(), 4500);
        assert!(index.matches("title 0000", 10).is_empty());
        assert!(index.matches("title 0500", 10).is_empty());
        assert_eq!(ids(&index.matches("title 0501", 10)), ["id-501"]);
        assert_eq!(ids(&index.matches("title 4999", 10)), ["id-4999"]);
        assert_eq!(ids(&index.matches("title 5000", 10)), ["id-5000"]);
        index.add(&[item("id-5001", "Title 5001")]);
        assert_eq!(index.len(), 4501);
    }

    #[test]
    fn remembered_search_keeps_order_and_is_fresh_for_ten_minutes() {
        let mut index = TitleIndex::default();
        index.add(&[item("a", "Alpha"), item("b", "Beta"), item("c", "Gamma")]);
        let t0 = Instant::now();
        index.remember("Avatar", vec!["c".into(), "a".into()], t0);
        assert_eq!(ids(&index.past("AVATAR").unwrap()), ["c", "a"]);
        assert!(index.past("never").is_none());
        assert!(index.is_fresh("avatar", t0 + Duration::from_secs(599)));
        assert!(index.is_fresh("avatar", t0));
        assert!(!index.is_fresh("avatar", t0 + Duration::from_secs(600)));
        assert!(!index.is_fresh("never", t0));
        index.remember("ghosts", vec!["c".into(), "ghost".into(), "a".into()], t0);
        assert_eq!(ids(&index.past("ghosts").unwrap()), ["c", "a"]);
    }

    #[test]
    fn remembering_is_dirty_only_when_ids_changed_or_new() {
        let mut index = TitleIndex::default();
        index.add(&[item("a", "Alpha")]);
        let now = Instant::now();
        let _ = index.snapshot();
        assert!(!index.is_dirty());
        index.remember("q", vec!["a".into()], now);
        assert!(index.is_dirty());
        let _ = index.snapshot();
        assert!(!index.is_dirty());
        index.remember("Q", vec!["a".into()], now);
        assert!(!index.is_dirty());
        index.remember("q", vec!["missing".into()], now);
        assert!(index.is_dirty());
    }

    #[test]
    fn remembered_search_replaces_and_caps_at_200() {
        let mut index = TitleIndex::default();
        let t0 = Instant::now();
        index.remember("first", Vec::new(), t0);
        index.remember("second", Vec::new(), t0);
        index.remember("first", Vec::new(), t0);
        for i in 0..199 {
            index.remember(&format!("q{i}"), Vec::new(), t0);
        }
        assert!(index.past("first").is_some());
        assert!(index.past("q0").is_some());
        assert!(index.past("q198").is_some());
        assert!(index.past("second").is_none());
    }

    #[test]
    fn save_and_load_round_trips_titles_and_searches() {
        let dir = temp_dir("round_trip");
        let owner = owner_key("https://base.example", "uuid-1", "profile-1");
        let mut index = TitleIndex::default();
        let mut rich = item("m1", "Élève Rich");
        rich.media_type = "series".into();
        rich.poster = Some("https://clean.example/poster.jpg".into());
        rich.backdrop = Some("https://clean.example/back.jpg".into());
        rich.logo = Some("https://clean.example/logo.png".into());
        rich.landscape = vec![
            "https://clean.example/land1.jpg".into(),
            "https://clean.example/land2.jpg".into(),
        ];
        rich.poster_shape = Some("landscape".into());
        rich.description = Some("desc".into());
        rich.release_info = Some("2024".into());
        rich.imdb_rating = Some("8.1".into());
        rich.imdb_id = Some("tt1".into());
        rich.tmdb_id = Some("27".into());
        rich.genres = vec!["Drama".into()];
        rich.cast = vec!["Ada".into()];
        rich.release_date = Some("2026-12-01".into());
        rich.directors = vec!["Ada Director".into(), "Bo".into()];
        rich.series_ended = true;
        index.add(&[rich, item("m2", "Second")]);
        let now = Instant::now();
        index.remember("élève", vec!["m2".into(), "m1".into()], now);
        let snapshot = index.snapshot();
        assert!(!index.is_dirty());
        snapshot.save_in(&dir, &owner);

        let loaded = load_in(&dir, &owner);
        assert!(!loaded.is_dirty());
        assert_eq!(loaded.len(), 2);
        let found = loaded.matches("ELEVE", 10);
        assert_eq!(ids(&found), ["m1"]);
        let got = &found[0];
        assert_eq!(got.name, "Élève Rich");
        assert_eq!(got.media_type, "series");
        assert_eq!(
            got.poster.as_deref(),
            Some("https://clean.example/poster.jpg")
        );
        assert_eq!(got.backdrop.as_deref(), Some("https://clean.example/back.jpg"));
        assert_eq!(got.logo.as_deref(), Some("https://clean.example/logo.png"));
        assert_eq!(
            got.landscape,
            vec![
                "https://clean.example/land1.jpg".to_string(),
                "https://clean.example/land2.jpg".to_string()
            ]
        );
        assert_eq!(got.poster_shape.as_deref(), Some("landscape"));
        assert_eq!(got.description.as_deref(), Some("desc"));
        assert_eq!(got.release_info.as_deref(), Some("2024"));
        assert_eq!(got.imdb_rating.as_deref(), Some("8.1"));
        assert_eq!(got.imdb_id.as_deref(), Some("tt1"));
        assert_eq!(got.tmdb_id.as_deref(), Some("27"));
        assert_eq!(got.genres, vec!["Drama".to_string()]);
        assert_eq!(got.cast, vec!["Ada".to_string()]);
        assert_eq!(got.release_date.as_deref(), Some("2026-12-01"));
        assert_eq!(
            got.directors,
            vec!["Ada Director".to_string(), "Bo".to_string()]
        );
        assert!(got.series_ended);
        assert!(got.poster_rgba.is_none());
        assert!(got.resume_position_secs.is_none());
        assert_eq!(got.progress_percent, None);

        let search = loaded.past("Élève").expect("search remembered");
        assert_eq!(ids(&search), ["m2", "m1"]);
        assert_eq!(search[0].name, "Second");
        assert!(!loaded.is_fresh("élève", now), "loaded search is not fresh");
        assert!(!loaded.is_fresh("élève", Instant::now()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_owners_never_see_each_other_titles() {
        let dir = temp_dir("two_owners");
        let alice = owner_key("https://a.example", "uuid-a", "profile-a");
        let bob = owner_key("https://b.example", "uuid-b", "profile-b");
        let mut a = TitleIndex::default();
        a.add(&[item("a1", "Alice Title")]);
        let snap = a.snapshot();
        snap.save_in(&dir, &alice);
        let mut b = TitleIndex::default();
        b.add(&[item("b1", "Bob Title")]);
        let snap = b.snapshot();
        snap.save_in(&dir, &bob);

        let loaded_a = load_in(&dir, &alice);
        assert_eq!(loaded_a.len(), 1);
        assert_eq!(ids(&loaded_a.matches("title", 10)), ["a1"]);
        let loaded_b = load_in(&dir, &bob);
        assert_eq!(loaded_b.len(), 1);
        assert_eq!(ids(&loaded_b.matches("title", 10)), ["b1"]);
        let loaded_c = load_in(&dir, &owner_key("https://c.example", "uuid-c", "profile-c"));
        assert!(loaded_c.is_empty());

        clear_in(&dir);
        assert!(!dir.join("titles").exists());
        assert!(load_in(&dir, &alice).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_file_has_no_secret_addresses_and_no_owner_parts() {
        let dir = temp_dir("no_secrets");
        let owner = owner_key(
            "https://ssh.example-secret-host",
            "uuid-secret-9",
            "profile-secret-7",
        );
        let mut index = TitleIndex::default();

        let mut clean = item("clean", "Clean One");
        clean.poster = Some("https://clean.example/poster.jpg".into());
        clean.backdrop = Some("https://cdn.example/b.jpg?token=SECRET_TOK".into());
        clean.logo = Some("https://cdn.example/l.png?Password=SECRET_PW".into());
        clean.landscape = vec![
            "https://cdn.example/land.jpg?auth=SECRET_AUTH".into(),
            "https://cdn.example/land2.jpg?mySecretParam=SECRET_VAL".into(),
            "https://user:pass@cdn.example/l3.jpg".into(),
            "https://ratingposterdb.com/p/abc.jpg".into(),
            "https://cdn.ratingposterdb.com/x.jpg".into(),
            "https://RATINGPOSTERDB.COM/y.jpg".into(),
        ];

        let mut query_key = item("qkey", "Query Key");
        query_key.poster = Some("https://cdn.example/p.jpg?X-Api-Key=SECRET_KEY".into());
        query_key.backdrop = Some("https://cdn.example/b.jpg?api_key=SECRET_APIKEY".into());

        let mut userinfo = item("userinfo", "User Info");
        userinfo.poster = Some("https://bob:secretpw@img.example/p.jpg".into());

        let mut rating = item("rating", "Rating Host");
        rating.poster = Some("https://ratingposterdb.com/poster/abc.jpg".into());
        rating.logo = Some("https://cdn.ratingposterdb.com/l.png".into());
        rating.backdrop = Some("https://RATINGPOSTERDB.COM/x.jpg".into());
        rating.landscape = vec!["https://sub.ratingposterdb.com/y.jpg".into()];

        let mut jellyfin = item("jelly", "Jellyfin Key");
        jellyfin.poster =
            Some("http://h/jellyfin/Items/m1/Images/Primary?tag=t&api_key=SECRET_JF".into());

        index.add(&[clean, query_key, userinfo, rating, jellyfin]);
        let snapshot = index.snapshot();
        snapshot.save_in(&dir, &owner);

        let path = dir
            .join("titles")
            .join(format!("{}.json", cache::hash_key(&owner)));
        let raw = fs::read_to_string(&path).expect("title index file");
        assert!(
            raw.contains("https://clean.example/poster.jpg"),
            "clean poster missing: {raw}"
        );
        let lower = raw.to_ascii_lowercase();
        for marker in [
            "secret",
            "token",
            "auth",
            "password",
            "ratingposterdb",
            "user:pass",
            "api_key",
            "apikey",
            "api-key",
            "key=",
        ] {
            assert!(!lower.contains(marker), "leaked '{marker}' in {raw}");
        }
        for part in ["ssh.example-secret-host", "uuid-secret-9", "profile-secret-7"] {
            assert!(!raw.contains(part), "owner part '{part}' leaked in {raw}");
        }
        for token in [
            "SECRET_TOK",
            "SECRET_PW",
            "SECRET_AUTH",
            "SECRET_VAL",
            "SECRET_KEY",
            "SECRET_APIKEY",
            "SECRET_JF",
            "secretpw",
        ] {
            assert!(!raw.contains(token), "leaked token '{token}' in {raw}");
        }

        let loaded = load_in(&dir, &owner);
        assert_eq!(loaded.len(), 5, "titles survive dropped addresses");
        let found = loaded.matches("clean one", 10);
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].poster.as_deref(),
            Some("https://clean.example/poster.jpg")
        );
        assert_eq!(found[0].backdrop, None);
        assert_eq!(found[0].logo, None);
        assert!(found[0].landscape.is_empty());
        let jelly = loaded.matches("jellyfin key", 10);
        assert_eq!(
            jelly[0].poster.as_deref(),
            Some("http://h/jellyfin/Items/m1/Images/Primary?tag=t")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_file_gives_empty_index_and_is_deleted() {
        let dir = temp_dir("broken");
        let owner = owner_key("https://base.example", "uuid-1", "profile-1");
        let empty = load_in(&dir, &owner);
        assert!(empty.is_empty());
        assert!(!empty.is_dirty());

        let titles_dir = dir.join("titles");
        fs::create_dir_all(&titles_dir).unwrap();
        let path = titles_dir.join(format!("{}.json", cache::hash_key(&owner)));
        fs::write(&path, b"{ not valid json").unwrap();
        let loaded = load_in(&dir, &owner);
        assert!(loaded.is_empty());
        assert!(!loaded.is_dirty());
        assert!(!path.exists(), "broken file is deleted");

        fs::write(&path, br#"{"titles": "wrong shape", "searches": []}"#).unwrap();
        let loaded = load_in(&dir, &owner);
        assert!(loaded.is_empty());
        assert!(!path.exists(), "wrong shape file is deleted");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sensitive_query_words_are_found_in_values_and_encoded_addresses() {
        for url in [
            "https://cdn.example/p.jpg?url=https://other.example/x.jpg?token=abc",
            "https://cdn.example/p.jpg?url=https%3A%2F%2Fother.example%2Fx.jpg%3Fapi_key%3Dabc",
            "https://cdn.example/p.jpg?tag=secret-value",
            "https://cdn.example/p.jpg?X-Api-Key=abc",
            "https://cdn.example/p.jpg?%74oken=abc",
            "https://cdn.example/p.jpg?fallback=https://ratingposterdb.com/x.jpg",
            "https://cdn.example/p.jpg?host=ratingposterdb",
        ] {
            assert!(has_sensitive_query(url), "missed {url}");
        }
        for url in [
            "https://cdn.example/p.jpg",
            "https://cdn.example/p.jpg?w=300&h=450",
            "https://cdn.example/p.jpg?url=https://other.example/x.jpg%3Fwidth%3D300",
        ] {
            assert!(!has_sensitive_query(url), "false positive {url}");
        }
        let scrubbed = scrub_url(Some(
            "https://cdn.example/p.jpg?url=https%3A%2F%2Fother.example%2Fx.jpg%3Ftoken%3Dabc"
                .into(),
        ));
        assert!(scrubbed.is_none(), "encoded token address kept");
    }

    #[test]
    fn absorb_adds_titles_only() {
        let mut other = TitleIndex::default();
        other.add(&[item("a1", "Alpha"), item("a2", "Alps")]);
        other.remember("alpha", vec!["a1".into()], Instant::now());
        let mut target = TitleIndex::default();
        target.add(&[item("t1", "Target")]);
        target.absorb(other);
        assert_eq!(ids(&target.matches("target", 10)), ["t1"]);
        assert_eq!(ids(&target.matches("alps", 10)), ["a2"]);
        assert_eq!(ids(&target.matches("alpha", 10)), ["a1"]);
        assert!(target.past("alpha").is_none());
        assert!(target.is_dirty());
    }

    #[test]
    fn snapshot_is_send() {
        fn assert_send<T: Send>() {}
        assert_send::<Snapshot>();
    }

    #[test]
    #[ignore]
    fn speed_title_index() {
        let mut index = TitleIndex::default();
        let items: Vec<CatalogItem> = (0..5000)
            .map(|i| {
                let mut it = item(&format!("id-{i}"), &format!("Title {i} alpha beta"));
                it.description = Some("d".repeat(300));
                it.poster = Some(format!("https://clean.example/poster{i}.jpg"));
                it
            })
            .collect();
        index.add(&items);

        let t = Instant::now();
        let found = index.matches("a", 120);
        let matches_ms = t.elapsed().as_secs_f64() * 1000.0;

        let t = Instant::now();
        let snapshot = index.snapshot();
        let snapshot_ms = t.elapsed().as_secs_f64() * 1000.0;

        let dir = temp_dir("speed");
        let owner = owner_key("https://speed.example", "speed-uuid", "speed-profile");
        let t = Instant::now();
        snapshot.save_in(&dir, &owner);
        let save_ms = t.elapsed().as_secs_f64() * 1000.0;

        let t = Instant::now();
        let loaded = load_in(&dir, &owner);
        let load_ms = t.elapsed().as_secs_f64() * 1000.0;

        println!(
            "speed_title_index: matches(\"a\", 120) = {matches_ms:.2} ms, snapshot() = {snapshot_ms:.2} ms, save_in = {save_ms:.2} ms, load_in = {load_ms:.2} ms (matched {}, loaded {})",
            found.len(),
            loaded.len()
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
