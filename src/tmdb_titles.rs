use std::collections::HashMap;
use std::fmt;
use std::sync::{mpsc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::aiostreams::percent_encode;
use crate::tmdb_search::{valid_file_path, valid_imdb_id, valid_tmdb_id, Fetched, TmdbClient};
use crate::types::{CatalogItem, TmdbFilters};

const MAX_REMEMBERED: usize = 2000;
const MAX_DETAILS_OPEN: usize = 6;

/// Builds the id AIOStreams opens a title by: plain IMDb for Stremio, or the
/// 16-byte packed id AIOStreams reads (`packages/core/src/jellyfin/ids.ts`,
/// `tryPack`, read at v2.39.4) for Jellyfin.
pub fn title_id(jellyfin: bool, series: bool, imdb_id: &str) -> Option<String> {
    if !valid_imdb_id(imdb_id) {
        return None;
    }
    let number: u64 = imdb_id[2..].parse().ok()?;
    if number > (1u64 << 48) - 1 || format!("tt{number:07}") != imdb_id {
        return None;
    }
    if !jellyfin {
        return Some(imdb_id.to_string());
    }
    let mut bytes = [0u8; 16];
    bytes[0] = 0xa1;
    bytes[1] = if series { 0x21 } else { 0x11 };
    bytes[2] = if series { 2 } else { 1 };
    // Six bytes of the number, big endian, at indexes 3..9.
    for i in 0..6 {
        bytes[8 - i] = ((number >> (8 * i)) & 0xff) as u8;
    }
    for byte in &mut bytes[9..13] {
        *byte = 0xff;
    }
    use std::fmt::Write as _;
    let mut out = String::with_capacity(32);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    Some(out)
}

/// True for a 32-character lowercase hex packed Jellyfin id.
pub fn is_packed_id(id: &str) -> bool {
    id.len() == 32
        && id.starts_with("a1")
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// True when the two items name the same title: equal ids, or both series or
/// both not, sharing a non-empty IMDb or TMDB id.
pub fn same_title(a: &CatalogItem, b: &CatalogItem) -> bool {
    if a.id == b.id {
        return true;
    }
    let a_series = a.media_type.eq_ignore_ascii_case("series");
    let b_series = b.media_type.eq_ignore_ascii_case("series");
    if a_series != b_series {
        return false;
    }
    let shared = |x: &Option<String>, y: &Option<String>| match (x.as_deref(), y.as_deref()) {
        (Some(x), Some(y)) => !x.is_empty() && x == y,
        _ => false,
    };
    shared(&a.imdb_id, &b.imdb_id) || shared(&a.tmdb_id, &b.tmdb_id)
}

/// Today in UTC as YYYY-MM-DD.
pub fn today() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    date_from_days((secs / 86_400) as i64)
}

pub(crate) fn date_from_days(days: i64) -> String {
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

// Days since 1970-01-01 to civil date, Howard Hinnant's civil-from-days.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = if month <= 2 { year + 1 } else { year };
    (year, month, day)
}

// Civil date to days since 1970-01-01, Howard Hinnant's days-from-civil.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let mut y = year;
    let m = month as i64;
    let d = day as i64;
    if m <= 2 {
        y -= 1;
    }
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Whole days from `earlier` to `later`; each text starts with a YYYY-MM-DD date.
/// Returns `None` unless both are valid calendar dates.
pub(crate) fn days_between(earlier: &str, later: &str) -> Option<i64> {
    let earlier = parse_date_days(earlier)?;
    let later = parse_date_days(later)?;
    Some(later - earlier)
}

fn parse_date_days(s: &str) -> Option<i64> {
    let head = s.get(..10)?;
    if !valid_date(head) {
        return None;
    }
    let year: i64 = head[0..4].parse().ok()?;
    let month: u32 = head[5..7].parse().ok()?;
    let day: u32 = head[8..10].parse().ok()?;
    let days = days_from_civil(year, month, day);
    if civil_from_days(days) != (year, month, day) {
        return None;
    }
    Some(days)
}

fn valid_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b[..4].iter().all(|c| c.is_ascii_digit())
        && b[5..7].iter().all(|c| c.is_ascii_digit())
        && b[8..].iter().all(|c| c.is_ascii_digit())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Details {
    imdb_id: Option<String>,
    released_in_italy: Option<bool>,
}

/// Details remembered per `(series, tmdb_id)` while StreamFast runs.
pub struct TitleSearch {
    details: Mutex<HashMap<(bool, String), Details>>,
}

impl TitleSearch {
    pub fn new() -> Self {
        Self {
            details: Mutex::new(HashMap::new()),
        }
    }

    fn get(&self, key: &(bool, String)) -> Option<Details> {
        self.details
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .cloned()
    }

    fn remember(&self, key: (bool, String), details: Details) {
        let mut map = self.details.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() >= MAX_REMEMBERED && !map.contains_key(&key) {
            map.clear();
        }
        map.insert(key, details);
    }

    /// Finds titles matching `query` on TMDB, filters them and reports them
    /// through `on_item` in TMDB's order.
    pub fn find_each(
        &self,
        client: &TmdbClient,
        query: &str,
        jellyfin: bool,
        filters: &TmdbFilters,
        today: &str,
        wanted: &(dyn Fn() -> bool + Sync),
        on_item: &(dyn Fn(CatalogItem) + Sync),
    ) -> SearchEnd {
        if !wanted() {
            return SearchEnd::Replaced;
        }
        let path = format!(
            "/3/search/multi?query={}&include_adult=false&language=it-IT&page=1",
            percent_encode(query)
        );
        let body = match client.get_json(&path) {
            Fetched::Body(body) => body,
            Fetched::Limited(d) => return SearchEnd::Limited(d),
            Fetched::Rejected => return SearchEnd::Rejected,
            Fetched::Failed | Fetched::Missing => return SearchEnd::Failed,
        };
        if !wanted() {
            return SearchEnd::Replaced;
        }
        let Some(list) = body.get("results").and_then(Value::as_array) else {
            return SearchEnd::Failed;
        };

        let mut candidates = Vec::new();
        let mut slots = Vec::new();
        for raw in list {
            let Some(candidate) = search_candidate(raw, filters, today) else {
                continue;
            };
            let key = (candidate.series, candidate.tmdb_id.clone());
            let slot = match self.get(&key) {
                Some(details) => Slot::Settled(Some(details)),
                None => Slot::Asking,
            };
            candidates.push(candidate);
            slots.push(slot);
        }

        let images = client.images_host();
        let mut next = 0usize;
        if let Some(stop) = flush_prefix(
            &mut slots,
            &mut next,
            &candidates,
            jellyfin,
            filters,
            images,
            wanted,
            on_item,
        ) {
            return stop;
        }

        let ask_indices: Vec<usize> = slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| matches!(slot, Slot::Asking).then_some(index))
            .collect();
        if ask_indices.is_empty() {
            return SearchEnd::Done;
        }

        let pool = Pool::new();
        let (tx, rx) = mpsc::channel::<(usize, AskOutcome)>();
        let mut end: Option<SearchEnd> = None;
        std::thread::scope(|scope| {
            for &index in &ask_indices {
                let tx = tx.clone();
                let pool = &pool;
                let candidate = &candidates[index];
                let searching = self;
                scope.spawn(move || {
                    let outcome = run_ask(searching, client, candidate, wanted, pool);
                    let _ = tx.send((index, outcome));
                });
            }
            drop(tx);

            let mut remaining = ask_indices.len();
            while remaining > 0 {
                let Ok((index, outcome)) = rx.recv() else {
                    break;
                };
                remaining -= 1;
                match outcome {
                    AskOutcome::Details(details) => {
                        if matches!(slots[index], Slot::Asking) {
                            slots[index] = Slot::Settled(Some(details));
                        }
                    }
                    AskOutcome::Skipped => {
                        if matches!(slots[index], Slot::Asking) {
                            slots[index] = Slot::Settled(None);
                        }
                    }
                    AskOutcome::NotStarted | AskOutcome::Limited(_) | AskOutcome::Rejected => {
                        end = Some(pool.stop_reason().unwrap_or(match outcome {
                            AskOutcome::NotStarted => SearchEnd::Replaced,
                            AskOutcome::Limited(d) => SearchEnd::Limited(d),
                            AskOutcome::Rejected => SearchEnd::Rejected,
                            _ => SearchEnd::Replaced,
                        }));
                    }
                }
                if end.is_none() {
                    end = pool.stop_reason();
                }
                if end.is_none() {
                    end = flush_prefix(
                        &mut slots,
                        &mut next,
                        &candidates,
                        jellyfin,
                        filters,
                        images,
                        wanted,
                        on_item,
                    );
                }
                if let Some(stop) = &end {
                    pool.stop(stop.clone());
                    break;
                }
            }
        });

        match end {
            Some(stop) => stop,
            None => SearchEnd::Done,
        }
    }
}

impl Default for TitleSearch {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for TitleSearch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TitleSearch(..)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchEnd {
    Done,
    Replaced,
    Limited(Duration),
    Rejected,
    Failed,
}

struct Candidate {
    raw: Value,
    series: bool,
    tmdb_id: String,
}

enum Slot {
    Asking,
    Settled(Option<Details>),
}

fn search_candidate(raw: &Value, filters: &TmdbFilters, today: &str) -> Option<Candidate> {
    let media_type = raw.get("media_type").and_then(Value::as_str)?;
    let series = match media_type {
        "movie" => false,
        "tv" => true,
        _ => return None,
    };
    if raw.get("adult").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let name_key = if series { "name" } else { "title" };
    let name = raw.get(name_key).and_then(Value::as_str)?;
    if name.is_empty() {
        return None;
    }
    let tmdb_id = raw.get("id").and_then(id_to_string)?;
    if !valid_tmdb_id(&tmdb_id) {
        return None;
    }
    if let Some(lang) = raw.get("original_language").and_then(Value::as_str) {
        if filters
            .excluded_languages
            .iter()
            .any(|code| code.eq_ignore_ascii_case(lang))
        {
            return None;
        }
    }
    let check_votes = filters.min_votes > 0;
    let check_popularity = filters.min_popularity > 0;
    if check_votes || check_popularity {
        let votes = raw
            .get("vote_count")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let popularity = raw
            .get("popularity")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let reaches_votes = check_votes && votes >= f64::from(filters.min_votes);
        let reaches_popularity =
            check_popularity && popularity >= f64::from(filters.min_popularity);
        if !reaches_votes && !reaches_popularity {
            return None;
        }
    }
    if filters.min_rating_tenths > 0 {
        let rating = raw
            .get("vote_average")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        if rating < f64::from(filters.min_rating_tenths) / 10.0 {
            return None;
        }
    }
    let date_key = if series { "first_air_date" } else { "release_date" };
    if filters.year_from.is_some() || filters.year_to.is_some() {
        let date = raw.get(date_key).and_then(Value::as_str).unwrap_or("");
        if !valid_date(date) {
            return None;
        }
        let year: u16 = date[..4].parse().ok()?;
        if filters.year_from.is_some_and(|from| year < from)
            || filters.year_to.is_some_and(|to| year > to)
        {
            return None;
        }
    }
    if !filters.excluded_genres.is_empty() {
        if let Some(genres) = raw.get("genre_ids").and_then(Value::as_array) {
            if genres.iter().any(|g| {
                g.as_u64()
                    .is_some_and(|id| filters.excluded_genres.contains(&(id as u32)))
            }) {
                return None;
            }
        }
    }
    if filters.unreleased {
        let date = raw.get(date_key).and_then(Value::as_str).unwrap_or("");
        if !valid_date(date) || date > today {
            return None;
        }
    }
    Some(Candidate {
        raw: raw.clone(),
        series,
        tmdb_id,
    })
}

fn id_to_string(value: &Value) -> Option<String> {
    match value {
        Value::Number(n) => n.as_u64().map(|v| v.to_string()),
        Value::String(s) => Some(s.clone()),
        _ => None,
    }
}

fn details_from_body(body: &Value, fallback_lang: Option<&str>, series: bool) -> Details {
    let external = body
        .get("external_ids")
        .and_then(|e| e.get("imdb_id"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let top = if series {
        None
    } else {
        body.get("imdb_id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    };
    let imdb_id = external.or(top).map(str::to_string);
    let released_in_italy = if series {
        None
    } else {
        let lang = body
            .get("original_language")
            .and_then(Value::as_str)
            .or(fallback_lang);
        Some(released_in_italy(body, lang))
    };
    Details {
        imdb_id,
        released_in_italy,
    }
}

fn released_in_italy(body: &Value, original_language: Option<&str>) -> bool {
    let Some(results) = body
        .get("release_dates")
        .and_then(|r| r.get("results"))
        .and_then(Value::as_array)
    else {
        return true;
    };
    if results.is_empty() {
        return true;
    }
    if results
        .iter()
        .any(|entry| entry.get("iso_3166_1").and_then(Value::as_str) == Some("IT"))
    {
        return true;
    }
    original_language.is_some_and(|l| l.eq_ignore_ascii_case("it"))
}

fn build_item(
    candidate: &Candidate,
    details: &Details,
    jellyfin: bool,
    filters: &TmdbFilters,
    images: &str,
) -> Option<CatalogItem> {
    if filters.never_in_italy && !candidate.series && details.released_in_italy == Some(false) {
        return None;
    }
    let imdb = details.imdb_id.as_deref()?;
    let id = title_id(jellyfin, candidate.series, imdb)?;
    let raw = &candidate.raw;
    let name_key = if candidate.series { "name" } else { "title" };
    let name = raw.get(name_key).and_then(Value::as_str)?;
    let overview = raw.get("overview").and_then(Value::as_str);
    let description = overview.filter(|s| !s.is_empty()).map(str::to_string);
    let date_key = if candidate.series {
        "first_air_date"
    } else {
        "release_date"
    };
    let date = raw.get(date_key).and_then(Value::as_str);
    let release_info = date.filter(|d| valid_date(d)).map(|d| d[..4].to_string());
    let images = images.trim_end_matches('/');
    let poster_path = raw
        .get("poster_path")
        .and_then(Value::as_str)
        .filter(|p| valid_file_path(p));
    let backdrop_path = raw
        .get("backdrop_path")
        .and_then(Value::as_str)
        .filter(|p| valid_file_path(p));
    let poster = poster_path.map(|p| format!("{images}/t/p/w342{p}"));
    let backdrop = backdrop_path.map(|p| format!("{images}/t/p/w1280{p}"));
    let landscape = backdrop_path
        .map(|p| vec![format!("{images}/t/p/w780{p}")])
        .unwrap_or_default();
    Some(CatalogItem {
        id,
        media_type: if candidate.series { "series" } else { "movie" }.to_string(),
        name: name.to_string(),
        poster,
        backdrop,
        landscape,
        poster_shape: Some("poster".to_string()),
        description,
        release_info,
        imdb_rating: None,
        imdb_id: Some(imdb.to_string()),
        tmdb_id: Some(candidate.tmdb_id.clone()),
        ..Default::default()
    })
}

#[allow(clippy::too_many_arguments)]
fn flush_prefix(
    slots: &mut [Slot],
    next: &mut usize,
    candidates: &[Candidate],
    jellyfin: bool,
    filters: &TmdbFilters,
    images: &str,
    wanted: &(dyn Fn() -> bool + Sync),
    on_item: &(dyn Fn(CatalogItem) + Sync),
) -> Option<SearchEnd> {
    while *next < slots.len() {
        if !wanted() {
            return Some(SearchEnd::Replaced);
        }
        match &slots[*next] {
            Slot::Asking => break,
            Slot::Settled(None) => {
                *next += 1;
            }
            Slot::Settled(Some(details)) => {
                let item = build_item(
                    &candidates[*next],
                    details,
                    jellyfin,
                    filters,
                    images,
                );
                if let Some(item) = item {
                    if !wanted() {
                        return Some(SearchEnd::Replaced);
                    }
                    on_item(item);
                }
                *next += 1;
            }
        }
    }
    None
}

enum AskOutcome {
    Details(Details),
    Skipped,
    NotStarted,
    Limited(Duration),
    Rejected,
}

struct Pool {
    state: Mutex<PoolState>,
    cond: Condvar,
}

struct PoolState {
    active: usize,
    stop: Option<SearchEnd>,
}

impl Pool {
    fn new() -> Self {
        Self {
            state: Mutex::new(PoolState {
                active: 0,
                stop: None,
            }),
            cond: Condvar::new(),
        }
    }

    fn stop_reason(&self) -> Option<SearchEnd> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stop
            .clone()
    }

    fn stop(&self, reason: SearchEnd) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.stop.is_none() {
            state.stop = Some(reason);
        }
        drop(state);
        self.cond.notify_all();
    }
}

fn run_ask(
    searching: &TitleSearch,
    client: &TmdbClient,
    candidate: &Candidate,
    wanted: &(dyn Fn() -> bool + Sync),
    pool: &Pool,
) -> AskOutcome {
    {
        let mut state = pool.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if state.stop.is_some() {
                return AskOutcome::NotStarted;
            }
            if !wanted() {
                state.stop = Some(SearchEnd::Replaced);
                drop(state);
                pool.cond.notify_all();
                return AskOutcome::NotStarted;
            }
            if state.active < MAX_DETAILS_OPEN {
                state.active += 1;
                break;
            }
            state = pool.cond.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }
    let path = if candidate.series {
        format!(
            "/3/tv/{}?append_to_response=external_ids",
            candidate.tmdb_id
        )
    } else {
        format!(
            "/3/movie/{}?append_to_response=external_ids,release_dates",
            candidate.tmdb_id
        )
    };
    let fetched = client.get_json(&path);
    let outcome = match fetched {
        Fetched::Body(body) => {
            let fallback = candidate
                .raw
                .get("original_language")
                .and_then(Value::as_str);
            let details = details_from_body(&body, fallback, candidate.series);
            searching.remember((candidate.series, candidate.tmdb_id.clone()), details.clone());
            AskOutcome::Details(details)
        }
        Fetched::Limited(d) => AskOutcome::Limited(d),
        Fetched::Rejected => AskOutcome::Rejected,
        Fetched::Failed | Fetched::Missing => AskOutcome::Skipped,
    };
    {
        let mut state = pool.state.lock().unwrap_or_else(|e| e.into_inner());
        state.active -= 1;
        match &outcome {
            AskOutcome::Limited(d) => {
                if state.stop.is_none() {
                    state.stop = Some(SearchEnd::Limited(*d));
                }
            }
            AskOutcome::Rejected => {
                if state.stop.is_none() {
                    state.stop = Some(SearchEnd::Rejected);
                }
            }
            _ => {}
        }
        drop(state);
        pool.cond.notify_all();
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tmdb::{from_user_answer, TmdbKey, TmdbKeyState};
    use crate::tmdb_search::TmdbHosts;
    use serde_json::json;
    use std::collections::BTreeSet;
    use std::io::{BufRead, BufReader, Write as IoWrite};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::thread;

    #[derive(Clone, Debug)]
    struct Recorded {
        target: String,
        headers: Vec<(String, String)>,
    }

    impl Recorded {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
        }
    }

    #[derive(Clone)]
    struct Route {
        status: u16,
        body: String,
        headers: Vec<(String, String)>,
    }

    struct Gate {
        state: Mutex<GateState>,
        cond: Condvar,
    }

    struct GateState {
        open: bool,
        permits: usize,
    }

    impl Gate {
        fn closed() -> Self {
            Self {
                state: Mutex::new(GateState {
                    open: false,
                    permits: 0,
                }),
                cond: Condvar::new(),
            }
        }

        fn wait(&self) {
            let mut state = self.state.lock().unwrap();
            loop {
                if state.open {
                    return;
                }
                if state.permits > 0 {
                    state.permits -= 1;
                    return;
                }
                state = self.cond.wait(state).unwrap();
            }
        }

        fn open(&self) {
            let mut state = self.state.lock().unwrap();
            state.open = true;
            self.cond.notify_all();
        }

        fn release_one(&self) {
            let mut state = self.state.lock().unwrap();
            state.permits += 1;
            self.cond.notify_one();
        }
    }

    struct ServerData {
        routes: HashMap<String, Route>,
        requests: Vec<Recorded>,
        details_requests: usize,
    }

    struct ServerInner {
        data: Mutex<ServerData>,
        cond: Condvar,
        gates: Mutex<HashMap<String, Arc<Gate>>>,
        details_active: AtomicUsize,
        details_max: AtomicUsize,
        stop: AtomicBool,
    }

    struct TestServer {
        addr: SocketAddr,
        inner: Arc<ServerInner>,
        handle: Option<thread::JoinHandle<()>>,
    }

    impl TestServer {
        fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind listener");
            let addr = listener.local_addr().expect("local addr");
            let inner = Arc::new(ServerInner {
                data: Mutex::new(ServerData {
                    routes: HashMap::new(),
                    requests: Vec::new(),
                    details_requests: 0,
                }),
                cond: Condvar::new(),
                gates: Mutex::new(HashMap::new()),
                details_active: AtomicUsize::new(0),
                details_max: AtomicUsize::new(0),
                stop: AtomicBool::new(false),
            });
            let thread_inner = Arc::clone(&inner);
            let handle = thread::spawn(move || {
                for incoming in listener.incoming() {
                    if thread_inner.stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(stream) = incoming else { continue };
                    let shared = Arc::clone(&thread_inner);
                    thread::spawn(move || handle_connection(shared, stream));
                }
            });
            Self {
                addr,
                inner,
                handle: Some(handle),
            }
        }

        fn route(&self, key: &str, status: u16, body: impl Into<String>) {
            self.route_with_headers(key, status, body, &[]);
        }

        fn route_with_headers(
            &self,
            key: &str,
            status: u16,
            body: impl Into<String>,
            headers: &[(&str, &str)],
        ) {
            self.inner.data.lock().unwrap().routes.insert(
                key.to_string(),
                Route {
                    status,
                    body: body.into(),
                    headers: headers
                        .iter()
                        .map(|(n, v)| (n.to_string(), v.to_string()))
                        .collect(),
                },
            );
        }

        fn hold(&self, key: &str) {
            self.inner
                .gates
                .lock()
                .unwrap()
                .entry(key.to_string())
                .or_insert_with(|| Arc::new(Gate::closed()));
        }

        fn release(&self, key: &str) {
            if let Some(gate) = self.inner.gates.lock().unwrap().get(key) {
                gate.open();
            }
        }

        fn hold_all_details(&self) {
            self.hold("*");
        }

        fn release_one_detail(&self) {
            if let Some(gate) = self.inner.gates.lock().unwrap().get("*") {
                gate.release_one();
            }
        }

        fn release_all_details(&self) {
            self.release("*");
        }

        fn clear_requests(&self) {
            let mut data = self.inner.data.lock().unwrap();
            data.requests.clear();
            data.details_requests = 0;
            self.inner
                .details_max
                .store(self.inner.details_active.load(Ordering::SeqCst), Ordering::SeqCst);
        }

        fn requests(&self) -> Vec<Recorded> {
            self.inner.data.lock().unwrap().requests.clone()
        }

        fn detail_requests(&self) -> usize {
            self.inner.data.lock().unwrap().details_requests
        }

        fn max_details_open(&self) -> usize {
            self.inner.details_max.load(Ordering::SeqCst)
        }

        fn wait_for_details(&self, count: usize) {
            let mut data = self.inner.data.lock().unwrap();
            while data.details_requests < count {
                data = self.inner.cond.wait(data).unwrap();
            }
        }
    }

    impl Drop for TestServer {
        fn drop(&mut self) {
            self.inner.stop.store(true, Ordering::SeqCst);
            for gate in self.inner.gates.lock().unwrap().values() {
                gate.open();
            }
            let _ = TcpStream::connect(self.addr);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    fn read_head(stream: &mut TcpStream) -> String {
        let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));
        let mut out = String::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                break;
            }
            out.push_str(&line);
            if line.trim().is_empty() {
                break;
            }
        }
        out
    }

    fn handle_connection(inner: Arc<ServerInner>, mut stream: TcpStream) {
        let head = read_head(&mut stream);
        let mut lines = head.lines();
        let first = lines.next().unwrap_or("");
        let target = first.split_whitespace().nth(1).unwrap_or("").to_string();
        let headers: Vec<(String, String)> = lines
            .filter_map(|line| {
                line.split_once(':')
                    .map(|(n, v)| (n.trim().to_string(), v.trim().to_string()))
            })
            .collect();
        let key = target
            .split('?')
            .next()
            .unwrap_or("")
            .to_string();
        let is_detail = key.starts_with("/3/movie/") || key.starts_with("/3/tv/");
        if is_detail {
            let active = inner.details_active.fetch_add(1, Ordering::SeqCst) + 1;
            inner.details_max.fetch_max(active, Ordering::SeqCst);
        }
        {
            let mut data = inner.data.lock().unwrap();
            data.requests.push(Recorded { target, headers });
            if is_detail {
                data.details_requests += 1;
            }
            inner.cond.notify_all();
        }
        let gate = {
            let gates = inner.gates.lock().unwrap();
            gates.get(&key).cloned().or_else(|| {
                if is_detail {
                    gates.get("*").cloned()
                } else {
                    None
                }
            })
        };
        if let Some(gate) = gate {
            gate.wait();
        }
        let route = inner
            .data
            .lock()
            .unwrap()
            .routes
            .get(&key)
            .cloned()
            .unwrap_or(Route {
                status: 404,
                body: "{}".to_string(),
                headers: Vec::new(),
            });
        if is_detail {
            inner.details_active.fetch_sub(1, Ordering::SeqCst);
        }
        let reason = match route.status {
            200 => "OK",
            401 => "Unauthorized",
            429 => "Too Many Requests",
            _ => "Error",
        };
        let mut response = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            route.status,
            reason,
            route.body.len()
        );
        for (name, value) in &route.headers {
            response.push_str(&format!("{name}: {value}\r\n"));
        }
        response.push_str("\r\n");
        response.push_str(&route.body);
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.flush();
    }

    fn test_key(api: Option<&str>, token: Option<&str>) -> TmdbKey {
        let mut user = serde_json::Map::new();
        if let Some(api) = api {
            user.insert("tmdbApiKey".to_string(), json!(api));
        }
        if let Some(token) = token {
            user.insert("tmdbAccessToken".to_string(), json!(token));
        }
        let body = json!({"success": true, "data": {"userData": user}}).to_string();
        match from_user_answer(body.as_bytes()) {
            TmdbKeyState::Present(key) => key,
            other => panic!("expected a present key, got {other:?}"),
        }
    }

    fn server_client(server: &TestServer, api: Option<&str>, token: Option<&str>) -> TmdbClient {
        let origin = format!("http://{}", server.addr);
        TmdbClient::new(
            TmdbHosts {
                api: origin.clone(),
                images: origin,
            },
            test_key(api, token),
        )
    }

    fn movie(id: u64, title: &str, lang: &str, votes: i64, popularity: f64, date: &str) -> Value {
        json!({
            "id": id,
            "media_type": "movie",
            "title": title,
            "original_language": lang,
            "vote_count": votes,
            "popularity": popularity,
            "release_date": date,
            "overview": "Una trama",
            "poster_path": "/poster.jpg",
            "backdrop_path": "/backdrop.jpg"
        })
    }

    fn tv(id: u64, name: &str, lang: &str, votes: i64, popularity: f64, date: &str) -> Value {
        json!({
            "id": id,
            "media_type": "tv",
            "name": name,
            "original_language": lang,
            "vote_count": votes,
            "popularity": popularity,
            "first_air_date": date,
            "overview": "Una serie"
        })
    }

    fn movie_details(imdb: &str, lang: &str, regions: &[&str]) -> String {
        let results: Vec<Value> = regions
            .iter()
            .map(|region| json!({"iso_3166_1": region}))
            .collect();
        json!({
            "imdb_id": imdb,
            "external_ids": {"imdb_id": imdb},
            "original_language": lang,
            "release_dates": {"results": results}
        })
        .to_string()
    }

    fn movie_details_no_dates(imdb: &str, lang: &str) -> String {
        json!({
            "imdb_id": imdb,
            "external_ids": {"imdb_id": imdb},
            "original_language": lang
        })
        .to_string()
    }

    fn series_details(imdb: &str) -> String {
        json!({"external_ids": {"imdb_id": imdb}}).to_string()
    }

    fn search_once(
        client: &TmdbClient,
        search: &TitleSearch,
        query: &str,
        jellyfin: bool,
        filters: TmdbFilters,
        today: &str,
    ) -> (SearchEnd, Vec<CatalogItem>) {
        let items = Mutex::new(Vec::new());
        let end = search.find_each(
            client,
            query,
            jellyfin,
            &filters,
            today,
            &|| true,
            &|item| items.lock().unwrap().push(item),
        );
        (end, items.into_inner().unwrap())
    }

    fn wait_items(pair: &(Mutex<Vec<String>>, Condvar), count: usize) {
        let mut guard = pair.0.lock().unwrap();
        while guard.len() < count {
            guard = pair.1.wait(guard).unwrap();
        }
    }

    #[test]
    fn title_id_builds_expected_packed_values_and_stremio_form() {
        assert_eq!(
            title_id(true, false, "tt0133093").as_deref(),
            Some("a111010000000207e5ffffffff000000")
        );
        assert_eq!(
            title_id(true, true, "tt0944947").as_deref(),
            Some("a121020000000e6b33ffffffff000000")
        );
        assert_eq!(
            title_id(false, false, "tt0133093").as_deref(),
            Some("tt0133093")
        );
        assert_eq!(
            title_id(false, true, "tt0944947").as_deref(),
            Some("tt0944947")
        );
    }

    #[test]
    fn title_id_accepts_eight_digit_ids_and_refuses_odd_padding() {
        assert_eq!(
            title_id(false, false, "tt12345678").as_deref(),
            Some("tt12345678")
        );
        let packed = title_id(true, false, "tt12345678").expect("eight digit packed id");
        assert_eq!(packed, "a11101000000bc614effffffff000000");
        assert!(is_packed_id(&packed));
        assert_eq!(title_id(false, false, "tt001233"), None);
        assert_eq!(title_id(true, true, "tt001233"), None);
        assert_eq!(title_id(true, false, "tt281474976710656"), None);
        assert_eq!(
            title_id(false, false, "tt281474976710655").as_deref(),
            Some("tt281474976710655")
        );
        assert_eq!(title_id(false, false, "not-an-id"), None);
    }

    #[test]
    fn is_packed_id_checks_layout() {
        assert!(is_packed_id("a111010000000207e5ffffffff000000"));
        assert!(is_packed_id("a121020000000e6b33ffffffff000000"));
        assert!(!is_packed_id("tt0133093"));
        assert!(!is_packed_id("A111010000000207e5ffffffff000000"));
        assert!(!is_packed_id("a111010000000207e5ffffffff00000"));
        assert!(!is_packed_id("b111010000000207e5ffffffff000000"));
        assert!(!is_packed_id("a111010000000207e5ffffffff00000g"));
    }

    #[test]
    fn date_arithmetic_handles_fixed_days_and_leap_day() {
        assert_eq!(date_from_days(0), "1970-01-01");
        assert_eq!(date_from_days(10_957), "2000-01-01");
        assert_eq!(date_from_days(11_016), "2000-02-29");
        assert_eq!(date_from_days(11_017), "2000-03-01");
        assert_eq!(date_from_days(19_723), "2024-01-01");
        assert_eq!(date_from_days(19_782), "2024-02-29");
        assert_eq!(date_from_days(19_783), "2024-03-01");
        let value = today();
        assert!(valid_date(&value), "today {value} is YYYY-MM-DD");
    }

    #[test]
    fn days_between_counts_zero_one_and_negative() {
        assert_eq!(days_between("2026-12-01", "2026-12-01"), Some(0));
        assert_eq!(days_between("2026-12-01", "2026-12-02"), Some(1));
        assert_eq!(days_between("2026-12-02", "2026-12-01"), Some(-1));
    }

    #[test]
    fn days_between_spans_leap_day_and_year_end() {
        assert_eq!(days_between("2024-02-28", "2024-03-01"), Some(2));
        assert_eq!(days_between("2025-12-31", "2026-01-01"), Some(1));
        assert_eq!(days_between("2024-12-31", "2025-01-01"), Some(1));
    }

    #[test]
    fn days_between_ignores_time_suffix() {
        assert_eq!(
            days_between("2026-12-01T00:00:00.000Z", "2026-12-02T10:30:00.000Z"),
            Some(1)
        );
    }

    #[test]
    fn days_between_refuses_impossible_short_empty_and_non_ascii() {
        assert_eq!(days_between("2026-02-30", "2026-03-01"), None);
        assert_eq!(days_between("2026-02-29", "2026-03-01"), None);
        assert_eq!(days_between("2026-13-01", "2026-12-01"), None);
        assert_eq!(days_between("2026-00-10", "2026-12-01"), None);
        assert_eq!(days_between("", "2026-12-01"), None);
        assert_eq!(days_between("2026-12-0", "2026-12-01"), None);
        assert_eq!(days_between("2026-01-0é", "2026-12-01"), None);
        assert_eq!(days_between("2026-12-01", "2026-12-0é"), None);
    }

    #[test]
    fn search_encodes_query_and_builds_catalog_item_fields() {
        let server = TestServer::start();
        server.route(
            "/3/search/multi",
            200,
            json!({"results": [movie(500, "Matrix", "en", 100, 10.0, "1999-03-31")]}).to_string(),
        );
        server.route(
            "/3/movie/500",
            200,
            movie_details("tt0133093", "en", &["IT", "US"]),
        );
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let (end, items) = search_once(
            &client,
            &search,
            "mat rix & co",
            true,
            TmdbFilters::default(),
            "2025-01-01",
        );
        assert_eq!(end, SearchEnd::Done);
        let requests = server.requests();
        assert!(requests[0].target.starts_with(
            "/3/search/multi?query=mat%20rix%20%26%20co&include_adult=false&language=it-IT&page=1"
        ));
        assert!(requests[1]
            .target
            .starts_with("/3/movie/500?append_to_response=external_ids,release_dates"));
        assert_eq!(items.len(), 1);
        let item = &items[0];
        let images = client.images_host();
        let poster_url = format!("{images}/t/p/w342/poster.jpg");
        let backdrop_url = format!("{images}/t/p/w1280/backdrop.jpg");
        let landscape_url = format!("{images}/t/p/w780/backdrop.jpg");
        assert_eq!(item.id, "a111010000000207e5ffffffff000000");
        assert_eq!(item.media_type, "movie");
        assert_eq!(item.name, "Matrix");
        assert_eq!(item.description.as_deref(), Some("Una trama"));
        assert_eq!(item.release_info.as_deref(), Some("1999"));
        assert_eq!(item.tmdb_id.as_deref(), Some("500"));
        assert_eq!(item.imdb_id.as_deref(), Some("tt0133093"));
        assert_eq!(item.poster.as_deref(), Some(poster_url.as_str()));
        assert_eq!(item.backdrop.as_deref(), Some(backdrop_url.as_str()));
        assert_eq!(item.landscape, vec![landscape_url]);
        assert_eq!(item.poster_shape.as_deref(), Some("poster"));
        assert_eq!(item.imdb_rating, None);
    }

    #[test]
    fn invalid_image_paths_are_dropped_and_empty_overview_is_none() {
        let server = TestServer::start();
        let mut entry = movie(505, "Rotta", "en", 100, 10.0, "2020-01-01");
        entry["poster_path"] = json!("/ok/../bad");
        entry["backdrop_path"] = json!("no-slash");
        entry["overview"] = json!("");
        server.route(
            "/3/search/multi",
            200,
            json!({"results": [entry]}).to_string(),
        );
        server.route(
            "/3/movie/505",
            200,
            movie_details("tt0050505", "en", &["IT"]),
        );
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let (end, items) = search_once(&client, &search, "q", false, TmdbFilters::default(), "2025-01-01");
        assert_eq!(end, SearchEnd::Done);
        assert_eq!(items.len(), 1);
        let item = &items[0];
        assert_eq!(item.poster, None);
        assert_eq!(item.backdrop, None);
        assert!(item.landscape.is_empty());
        assert_eq!(item.description, None);
    }

    #[test]
    fn language_filter_hides_excluded_language_only_when_on() {
        let server = TestServer::start();
        server.route(
            "/3/search/multi",
            200,
            json!({"results": [movie(10, "Hindi Film", "hi", 100, 10.0, "2020-01-01")]})
                .to_string(),
        );
        server.route("/3/movie/10", 200, movie_details("tt0100000", "hi", &["IT"]));
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();

        let on = TmdbFilters::default();
        let (end, items) = search_once(&client, &search, "q", false, on, "2025-01-01");
        assert_eq!(end, SearchEnd::Done);
        assert!(items.is_empty());
        assert_eq!(server.detail_requests(), 0);

        let off = TmdbFilters {
            excluded_languages: BTreeSet::new(),
            ..Default::default()
        };
        let (end, items) = search_once(&client, &search, "q", false, off, "2025-01-01");
        assert_eq!(end, SearchEnd::Done);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].imdb_id.as_deref(), Some("tt0100000"));
        assert_eq!(server.detail_requests(), 1);
    }

    #[test]
    fn little_known_filter_keeps_titles_with_votes_or_popularity() {
        let server = TestServer::start();
        let entries = vec![
            movie(11, "Ignoto", "en", 5, 1.0, "2020-01-01"),
            movie(12, "Votato", "en", 100, 0.5, "2020-01-01"),
            movie(13, "Popolare", "en", 1, 10.0, "2020-01-01"),
        ];
        server.route(
            "/3/search/multi",
            200,
            json!({"results": entries}).to_string(),
        );
        for (id, imdb) in [
            (11, "tt0100001"),
            (12, "tt0100002"),
            (13, "tt0100003"),
        ] {
            server.route(&format!("/3/movie/{id}"), 200, movie_details(imdb, "en", &["IT"]));
        }
        let client = server_client(&server, Some("key"), None);

        let search = TitleSearch::new();
        let on = TmdbFilters::default();
        let (end, items) = search_once(&client, &search, "q", false, on, "2025-01-01");
        assert_eq!(end, SearchEnd::Done);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["Votato", "Popolare"]);
        assert_eq!(server.detail_requests(), 2);

        server.clear_requests();
        let search = TitleSearch::new();
        let off = TmdbFilters {
            min_votes: 0,
            min_popularity: 0,
            ..Default::default()
        };
        let (end, items) = search_once(&client, &search, "q", false, off, "2025-01-01");
        assert_eq!(end, SearchEnd::Done);
        assert_eq!(items.len(), 3);
        assert_eq!(server.detail_requests(), 3);
    }

    #[test]
    fn unreleased_filter_checks_date_edges_against_today() {
        let server = TestServer::start();
        let mut missing = movie(23, "Senza data", "en", 100, 10.0, "");
        missing.as_object_mut().unwrap().remove("release_date");
        let entries = vec![
            movie(20, "Oggi", "en", 100, 10.0, "2024-06-15"),
            movie(21, "Domani", "en", 100, 10.0, "2024-06-16"),
            movie(22, "Ieri", "en", 100, 10.0, "2024-06-14"),
            missing,
            movie(24, "Vuota", "en", 100, 10.0, ""),
            movie(25, "Corta", "en", 100, 10.0, "2024-6-15"),
            movie(26, "Storta", "en", 100, 10.0, "15/06/2024"),
        ];
        server.route(
            "/3/search/multi",
            200,
            json!({"results": entries}).to_string(),
        );
        for id in 20..=26u64 {
            let imdb = format!("tt{:07}", 2_000_000 + (id - 20));
            server.route(
                &format!("/3/movie/{id}"),
                200,
                movie_details(&imdb, "en", &["IT"]),
            );
        }
        let client = server_client(&server, Some("key"), None);

        let search = TitleSearch::new();
        let on = TmdbFilters {
            unreleased: true,
            ..Default::default()
        };
        let (end, items) = search_once(&client, &search, "q", false, on, "2024-06-15");
        assert_eq!(end, SearchEnd::Done);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["Oggi", "Ieri"]);

        server.clear_requests();
        let search = TitleSearch::new();
        let off = TmdbFilters {
            unreleased: false,
            ..Default::default()
        };
        let (end, items) = search_once(&client, &search, "q", false, off, "2024-06-15");
        assert_eq!(end, SearchEnd::Done);
        assert_eq!(items.len(), 7);
    }

    #[test]
    fn never_in_italy_filter_handles_regions_italian_films_and_series() {
        let server = TestServer::start();
        let entries = vec![
            movie(30, "Con IT", "en", 100, 10.0, "2020-01-01"),
            movie(31, "Senza IT", "en", 100, 10.0, "2020-01-01"),
            movie(32, "Lista vuota", "en", 100, 10.0, "2020-01-01"),
            movie(33, "Senza lista", "en", 100, 10.0, "2020-01-01"),
            movie(34, "Film italiano", "it", 100, 10.0, "2020-01-01"),
            tv(35, "Serie", "en", 100, 10.0, "2022-05-01"),
        ];
        server.route(
            "/3/search/multi",
            200,
            json!({"results": entries}).to_string(),
        );
        server.route("/3/movie/30", 200, movie_details("tt0300000", "en", &["IT", "US"]));
        server.route("/3/movie/31", 200, movie_details("tt0300001", "en", &["US"]));
        server.route("/3/movie/32", 200, movie_details("tt0300002", "en", &[]));
        server.route("/3/movie/33", 200, movie_details_no_dates("tt0300003", "en"));
        server.route("/3/movie/34", 200, movie_details("tt0300004", "it", &["US"]));
        server.route("/3/tv/35", 200, series_details("tt0300005"));
        let client = server_client(&server, Some("key"), None);

        let search = TitleSearch::new();
        let (end, items) = search_once(
            &client,
            &search,
            "q",
            false,
            TmdbFilters::default(),
            "2025-01-01",
        );
        assert_eq!(end, SearchEnd::Done);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["Con IT", "Lista vuota", "Senza lista", "Film italiano", "Serie"]
        );
        let series = items.iter().find(|i| i.name == "Serie").unwrap();
        assert_eq!(series.media_type, "series");
        assert_eq!(series.release_info.as_deref(), Some("2022"));
        let requests = server.requests();
        assert!(requests
            .iter()
            .any(|r| r.target.starts_with("/3/tv/35?append_to_response=external_ids")));
        assert_eq!(server.detail_requests(), 6);

        server.clear_requests();
        let search = TitleSearch::new();
        let off = TmdbFilters {
            never_in_italy: false,
            ..Default::default()
        };
        let (end, items) = search_once(&client, &search, "q", false, off, "2025-01-01");
        assert_eq!(end, SearchEnd::Done);
        assert_eq!(items.len(), 6);
        assert!(items.iter().any(|i| i.name == "Senza IT"));
    }

    #[test]
    fn always_dropped_entries_are_removed_with_all_filters_off() {
        let server = TestServer::start();
        let adult = json!({
            "id": 41, "media_type": "movie", "title": "Adulto", "adult": true,
            "original_language": "en", "vote_count": 100, "popularity": 10.0,
            "release_date": "2020-01-01"
        });
        let empty_title = json!({
            "id": 42, "media_type": "movie", "title": "",
            "original_language": "en", "vote_count": 100, "popularity": 10.0,
            "release_date": "2020-01-01"
        });
        let bad_id = json!({
            "id": "abc", "media_type": "movie", "title": "Brutto id",
            "original_language": "en", "vote_count": 100, "popularity": 10.0,
            "release_date": "2020-01-01"
        });
        let person = json!({"id": 43, "media_type": "person", "name": "Persona"});
        let no_id = json!({"media_type": "movie", "title": "Senza id"});
        let entries = vec![
            adult,
            empty_title,
            bad_id,
            person,
            no_id,
            movie(44, "Tieni", "en", 1, 1.0, ""),
        ];
        server.route(
            "/3/search/multi",
            200,
            json!({"results": entries}).to_string(),
        );
        server.route("/3/movie/44", 200, movie_details("tt0040044", "en", &["IT"]));
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let filters = TmdbFilters {
            excluded_languages: BTreeSet::new(),
            min_votes: 0,
            min_popularity: 0,
            unreleased: false,
            never_in_italy: false,
            ..Default::default()
        };
        let (end, items) = search_once(&client, &search, "q", false, filters, "2025-01-01");
        assert_eq!(end, SearchEnd::Done);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["Tieni"]);
        assert_eq!(server.detail_requests(), 1);
    }

    #[test]
    fn votes_threshold_alone_hides_popular_title_with_few_votes() {
        let server = TestServer::start();
        let entries = vec![
            movie(400, "Poco votato", "en", 100, 1000.0, "2020-01-01"),
            movie(401, "Molto votato", "en", 300, 0.0, "2020-01-01"),
        ];
        server.route(
            "/3/search/multi",
            200,
            json!({"results": entries}).to_string(),
        );
        server.route("/3/movie/400", 200, movie_details("tt0400000", "en", &["IT"]));
        server.route("/3/movie/401", 200, movie_details("tt0400001", "en", &["IT"]));
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let filters = TmdbFilters {
            min_votes: 200,
            min_popularity: 0,
            ..Default::default()
        };
        let (end, items) = search_once(&client, &search, "q", false, filters, "2025-01-01");
        assert_eq!(end, SearchEnd::Done);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["Molto votato"]);
        assert_eq!(server.detail_requests(), 1);
    }

    #[test]
    fn zero_vote_and_popularity_thresholds_hide_nothing() {
        let server = TestServer::start();
        server.route(
            "/3/search/multi",
            200,
            json!({"results": [movie(402, "Zero", "en", 0, 0.0, "2020-01-01")]}).to_string(),
        );
        server.route("/3/movie/402", 200, movie_details("tt0402000", "en", &["IT"]));
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let filters = TmdbFilters {
            min_votes: 0,
            min_popularity: 0,
            ..Default::default()
        };
        let (end, items) = search_once(&client, &search, "q", false, filters, "2025-01-01");
        assert_eq!(end, SearchEnd::Done);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "Zero");
        assert_eq!(server.detail_requests(), 1);
    }

    #[test]
    fn rating_filter_keeps_threshold_and_hides_lower_or_unvoted_titles() {
        let server = TestServer::start();
        let mut low = movie(403, "Basso", "en", 100, 10.0, "2020-01-01");
        low["vote_average"] = json!(6.9);
        let mut exact = movie(404, "Esatto", "en", 100, 10.0, "2020-01-01");
        exact["vote_average"] = json!(7.0);
        let unvoted = movie(405, "Senza voti", "en", 100, 10.0, "2020-01-01");
        server.route(
            "/3/search/multi",
            200,
            json!({"results": [low, exact, unvoted]}).to_string(),
        );
        for id in 403..=405u64 {
            let imdb = format!("tt{:07}", 4_030_000 + (id - 403));
            server.route(&format!("/3/movie/{id}"), 200, movie_details(&imdb, "en", &["IT"]));
        }
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let filters = TmdbFilters {
            min_rating_tenths: 70,
            ..Default::default()
        };
        let (end, items) = search_once(&client, &search, "q", false, filters, "2025-01-01");
        assert_eq!(end, SearchEnd::Done);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["Esatto"]);
        assert_eq!(server.detail_requests(), 1);
    }

    #[test]
    fn year_filter_keeps_both_ends_hides_dateless_and_judges_series_by_first_air_date() {
        let server = TestServer::start();
        let mut dateless = movie(414, "Senza data", "en", 100, 10.0, "");
        dateless.as_object_mut().unwrap().remove("release_date");
        let mut series = tv(415, "Serie", "en", 100, 10.0, "1995-01-01");
        series["release_date"] = json!("1980-01-01");
        let entries = vec![
            movie(410, "Prima del limite", "en", 100, 10.0, "1989-12-31"),
            movie(411, "Dal limite", "en", 100, 10.0, "1990-01-01"),
            series,
            movie(412, "Al limite", "en", 100, 10.0, "2000-12-31"),
            movie(413, "Dopo il limite", "en", 100, 10.0, "2001-01-01"),
            dateless,
        ];
        server.route(
            "/3/search/multi",
            200,
            json!({"results": entries}).to_string(),
        );
        for id in 410..=414u64 {
            let imdb = format!("tt{:07}", 4_100_000 + (id - 410));
            server.route(&format!("/3/movie/{id}"), 200, movie_details(&imdb, "en", &["IT"]));
        }
        server.route("/3/tv/415", 200, series_details("tt0415000"));
        let client = server_client(&server, Some("key"), None);

        let both = TmdbFilters {
            year_from: Some(1990),
            year_to: Some(2000),
            ..Default::default()
        };
        let (end, items) = search_once(&client, &TitleSearch::new(), "q", false, both, "2025-01-01");
        assert_eq!(end, SearchEnd::Done);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["Dal limite", "Serie", "Al limite"]);

        let from = TmdbFilters {
            year_from: Some(2001),
            ..Default::default()
        };
        let (end, items) = search_once(&client, &TitleSearch::new(), "q", false, from, "2025-01-01");
        assert_eq!(end, SearchEnd::Done);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["Dopo il limite"]);

        let to = TmdbFilters {
            year_to: Some(1989),
            ..Default::default()
        };
        let (end, items) = search_once(&client, &TitleSearch::new(), "q", false, to, "2025-01-01");
        assert_eq!(end, SearchEnd::Done);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["Prima del limite"]);
    }

    #[test]
    fn genre_filter_hides_excluded_genre_and_keeps_titles_without_genre_ids() {
        let server = TestServer::start();
        let mut horror = movie(420, "Con genere escluso", "en", 100, 10.0, "2020-01-01");
        horror["genre_ids"] = json!([18, 27]);
        let mut drama = movie(421, "Senza genere escluso", "en", 100, 10.0, "2020-01-01");
        drama["genre_ids"] = json!([18]);
        let missing = movie(422, "Senza generi", "en", 100, 10.0, "2020-01-01");
        server.route(
            "/3/search/multi",
            200,
            json!({"results": [horror, drama, missing]}).to_string(),
        );
        for id in 420..=422u64 {
            let imdb = format!("tt{:07}", 4_200_000 + (id - 420));
            server.route(&format!("/3/movie/{id}"), 200, movie_details(&imdb, "en", &["IT"]));
        }
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let filters = TmdbFilters {
            excluded_genres: BTreeSet::from([27]),
            ..Default::default()
        };
        let (end, items) = search_once(&client, &search, "q", false, filters, "2025-01-01");
        assert_eq!(end, SearchEnd::Done);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["Senza genere escluso", "Senza generi"]);
        assert_eq!(server.detail_requests(), 2);
    }

    #[test]
    fn default_filters_hide_19_votes_and_2_99_popularity_but_keep_both_edges() {
        let server = TestServer::start();
        let entries = vec![
            movie(430, "Sotto soglia", "en", 19, 2.99, "2020-01-01"),
            movie(431, "Venti voti", "en", 20, 2.99, "2020-01-01"),
            movie(432, "Popolarita tre", "en", 19, 3.0, "2020-01-01"),
        ];
        server.route(
            "/3/search/multi",
            200,
            json!({"results": entries}).to_string(),
        );
        for id in 430..=432u64 {
            let imdb = format!("tt{:07}", 4_300_000 + (id - 430));
            server.route(&format!("/3/movie/{id}"), 200, movie_details(&imdb, "en", &["IT"]));
        }
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let (end, items) = search_once(
            &client,
            &search,
            "q",
            false,
            TmdbFilters::default(),
            "2025-01-01",
        );
        assert_eq!(end, SearchEnd::Done);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["Venti voti", "Popolarita tre"]);
        assert_eq!(server.detail_requests(), 2);
    }

    #[test]
    fn details_fall_back_to_top_imdb_id_and_skip_unusable_ones() {
        let server = TestServer::start();
        let entries = vec![
            movie(160, "Top", "en", 100, 10.0, "2020-01-01"),
            movie(162, "Brutto", "en", 100, 10.0, "2020-01-01"),
            tv(161, "Senza imdb", "en", 100, 10.0, "2020-01-01"),
        ];
        server.route(
            "/3/search/multi",
            200,
            json!({"results": entries}).to_string(),
        );
        server.route(
            "/3/movie/160",
            200,
            json!({"imdb_id": "tt0160000", "external_ids": {"imdb_id": ""}}).to_string(),
        );
        server.route(
            "/3/movie/162",
            200,
            movie_details("not-an-id", "en", &["IT"]),
        );
        server.route("/3/tv/161", 200, json!({"external_ids": {}}).to_string());
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let (end, items) = search_once(
            &client,
            &search,
            "q",
            false,
            TmdbFilters::default(),
            "2025-01-01",
        );
        assert_eq!(end, SearchEnd::Done);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["Top"]);
        assert_eq!(items[0].imdb_id.as_deref(), Some("tt0160000"));
    }

    #[test]
    fn failed_details_request_is_skipped_and_not_remembered() {
        let server = TestServer::start();
        let entries = vec![
            movie(150, "Uno", "en", 100, 10.0, "2020-01-01"),
            movie(151, "Due", "en", 100, 10.0, "2020-01-01"),
        ];
        server.route(
            "/3/search/multi",
            200,
            json!({"results": entries}).to_string(),
        );
        server.route("/3/movie/150", 500, "{}");
        server.route("/3/movie/151", 200, movie_details("tt0150001", "en", &["IT"]));
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let (end, items) = search_once(
            &client,
            &search,
            "q",
            false,
            TmdbFilters::default(),
            "2025-01-01",
        );
        assert_eq!(end, SearchEnd::Done);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["Due"]);
        assert_eq!(server.detail_requests(), 2);

        server.clear_requests();
        server.route("/3/movie/150", 200, movie_details("tt0150000", "en", &["IT"]));
        let (end, items) = search_once(
            &client,
            &search,
            "q",
            false,
            TmdbFilters::default(),
            "2025-01-01",
        );
        assert_eq!(end, SearchEnd::Done);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["Uno", "Due"]);
        assert_eq!(server.detail_requests(), 1);
        assert_eq!(server.requests()[1].target.starts_with("/3/movie/150?"), true);
    }

    #[test]
    fn second_search_uses_remembered_details_and_makes_one_request() {
        let server = TestServer::start();
        server.route(
            "/3/search/multi",
            200,
            json!({"results": [movie(50, "Film", "en", 100, 10.0, "2020-01-01")]}).to_string(),
        );
        server.route("/3/movie/50", 200, movie_details("tt0050000", "en", &["IT"]));
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let (end, items) = search_once(
            &client,
            &search,
            "q",
            false,
            TmdbFilters::default(),
            "2025-01-01",
        );
        assert_eq!(end, SearchEnd::Done);
        assert_eq!(items.len(), 1);
        assert_eq!(server.detail_requests(), 1);

        server.clear_requests();
        let (end, items) = search_once(
            &client,
            &search,
            "q",
            false,
            TmdbFilters::default(),
            "2025-01-01",
        );
        assert_eq!(end, SearchEnd::Done);
        assert_eq!(items.len(), 1);
        assert_eq!(server.requests().len(), 1);
        assert_eq!(server.detail_requests(), 0);
    }

    #[test]
    fn details_held_back_keep_tmdb_order() {
        let server = TestServer::start();
        let entries = vec![
            movie(60, "Uno", "en", 100, 10.0, "2020-01-01"),
            movie(61, "Due", "en", 100, 10.0, "2020-01-01"),
            movie(62, "Tre", "en", 100, 10.0, "2020-01-01"),
        ];
        server.route(
            "/3/search/multi",
            200,
            json!({"results": entries}).to_string(),
        );
        for (id, imdb) in [(60, "tt0060000"), (61, "tt0061000"), (62, "tt0062000")] {
            server.route(&format!("/3/movie/{id}"), 200, movie_details(imdb, "en", &["IT"]));
        }
        server.hold("/3/movie/60");
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let names = Arc::new(Mutex::new(Vec::<String>::new()));
        let names_thread = Arc::clone(&names);
        let end = thread::scope(|scope| {
            let handle = scope.spawn(|| {
                search.find_each(
                    &client,
                    "q",
                    false,
                    &TmdbFilters::default(),
                    "2025-01-01",
                    &|| true,
                    &|item| names_thread.lock().unwrap().push(item.name),
                )
            });
            server.wait_for_details(3);
            assert!(names.lock().unwrap().is_empty());
            server.release("/3/movie/60");
            handle.join().expect("search thread")
        });
        assert_eq!(end, SearchEnd::Done);
        assert_eq!(*names.lock().unwrap(), vec!["Uno", "Due", "Tre"]);
    }

    #[test]
    fn first_items_are_delivered_while_last_details_are_held() {
        let server = TestServer::start();
        let entries = vec![
            movie(70, "Uno", "en", 100, 10.0, "2020-01-01"),
            movie(71, "Due", "en", 100, 10.0, "2020-01-01"),
            movie(72, "Tre", "en", 100, 10.0, "2020-01-01"),
        ];
        server.route(
            "/3/search/multi",
            200,
            json!({"results": entries}).to_string(),
        );
        for (id, imdb) in [(70, "tt0070000"), (71, "tt0071000"), (72, "tt0072000")] {
            server.route(&format!("/3/movie/{id}"), 200, movie_details(imdb, "en", &["IT"]));
        }
        server.hold("/3/movie/72");
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let delivered: Arc<(Mutex<Vec<String>>, Condvar)> =
            Arc::new((Mutex::new(Vec::new()), Condvar::new()));
        let delivered_thread = Arc::clone(&delivered);
        let end = thread::scope(|scope| {
            let handle = scope.spawn(|| {
                search.find_each(
                    &client,
                    "q",
                    false,
                    &TmdbFilters::default(),
                    "2025-01-01",
                    &|| true,
                    &|item| {
                        delivered_thread.0.lock().unwrap().push(item.name);
                        delivered_thread.1.notify_all();
                    },
                )
            });
            wait_items(&delivered, 2);
            assert_eq!(*delivered.0.lock().unwrap(), vec!["Uno", "Due"]);
            assert!(!handle.is_finished());
            server.release("/3/movie/72");
            handle.join().expect("search thread")
        });
        assert_eq!(end, SearchEnd::Done);
        assert_eq!(*delivered.0.lock().unwrap(), vec!["Uno", "Due", "Tre"]);
    }

    #[test]
    fn wanted_false_after_first_item_stops_further_items() {
        let server = TestServer::start();
        let entries = vec![
            movie(75, "Uno", "en", 100, 10.0, "2020-01-01"),
            movie(76, "Due", "en", 100, 10.0, "2020-01-01"),
            movie(77, "Tre", "en", 100, 10.0, "2020-01-01"),
        ];
        server.route(
            "/3/search/multi",
            200,
            json!({"results": entries}).to_string(),
        );
        for (id, imdb) in [(75, "tt0075000"), (76, "tt0076000"), (77, "tt0077000")] {
            server.route(&format!("/3/movie/{id}"), 200, movie_details(imdb, "en", &["IT"]));
        }
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let wanted = AtomicBool::new(true);
        let names = Mutex::new(Vec::new());
        let end = search.find_each(
            &client,
            "q",
            false,
            &TmdbFilters::default(),
            "2025-01-01",
            &|| wanted.load(Ordering::SeqCst),
            &|item| {
                names.lock().unwrap().push(item.name);
                wanted.store(false, Ordering::SeqCst);
            },
        );
        assert_eq!(end, SearchEnd::Replaced);
        assert_eq!(names.lock().unwrap().as_slice(), ["Uno"]);
    }

    #[test]
    fn replaced_while_held_starts_no_more_requests_and_delivers_nothing() {
        let server = TestServer::start();
        let entries: Vec<Value> = (0..7u64)
            .map(|i| movie(80 + i, &format!("T{i}"), "en", 100, 10.0, "2020-01-01"))
            .collect();
        server.route(
            "/3/search/multi",
            200,
            json!({"results": entries}).to_string(),
        );
        for i in 0..7u64 {
            let imdb = format!("tt{:07}", 8_000_000 + i);
            server.route(
                &format!("/3/movie/{}", 80 + i),
                200,
                movie_details(&imdb, "en", &["IT"]),
            );
        }
        server.hold_all_details();
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let wanted = Arc::new(AtomicBool::new(true));
        let wanted_thread = Arc::clone(&wanted);
        let names = Arc::new(Mutex::new(Vec::new()));
        let names_thread = Arc::clone(&names);
        let end = thread::scope(|scope| {
            let handle = scope.spawn(|| {
                search.find_each(
                    &client,
                    "q",
                    false,
                    &TmdbFilters::default(),
                    "2025-01-01",
                    &|| wanted_thread.load(Ordering::SeqCst),
                    &|item| names_thread.lock().unwrap().push(item.name),
                )
            });
            server.wait_for_details(6);
            wanted.store(false, Ordering::SeqCst);
            server.release_all_details();
            handle.join().expect("search thread")
        });
        assert_eq!(end, SearchEnd::Replaced);
        assert!(names.lock().unwrap().is_empty());
        assert_eq!(server.detail_requests(), 6);
        assert_eq!(server.requests().len(), 7);
    }

    #[test]
    fn limited_keeps_delivered_item_and_stops_queued_requests() {
        let server = TestServer::start();
        let entries = vec![
            movie(90, "Uno", "en", 100, 10.0, "2020-01-01"),
            movie(91, "Due", "en", 100, 10.0, "2020-01-01"),
        ];
        server.route(
            "/3/search/multi",
            200,
            json!({"results": entries}).to_string(),
        );
        server.route("/3/movie/90", 200, movie_details("tt0090000", "en", &["IT"]));
        server.route_with_headers("/3/movie/91", 429, "", &[("Retry-After", "7")]);
        server.hold("/3/movie/91");
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let delivered: Arc<(Mutex<Vec<String>>, Condvar)> =
            Arc::new((Mutex::new(Vec::new()), Condvar::new()));
        let delivered_thread = Arc::clone(&delivered);
        let end = thread::scope(|scope| {
            let handle = scope.spawn(|| {
                search.find_each(
                    &client,
                    "q",
                    false,
                    &TmdbFilters::default(),
                    "2025-01-01",
                    &|| true,
                    &|item| {
                        delivered_thread.0.lock().unwrap().push(item.name);
                        delivered_thread.1.notify_all();
                    },
                )
            });
            wait_items(&delivered, 1);
            server.release("/3/movie/91");
            handle.join().expect("search thread")
        });
        assert_eq!(end, SearchEnd::Limited(Duration::from_secs(7)));
        assert_eq!(*delivered.0.lock().unwrap(), vec!["Uno"]);
    }

    #[test]
    fn limited_does_not_ask_details_past_the_sixth_when_all_get_429() {
        let server = TestServer::start();
        let entries: Vec<Value> = (0..7u64)
            .map(|i| movie(100 + i, &format!("T{i}"), "en", 100, 10.0, "2020-01-01"))
            .collect();
        server.route(
            "/3/search/multi",
            200,
            json!({"results": entries}).to_string(),
        );
        for i in 0..7u64 {
            server.route(&format!("/3/movie/{}", 100 + i), 429, "");
        }
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let items = Mutex::new(Vec::new());
        let end = search.find_each(
            &client,
            "q",
            false,
            &TmdbFilters::default(),
            "2025-01-01",
            &|| true,
            &|item| items.lock().unwrap().push(item),
        );
        assert!(matches!(end, SearchEnd::Limited(_)));
        assert!(items.into_inner().unwrap().is_empty());
        assert!(server.detail_requests() < 7);
        assert!(server.detail_requests() >= 1);
    }

    #[test]
    fn rejected_keeps_delivered_item_and_returns_rejected() {
        let server = TestServer::start();
        let entries = vec![
            movie(110, "Uno", "en", 100, 10.0, "2020-01-01"),
            movie(111, "Due", "en", 100, 10.0, "2020-01-01"),
        ];
        server.route(
            "/3/search/multi",
            200,
            json!({"results": entries}).to_string(),
        );
        server.route("/3/movie/110", 200, movie_details("tt0110000", "en", &["IT"]));
        server.route("/3/movie/111", 401, "");
        server.hold("/3/movie/111");
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let delivered: Arc<(Mutex<Vec<String>>, Condvar)> =
            Arc::new((Mutex::new(Vec::new()), Condvar::new()));
        let delivered_thread = Arc::clone(&delivered);
        let end = thread::scope(|scope| {
            let handle = scope.spawn(|| {
                search.find_each(
                    &client,
                    "q",
                    false,
                    &TmdbFilters::default(),
                    "2025-01-01",
                    &|| true,
                    &|item| {
                        delivered_thread.0.lock().unwrap().push(item.name);
                        delivered_thread.1.notify_all();
                    },
                )
            });
            wait_items(&delivered, 1);
            server.release("/3/movie/111");
            handle.join().expect("search thread")
        });
        assert_eq!(end, SearchEnd::Rejected);
        assert_eq!(*delivered.0.lock().unwrap(), vec!["Uno"]);
    }

    #[test]
    fn garbage_and_connection_refused_return_failed() {
        let server = TestServer::start();
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();

        server.route("/3/search/multi", 200, "not json at all");
        let (end, items) = search_once(
            &client,
            &search,
            "q",
            false,
            TmdbFilters::default(),
            "2025-01-01",
        );
        assert_eq!(end, SearchEnd::Failed);
        assert!(items.is_empty());

        server.route("/3/search/multi", 200, json!({"results": "nope"}).to_string());
        let (end, _) = search_once(
            &client,
            &search,
            "q",
            false,
            TmdbFilters::default(),
            "2025-01-01",
        );
        assert_eq!(end, SearchEnd::Failed);

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind free port");
        let addr = listener.local_addr().expect("addr");
        drop(listener);
        let origin = format!("http://{addr}");
        let closed_client = TmdbClient::new(
            TmdbHosts {
                api: origin.clone(),
                images: origin,
            },
            test_key(Some("key"), None),
        );
        let (end, items) = search_once(
            &closed_client,
            &search,
            "q",
            false,
            TmdbFilters::default(),
            "2025-01-01",
        );
        assert_eq!(end, SearchEnd::Failed);
        assert!(items.is_empty());
    }

    #[test]
    fn never_more_than_six_detail_requests_open_at_once() {
        let server = TestServer::start();
        let entries: Vec<Value> = (0..8u64)
            .map(|i| movie(120 + i, &format!("T{i}"), "en", 100, 10.0, "2020-01-01"))
            .collect();
        server.route(
            "/3/search/multi",
            200,
            json!({"results": entries}).to_string(),
        );
        for i in 0..8u64 {
            let imdb = format!("tt{:07}", 1_200_000 + i);
            server.route(
                &format!("/3/movie/{}", 120 + i),
                200,
                movie_details(&imdb, "en", &["IT"]),
            );
        }
        server.hold_all_details();
        let client = server_client(&server, Some("key"), None);
        let search = TitleSearch::new();
        let names = Arc::new(Mutex::new(Vec::new()));
        let names_thread = Arc::clone(&names);
        let end = thread::scope(|scope| {
            let handle = scope.spawn(|| {
                search.find_each(
                    &client,
                    "q",
                    false,
                    &TmdbFilters::default(),
                    "2025-01-01",
                    &|| true,
                    &|item| names_thread.lock().unwrap().push(item.name),
                )
            });
            server.wait_for_details(6);
            server.release_one_detail();
            server.wait_for_details(7);
            assert!(
                server.max_details_open() <= 6,
                "max open {}",
                server.max_details_open()
            );
            server.release_all_details();
            handle.join().expect("search thread")
        });
        assert_eq!(end, SearchEnd::Done);
        assert_eq!(names.lock().unwrap().len(), 8);
        assert_eq!(server.detail_requests(), 8);
        assert_eq!(server.max_details_open(), 6);
    }

    #[test]
    fn secrets_stay_in_query_or_authorization_and_out_of_items_and_debug() {
        let server = TestServer::start();
        server.route(
            "/3/search/multi",
            200,
            json!({"results": [movie(130, "Film", "en", 100, 10.0, "2020-01-01")]})
                .to_string(),
        );
        server.route("/3/movie/130", 200, movie_details("tt0130000", "en", &["IT"]));

        assert_eq!(format!("{:?}", TitleSearch::new()), "TitleSearch(..)");

        let api_key = "super-secret-api-key";
        let client = server_client(&server, Some(api_key), None);
        let search = TitleSearch::new();
        let (end, items) = search_once(
            &client,
            &search,
            "q",
            false,
            TmdbFilters::default(),
            "2025-01-01",
        );
        assert_eq!(end, SearchEnd::Done);
        assert_eq!(items.len(), 1);
        for request in server.requests() {
            assert!(request
                .target
                .contains(&format!("api_key={api_key}")), "target {}", request.target);
            assert!(!request
                .headers
                .iter()
                .any(|(n, v)| n.contains(api_key) || v.contains(api_key)));
        }
        for text in [
            format!("{:?}", search),
            format!("{:?}", items),
            format!("{:?}", end),
            format!("{:?}", client),
        ] {
            assert!(!text.contains(api_key), "debug leaked key: {text}");
        }

        server.clear_requests();
        let token = "super-secret-token";
        let bearer_client = server_client(&server, None, Some(token));
        let search = TitleSearch::new();
        let (end, items) = search_once(
            &bearer_client,
            &search,
            "q",
            false,
            TmdbFilters::default(),
            "2025-01-01",
        );
        assert_eq!(end, SearchEnd::Done);
        assert_eq!(items.len(), 1);
        let bearer = format!("Bearer {token}");
        for request in server.requests() {
            assert_eq!(request.header("Authorization"), Some(bearer.as_str()));
            assert!(!request.target.contains(token), "target {}", request.target);
            assert!(!request
                .headers
                .iter()
                .any(|(n, v)| !n.eq_ignore_ascii_case("Authorization")
                    && (n.contains(token) || v.contains(token))));
        }
        for text in [
            format!("{:?}", search),
            format!("{:?}", items),
            format!("{:?}", end),
            format!("{:?}", bearer_client),
        ] {
            assert!(!text.contains(token), "debug leaked token: {text}");
        }
    }
}
