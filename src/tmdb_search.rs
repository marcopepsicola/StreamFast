use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ureq::Agent;

use crate::aiostreams::{new_agent, percent_encode};
use crate::tmdb::TmdbKey;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TmdbHosts {
    pub api: String,
    pub images: String,
}

impl TmdbHosts {
    pub fn real() -> Self {
        Self {
            api: "https://api.themoviedb.org".to_string(),
            images: "https://image.tmdb.org".to_string(),
        }
    }
}

pub struct TmdbClient {
    hosts: TmdbHosts,
    key: TmdbKey,
    agent: Agent,
    key_only: AtomicBool,
}

impl fmt::Debug for TmdbClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TmdbClient(..)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Query {
    SeriesIds { series_id: String },
    Find { series: bool, imdb_id: String },
    Title { series: bool, tmdb_id: String },
    Still { tmdb_id: String, season: u32, episode: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    SeriesIds {
        tmdb_id: Option<String>,
        imdb_id: Option<String>,
    },
    FoundTmdbId(Option<String>),
    Images {
        logo: Option<String>,
        backdrop: Option<String>,
    },
    Still(Option<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Answer(Answer),
    Limited(Duration),
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FactsQuery {
    Find { series: bool, imdb_id: String },
    Title { series: bool, tmdb_id: String },
    Trending { series: bool },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleDates {
    #[serde(default)]
    pub release_date: Option<String>,
    #[serde(default)]
    pub last_episode_date: Option<String>,
    #[serde(default)]
    pub directors: Vec<String>,
    #[serde(default)]
    pub cast: Vec<String>,
    #[serde(default)]
    pub season_start: Option<String>,
    #[serde(default)]
    pub miniseries: bool,
    #[serde(default)]
    pub ended: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrendingTitle {
    pub tmdb_id: String,
    pub names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FactsAnswer {
    TmdbId(Option<String>),
    Dates(TitleDates),
    Trending(Vec<TrendingTitle>),
}

/// Outcomes for poster facts. Unlike `Outcome`, where a network error counts
/// as "nothing" for the session, the facts answer is kept on disk for days,
/// so `Failed` must stay apart from "nothing".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FactsOutcome {
    Answer(FactsAnswer),
    Limited(Duration),
    Rejected,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    Title {
        series: bool,
        tmdb_id: Option<String>,
        imdb_id: Option<String>,
    },
    Episode {
        series_id: String,
        /// Series ids known already, as `(tmdb_id, imdb_id)`.
        known: Option<(Option<String>, Option<String>)>,
        season: Option<u32>,
        episode: Option<u32>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    Logo,
    Wide,
    Still,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    Address(String),
    Nothing,
    Ask(Query),
}

pub const MAX_OPEN_SEARCHES: usize = 4;

const LOGO_SIZE: &str = "w500";
const BACKDROP_SIZE: &str = "w1280";
const STILL_SIZE: &str = "w300";

pub fn valid_tmdb_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())
}

pub fn valid_imdb_id(id: &str) -> bool {
    id.strip_prefix("tt")
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
}

pub(crate) fn valid_file_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix('/') else {
        return false;
    };
    !rest.is_empty()
        && !rest.contains("..")
        && rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn logo_path(path: &str) -> String {
    if path.len() >= 4 && path[path.len() - 4..].eq_ignore_ascii_case(".svg") {
        format!("{}.png", &path[..path.len() - 4])
    } else {
        path.to_string()
    }
}

fn logo_lang_rank(iso: Option<&str>) -> Option<u8> {
    match iso {
        Some(l) if l.eq_ignore_ascii_case("it") => Some(0),
        Some(l) if l.eq_ignore_ascii_case("en") => Some(1),
        None => Some(2),
        _ => None,
    }
}

fn wide_lang_rank(iso: Option<&str>) -> Option<u8> {
    match iso {
        None => Some(0),
        Some(l) if l.eq_ignore_ascii_case("it") => Some(1),
        Some(l) if l.eq_ignore_ascii_case("en") => Some(2),
        _ => None,
    }
}

struct ImageEntry {
    file_path: String,
    iso: Option<String>,
    vote: f64,
    width: u64,
    height: u64,
}

fn parse_image_entry(v: &Value) -> Option<ImageEntry> {
    let obj = v.as_object()?;
    let file_path = obj.get("file_path")?.as_str()?;
    if !valid_file_path(file_path) {
        return None;
    }
    let iso = match obj.get("iso_639_1")? {
        Value::Null => None,
        Value::String(s) if s.is_empty() => None,
        Value::String(s) => Some(s.clone()),
        _ => return None,
    };
    let vote = obj.get("vote_average")?.as_f64()?;
    let width = obj.get("width")?.as_u64()?;
    let height = obj.get("height")?.as_u64()?;
    Some(ImageEntry {
        file_path: file_path.to_string(),
        iso,
        vote,
        width,
        height,
    })
}

fn pick_image(
    images: &str,
    list: Option<&Value>,
    size: &str,
    wide: bool,
    rank: fn(Option<&str>) -> Option<u8>,
    is_logo: bool,
) -> Option<String> {
    let list = list?.as_array()?;
    let mut candidates: Vec<(u8, ImageEntry)> = Vec::new();
    for value in list {
        let Some(entry) = parse_image_entry(value) else {
            continue;
        };
        if wide && entry.width < entry.height {
            continue;
        }
        let Some(lang) = rank(entry.iso.as_deref()) else {
            continue;
        };
        candidates.push((lang, entry));
    }
    candidates.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| b.1.vote.total_cmp(&a.1.vote))
            .then_with(|| b.1.width.cmp(&a.1.width))
            .then_with(|| a.1.file_path.cmp(&b.1.file_path))
    });
    let (_, best) = candidates.into_iter().next()?;
    let path = if is_logo {
        logo_path(&best.file_path)
    } else {
        best.file_path
    };
    Some(format!(
        "{}/t/p/{}{}",
        images.trim_end_matches('/'),
        size,
        path
    ))
}

/// Picks the logo address from an images answer body.
pub fn choose_logo(images: &str, body: &Value) -> Option<String> {
    pick_image(
        images,
        body.get("logos"),
        LOGO_SIZE,
        false,
        logo_lang_rank,
        true,
    )
}

/// Picks the backdrop address from an images answer body.
pub fn choose_backdrop(images: &str, body: &Value) -> Option<String> {
    pick_image(
        images,
        body.get("backdrops"),
        BACKDROP_SIZE,
        true,
        wide_lang_rank,
        false,
    )
}

/// Picks the episode still address from an images answer body.
pub fn choose_still(images: &str, body: &Value) -> Option<String> {
    pick_image(
        images,
        body.get("stills"),
        STILL_SIZE,
        true,
        wide_lang_rank,
        false,
    )
}

fn parse_id_value(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if valid_tmdb_id(s) => Some(s.clone()),
        Value::Number(n) => n.as_u64().map(|id| id.to_string()),
        _ => None,
    }
}

/// Picks the TMDB id from a find answer body.
pub fn choose_find(series: bool, body: &Value) -> Option<String> {
    let key = if series { "tv_results" } else { "movie_results" };
    let list = body.get(key)?.as_array()?;
    list.iter()
        .find_map(|element| element.get("id").and_then(parse_id_value))
}

/// Keeps a date only when it is a real `YYYY-MM-DD` calendar date.
fn facts_date(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?;
    if text.len() == 10 && crate::tmdb_titles::days_between(text, text).is_some() {
        Some(text.to_string())
    } else {
        None
    }
}

fn clean_names<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        let name = name.trim();
        if name.is_empty() || name.contains("://") || out.iter().any(|n| n == name) {
            continue;
        }
        out.push(name.to_string());
    }
    out
}

fn facts_directors(body: &Value) -> Vec<String> {
    let Some(crew) = body
        .get("credits")
        .and_then(|credits| credits.get("crew"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let names = crew
        .iter()
        .filter(|entry| entry.get("job").and_then(Value::as_str) == Some("Director"))
        .filter_map(|entry| entry.get("name").and_then(Value::as_str));
    clean_names(names)
}

fn facts_cast(body: &Value) -> Vec<String> {
    let Some(cast) = body
        .get("credits")
        .and_then(|credits| credits.get("cast"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut ordered: Vec<(Option<i64>, &Value)> = cast
        .iter()
        .map(|entry| (entry.get("order").and_then(Value::as_i64), entry))
        .collect();
    ordered.sort_by_key(|(order, _)| (order.is_none(), order.unwrap_or(0)));
    let names = ordered
        .iter()
        .filter_map(|(_, entry)| entry.get("name").and_then(Value::as_str));
    clean_names(names).into_iter().take(5).collect()
}

fn facts_season_number(entry: &Value) -> Option<i64> {
    entry.get("season_number").and_then(Value::as_i64)
}

/// The air date of the season the last episode belongs to, only when an earlier
/// season (1 to S-1) started before it.
fn facts_season_start(body: &Value) -> Option<String> {
    let seasons = body.get("seasons")?.as_array()?;
    let last_season = body
        .get("last_episode_to_air")
        .and_then(facts_season_number)?;
    if last_season < 2 {
        return None;
    }
    let target = seasons
        .iter()
        .find(|season| facts_season_number(season) == Some(last_season))
        .and_then(|season| facts_date(season.get("air_date")))?;
    let earlier = seasons.iter().any(|season| {
        let Some(number) = facts_season_number(season) else {
            return false;
        };
        if !(1..last_season).contains(&number) {
            return false;
        }
        let Some(date) = facts_date(season.get("air_date")) else {
            return false;
        };
        matches!(crate::tmdb_titles::days_between(&date, &target), Some(delta) if delta > 0)
    });
    earlier.then_some(target)
}

fn facts_miniseries(body: &Value) -> bool {
    if body.get("type").and_then(Value::as_str) != Some("Miniseries") {
        return false;
    }
    let count = body
        .get("seasons")
        .and_then(Value::as_array)
        .map(|seasons| {
            seasons
                .iter()
                .filter(|season| facts_season_number(season).is_some_and(|number| number > 0))
                .count()
        })
        .unwrap_or(0);
    count == 1
}

fn facts_ended(body: &Value) -> bool {
    matches!(
        body.get("status").and_then(Value::as_str),
        Some("Ended") | Some("Canceled")
    )
}

fn facts_from_body(series: bool, body: &Value) -> TitleDates {
    if series {
        TitleDates {
            release_date: facts_date(body.get("first_air_date")),
            last_episode_date: facts_date(
                body.get("last_episode_to_air")
                    .and_then(|last| last.get("air_date")),
            ),
            directors: Vec::new(),
            cast: Vec::new(),
            season_start: facts_season_start(body),
            miniseries: facts_miniseries(body),
            ended: facts_ended(body),
        }
    } else {
        TitleDates {
            release_date: facts_date(body.get("release_date")),
            last_episode_date: None,
            directors: facts_directors(body),
            cast: facts_cast(body),
            season_start: None,
            miniseries: false,
            ended: false,
        }
    }
}

fn trending_from_results(series: bool, results: &[Value]) -> Vec<TrendingTitle> {
    let keys: [&str; 2] = if series {
        ["name", "original_name"]
    } else {
        ["title", "original_title"]
    };
    results
        .iter()
        .filter_map(|entry| {
            let tmdb_id = entry.get("id").and_then(parse_id_value)?;
            let names = clean_names(
                keys.iter()
                    .filter_map(|key| entry.get(*key).and_then(Value::as_str)),
            );
            Some(TrendingTitle { tmdb_id, names })
        })
        .take(20)
        .collect()
}

fn retry_after(value: Option<&str>) -> Duration {
    let secs = match value.map(str::trim).and_then(|s| s.parse::<i128>().ok()) {
        Some(n) => n.clamp(5, 300) as u64,
        None => 30,
    };
    Duration::from_secs(secs)
}

enum Raw {
    Body(Value),
    Status(u16, Option<String>),
    Failed,
}

pub(crate) enum Fetched {
    Body(Value),
    Missing,
    Limited(Duration),
    Rejected,
    Failed,
}

impl TmdbClient {
    pub fn new(hosts: TmdbHosts, key: TmdbKey) -> Self {
        Self {
            hosts,
            key,
            agent: new_agent(),
            key_only: AtomicBool::new(false),
        }
    }

    pub(crate) fn images_host(&self) -> &str {
        &self.hosts.images
    }

    pub fn ask(&self, query: &Query) -> Outcome {
        match query {
            Query::SeriesIds { .. } => Outcome::Answer(Answer::SeriesIds {
                tmdb_id: None,
                imdb_id: None,
            }),
            Query::Find { series, imdb_id } => {
                if !valid_imdb_id(imdb_id) {
                    return Outcome::Answer(Answer::FoundTmdbId(None));
                }
                let path = format!("/3/find/{imdb_id}?external_source=imdb_id");
                match self.get_json(&path) {
                    Fetched::Body(body) => {
                        Outcome::Answer(Answer::FoundTmdbId(choose_find(*series, &body)))
                    }
                    Fetched::Limited(d) => Outcome::Limited(d),
                    Fetched::Rejected => Outcome::Rejected,
                    Fetched::Failed | Fetched::Missing => {
                        Outcome::Answer(Answer::FoundTmdbId(None))
                    }
                }
            }
            Query::Title { series, tmdb_id } => {
                if !valid_tmdb_id(tmdb_id) {
                    return Outcome::Answer(Answer::Images {
                        logo: None,
                        backdrop: None,
                    });
                }
                let kind = if *series { "tv" } else { "movie" };
                let path =
                    format!("/3/{kind}/{tmdb_id}/images?include_image_language=it,en,null");
                match self.get_json(&path) {
                    Fetched::Body(body) => Outcome::Answer(Answer::Images {
                        logo: choose_logo(&self.hosts.images, &body),
                        backdrop: choose_backdrop(&self.hosts.images, &body),
                    }),
                    Fetched::Limited(d) => Outcome::Limited(d),
                    Fetched::Rejected => Outcome::Rejected,
                    Fetched::Failed | Fetched::Missing => Outcome::Answer(Answer::Images {
                        logo: None,
                        backdrop: None,
                    }),
                }
            }
            Query::Still {
                tmdb_id,
                season,
                episode,
            } => {
                if !valid_tmdb_id(tmdb_id) {
                    return Outcome::Answer(Answer::Still(None));
                }
                let path = format!(
                    "/3/tv/{tmdb_id}/season/{season}/episode/{episode}/images?include_image_language=it,en,null"
                );
                match self.get_json(&path) {
                    Fetched::Body(body) => {
                        Outcome::Answer(Answer::Still(choose_still(&self.hosts.images, &body)))
                    }
                    Fetched::Limited(d) => Outcome::Limited(d),
                    Fetched::Rejected => Outcome::Rejected,
                    Fetched::Failed | Fetched::Missing => Outcome::Answer(Answer::Still(None)),
                }
            }
        }
    }

    pub fn ask_facts(&self, query: &FactsQuery) -> FactsOutcome {
        match query {
            FactsQuery::Find { series, imdb_id } => {
                if !valid_imdb_id(imdb_id) {
                    return FactsOutcome::Answer(FactsAnswer::TmdbId(None));
                }
                let path = format!("/3/find/{imdb_id}?external_source=imdb_id");
                match self.get_json(&path) {
                    Fetched::Body(body) => {
                        if !body.is_object() {
                            return FactsOutcome::Failed;
                        }
                        FactsOutcome::Answer(FactsAnswer::TmdbId(choose_find(*series, &body)))
                    }
                    Fetched::Missing => FactsOutcome::Answer(FactsAnswer::TmdbId(None)),
                    Fetched::Limited(d) => FactsOutcome::Limited(d),
                    Fetched::Rejected => FactsOutcome::Rejected,
                    Fetched::Failed => FactsOutcome::Failed,
                }
            }
            FactsQuery::Title { series, tmdb_id } => {
                if !valid_tmdb_id(tmdb_id) {
                    return FactsOutcome::Answer(FactsAnswer::Dates(TitleDates::default()));
                }
                let path = if *series {
                    format!("/3/tv/{tmdb_id}")
                } else {
                    format!("/3/movie/{tmdb_id}?append_to_response=credits")
                };
                match self.get_json(&path) {
                    Fetched::Body(body) => {
                        if !body.is_object() {
                            return FactsOutcome::Failed;
                        }
                        FactsOutcome::Answer(FactsAnswer::Dates(facts_from_body(*series, &body)))
                    }
                    Fetched::Missing => {
                        FactsOutcome::Answer(FactsAnswer::Dates(TitleDates::default()))
                    }
                    Fetched::Limited(d) => FactsOutcome::Limited(d),
                    Fetched::Rejected => FactsOutcome::Rejected,
                    Fetched::Failed => FactsOutcome::Failed,
                }
            }
            FactsQuery::Trending { series } => {
                let path = if *series {
                    "/3/trending/tv/week?language=it-IT"
                } else {
                    "/3/trending/movie/week?language=it-IT"
                };
                match self.get_json(path) {
                    Fetched::Body(body) => {
                        let Some(results) = body.get("results").and_then(Value::as_array) else {
                            return FactsOutcome::Failed;
                        };
                        FactsOutcome::Answer(FactsAnswer::Trending(trending_from_results(
                            *series, results,
                        )))
                    }
                    Fetched::Missing => {
                        FactsOutcome::Answer(FactsAnswer::Trending(Vec::new()))
                    }
                    Fetched::Limited(d) => FactsOutcome::Limited(d),
                    Fetched::Rejected => FactsOutcome::Rejected,
                    Fetched::Failed => FactsOutcome::Failed,
                }
            }
        }
    }

    pub(crate) fn get_json(&self, path: &str) -> Fetched {
        if let Some(token) = self.key.access_token() {
            if !self.key_only.load(Ordering::Acquire) {
                match self.send(path, Some(token), None) {
                    Raw::Status(401, _) => {
                        if let Some(key) = self.key.api_key() {
                            self.key_only.store(true, Ordering::Release);
                            return finish_raw(self.send(path, None, Some(key)));
                        }
                        return Fetched::Rejected;
                    }
                    other => return finish_raw(other),
                }
            }
        }
        if let Some(key) = self.key.api_key() {
            return finish_raw(self.send(path, None, Some(key)));
        }
        finish_raw(self.send(path, None, None))
    }

    fn send(&self, path: &str, bearer: Option<&str>, api_key: Option<&str>) -> Raw {
        let mut url = format!("{}{}", self.hosts.api.trim_end_matches('/'), path);
        if let Some(key) = api_key {
            let sep = if url.contains('?') { '&' } else { '?' };
            url.push(sep);
            url.push_str("api_key=");
            url.push_str(&percent_encode(key));
        }
        let mut req = self
            .agent
            .get(&url)
            .config()
            .max_redirects(0)
            .http_status_as_error(false)
            .build();
        if let Some(token) = bearer {
            req = req.header("Authorization", &format!("Bearer {token}"));
        }
        let resp = match req.call() {
            Ok(resp) => resp,
            Err(ureq::Error::StatusCode(code)) => return Raw::Status(code, None),
            Err(_) => return Raw::Failed,
        };
        let code = resp.status().as_u16();
        if code == 200 {
            match resp.into_body().read_to_vec() {
                Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
                    Ok(value) => Raw::Body(value),
                    Err(_) => Raw::Failed,
                },
                Err(_) => Raw::Failed,
            }
        } else {
            let retry = resp
                .headers()
                .get("retry-after")
                .and_then(|v| std::str::from_utf8(v.as_bytes()).ok())
                .map(str::to_string);
            Raw::Status(code, retry)
        }
    }
}

fn finish_raw(raw: Raw) -> Fetched {
    match raw {
        Raw::Body(value) => Fetched::Body(value),
        Raw::Status(429, retry) => Fetched::Limited(retry_after(retry.as_deref())),
        Raw::Status(401, _) => Fetched::Rejected,
        Raw::Status(404, _) => Fetched::Missing,
        _ => Fetched::Failed,
    }
}

enum Need {
    Logo,
    Backdrop,
}

enum EpisodeIds {
    Have(Option<String>, Option<String>),
    Ask(Query),
    Empty,
}

enum IdState {
    Id(String),
    Ask(Query),
    Empty,
}

#[derive(Debug, Default)]
pub struct TmdbSearches {
    answers: HashMap<Query, Answer>,
    open: HashSet<Query>,
    paused_until: Option<Instant>,
}

fn clean_ids(
    tmdb_id: &Option<String>,
    imdb_id: &Option<String>,
) -> (Option<String>, Option<String>) {
    let tmdb = tmdb_id
        .as_deref()
        .filter(|s| valid_tmdb_id(s))
        .map(str::to_string);
    let imdb = imdb_id
        .as_deref()
        .filter(|s| valid_imdb_id(s))
        .map(str::to_string);
    (tmdb, imdb)
}

impl TmdbSearches {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn resolve(&self, subject: &Subject, want: Want) -> Resolved {
        match subject {
            Subject::Title {
                series,
                tmdb_id,
                imdb_id,
            } => match want {
                Want::Logo => self.resolve_title(
                    *series,
                    tmdb_id.as_deref(),
                    imdb_id.as_deref(),
                    Need::Logo,
                ),
                Want::Wide | Want::Still => self.resolve_title(
                    *series,
                    tmdb_id.as_deref(),
                    imdb_id.as_deref(),
                    Need::Backdrop,
                ),
            },
            Subject::Episode {
                series_id,
                known,
                season,
                episode,
            } => {
                let (tmdb, imdb) = match self.episode_ids(series_id, known) {
                    EpisodeIds::Have(t, i) => (t, i),
                    EpisodeIds::Ask(query) => return Resolved::Ask(query),
                    EpisodeIds::Empty => return Resolved::Nothing,
                };
                match want {
                    Want::Logo => {
                        self.resolve_title(true, tmdb.as_deref(), imdb.as_deref(), Need::Logo)
                    }
                    Want::Wide => {
                        self.resolve_title(true, tmdb.as_deref(), imdb.as_deref(), Need::Backdrop)
                    }
                    Want::Still => self.resolve_still(
                        tmdb.as_deref(),
                        imdb.as_deref(),
                        *season,
                        *episode,
                    ),
                }
            }
        }
    }

    pub fn start(&mut self, query: &Query, now: Instant) -> bool {
        if self.answers.contains_key(query) || self.open.contains(query) {
            return false;
        }
        if self.paused_for(now).is_some() {
            return false;
        }
        if self.open.len() >= MAX_OPEN_SEARCHES {
            return false;
        }
        self.open.insert(query.clone());
        true
    }

    pub fn finish(&mut self, query: &Query, outcome: Outcome, now: Instant) {
        self.open.remove(query);
        match outcome {
            Outcome::Answer(answer) => {
                self.answers.insert(query.clone(), answer);
            }
            Outcome::Limited(d) => self.pause(d, now),
            Outcome::Rejected => {}
        }
    }

    /// Holds every TMDB request for `d`, as a 429 answer does.
    pub fn pause(&mut self, d: Duration, now: Instant) {
        let until = now + d;
        self.paused_until = Some(match self.paused_until {
            Some(existing) if existing > until => existing,
            _ => until,
        });
    }

    pub fn finish_stale(&mut self, query: &Query) {
        self.open.remove(query);
    }

    pub fn paused_for(&self, now: Instant) -> Option<Duration> {
        let until = self.paused_until?;
        if until > now {
            Some(until - now)
        } else {
            None
        }
    }

    pub fn new_connection(&mut self) {
        self.answers
            .retain(|query, _| !matches!(query, Query::SeriesIds { .. }));
    }

    pub fn clear_pause(&mut self) {
        self.paused_until = None;
    }

    /// True when no TMDB picture search is open.
    pub fn is_idle(&self) -> bool {
        self.open.is_empty()
    }

    fn episode_ids(
        &self,
        series_id: &str,
        known: &Option<(Option<String>, Option<String>)>,
    ) -> EpisodeIds {
        if let Some((tmdb, imdb)) = known {
            let (t, i) = clean_ids(tmdb, imdb);
            if t.is_some() || i.is_some() {
                return EpisodeIds::Have(t, i);
            }
        }
        if series_id.is_empty() {
            return EpisodeIds::Empty;
        }
        let query = Query::SeriesIds {
            series_id: series_id.to_string(),
        };
        match self.answers.get(&query) {
            Some(Answer::SeriesIds { tmdb_id, imdb_id }) => {
                let (t, i) = clean_ids(tmdb_id, imdb_id);
                if t.is_some() || i.is_some() {
                    EpisodeIds::Have(t, i)
                } else {
                    EpisodeIds::Empty
                }
            }
            Some(_) => EpisodeIds::Empty,
            None => EpisodeIds::Ask(query),
        }
    }

    fn resolve_title(
        &self,
        series: bool,
        tmdb_id: Option<&str>,
        imdb_id: Option<&str>,
        need: Need,
    ) -> Resolved {
        if let Some(id) = tmdb_id.filter(|s| valid_tmdb_id(s)) {
            return self.title_images(series, id, need);
        }
        let Some(iid) = imdb_id.filter(|s| valid_imdb_id(s)) else {
            return Resolved::Nothing;
        };
        let query = Query::Find {
            series,
            imdb_id: iid.to_string(),
        };
        match self.answers.get(&query) {
            Some(Answer::FoundTmdbId(Some(id))) if valid_tmdb_id(id) => {
                self.title_images(series, id, need)
            }
            Some(_) => Resolved::Nothing,
            None => Resolved::Ask(query),
        }
    }

    fn title_images(&self, series: bool, tmdb_id: &str, need: Need) -> Resolved {
        let query = Query::Title {
            series,
            tmdb_id: tmdb_id.to_string(),
        };
        match self.answers.get(&query) {
            Some(Answer::Images { logo, backdrop }) => {
                let picked = match need {
                    Need::Logo => logo,
                    Need::Backdrop => backdrop,
                };
                match picked.as_deref().filter(|s| !s.is_empty()) {
                    Some(address) => Resolved::Address(address.to_string()),
                    None => Resolved::Nothing,
                }
            }
            Some(_) => Resolved::Nothing,
            None => Resolved::Ask(query),
        }
    }

    fn series_tmdb_id(&self, tmdb_id: Option<&str>, imdb_id: Option<&str>) -> IdState {
        if let Some(id) = tmdb_id.filter(|s| valid_tmdb_id(s)) {
            return IdState::Id(id.to_string());
        }
        let Some(iid) = imdb_id.filter(|s| valid_imdb_id(s)) else {
            return IdState::Empty;
        };
        let query = Query::Find {
            series: true,
            imdb_id: iid.to_string(),
        };
        match self.answers.get(&query) {
            Some(Answer::FoundTmdbId(Some(id))) if valid_tmdb_id(id) => {
                IdState::Id(id.clone())
            }
            Some(_) => IdState::Empty,
            None => IdState::Ask(query),
        }
    }

    fn resolve_still(
        &self,
        tmdb_id: Option<&str>,
        imdb_id: Option<&str>,
        season: Option<u32>,
        episode: Option<u32>,
    ) -> Resolved {
        let (Some(season), Some(episode)) = (season, episode) else {
            return self.resolve_title(true, tmdb_id, imdb_id, Need::Backdrop);
        };
        let tmdb_id = match self.series_tmdb_id(tmdb_id, imdb_id) {
            IdState::Id(id) => id,
            IdState::Ask(query) => return Resolved::Ask(query),
            IdState::Empty => return Resolved::Nothing,
        };
        let query = Query::Still {
            tmdb_id: tmdb_id.clone(),
            season,
            episode,
        };
        match self.answers.get(&query) {
            Some(Answer::Still(Some(address))) if !address.is_empty() => {
                Resolved::Address(address.clone())
            }
            Some(Answer::Still(_)) => self.title_images(true, &tmdb_id, Need::Backdrop),
            Some(_) => self.title_images(true, &tmdb_id, Need::Backdrop),
            None => Resolved::Ask(query),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::thread::{self, JoinHandle};

    use serde_json::json;

    use crate::aiostreams::AioStreamsClient;
    use crate::mock_jellyfin::{
        MockJellyfinServer, EPISODE_WITH_IMAGE, EPISODE_WITHOUT_IMAGE, MOVIE_WITH_THUMB,
        SERIES_WITH_LOGO, MOCK_TMDB_ACCESS_TOKEN, MOCK_TMDB_API_KEY,
    };
    use crate::tmdb::{from_user_answer, TmdbKey, TmdbKeyState};
    use crate::types::EpisodeOf;

    fn key(api: Option<&str>, token: Option<&str>) -> TmdbKey {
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

    fn mock_client(server: &MockJellyfinServer, key: TmdbKey) -> TmdbClient {
        TmdbClient::new(
            TmdbHosts {
                api: server.images_origin().to_string(),
                images: server.images_origin().to_string(),
            },
            key,
        )
    }

    fn answer(outcome: Outcome) -> Answer {
        match outcome {
            Outcome::Answer(answer) => answer,
            other => panic!("expected an answer, got {other:?}"),
        }
    }

    fn img(file: &str, iso: Option<&str>, vote: f64, width: u64, height: u64) -> Value {
        json!({
            "file_path": file,
            "iso_639_1": iso,
            "vote_average": vote,
            "width": width,
            "height": height,
        })
    }

    #[test]
    fn tmdb_hosts_real_strings() {
        let real = TmdbHosts::real();
        assert_eq!(real.api, "https://api.themoviedb.org");
        assert_eq!(real.images, "https://image.tmdb.org");
    }

    #[test]
    fn choice_logo_language_tiebreaks_svg_and_bad_paths() {
        let images = "https://img.example";
        let it_low = img("/it.png", Some("it"), 1.0, 100, 50);
        let en_high = img("/en.png", Some("en"), 9.0, 100, 50);
        let none_high = img("/none.png", None, 9.5, 100, 50);
        let fr_highest = img("/fr.png", Some("fr"), 10.0, 1000, 500);

        let body = json!({"logos": [none_high.clone(), en_high.clone(), it_low.clone(), fr_highest.clone()]});
        assert_eq!(
            choose_logo(images, &body),
            Some(format!("{images}/t/p/w500/it.png"))
        );

        let body = json!({"logos": [none_high.clone(), en_high.clone(), fr_highest.clone()]});
        assert_eq!(
            choose_logo(images, &body),
            Some(format!("{images}/t/p/w500/en.png"))
        );

        let body = json!({"logos": [none_high.clone(), fr_highest.clone()]});
        assert_eq!(
            choose_logo(images, &body),
            Some(format!("{images}/t/p/w500/none.png"))
        );

        let body = json!({"logos": [fr_highest.clone()]});
        assert_eq!(choose_logo(images, &body), None);

        let body = json!({"logos": [
            img("/b.png", Some("it"), 9.0, 100, 50),
            img("/a.png", Some("it"), 8.0, 999, 50),
        ]});
        assert_eq!(
            choose_logo(images, &body),
            Some(format!("{images}/t/p/w500/b.png"))
        );

        let body = json!({"logos": [
            img("/small.png", Some("it"), 9.0, 100, 50),
            img("/wide.png", Some("it"), 9.0, 200, 50),
        ]});
        assert_eq!(
            choose_logo(images, &body),
            Some(format!("{images}/t/p/w500/wide.png"))
        );

        let body = json!({"logos": [
            img("/bbb.png", Some("it"), 9.0, 200, 50),
            img("/aaa.png", Some("it"), 9.0, 200, 50),
        ]});
        assert_eq!(
            choose_logo(images, &body),
            Some(format!("{images}/t/p/w500/aaa.png"))
        );

        let body = json!({"logos": [img("/logo.svg", Some("it"), 5.0, 100, 30)]});
        assert_eq!(
            choose_logo(images, &body),
            Some(format!("{images}/t/p/w500/logo.png"))
        );
        let body = json!({"logos": [img("/logo.SVG", Some("it"), 5.0, 100, 30)]});
        assert_eq!(
            choose_logo(images, &body),
            Some(format!("{images}/t/p/w500/logo.png"))
        );

        let body = json!({"logos": [
            img("/../secret.png", Some("it"), 10.0, 100, 50),
            img("noslash.png", Some("it"), 10.0, 100, 50),
            img("/dir/a.png", Some("it"), 10.0, 100, 50),
            img("/a b.png", Some("it"), 10.0, 100, 50),
            img("/a..b.png", Some("it"), 10.0, 100, 50),
            img("/", Some("it"), 10.0, 100, 50),
            img("/q.png?x", Some("it"), 10.0, 100, 50),
            img("/é.png", Some("it"), 10.0, 100, 50),
            img("/good.png", Some("it"), 1.0, 100, 50),
        ]});
        assert_eq!(
            choose_logo(images, &body),
            Some(format!("{images}/t/p/w500/good.png"))
        );

        let body = json!({"logos": [img("/../bad.png", Some("it"), 10.0, 100, 50)]});
        assert_eq!(choose_logo(images, &body), None);

        let body = json!({"logos": [
            42,
            {"iso_639_1": "it", "vote_average": 9.0, "width": 100, "height": 50},
            {"file_path": 5},
            {"file_path": "/a.png", "iso_639_1": 7, "vote_average": 9.0, "width": 100, "height": 50},
            {"file_path": "/b.png", "iso_639_1": "it", "width": 100, "height": 50},
            {"file_path": "/c.png", "iso_639_1": "it", "vote_average": "9", "width": 100, "height": 50},
            {"file_path": "/d.png", "iso_639_1": "it", "vote_average": 9.0, "width": "100", "height": 50},
            {"file_path": "/e.png", "iso_639_1": "it", "vote_average": 9.0, "width": 100},
            {"file_path": "/f.png", "vote_average": 9.0, "width": 100, "height": 50},
            img("/ok.png", Some("it"), 1.0, 10, 5),
        ]});
        assert_eq!(
            choose_logo(images, &body),
            Some(format!("{images}/t/p/w500/ok.png"))
        );

        assert_eq!(choose_logo(images, &json!({"logos": "nope"})), None);
        assert_eq!(choose_logo(images, &json!({})), None);
    }

    #[test]
    fn choice_backdrop_and_still_rules() {
        let images = "https://img.example";
        let none = img("/none.png", None, 1.0, 1280, 720);
        let it = img("/it.png", Some("it"), 9.0, 1280, 720);
        let en = img("/en.png", Some("en"), 9.5, 1280, 720);
        let fr = img("/fr.png", Some("fr"), 10.0, 1280, 720);
        let tall = img("/tall.png", None, 10.0, 500, 1000);

        let body = json!({"backdrops": [tall.clone(), en.clone(), it.clone(), none.clone(), fr.clone()]});
        assert_eq!(
            choose_backdrop(images, &body),
            Some(format!("{images}/t/p/w1280/none.png"))
        );

        let body = json!({"backdrops": [en.clone(), it.clone(), fr.clone()]});
        assert_eq!(
            choose_backdrop(images, &body),
            Some(format!("{images}/t/p/w1280/it.png"))
        );

        let body = json!({"backdrops": [en.clone(), fr.clone()]});
        assert_eq!(
            choose_backdrop(images, &body),
            Some(format!("{images}/t/p/w1280/en.png"))
        );

        let body = json!({"backdrops": [fr.clone()]});
        assert_eq!(choose_backdrop(images, &body), None);

        let body = json!({"backdrops": [tall.clone()]});
        assert_eq!(choose_backdrop(images, &body), None);

        let square = img("/square.png", None, 1.0, 100, 100);
        let body = json!({"backdrops": [square]});
        assert_eq!(
            choose_backdrop(images, &body),
            Some(format!("{images}/t/p/w1280/square.png"))
        );

        let body = json!({"backdrops": [
            img("/b.png", None, 8.0, 1280, 720),
            img("/a.png", None, 9.0, 1280, 720),
        ]});
        assert_eq!(
            choose_backdrop(images, &body),
            Some(format!("{images}/t/p/w1280/a.png"))
        );

        let body = json!({"backdrops": [
            img("/narrow.png", None, 9.0, 1280, 720),
            img("/wider.png", None, 9.0, 1920, 1080),
        ]});
        assert_eq!(
            choose_backdrop(images, &body),
            Some(format!("{images}/t/p/w1280/wider.png"))
        );

        let body = json!({"backdrops": [
            img("/zzz.png", None, 9.0, 1920, 1080),
            img("/aaa.png", None, 9.0, 1920, 1080),
        ]});
        assert_eq!(
            choose_backdrop(images, &body),
            Some(format!("{images}/t/p/w1280/aaa.png"))
        );

        let body = json!({"stills": [tall, en, it, none, fr]});
        assert_eq!(
            choose_still(images, &body),
            Some(format!("{images}/t/p/w300/none.png"))
        );
    }

    #[test]
    fn choices_tie_breaks_and_language_rules_for_stills() {
        let images = "https://img.example";
        let it_high = img("/it.png", Some("it"), 9.0, 300, 200);
        let en_high = img("/en.png", Some("en"), 10.0, 300, 200);
        let none_low = img("/none.png", None, 1.0, 300, 200);
        let tall = img("/tall.png", None, 10.0, 100, 300);
        let fr = img("/fr.png", Some("fr"), 10.0, 300, 200);
        let body = json!({"stills": [fr, tall, en_high, it_high, none_low]});
        assert_eq!(
            choose_still(images, &body),
            Some(format!("{images}/t/p/w300/none.png"))
        );

        let body = json!({"stills": [
            img("/it.png", Some("it"), 5.0, 300, 200),
            img("/en.png", Some("en"), 9.0, 300, 200),
        ]});
        assert_eq!(
            choose_still(images, &body),
            Some(format!("{images}/t/p/w300/it.png"))
        );

        let body = json!({"stills": [
            img("/b.png", Some("en"), 5.0, 300, 200),
            img("/a.png", Some("en"), 5.0, 300, 200),
        ]});
        assert_eq!(
            choose_still(images, &body),
            Some(format!("{images}/t/p/w300/a.png"))
        );
    }

    #[test]
    fn client_answers_questions_against_mock() {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        let client = mock_client(&server, key(None, Some(MOCK_TMDB_ACCESS_TOKEN)));
        let images = server.images_origin();

        let find = answer(client.ask(&Query::Find {
            series: false,
            imdb_id: "tt70000000".to_string(),
        }));
        assert_eq!(find, Answer::FoundTmdbId(Some("500000".to_string())));

        let title = answer(client.ask(&Query::Title {
            series: false,
            tmdb_id: "500000".to_string(),
        }));
        assert_eq!(
            title,
            Answer::Images {
                logo: Some(format!("{images}/t/p/w500/logo_wide.png")),
                backdrop: Some(format!("{images}/t/p/w1280/backdrop_00.png")),
            }
        );

        let find_series = answer(client.ask(&Query::Find {
            series: true,
            imdb_id: "tt70000024".to_string(),
        }));
        assert_eq!(find_series, Answer::FoundTmdbId(Some("500024".to_string())));

        let find_movie_flag_on_series = answer(client.ask(&Query::Find {
            series: false,
            imdb_id: "tt70000024".to_string(),
        }));
        assert_eq!(find_movie_flag_on_series, Answer::FoundTmdbId(None));

        let title_series = answer(client.ask(&Query::Title {
            series: true,
            tmdb_id: "500024".to_string(),
        }));
        assert_eq!(
            title_series,
            Answer::Images {
                logo: Some(format!("{images}/t/p/w500/logo_00.png")),
                backdrop: Some(format!("{images}/t/p/w1280/backdrop_00.png")),
            }
        );

        let still = answer(client.ask(&Query::Still {
            tmdb_id: "500025".to_string(),
            season: 1,
            episode: 3,
        }));
        match still {
            Answer::Still(Some(address)) => {
                assert!(
                    address.starts_with(&format!("{images}/t/p/w300/still_")),
                    "unexpected still address {address}"
                );
            }
            other => panic!("expected a still, got {other:?}"),
        }

        let no_still = answer(client.ask(&Query::Still {
            tmdb_id: "500024".to_string(),
            season: 1,
            episode: 3,
        }));
        assert_eq!(no_still, Answer::Still(None));

        let unknown_find = answer(client.ask(&Query::Find {
            series: false,
            imdb_id: "tt99999999".to_string(),
        }));
        assert_eq!(unknown_find, Answer::FoundTmdbId(None));
        let unknown_title = answer(client.ask(&Query::Title {
            series: false,
            tmdb_id: "999999".to_string(),
        }));
        assert_eq!(
            unknown_title,
            Answer::Images {
                logo: None,
                backdrop: None
            }
        );
        let unknown_still = answer(client.ask(&Query::Still {
            tmdb_id: "999999".to_string(),
            season: 1,
            episode: 1,
        }));
        assert_eq!(unknown_still, Answer::Still(None));
    }

    #[test]
    fn client_auth_modes_and_token_fallback() {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        let query = Query::Title {
            series: false,
            tmdb_id: "500000".to_string(),
        };

        server.clear_requests();
        let token_only = mock_client(&server, key(None, Some(MOCK_TMDB_ACCESS_TOKEN)));
        assert!(matches!(
            token_only.ask(&query),
            Outcome::Answer(Answer::Images { logo: Some(_), .. })
        ));
        let recs = server.requests();
        assert_eq!(recs.len(), 1);
        let bearer = format!("Bearer {MOCK_TMDB_ACCESS_TOKEN}");
        assert_eq!(recs[0].header("Authorization"), Some(bearer.as_str()));
        assert!(!recs[0].target.contains("api_key"));

        server.clear_requests();
        let key_only = mock_client(&server, key(Some(MOCK_TMDB_API_KEY), None));
        assert!(matches!(
            key_only.ask(&query),
            Outcome::Answer(Answer::Images { logo: Some(_), .. })
        ));
        let recs = server.requests();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].header("Authorization"), None);
        assert!(recs[0]
            .target
            .contains(&format!("api_key={MOCK_TMDB_API_KEY}")));

        server.clear_requests();
        let both = mock_client(
            &server,
            key(Some(MOCK_TMDB_API_KEY), Some(MOCK_TMDB_ACCESS_TOKEN)),
        );
        assert!(matches!(
            both.ask(&query),
            Outcome::Answer(Answer::Images { logo: Some(_), .. })
        ));
        let recs = server.requests();
        assert_eq!(recs.len(), 1);
        let bearer = format!("Bearer {MOCK_TMDB_ACCESS_TOKEN}");
        assert_eq!(recs[0].header("Authorization"), Some(bearer.as_str()));
        assert!(!recs[0].target.contains("api_key"));

        server.clear_requests();
        let wrong_token = mock_client(
            &server,
            key(Some(MOCK_TMDB_API_KEY), Some("wrong-token")),
        );
        assert!(matches!(
            wrong_token.ask(&query),
            Outcome::Answer(Answer::Images { logo: Some(_), .. })
        ));
        let recs = server.requests();
        assert_eq!(recs.len(), 2);
        assert_eq!(recs[0].header("Authorization"), Some("Bearer wrong-token"));
        assert!(!recs[0].target.contains("api_key"));
        assert_eq!(recs[1].header("Authorization"), None);
        assert!(recs[1]
            .target
            .contains(&format!("api_key={MOCK_TMDB_API_KEY}")));

        server.clear_requests();
        let next_query = Query::Title {
            series: true,
            tmdb_id: "500024".to_string(),
        };
        assert!(matches!(
            wrong_token.ask(&next_query),
            Outcome::Answer(Answer::Images { logo: Some(_), .. })
        ));
        let recs = server.requests();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].header("Authorization"), None);
        assert!(recs[0]
            .target
            .contains(&format!("api_key={MOCK_TMDB_API_KEY}")));
    }

    #[test]
    fn client_requests_never_carry_instance_secrets() {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        let client = mock_client(
            &server,
            key(Some(MOCK_TMDB_API_KEY), Some(MOCK_TMDB_ACCESS_TOKEN)),
        );
        server.clear_requests();
        let _ = client.ask(&Query::Find {
            series: false,
            imdb_id: "tt70000000".to_string(),
        });
        let _ = client.ask(&Query::Title {
            series: false,
            tmdb_id: "500000".to_string(),
        });
        let _ = client.ask(&Query::Still {
            tmdb_id: "500025".to_string(),
            season: 1,
            episode: 3,
        });
        let cfg = server.default_config();
        let secrets = [
            cfg.uuid.clone(),
            cfg.password.clone(),
            "mock-auth-token-1".to_string(),
            "mock-profile-token-1".to_string(),
        ];
        let recorded: Vec<_> = server
            .requests()
            .into_iter()
            .filter(|r| r.target.starts_with("/3/"))
            .collect();
        assert!(!recorded.is_empty());
        for req in &recorded {
            for name in ["X-Emby-Token", "X-Emby-Authorization"] {
                assert_eq!(req.header(name), None, "{name} on {}", req.target);
            }
            for (name, value) in &req.headers {
                for secret in &secrets {
                    assert!(
                        !name.contains(secret) && !value.contains(secret),
                        "header {name}: {value} leaked {secret}"
                    );
                }
            }
            for secret in &secrets {
                assert!(
                    !req.target.contains(secret),
                    "target {} leaked {secret}",
                    req.target
                );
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

    fn serve_once(
        status: &'static str,
        headers: Vec<(&'static str, String)>,
        body: &'static str,
    ) -> (SocketAddr, JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind listener");
        let addr = listener.local_addr().expect("local addr");
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let _ = read_head(&mut stream);
            let mut response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
                body.len()
            );
            for (name, value) in &headers {
                response.push_str(&format!("{name}: {value}\r\n"));
            }
            response.push_str("\r\n");
            response.push_str(body);
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        });
        (addr, handle)
    }

    fn serve_retry_headers(values: Vec<Option<&'static str>>) -> (SocketAddr, JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind listener");
        let addr = listener.local_addr().expect("local addr");
        let handle = thread::spawn(move || {
            for value in values {
                let (mut stream, _) = listener.accept().expect("accept");
                let _ = read_head(&mut stream);
                let extra = match value {
                    Some(v) => format!("Retry-After: {v}\r\n"),
                    None => String::new(),
                };
                let response = format!(
                    "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nContent-Length: 0\r\n{extra}Connection: close\r\n\r\n"
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (addr, handle)
    }

    fn local_client(addr: SocketAddr) -> TmdbClient {
        TmdbClient::new(
            TmdbHosts {
                api: format!("http://{addr}"),
                images: format!("http://{addr}"),
            },
            key(Some("local-key"), None),
        )
    }

    fn find_query() -> Query {
        Query::Find {
            series: false,
            imdb_id: "tt123".to_string(),
        }
    }

    #[test]
    fn client_http_failures_and_retry_after() {
        let find_nothing = Outcome::Answer(Answer::FoundTmdbId(None));

        let (addr, handle) = serve_once(
            "429 Too Many Requests",
            vec![("Retry-After", "7".to_string())],
            "",
        );
        assert_eq!(
            local_client(addr).ask(&find_query()),
            Outcome::Limited(Duration::from_secs(7))
        );
        handle.join().expect("429 listener");

        let (addr, handle) = serve_once("429 Too Many Requests", Vec::new(), "");
        assert_eq!(
            local_client(addr).ask(&find_query()),
            Outcome::Limited(Duration::from_secs(30))
        );
        handle.join().expect("429 no header listener");

        let (addr, handle) = serve_retry_headers(vec![
            Some("0"),
            Some("1"),
            Some("9999"),
            Some("-10"),
            Some("soon"),
        ]);
        let client = local_client(addr);
        let mut got = Vec::new();
        for _ in 0..5 {
            match client.ask(&find_query()) {
                Outcome::Limited(d) => got.push(d.as_secs()),
                other => panic!("expected Limited, got {other:?}"),
            }
        }
        assert_eq!(got, vec![5, 5, 300, 5, 30]);
        handle.join().expect("retry clamp listener");

        let (addr, handle) = serve_once("401 Unauthorized", Vec::new(), "{}");
        assert_eq!(local_client(addr).ask(&find_query()), Outcome::Rejected);
        handle.join().expect("401 listener");

        let (addr, handle) = serve_once("500 Internal Server Error", Vec::new(), "{}");
        assert_eq!(local_client(addr).ask(&find_query()), find_nothing);
        handle.join().expect("500 listener");

        let trap = TcpListener::bind("127.0.0.1:0").expect("bind trap");
        trap.set_nonblocking(true).unwrap();
        let trap_addr = trap.local_addr().unwrap();
        let (addr, handle) = serve_once(
            "302 Found",
            vec![("Location", format!("http://{trap_addr}/steal"))],
            "",
        );
        assert_eq!(local_client(addr).ask(&find_query()), find_nothing);
        handle.join().expect("302 listener");
        thread::sleep(Duration::from_millis(50));
        assert!(
            matches!(trap.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock),
            "redirect target must receive no request"
        );

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind closed");
        let closed = listener.local_addr().expect("closed addr");
        drop(listener);
        let start = Instant::now();
        assert_eq!(local_client(closed).ask(&find_query()), find_nothing);
        assert!(start.elapsed() < Duration::from_secs(7));

        let (addr, handle) = serve_once("200 OK", Vec::new(), "not json at all");
        assert_eq!(local_client(addr).ask(&find_query()), find_nothing);
        handle.join().expect("garbage listener");

        let server = MockJellyfinServer::start().expect("mock jellyfin");
        let client = mock_client(&server, key(Some(MOCK_TMDB_API_KEY), None));
        server.set_tmdb_limited(true);
        assert_eq!(
            client.ask(&find_query()),
            Outcome::Limited(Duration::from_secs(7))
        );
        server.set_tmdb_limited(false);
        server.set_tmdb_rejects(true);
        assert_eq!(client.ask(&find_query()), Outcome::Rejected);
        server.set_tmdb_rejects(false);
        assert_eq!(client.ask(&find_query()), find_nothing);
    }

    #[test]
    fn facts_ask_film_directors_cast_dates_and_exact_targets() {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        server.set_tmdb_title(
            false,
            "900001",
            json!({
                "id": 900001,
                "release_date": "2021-05-14",
                "credits": {
                    "crew": [
                        {"job": "Producer", "name": "Prod One"},
                        {"job": "Director", "name": "Dir One"},
                        {"job": "Writer", "name": "Writer"},
                        {"job": "Director", "name": "Dir Two"}
                    ],
                    "cast": [
                        {"name": "Actor Six", "order": 5},
                        {"name": "Actor Three", "order": 2},
                        {"name": "Actor One", "order": 0},
                        {"name": "Actor Five", "order": 4},
                        {"name": "Actor Two", "order": 1},
                        {"name": "Actor Four", "order": 3}
                    ]
                }
            }),
        );
        server.set_tmdb_title(
            true,
            "900002",
            json!({
                "id": 900002,
                "first_air_date": "2019-09-02",
                "last_episode_to_air": {"air_date": "2026-12-28"}
            }),
        );
        let client = mock_client(&server, key(None, Some(MOCK_TMDB_ACCESS_TOKEN)));
        server.clear_requests();

        assert_eq!(
            client.ask_facts(&FactsQuery::Title {
                series: false,
                tmdb_id: "900001".to_string(),
            }),
            FactsOutcome::Answer(FactsAnswer::Dates(TitleDates {
                release_date: Some("2021-05-14".to_string()),
                last_episode_date: None,
                directors: vec!["Dir One".to_string(), "Dir Two".to_string()],
                cast: vec![
                    "Actor One".to_string(),
                    "Actor Two".to_string(),
                    "Actor Three".to_string(),
                    "Actor Four".to_string(),
                    "Actor Five".to_string(),
                ],
                season_start: None,
                miniseries: false,
                ended: false,
            }))
        );
        let recs = server.requests();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].target, "/3/movie/900001?append_to_response=credits");

        server.clear_requests();
        assert_eq!(
            client.ask_facts(&FactsQuery::Title {
                series: true,
                tmdb_id: "900002".to_string(),
            }),
            FactsOutcome::Answer(FactsAnswer::Dates(TitleDates {
                release_date: Some("2019-09-02".to_string()),
                last_episode_date: Some("2026-12-28".to_string()),
                directors: Vec::new(),
                cast: Vec::new(),
                season_start: None,
                miniseries: false,
                ended: false,
            }))
        );
        let recs = server.requests();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].target, "/3/tv/900002");
    }

    #[test]
    fn facts_dates_and_names_rules_and_bad_shapes() {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        let client = mock_client(&server, key(None, Some(MOCK_TMDB_ACCESS_TOKEN)));
        for (index, date) in [
            json!(null),
            json!(""),
            json!("2026"),
            json!("2026-02-30"),
            json!("2026-01-15T00:00:00"),
        ]
        .into_iter()
        .enumerate()
        {
            let id = format!("9100{:02}", index);
            server.set_tmdb_title(false, &id, json!({"release_date": date}));
            assert_eq!(
                client.ask_facts(&FactsQuery::Title {
                    series: false,
                    tmdb_id: id.clone(),
                }),
                FactsOutcome::Answer(FactsAnswer::Dates(TitleDates::default())),
                "film date {index}"
            );
            server.set_tmdb_title(true, &id, json!({"first_air_date": date}));
            assert_eq!(
                client.ask_facts(&FactsQuery::Title {
                    series: true,
                    tmdb_id: id,
                }),
                FactsOutcome::Answer(FactsAnswer::Dates(TitleDates::default())),
                "series date {index}"
            );
        }

        // Missing credits, cast entries without a name, trimmed and repeated names.
        server.set_tmdb_title(false, "910099", json!({"release_date": "2020-02-29"}));
        assert_eq!(
            client.ask_facts(&FactsQuery::Title {
                series: false,
                tmdb_id: "910099".to_string(),
            }),
            FactsOutcome::Answer(FactsAnswer::Dates(TitleDates {
                release_date: Some("2020-02-29".to_string()),
                last_episode_date: None,
                directors: Vec::new(),
                cast: Vec::new(),
                season_start: None,
                miniseries: false,
                ended: false,
            }))
        );

        server.set_tmdb_title(
            false,
            "910098",
            json!({
                "release_date": "2020-02-29",
                "credits": {
                    "crew": [
                        {"job": "Producer", "name": "Prod One"},
                        {"job": "Director", "name": "  Dir One  "},
                        {"job": "Director", "name": "Dir One"},
                        {"job": "Director", "name": ""},
                        {"job": "Director", "name": "http://evil.example"},
                        {"job": "Director"},
                        {"job": "director", "name": "Lower Job"},
                        {"job": "Director", "name": "Dir Three"}
                    ],
                    "cast": [
                        {"name": "No Order A"},
                        {"name": 42, "order": 0},
                        {"order": 1},
                        {"name": "Order Two", "order": 2},
                        {"name": "Tie First", "order": 3},
                        {"name": "Tie Second", "order": 3},
                        {"name": "Order Two ", "order": 4},
                        {"name": "https://bad", "order": 5},
                        {"name": "Trim Me", "order": 6},
                        {"name": "  Trim Me ", "order": 7},
                        {"name": "Late", "order": 9}
                    ]
                }
            }),
        );
        assert_eq!(
            client.ask_facts(&FactsQuery::Title {
                series: false,
                tmdb_id: "910098".to_string(),
            }),
            FactsOutcome::Answer(FactsAnswer::Dates(TitleDates {
                release_date: Some("2020-02-29".to_string()),
                last_episode_date: None,
                directors: vec!["Dir One".to_string(), "Dir Three".to_string()],
                cast: vec![
                    "Order Two".to_string(),
                    "Tie First".to_string(),
                    "Tie Second".to_string(),
                    "Trim Me".to_string(),
                    "Late".to_string(),
                ],
                season_start: None,
                miniseries: false,
                ended: false,
            }))
        );
    }

    #[test]
    fn facts_find_answers_by_kind_and_handles_missing_ids() {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        let client = mock_client(&server, key(None, Some(MOCK_TMDB_ACCESS_TOKEN)));

        // A film in the dataset is found as a film, not as a series.
        assert_eq!(
            client.ask_facts(&FactsQuery::Find {
                series: false,
                imdb_id: "tt70000000".to_string(),
            }),
            FactsOutcome::Answer(FactsAnswer::TmdbId(Some("500000".to_string())))
        );
        assert_eq!(
            client.ask_facts(&FactsQuery::Find {
                series: true,
                imdb_id: "tt70000000".to_string(),
            }),
            FactsOutcome::Answer(FactsAnswer::TmdbId(None))
        );

        server.set_tmdb_found(true, "tt12345678", Some("888001"));
        assert_eq!(
            client.ask_facts(&FactsQuery::Find {
                series: true,
                imdb_id: "tt12345678".to_string(),
            }),
            FactsOutcome::Answer(FactsAnswer::TmdbId(Some("888001".to_string())))
        );
        assert_eq!(
            client.ask_facts(&FactsQuery::Find {
                series: false,
                imdb_id: "tt12345678".to_string(),
            }),
            FactsOutcome::Answer(FactsAnswer::TmdbId(None))
        );

        server.set_tmdb_found(false, "tt12345679", None);
        assert_eq!(
            client.ask_facts(&FactsQuery::Find {
                series: false,
                imdb_id: "tt12345679".to_string(),
            }),
            FactsOutcome::Answer(FactsAnswer::TmdbId(None))
        );

        // Unknown to dataset and overrides: 404, read as "nothing".
        assert_eq!(
            client.ask_facts(&FactsQuery::Find {
                series: false,
                imdb_id: "tt99999999".to_string(),
            }),
            FactsOutcome::Answer(FactsAnswer::TmdbId(None))
        );
    }

    #[test]
    fn facts_http_failures_keep_network_errors_apart_from_nothing() {
        let find_query = FactsQuery::Find {
            series: false,
            imdb_id: "tt123".to_string(),
        };
        let title_query = FactsQuery::Title {
            series: false,
            tmdb_id: "123".to_string(),
        };
        let no_id = FactsOutcome::Answer(FactsAnswer::TmdbId(None));
        let no_dates = FactsOutcome::Answer(FactsAnswer::Dates(TitleDates::default()));

        let (addr, handle) = serve_once("404 Not Found", Vec::new(), "{}");
        assert_eq!(local_client(addr).ask_facts(&title_query), no_dates);
        handle.join().expect("404 title listener");

        let (addr, handle) = serve_once("404 Not Found", Vec::new(), "{}");
        assert_eq!(local_client(addr).ask_facts(&find_query), no_id);
        handle.join().expect("404 find listener");

        let (addr, handle) = serve_once("500 Internal Server Error", Vec::new(), "{}");
        assert_eq!(
            local_client(addr).ask_facts(&title_query),
            FactsOutcome::Failed
        );
        handle.join().expect("500 listener");

        let (addr, handle) = serve_once("200 OK", Vec::new(), "not json at all");
        assert_eq!(
            local_client(addr).ask_facts(&title_query),
            FactsOutcome::Failed
        );
        handle.join().expect("garbage listener");

        let (addr, handle) = serve_once("200 OK", Vec::new(), "[1, 2]");
        assert_eq!(
            local_client(addr).ask_facts(&title_query),
            FactsOutcome::Failed
        );
        handle.join().expect("list title listener");

        let (addr, handle) = serve_once("200 OK", Vec::new(), "[1, 2]");
        assert_eq!(
            local_client(addr).ask_facts(&find_query),
            FactsOutcome::Failed
        );
        handle.join().expect("list find listener");

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind closed");
        let closed = listener.local_addr().expect("closed addr");
        drop(listener);
        assert_eq!(
            local_client(closed).ask_facts(&title_query),
            FactsOutcome::Failed
        );

        let (addr, handle) = serve_once(
            "429 Too Many Requests",
            vec![("Retry-After", "7".to_string())],
            "",
        );
        assert_eq!(
            local_client(addr).ask_facts(&title_query),
            FactsOutcome::Limited(Duration::from_secs(7))
        );
        handle.join().expect("429 listener");

        let (addr, handle) = serve_once("401 Unauthorized", Vec::new(), "{}");
        assert_eq!(
            local_client(addr).ask_facts(&find_query),
            FactsOutcome::Rejected
        );
        handle.join().expect("401 listener");
    }

    #[test]
    fn facts_bad_ids_answer_nothing_without_requests() {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        let client = mock_client(&server, key(Some(MOCK_TMDB_API_KEY), None));
        server.clear_requests();

        for id in ["", "abc", "12a", " 12"] {
            assert_eq!(
                client.ask_facts(&FactsQuery::Title {
                    series: false,
                    tmdb_id: id.to_string(),
                }),
                FactsOutcome::Answer(FactsAnswer::Dates(TitleDates::default()))
            );
            assert_eq!(
                client.ask_facts(&FactsQuery::Title {
                    series: true,
                    tmdb_id: id.to_string(),
                }),
                FactsOutcome::Answer(FactsAnswer::Dates(TitleDates::default()))
            );
        }
        for id in ["", "123", "tt", "tt12a", "TT123"] {
            assert_eq!(
                client.ask_facts(&FactsQuery::Find {
                    series: false,
                    imdb_id: id.to_string(),
                }),
                FactsOutcome::Answer(FactsAnswer::TmdbId(None))
            );
            assert_eq!(
                client.ask_facts(&FactsQuery::Find {
                    series: true,
                    imdb_id: id.to_string(),
                }),
                FactsOutcome::Answer(FactsAnswer::TmdbId(None))
            );
        }
        assert!(server.requests().is_empty());
    }

    #[test]
    fn picture_questions_still_treat_404_as_nothing() {
        let (addr, handle) = serve_once("404 Not Found", Vec::new(), "{}");
        assert_eq!(
            local_client(addr).ask(&find_query()),
            Outcome::Answer(Answer::FoundTmdbId(None))
        );
        handle.join().expect("404 find listener");

        let (addr, handle) = serve_once("404 Not Found", Vec::new(), "{}");
        assert_eq!(
            local_client(addr).ask(&Query::Title {
                series: false,
                tmdb_id: "123".to_string(),
            }),
            Outcome::Answer(Answer::Images {
                logo: None,
                backdrop: None,
            })
        );
        handle.join().expect("404 title listener");

        let (addr, handle) = serve_once("404 Not Found", Vec::new(), "{}");
        assert_eq!(
            local_client(addr).ask(&Query::Still {
                tmdb_id: "123".to_string(),
                season: 1,
                episode: 1,
            }),
            Outcome::Answer(Answer::Still(None))
        );
        handle.join().expect("404 still listener");
    }

    #[test]
    fn facts_mock_defaults_and_series_with_logo() {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        let client = mock_client(&server, key(None, Some(MOCK_TMDB_ACCESS_TOKEN)));

        // Default film: empty release date, empty credits.
        assert_eq!(
            client.ask_facts(&FactsQuery::Title {
                series: false,
                tmdb_id: "500000".to_string(),
            }),
            FactsOutcome::Answer(FactsAnswer::Dates(TitleDates::default()))
        );
        // Default series: empty first air date, null last episode.
        assert_eq!(
            client.ask_facts(&FactsQuery::Title {
                series: true,
                tmdb_id: "500025".to_string(),
            }),
            FactsOutcome::Answer(FactsAnswer::Dates(TitleDates::default()))
        );
        // Series with logo: its premiere date and an episode 3 days ago.
        let dates = match client.ask_facts(&FactsQuery::Title {
            series: true,
            tmdb_id: "500024".to_string(),
        }) {
            FactsOutcome::Answer(FactsAnswer::Dates(dates)) => dates,
            other => panic!("expected dates, got {other:?}"),
        };
        assert_eq!(dates.release_date.as_deref(), Some("2024-01-26"));
        let last = dates.last_episode_date.expect("last episode date");
        assert_eq!(
            crate::tmdb_titles::days_between(&last, &crate::tmdb_titles::today()),
            Some(3)
        );
        assert!(dates.directors.is_empty());
        assert!(dates.cast.is_empty());

        // Unknown titles are 404, read as nothing.
        assert_eq!(
            client.ask_facts(&FactsQuery::Title {
                series: false,
                tmdb_id: "999999".to_string(),
            }),
            FactsOutcome::Answer(FactsAnswer::Dates(TitleDates::default()))
        );
        assert_eq!(
            client.ask_facts(&FactsQuery::Title {
                series: true,
                tmdb_id: "999999".to_string(),
            }),
            FactsOutcome::Answer(FactsAnswer::Dates(TitleDates::default()))
        );
    }

    #[test]
    fn searches_walk_title_episode_and_still_fallback() {
        let t0 = Instant::now();

        // Film with IMDb only: Find, then Title, each asked once.
        let mut s = TmdbSearches::new();
        let film = Subject::Title {
            series: false,
            tmdb_id: None,
            imdb_id: Some("tt1234567".to_string()),
        };
        let find_q = Query::Find {
            series: false,
            imdb_id: "tt1234567".to_string(),
        };
        assert_eq!(s.resolve(&film, Want::Logo), Resolved::Ask(find_q.clone()));
        assert!(s.start(&find_q, t0));
        assert!(!s.start(&find_q, t0));
        s.finish(
            &find_q,
            Outcome::Answer(Answer::FoundTmdbId(Some("42".to_string()))),
            t0,
        );
        let title_q = Query::Title {
            series: false,
            tmdb_id: "42".to_string(),
        };
        assert_eq!(s.resolve(&film, Want::Logo), Resolved::Ask(title_q.clone()));
        assert!(s.start(&title_q, t0));
        s.finish(
            &title_q,
            Outcome::Answer(Answer::Images {
                logo: Some("L".to_string()),
                backdrop: Some("B".to_string()),
            }),
            t0,
        );
        assert_eq!(s.resolve(&film, Want::Logo), Resolved::Address("L".to_string()));
        assert_eq!(s.resolve(&film, Want::Wide), Resolved::Address("B".to_string()));
        assert_eq!(s.resolve(&film, Want::Still), Resolved::Address("B".to_string()));
        assert!(!s.start(&find_q, t0));
        assert!(!s.start(&title_q, t0));

        // A "nothing" answer is also remembered, never asked again.
        let mut s = TmdbSearches::new();
        let film2 = Subject::Title {
            series: false,
            tmdb_id: None,
            imdb_id: Some("tt7654321".to_string()),
        };
        let find_q2 = Query::Find {
            series: false,
            imdb_id: "tt7654321".to_string(),
        };
        assert_eq!(s.resolve(&film2, Want::Logo), Resolved::Ask(find_q2.clone()));
        s.finish(&find_q2, Outcome::Answer(Answer::FoundTmdbId(None)), t0);
        assert_eq!(s.resolve(&film2, Want::Logo), Resolved::Nothing);
        assert_eq!(s.resolve(&film2, Want::Wide), Resolved::Nothing);
        assert!(!s.start(&find_q2, t0));

        // Title answered with no pictures.
        let mut s = TmdbSearches::new();
        let film3 = Subject::Title {
            series: false,
            tmdb_id: Some("7".to_string()),
            imdb_id: None,
        };
        let title_q3 = Query::Title {
            series: false,
            tmdb_id: "7".to_string(),
        };
        assert_eq!(s.resolve(&film3, Want::Logo), Resolved::Ask(title_q3.clone()));
        s.finish(
            &title_q3,
            Outcome::Answer(Answer::Images {
                logo: None,
                backdrop: None,
            }),
            t0,
        );
        assert_eq!(s.resolve(&film3, Want::Logo), Resolved::Nothing);
        assert_eq!(s.resolve(&film3, Want::Wide), Resolved::Nothing);
        assert!(!s.start(&title_q3, t0));

        // Episode with known ids: Still, then the series backdrop.
        let mut s = TmdbSearches::new();
        let episode = Subject::Episode {
            series_id: "sid".to_string(),
            known: Some((Some("100".to_string()), Some("tt999".to_string()))),
            season: Some(1),
            episode: Some(2),
        };
        let still_q = Query::Still {
            tmdb_id: "100".to_string(),
            season: 1,
            episode: 2,
        };
        let title_q = Query::Title {
            series: true,
            tmdb_id: "100".to_string(),
        };
        assert_eq!(s.resolve(&episode, Want::Still), Resolved::Ask(still_q.clone()));
        assert!(s.start(&still_q, t0));
        s.finish(&still_q, Outcome::Answer(Answer::Still(None)), t0);
        assert_eq!(s.resolve(&episode, Want::Still), Resolved::Ask(title_q.clone()));
        assert!(s.start(&title_q, t0));
        s.finish(
            &title_q,
            Outcome::Answer(Answer::Images {
                logo: Some("EL".to_string()),
                backdrop: Some("EB".to_string()),
            }),
            t0,
        );
        assert_eq!(s.resolve(&episode, Want::Still), Resolved::Address("EB".to_string()));
        assert_eq!(s.resolve(&episode, Want::Logo), Resolved::Address("EL".to_string()));
        assert_eq!(s.resolve(&episode, Want::Wide), Resolved::Address("EB".to_string()));

        // Still on an episode without season or episode goes straight to the backdrop.
        let mut s = TmdbSearches::new();
        let episode_no_numbers = Subject::Episode {
            series_id: "sid".to_string(),
            known: Some((Some("100".to_string()), None)),
            season: None,
            episode: Some(2),
        };
        let title_q = Query::Title {
            series: true,
            tmdb_id: "100".to_string(),
        };
        assert_eq!(
            s.resolve(&episode_no_numbers, Want::Still),
            Resolved::Ask(title_q.clone())
        );
        s.finish(
            &title_q,
            Outcome::Answer(Answer::Images {
                logo: None,
                backdrop: Some("B".to_string()),
            }),
            t0,
        );
        assert_eq!(
            s.resolve(&episode_no_numbers, Want::Still),
            Resolved::Address("B".to_string())
        );

        // Episode without known ids asks SeriesIds first.
        let mut s = TmdbSearches::new();
        let episode2 = Subject::Episode {
            series_id: "sid2".to_string(),
            known: None,
            season: Some(2),
            episode: Some(4),
        };
        let ids_q = Query::SeriesIds {
            series_id: "sid2".to_string(),
        };
        assert_eq!(s.resolve(&episode2, Want::Logo), Resolved::Ask(ids_q.clone()));
        assert!(s.start(&ids_q, t0));
        s.finish(
            &ids_q,
            Outcome::Answer(Answer::SeriesIds {
                tmdb_id: Some("200".to_string()),
                imdb_id: Some("tt200".to_string()),
            }),
            t0,
        );
        let title_q = Query::Title {
            series: true,
            tmdb_id: "200".to_string(),
        };
        assert_eq!(s.resolve(&episode2, Want::Wide), Resolved::Ask(title_q.clone()));
        s.finish(
            &title_q,
            Outcome::Answer(Answer::Images {
                logo: Some("L2".to_string()),
                backdrop: Some("B2".to_string()),
            }),
            t0,
        );
        assert_eq!(s.resolve(&episode2, Want::Logo), Resolved::Address("L2".to_string()));
        let still_q = Query::Still {
            tmdb_id: "200".to_string(),
            season: 2,
            episode: 4,
        };
        assert_eq!(s.resolve(&episode2, Want::Still), Resolved::Ask(still_q));

        // Episode with only an IMDb id finds the series TMDB id first.
        let mut s = TmdbSearches::new();
        let episode3 = Subject::Episode {
            series_id: "sid3".to_string(),
            known: Some((None, Some("tt300".to_string()))),
            season: Some(1),
            episode: Some(1),
        };
        let find_q = Query::Find {
            series: true,
            imdb_id: "tt300".to_string(),
        };
        assert_eq!(s.resolve(&episode3, Want::Still), Resolved::Ask(find_q.clone()));
        s.finish(
            &find_q,
            Outcome::Answer(Answer::FoundTmdbId(Some("300".to_string()))),
            t0,
        );
        let still_q = Query::Still {
            tmdb_id: "300".to_string(),
            season: 1,
            episode: 1,
        };
        assert_eq!(s.resolve(&episode3, Want::Still), Resolved::Ask(still_q.clone()));
        s.finish(&still_q, Outcome::Answer(Answer::Still(None)), t0);
        let title_q = Query::Title {
            series: true,
            tmdb_id: "300".to_string(),
        };
        assert_eq!(s.resolve(&episode3, Want::Still), Resolved::Ask(title_q.clone()));
        s.finish(
            &title_q,
            Outcome::Answer(Answer::Images {
                logo: None,
                backdrop: Some("B3".to_string()),
            }),
            t0,
        );
        assert_eq!(s.resolve(&episode3, Want::Still), Resolved::Address("B3".to_string()));

        // Still on a Title subject is its backdrop.
        let mut s = TmdbSearches::new();
        let series_subject = Subject::Title {
            series: true,
            tmdb_id: Some("9".to_string()),
            imdb_id: None,
        };
        let title_q = Query::Title {
            series: true,
            tmdb_id: "9".to_string(),
        };
        assert_eq!(
            s.resolve(&series_subject, Want::Still),
            Resolved::Ask(title_q.clone())
        );
        s.finish(
            &title_q,
            Outcome::Answer(Answer::Images {
                logo: Some("L9".to_string()),
                backdrop: Some("B9".to_string()),
            }),
            t0,
        );
        assert_eq!(
            s.resolve(&series_subject, Want::Still),
            Resolved::Address("B9".to_string())
        );
    }

    #[test]
    fn searches_start_cap_pause_and_retry_rules() {
        let t0 = Instant::now();

        // Cap of four open searches.
        let mut s = TmdbSearches::new();
        let queries: Vec<Query> = (1..=5)
            .map(|i| Query::Title {
                series: false,
                tmdb_id: i.to_string(),
            })
            .collect();
        for q in &queries[..4] {
            assert!(s.start(q, t0));
        }
        assert!(!s.start(&queries[0], t0));
        assert!(!s.start(&queries[4], t0));
        s.finish(
            &queries[0],
            Outcome::Answer(Answer::Images {
                logo: Some("L".to_string()),
                backdrop: None,
            }),
            t0,
        );
        assert!(!s.start(&queries[0], t0));
        assert!(s.start(&queries[4], t0));

        // Pause from Limited: blocks start, ends at its time, never shortens.
        let mut s = TmdbSearches::new();
        let q1 = Query::Title {
            series: false,
            tmdb_id: "1".to_string(),
        };
        let q2 = Query::Title {
            series: false,
            tmdb_id: "2".to_string(),
        };
        assert!(s.start(&q1, t0));
        assert!(s.start(&q2, t0));
        s.finish(&q1, Outcome::Limited(Duration::from_secs(10)), t0);
        s.finish(
            &q2,
            Outcome::Limited(Duration::from_secs(3)),
            t0 + Duration::from_secs(1),
        );
        assert_eq!(
            s.paused_for(t0 + Duration::from_secs(1)),
            Some(Duration::from_secs(9))
        );
        let other = Query::Title {
            series: false,
            tmdb_id: "3".to_string(),
        };
        assert!(!s.start(&other, t0 + Duration::from_secs(9)));
        assert_eq!(
            s.paused_for(t0 + Duration::from_secs(9)),
            Some(Duration::from_secs(1))
        );
        assert_eq!(s.paused_for(t0 + Duration::from_secs(10)), None);
        assert!(s.start(&other, t0 + Duration::from_secs(10)));

        // Limited is not remembered: the same question can be asked again.
        let film = Subject::Title {
            series: false,
            tmdb_id: Some("1".to_string()),
            imdb_id: None,
        };
        assert_eq!(s.resolve(&film, Want::Logo), Resolved::Ask(q1.clone()));
        assert!(s.start(&q1, t0 + Duration::from_secs(10)));

        // clear_pause removes the pause.
        let mut s = TmdbSearches::new();
        assert!(s.start(&q1, t0));
        s.finish(&q1, Outcome::Limited(Duration::from_secs(10)), t0);
        assert!(s.paused_for(t0).is_some());
        s.clear_pause();
        assert_eq!(s.paused_for(t0), None);
        assert!(s.start(&q1, t0));

        // Rejected is not remembered either.
        let mut s = TmdbSearches::new();
        let find_q = Query::Find {
            series: true,
            imdb_id: "tt1".to_string(),
        };
        assert!(s.start(&find_q, t0));
        s.finish(&find_q, Outcome::Rejected, t0);
        assert!(s.start(&find_q, t0));
        let subj = Subject::Title {
            series: true,
            tmdb_id: None,
            imdb_id: Some("tt1".to_string()),
        };
        assert_eq!(s.resolve(&subj, Want::Logo), Resolved::Ask(find_q));
    }

    #[test]
    fn searches_new_connection_stale_and_bad_ids() {
        let t0 = Instant::now();

        let mut s = TmdbSearches::new();
        let title_q = Query::Title {
            series: false,
            tmdb_id: "5".to_string(),
        };
        let find_q = Query::Find {
            series: false,
            imdb_id: "tt5".to_string(),
        };
        let ids_q = Query::SeriesIds {
            series_id: "s".to_string(),
        };
        for q in [&title_q, &find_q, &ids_q] {
            assert!(s.start(q, t0));
        }
        s.finish(
            &title_q,
            Outcome::Answer(Answer::Images {
                logo: Some("L5".to_string()),
                backdrop: Some("B5".to_string()),
            }),
            t0,
        );
        s.finish(
            &find_q,
            Outcome::Answer(Answer::FoundTmdbId(Some("6".to_string()))),
            t0,
        );
        s.finish(
            &ids_q,
            Outcome::Answer(Answer::SeriesIds {
                tmdb_id: Some("7".to_string()),
                imdb_id: None,
            }),
            t0,
        );
        s.new_connection();
        let film = Subject::Title {
            series: false,
            tmdb_id: Some("5".to_string()),
            imdb_id: None,
        };
        assert_eq!(s.resolve(&film, Want::Logo), Resolved::Address("L5".to_string()));
        let film_imdb = Subject::Title {
            series: false,
            tmdb_id: None,
            imdb_id: Some("tt5".to_string()),
        };
        let found_title_q = Query::Title {
            series: false,
            tmdb_id: "6".to_string(),
        };
        assert_eq!(
            s.resolve(&film_imdb, Want::Wide),
            Resolved::Ask(found_title_q)
        );
        let episode = Subject::Episode {
            series_id: "s".to_string(),
            known: None,
            season: None,
            episode: None,
        };
        assert_eq!(s.resolve(&episode, Want::Logo), Resolved::Ask(ids_q.clone()));
        assert!(s.start(&ids_q, t0));

        // finish_stale frees the place without remembering an answer.
        let mut s = TmdbSearches::new();
        let ids_q = Query::SeriesIds {
            series_id: "stale".to_string(),
        };
        let fill: Vec<Query> = (1..=3)
            .map(|i| Query::Title {
                series: false,
                tmdb_id: i.to_string(),
            })
            .collect();
        assert!(s.start(&ids_q, t0));
        for q in &fill {
            assert!(s.start(q, t0));
        }
        let extra = Query::Title {
            series: false,
            tmdb_id: "99".to_string(),
        };
        assert!(!s.start(&extra, t0));
        s.finish_stale(&ids_q);
        let stale_episode = Subject::Episode {
            series_id: "stale".to_string(),
            known: None,
            season: None,
            episode: None,
        };
        assert_eq!(
            s.resolve(&stale_episode, Want::Logo),
            Resolved::Ask(ids_q.clone())
        );
        assert!(s.start(&ids_q, t0));
        assert!(!s.start(&extra, t0));

        // Bad ids count as absent: no question when nothing usable remains.
        let mut s = TmdbSearches::new();
        for subject in [
            Subject::Title {
                series: false,
                tmdb_id: Some("abc".to_string()),
                imdb_id: Some("ttabc".to_string()),
            },
            Subject::Title {
                series: true,
                tmdb_id: Some("12a".to_string()),
                imdb_id: Some("nm123".to_string()),
            },
            Subject::Title {
                series: false,
                tmdb_id: Some(String::new()),
                imdb_id: Some("tt".to_string()),
            },
        ] {
            assert_eq!(s.resolve(&subject, Want::Logo), Resolved::Nothing);
            assert_eq!(s.resolve(&subject, Want::Wide), Resolved::Nothing);
            assert_eq!(s.resolve(&subject, Want::Still), Resolved::Nothing);
        }
        let bad_tmdb_good_imdb = Subject::Title {
            series: false,
            tmdb_id: Some("bad".to_string()),
            imdb_id: Some("tt42".to_string()),
        };
        assert_eq!(
            s.resolve(&bad_tmdb_good_imdb, Want::Logo),
            Resolved::Ask(Query::Find {
                series: false,
                imdb_id: "tt42".to_string(),
            })
        );

        let bad_ids_q = Query::SeriesIds {
            series_id: "bad".to_string(),
        };
        s.finish(
            &bad_ids_q,
            Outcome::Answer(Answer::SeriesIds {
                tmdb_id: Some("nope".to_string()),
                imdb_id: Some("ttx".to_string()),
            }),
            t0,
        );
        let bad_episode = Subject::Episode {
            series_id: "bad".to_string(),
            known: None,
            season: Some(1),
            episode: Some(1),
        };
        assert_eq!(s.resolve(&bad_episode, Want::Still), Resolved::Nothing);

        // Known ids with no usable value fall back to SeriesIds.
        let bad_known = Subject::Episode {
            series_id: "s".to_string(),
            known: Some((Some("bad".to_string()), Some("bad".to_string()))),
            season: None,
            episode: None,
        };
        assert_eq!(
            s.resolve(&bad_known, Want::Logo),
            Resolved::Ask(Query::SeriesIds {
                series_id: "s".to_string(),
            })
        );
    }

    #[test]
    fn provider_ids_and_episode_of_against_mock() {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        let client = AioStreamsClient::new(server.default_config());
        assert_eq!(
            client.fetch_provider_ids(SERIES_WITH_LOGO),
            (
                Some("500024".to_string()),
                Some("tt70000024".to_string())
            )
        );
        assert_eq!(
            client.fetch_provider_ids("no-such-item"),
            (None, None)
        );

        let cfg = server.default_config();
        let mut stremio_cfg = cfg.clone();
        stremio_cfg.base_url = format!(
            "{}/stremio/{}/{}",
            server.origin(),
            cfg.uuid,
            cfg.password
        );
        let stremio = AioStreamsClient::new(stremio_cfg);
        assert!(!stremio.is_jellyfin());
        server.clear_requests();
        assert_eq!(
            stremio.fetch_provider_ids(SERIES_WITH_LOGO),
            (None, None)
        );
        assert!(server.requests().is_empty());

        let resume = client.fetch_resume_list(None).expect("resume list");
        let episode = resume
            .items
            .iter()
            .find(|it| it.id == EPISODE_WITH_IMAGE)
            .expect("resume episode");
        assert_eq!(
            episode.episode_of,
            Some(EpisodeOf {
                series_id: SERIES_WITH_LOGO.to_string(),
                season: Some(1),
                number: Some(3),
            })
        );
        assert_eq!(episode.tmdb_id, None);
        assert_eq!(episode.imdb_id, None);

        let second_episode = resume
            .items
            .iter()
            .find(|it| it.id == EPISODE_WITHOUT_IMAGE)
            .expect("second resume episode");
        assert_eq!(
            second_episode.episode_of,
            Some(EpisodeOf {
                series_id: "a2000000000000000000000000000002".to_string(),
                season: Some(1),
                number: Some(3),
            })
        );

        let film = resume
            .items
            .iter()
            .find(|it| it.id == MOVIE_WITH_THUMB)
            .expect("resume film");
        assert_eq!(film.episode_of, None);
    }

    #[test]
    fn debug_never_prints_keys() {
        let invented_key = "invented-key-123";
        let invented_token = "invented-token-456";
        let (addr, handle) = serve_once(
            "200 OK",
            Vec::new(),
            r#"{"movie_results":[{"id":42}]}"#,
        );
        let client = TmdbClient::new(
            TmdbHosts {
                api: format!("http://{addr}"),
                images: format!("http://{addr}"),
            },
            key(Some(invented_key), Some(invented_token)),
        );
        let outcome = client.ask(&Query::Find {
            series: false,
            imdb_id: "tt1".to_string(),
        });
        handle.join().expect("debug listener");
        assert_eq!(
            outcome,
            Outcome::Answer(Answer::FoundTmdbId(Some("42".to_string())))
        );

        assert_eq!(format!("{client:?}"), "TmdbClient(..)");
        assert!(!format!("{client:?}").contains(invented_key));
        assert!(!format!("{client:?}").contains(invented_token));

        let outcomes = [
            outcome,
            Outcome::Answer(Answer::FoundTmdbId(None)),
            Outcome::Answer(Answer::Images {
                logo: Some("https://image.example/t/p/w500/x.png".to_string()),
                backdrop: None,
            }),
            Outcome::Answer(Answer::Still(None)),
            Outcome::Answer(Answer::SeriesIds {
                tmdb_id: Some("42".to_string()),
                imdb_id: None,
            }),
            Outcome::Limited(Duration::from_secs(7)),
            Outcome::Rejected,
        ];
        for outcome in &outcomes {
            let shown = format!("{outcome:?}");
            assert!(!shown.contains(invented_key), "outcome leaked key: {shown}");
            assert!(!shown.contains(invented_token), "outcome leaked token: {shown}");
        }
    }

    #[test]
    fn episode_with_empty_series_id_and_no_usable_known_resolves_nothing() {
        let s = TmdbSearches::new();
        for subject in [
            Subject::Episode {
                series_id: String::new(),
                known: None,
                season: Some(1),
                episode: Some(3),
            },
            Subject::Episode {
                series_id: String::new(),
                known: Some((None, None)),
                season: Some(1),
                episode: Some(3),
            },
            Subject::Episode {
                series_id: String::new(),
                known: Some((Some("bad".to_string()), Some("ttx".to_string()))),
                season: None,
                episode: None,
            },
        ] {
            for want in [Want::Logo, Want::Wide, Want::Still] {
                assert_eq!(s.resolve(&subject, want), Resolved::Nothing);
            }
        }
        // A usable known id still answers without a SeriesIds question.
        let known = Subject::Episode {
            series_id: String::new(),
            known: Some((Some("500025".to_string()), None)),
            season: Some(1),
            episode: Some(3),
        };
        assert_eq!(
            s.resolve(&known, Want::Still),
            Resolved::Ask(Query::Still {
                tmdb_id: "500025".to_string(),
                season: 1,
                episode: 3,
            })
        );
    }

    #[test]
    fn facts_from_body_season_start_rules() {
        let season = |number: i64, date: Value| json!({"season_number": number, "air_date": date});
        let body = |seasons: Value, last_season: i64| {
            json!({
                "last_episode_to_air": {"season_number": last_season, "air_date": "2026-12-20"},
                "seasons": seasons,
            })
        };
        let start = |seasons: Value, last_season: i64| {
            facts_from_body(true, &body(seasons, last_season)).season_start
        };
        assert_eq!(
            start(
                json!([season(1, json!("2020-01-01")), season(2, json!("2026-12-01"))]),
                2
            ),
            Some("2026-12-01".to_string())
        );
        // Only season 1.
        assert_eq!(
            start(json!([season(1, json!("2020-01-01"))]), 1),
            None
        );
        // Last episode in season 0.
        assert_eq!(
            start(
                json!([season(0, json!("2019-01-01")), season(1, json!("2020-01-01"))]),
                0
            ),
            None
        );
        // Missing or broken dates.
        for target_date in [json!(null), json!(""), json!("2026-02-30"), json!("2026-12-01T00:00:00")] {
            assert_eq!(
                start(
                    json!([season(1, json!("2020-01-01")), season(2, target_date)]),
                    2
                ),
                None
            );
        }
        for earlier_date in [json!(null), json!(""), json!("2020-02-30")] {
            assert_eq!(
                start(
                    json!([season(1, earlier_date), season(2, json!("2026-12-01"))]),
                    2
                ),
                None
            );
        }
        // Season 2 alone in the list.
        assert_eq!(
            start(json!([season(2, json!("2026-12-01"))]), 2),
            None
        );
        // Season 1 not earlier: same day or later.
        for earlier in ["2026-12-01", "2026-12-02"] {
            assert_eq!(
                start(
                    json!([season(1, json!(earlier)), season(2, json!("2026-12-01"))]),
                    2
                ),
                None
            );
        }
        // A season 0 earlier does not count.
        assert_eq!(
            start(
                json!([season(0, json!("2019-01-01")), season(2, json!("2026-12-01"))]),
                2
            ),
            None
        );
        // Missing seasons or last episode.
        assert_eq!(
            facts_from_body(true, &json!({"last_episode_to_air": {"season_number": 2}}))
                .season_start,
            None
        );
        assert_eq!(
            facts_from_body(
                true,
                &json!({"seasons": [
                    {"season_number": 1, "air_date": "2020-01-01"},
                    {"season_number": 2, "air_date": "2026-12-01"}
                ]})
            )
            .season_start,
            None
        );
        // A film body never gives a season.
        assert_eq!(
            facts_from_body(
                false,
                &body(json!([season(1, json!("2020-01-01")), season(2, json!("2026-12-01"))]), 2)
            )
            .season_start,
            None
        );
    }

    #[test]
    fn facts_from_body_miniseries_and_ended_rules() {
        let miniseries = |body: Value| facts_from_body(true, &body).miniseries;
        // Miniseries with one season and a season 0.
        assert!(miniseries(json!({
            "type": "Miniseries",
            "seasons": [{"season_number": 0}, {"season_number": 1}]
        })));
        // Two seasons after zero.
        assert!(!miniseries(json!({
            "type": "Miniseries",
            "seasons": [{"season_number": 0}, {"season_number": 1}, {"season_number": 2}]
        })));
        // No positive season.
        assert!(!miniseries(json!({
            "type": "Miniseries",
            "seasons": [{"season_number": 0}]
        })));
        // Other type, missing type and wrong case.
        assert!(!miniseries(json!({
            "type": "Scripted",
            "seasons": [{"season_number": 1}]
        })));
        assert!(!miniseries(json!({"seasons": [{"season_number": 1}]})));
        assert!(!miniseries(json!({
            "type": "miniseries",
            "seasons": [{"season_number": 1}]
        })));
        // A film body is never a miniseries or ended.
        let film = facts_from_body(
            false,
            &json!({"type": "Miniseries", "status": "Ended", "seasons": [{"season_number": 1}]}),
        );
        assert!(!film.miniseries);
        assert!(!film.ended);
        for (status, ended) in [
            ("Ended", true),
            ("Canceled", true),
            ("Returning Series", false),
            ("In Production", false),
            ("Planned", false),
        ] {
            assert_eq!(
                facts_from_body(true, &json!({"status": status})).ended,
                ended,
                "status {status}"
            );
        }
        assert!(!facts_from_body(true, &json!({})).ended);
        assert!(!facts_from_body(true, &json!({"status": "ended"})).ended);
    }

    #[test]
    fn facts_trending_asks_exact_paths_and_parses_names() {
        let server = MockJellyfinServer::start().expect("mock jellyfin");
        let client = mock_client(&server, key(None, Some(MOCK_TMDB_ACCESS_TOKEN)));
        server.set_tmdb_trending(
            false,
            json!({
                "results": [
                    {"id": 700001, "title": "  Film Uno  ", "original_title": "Original One"},
                    {"id": "700002", "title": "Film Due", "original_title": "film uno"},
                    {"id": "bad", "title": "Bad Id"},
                    {"title": "No Id"},
                    {"id": 700003, "title": "http://evil.example", "original_title": "Film Tre"}
                ]
            }),
        );
        server.set_tmdb_trending(
            true,
            json!({
                "results": [
                    {"id": 700010, "name": "Serie Uno", "original_name": "Serie Originale"},
                    {"id": 700011, "name": "", "original_name": 7},
                    {"id": "x1", "name": "Bad"}
                ]
            }),
        );
        server.clear_requests();
        assert_eq!(
            client.ask_facts(&FactsQuery::Trending { series: false }),
            FactsOutcome::Answer(FactsAnswer::Trending(vec![
                TrendingTitle {
                    tmdb_id: "700001".to_string(),
                    names: vec!["Film Uno".to_string(), "Original One".to_string()],
                },
                TrendingTitle {
                    tmdb_id: "700002".to_string(),
                    names: vec!["Film Due".to_string(), "film uno".to_string()],
                },
                TrendingTitle {
                    tmdb_id: "700003".to_string(),
                    names: vec!["Film Tre".to_string()],
                },
            ]))
        );
        let recs = server.requests();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].target, "/3/trending/movie/week?language=it-IT");

        server.clear_requests();
        assert_eq!(
            client.ask_facts(&FactsQuery::Trending { series: true }),
            FactsOutcome::Answer(FactsAnswer::Trending(vec![
                TrendingTitle {
                    tmdb_id: "700010".to_string(),
                    names: vec!["Serie Uno".to_string(), "Serie Originale".to_string()],
                },
                TrendingTitle {
                    tmdb_id: "700011".to_string(),
                    names: Vec::new(),
                },
            ]))
        );
        let recs = server.requests();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].target, "/3/trending/tv/week?language=it-IT");

        // At most 20 entries.
        let results: Vec<Value> = (0..25)
            .map(|index| json!({"id": 710000 + index, "title": format!("Titolo {index}")}))
            .collect();
        server.set_tmdb_trending(false, json!({"results": results}));
        let FactsOutcome::Answer(FactsAnswer::Trending(list)) =
            client.ask_facts(&FactsQuery::Trending { series: false })
        else {
            panic!("trending answer expected");
        };
        assert_eq!(list.len(), 20);
        assert_eq!(list[0].tmdb_id, "710000");
        assert_eq!(list[19].tmdb_id, "710019");
    }

    #[test]
    fn facts_trending_http_outcomes() {
        let empty = FactsOutcome::Answer(FactsAnswer::Trending(Vec::new()));
        for series in [false, true] {
            let query = FactsQuery::Trending { series };
            let (addr, handle) = serve_once("404 Not Found", Vec::new(), "{}");
            assert_eq!(local_client(addr).ask_facts(&query), empty);
            handle.join().expect("404 trending listener");

            let (addr, handle) = serve_once("200 OK", Vec::new(), "{}");
            assert_eq!(local_client(addr).ask_facts(&query), FactsOutcome::Failed);
            handle.join().expect("no results listener");

            let (addr, handle) = serve_once("200 OK", Vec::new(), r#"{"results": 7}"#);
            assert_eq!(local_client(addr).ask_facts(&query), FactsOutcome::Failed);
            handle.join().expect("results not array listener");

            let (addr, handle) = serve_once("200 OK", Vec::new(), "[1, 2]");
            assert_eq!(local_client(addr).ask_facts(&query), FactsOutcome::Failed);
            handle.join().expect("list trending listener");

            let (addr, handle) = serve_once(
                "429 Too Many Requests",
                vec![("Retry-After", "7".to_string())],
                "",
            );
            assert_eq!(
                local_client(addr).ask_facts(&query),
                FactsOutcome::Limited(Duration::from_secs(7))
            );
            handle.join().expect("429 trending listener");

            let (addr, handle) = serve_once("401 Unauthorized", Vec::new(), "{}");
            assert_eq!(local_client(addr).ask_facts(&query), FactsOutcome::Rejected);
            handle.join().expect("401 trending listener");
        }
        let query = FactsQuery::Trending { series: false };
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind closed");
        let closed = listener.local_addr().expect("closed addr");
        drop(listener);
        assert_eq!(local_client(closed).ask_facts(&query), FactsOutcome::Failed);
    }
}
