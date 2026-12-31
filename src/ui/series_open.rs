//! Series sheet opening: point reached, saved data from disk, background refresh and
//! settling the season and episode the sheet shows.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui;

use crate::saved_home;
use crate::saved_series::{self, guess, place, Reached, SavedSeries, Target};
use crate::title_index;
use crate::types::{Episode, NextUp, Season};

use super::{is_series, ItemAction, StreamFastApp, WorkerMsg};

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn target_season(target: Option<Target>) -> Option<u32> {
    target.map(|t| match t {
        Target::At { season, .. } | Target::After { season, .. } => season,
    })
}

fn next_up_target(next: &NextUp, seasons: &[Season]) -> Option<Target> {
    let first_season = seasons
        .iter()
        .filter(|s| s.number >= 1)
        .min_by_key(|s| s.number)
        .map(|s| s.number);
    let first_episode = !next.started
        && next.number == 1
        && match first_season {
            Some(first) => next.season == first,
            None => next.season == 1,
        };
    if first_episode {
        None
    } else {
        Some(Target::At {
            season: next.season,
            number: next.number,
        })
    }
}

/// Keeps the season picked by hand across a new seasons list: by id, then number, then index.
fn hand_picked_idx(
    seasons: &[Season],
    old_id: Option<&str>,
    old_number: Option<u32>,
    old_idx: usize,
) -> Option<usize> {
    if seasons.is_empty() {
        return None;
    }
    let found = old_id
        .and_then(|id| seasons.iter().position(|s| s.id == id))
        .or_else(|| old_number.and_then(|n| seasons.iter().position(|s| s.number == n)));
    Some(match found {
        Some(idx) => idx,
        None => old_idx.min(seasons.len() - 1),
    })
}

impl StreamFastApp {
    pub(super) fn clear_series_state(&mut self) {
        self.seasons.clear();
        self.seasons_series_id = None;
        self.selected_season_idx = 0;
        self.selected_season_id = None;
        self.episodes.clear();
        self.episodes_loading = false;
        self.episodes_error = None;
        self.selected_episode_id = None;
        self.selected_episode_label = None;
        self.reached_episode_id = None;
        self.series_target = None;
        self.series_next_up = None;
        self.season_by_hand = false;
        self.series_settle_waits = false;
        self.series_list_engaged = false;
        self.series_last_pointer = None;
        self.series_episode_list_rect = None;
        self.series_user_scrolled = false;
        self.series_scrolled_for = None;
    }

    /// Starts opening a series sheet: target from the point reached, resume entry or guess,
    /// and for the server's next episode when the point was not recorded in this run.
    pub(super) fn open_series(&mut self, series_id: &str, ctx: &egui::Context) {
        let resume = self.resume_entry_for(series_id);
        let reached = self.reached_for(series_id).cloned();
        let in_now = self.is_reached_now(series_id);
        let (target, ask_next_up) = if in_now {
            let t = reached.as_ref().map(|r| {
                if r.finished {
                    Target::After {
                        season: r.season,
                        number: r.number,
                    }
                } else {
                    Target::At {
                        season: r.season,
                        number: r.number,
                    }
                }
            });
            (t, false)
        } else {
            (guess(reached.as_ref(), resume), true)
        };
        self.series_target = target;
        if ask_next_up {
            self.start_next_up(series_id, ctx);
        }
        self.load_seasons(series_id, ctx);
    }

    fn resume_entry_for(&self, series_id: &str) -> Option<(u32, u32)> {
        let list = self.held_resume.as_ref().unwrap_or(&self.resume_items);
        let active = self.active_profile_id.clone();
        for it in list {
            if self.resume_removing.contains(&(active.clone(), it.id.clone())) {
                continue;
            }
            let Some(ep_of) = it.episode_of.as_ref() else {
                continue;
            };
            if !ep_of.series_id.eq_ignore_ascii_case(series_id) {
                continue;
            }
            if let (Some(season), Some(number)) = (ep_of.season, ep_of.number) {
                return Some((season, number));
            }
        }
        None
    }

    fn reached_for(&self, series_id: &str) -> Option<&Reached> {
        self.reached.get(series_id).or_else(|| {
            self.reached
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(series_id))
                .map(|(_, value)| value)
        })
    }

    fn is_reached_now(&self, series_id: &str) -> bool {
        self.reached_now.contains(series_id)
            || self
                .reached_now
                .iter()
                .any(|key| key.eq_ignore_ascii_case(series_id))
    }

    fn start_next_up(&mut self, series_id: &str, ctx: &egui::Context) {
        let Some(client) = self.client.as_ref().map(Arc::clone) else {
            return;
        };
        let gen = self.generation;
        let profile_id = self.active_profile_id.clone();
        let open_id = self.open_id;
        let series_id = series_id.to_string();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let res = client.fetch_next_up(&series_id, profile_id.as_deref());
            let _ = tx.send(WorkerMsg::NextUpLoaded {
                gen,
                profile_id,
                series_id,
                open_id,
                res,
            });
            ctx.request_repaint();
        });
    }

    pub(super) fn load_seasons(&mut self, series_id: &str, ctx: &egui::Context) {
        self.seasons_series_id = Some(series_id.to_string());
        self.series_settle_waits = false;
        if let Some(cached) = self.seasons_cache.get(series_id).cloned() {
            self.seasons = cached;
            if !self.series_fresh.contains(series_id) && self.client.is_some() {
                self.request_seasons(series_id, ctx);
            }
            self.settle_place(ctx);
            return;
        }
        if let Some(saved) = self.load_series_from_disk(series_id) {
            self.seasons_cache
                .insert(series_id.to_string(), saved.seasons.clone());
            for (season_id, eps) in saved.episodes {
                let key = format!("{series_id}:{season_id}");
                self.episodes_cache.insert(key.clone(), eps);
                self.episodes_from_disk.insert(key);
            }
            self.seasons = self.seasons_cache[series_id].clone();
            if !self.series_fresh.contains(series_id) && self.client.is_some() {
                self.request_seasons(series_id, ctx);
            }
            self.settle_place(ctx);
            return;
        }
        let Some(client) = self.client.as_ref().map(Arc::clone) else {
            return;
        };
        self.episodes_loading = true;
        self.spawn_seasons_fetch(client, series_id, ctx);
    }

    pub(super) fn load_series_from_disk(&self, series_id: &str) -> Option<SavedSeries> {
        let dir = self.catalogs_dir.clone()?;
        let account = saved_home::account_key(&self.base_url, &self.uuid);
        saved_series::load_series_in(&dir, &account, series_id)
    }

    fn request_seasons(&mut self, series_id: &str, ctx: &egui::Context) {
        let Some(client) = self.client.as_ref().map(Arc::clone) else {
            return;
        };
        self.spawn_seasons_fetch(client, series_id, ctx);
    }

    pub(super) fn spawn_seasons_fetch(
        &self,
        client: Arc<crate::aiostreams::AioStreamsClient>,
        series_id: &str,
        ctx: &egui::Context,
    ) {
        let gen = self.generation;
        let target_season = target_season(self.series_target);
        let series_id = series_id.to_string();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let res = client.fetch_seasons(&series_id);
            let prefetch: Vec<Season> = match &res {
                Ok(seasons) => {
                    let mut list: Vec<Season> = seasons.iter().take(12).cloned().collect();
                    if let Some(number) = target_season {
                        if !list.iter().any(|s| s.number == number) {
                            if let Some(found) = seasons.iter().find(|s| s.number == number) {
                                list.push(found.clone());
                            }
                        }
                    }
                    list
                }
                Err(_) => Vec::new(),
            };
            let prefetch_ids: Vec<String> = prefetch.iter().map(|s| s.id.clone()).collect();
            let _ = tx.send(WorkerMsg::SeasonsLoaded {
                gen,
                series_id: series_id.clone(),
                res,
                prefetch: prefetch_ids,
            });
            ctx.request_repaint();
            for season in prefetch {
                let c = Arc::clone(&client);
                let sid = series_id.clone();
                let season_id = season.id.clone();
                let tx_e = tx.clone();
                let ctx_e = ctx.clone();
                thread::spawn(move || {
                    let ep_res = c.fetch_episodes(&sid, &season);
                    let _ = tx_e.send(WorkerMsg::EpisodesLoaded {
                        gen,
                        series_id: sid,
                        season_id,
                        res: ep_res,
                    });
                    ctx_e.request_repaint();
                });
            }
        });
    }

    fn start_episode_fetch(&mut self, series_id: &str, season: &Season, ctx: &egui::Context) {
        let key = format!("{series_id}:{}", season.id);
        if self.episodes_fetching.contains(&key) {
            return;
        }
        let Some(client) = self.client.as_ref().map(Arc::clone) else {
            return;
        };
        self.episodes_fetching.insert(key);
        let gen = self.generation;
        let series_id = series_id.to_string();
        let season_id = season.id.clone();
        let season = season.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let res = client.fetch_episodes(&series_id, &season);
            let _ = tx.send(WorkerMsg::EpisodesLoaded {
                gen,
                series_id,
                season_id,
                res,
            });
            ctx.request_repaint();
        });
    }

    /// A season picked by hand from the drop-down: from now on answers never change the season.
    pub(super) fn pick_season(
        &mut self,
        series_id: &str,
        idx: usize,
        season: Season,
        ctx: &egui::Context,
    ) {
        self.season_by_hand = true;
        self.series_settle_waits = false;
        self.selected_season_idx = idx;
        self.load_episodes(series_id, season, ctx);
    }

    pub(super) fn load_episodes(&mut self, series_id: &str, season: Season, ctx: &egui::Context) {
        self.season_by_hand = true;
        self.episodes_error = None;
        self.streams_error = None;
        self.selected_season_id = Some(season.id.clone());
        self.episodes_loading = false;
        self.selected_episode_id = None;
        self.selected_episode_label = None;
        self.streams.clear();
        self.versions_item_id = None;
        let key = format!("{series_id}:{}", season.id);
        if let Some(cached) = self.episodes_cache.get(&key).cloned() {
            self.episodes = cached;
            self.episodes_loading = false;
            self.refresh_disk_episodes(series_id, season.id.as_str(), ctx);
            self.settle_place(ctx);
            return;
        }
        self.episodes.clear();
        if self.episodes_fetching.contains(&key) {
            self.episodes_loading = true;
        } else if self.client.is_some() {
            self.start_episode_fetch(series_id, &season, ctx);
            self.episodes_loading = true;
        }
        self.settle_place(ctx);
    }

    fn load_episodes_for_selected(&mut self, series_id: &str, season: &Season, ctx: &egui::Context) {
        let key = format!("{series_id}:{}", season.id);
        if let Some(cached) = self.episodes_cache.get(&key).cloned() {
            self.episodes = cached;
            self.episodes_loading = false;
            self.episodes_error = None;
            self.refresh_disk_episodes(series_id, season.id.as_str(), ctx);
            return;
        }
        if self.episodes_fetching.contains(&key) {
            self.episodes_loading = true;
            self.episodes_error = None;
            return;
        }
        self.episodes.clear();
        self.episodes_error = None;
        if self.client.is_some() {
            self.start_episode_fetch(series_id, season, ctx);
            self.episodes_loading = true;
        } else {
            self.episodes_loading = false;
        }
    }

    fn refresh_disk_episodes(&mut self, series_id: &str, season_id: &str, ctx: &egui::Context) {
        let key = format!("{series_id}:{season_id}");
        if !self.episodes_from_disk.contains(&key) || !self.series_fresh.contains(series_id) {
            return;
        }
        if self.client.is_none() || self.episodes_fetching.contains(&key) {
            return;
        }
        let Some(season) = self
            .seasons_cache
            .get(series_id)
            .and_then(|list| list.iter().find(|s| s.id == season_id).cloned())
            .or_else(|| {
                self.seasons
                    .iter()
                    .find(|s| s.id == season_id)
                    .cloned()
            })
        else {
            return;
        };
        self.start_episode_fetch(series_id, &season, ctx);
    }

    fn hand_season_number(&self) -> Option<u32> {
        self.seasons
            .get(self.selected_season_idx)
            .map(|s| s.number)
            .or_else(|| {
                self.selected_season_id.as_deref().and_then(|id| {
                    self.seasons
                        .iter()
                        .find(|s| s.id == id)
                        .map(|s| s.number)
                })
            })
    }

    /// Computes from the caches what the view would be: the shown season id and its episode ids.
    fn cached_view(&self) -> (Option<String>, Vec<String>) {
        let Some(series_id) = self.seasons_series_id.as_deref() else {
            return self.view_ids();
        };
        let Some(seasons) = self.seasons_cache.get(series_id) else {
            return self.view_ids();
        };
        let ids_of = |season_id: &str| -> Vec<String> {
            self.episodes_cache
                .get(&format!("{series_id}:{season_id}"))
                .map(|eps| eps.iter().map(|e| e.id.clone()).collect())
                .unwrap_or_default()
        };
        if self.season_by_hand {
            let Some(idx) = hand_picked_idx(
                seasons,
                self.selected_season_id.as_deref(),
                self.hand_season_number(),
                self.selected_season_idx,
            ) else {
                return (None, Vec::new());
            };
            let sid = seasons[idx].id.clone();
            return (Some(sid.clone()), ids_of(&sid));
        }
        match place(self.series_target, seasons, &|sid| {
            self.episodes_cache
                .get(&format!("{series_id}:{sid}"))
                .cloned()
        }) {
            None => (None, Vec::new()),
            Some(p) => {
                let sid = seasons[p.season_idx].id.clone();
                (Some(sid.clone()), ids_of(&sid))
            }
        }
    }

    /// Applies the caches to the shown season, its episodes and the highlighted row.
    pub(super) fn settle_place(&mut self, ctx: &egui::Context) {
        self.series_settle_waits = false;
        let Some(series_id) = self.seasons_series_id.clone() else {
            return;
        };
        let Some(seasons) = self.seasons_cache.get(&series_id).cloned() else {
            return;
        };
        if self.season_by_hand {
            let old_id = self.selected_season_id.clone();
            let old_number = self.hand_season_number();
            self.seasons = seasons;
            let idx = hand_picked_idx(
                &self.seasons,
                old_id.as_deref(),
                old_number,
                self.selected_season_idx,
            );
            let Some(idx) = idx else {
                self.selected_season_idx = 0;
                self.selected_season_id = None;
                self.episodes.clear();
                self.episodes_loading = false;
                self.episodes_error = None;
                self.reached_episode_id = None;
                return;
            };
            self.selected_season_idx = idx;
            let season = self.seasons.get(idx).cloned();
            let new_id = season.as_ref().map(|s| s.id.clone());
            let same_id = new_id.is_some() && new_id == old_id;
            self.selected_season_id = new_id;
            if let Some(season) = season {
                if !same_id {
                    self.episodes_error = None;
                    self.episodes_loading = false;
                    self.selected_episode_id = None;
                    self.selected_episode_label = None;
                    self.streams.clear();
                    self.versions_item_id = None;
                    self.episodes.clear();
                }
                self.load_episodes_for_selected(&series_id, &season, ctx);
            }
            let placed = place(self.series_target, &self.seasons, &|sid| {
                self.episodes_cache
                    .get(&format!("{series_id}:{sid}"))
                    .cloned()
            });
            let highlight = match placed {
                Some(p)
                    if p.season_idx == self.selected_season_idx
                        && self
                            .seasons
                            .get(p.season_idx)
                            .is_some_and(|s| {
                                self.selected_season_id.as_deref() == Some(s.id.as_str())
                            }) =>
                {
                    p.episode_id
                        .filter(|id| self.episodes.iter().any(|e| &e.id == id))
                }
                _ => None,
            };
            self.reached_episode_id = highlight;
            self.expand_for_highlight(&series_id);
            return;
        }
        self.seasons = seasons;
        let placed = place(self.series_target, &self.seasons, &|season_id| {
            self.episodes_cache
                .get(&format!("{series_id}:{season_id}"))
                .cloned()
        });
        match placed {
            None => {
                self.selected_season_idx = 0;
                self.selected_season_id = None;
                self.episodes.clear();
                self.episodes_loading = false;
                self.reached_episode_id = None;
            }
            Some(p) => {
                let Some(season) = self.seasons.get(p.season_idx).cloned() else {
                    self.selected_season_id = None;
                    self.episodes.clear();
                    self.episodes_loading = false;
                    self.reached_episode_id = None;
                    return;
                };
                let changed = self.selected_season_idx != p.season_idx
                    || self.selected_season_id.as_deref() != Some(season.id.as_str());
                self.selected_season_idx = p.season_idx;
                self.selected_season_id = Some(season.id.clone());
                if changed {
                    self.episodes.clear();
                    self.episodes_error = None;
                    self.selected_episode_id = None;
                    self.selected_episode_label = None;
                    self.streams.clear();
                    self.versions_item_id = None;
                }
                self.load_episodes_for_selected(&series_id, &season, ctx);
                let highlight = p
                    .episode_id
                    .clone()
                    .filter(|id| self.episodes.iter().any(|e| &e.id == id));
                self.reached_episode_id = highlight;
                self.expand_for_highlight(&series_id);
            }
        }
    }

    fn expand_for_highlight(&mut self, series_id: &str) {
        let Some(id) = self.reached_episode_id.clone() else {
            return;
        };
        let Some(idx) = self.episodes.iter().position(|e| e.id == id) else {
            return;
        };
        if idx >= crate::theme::EPISODE_VISIBLE_COUNT {
            let season_id = self
                .selected_season_id
                .clone()
                .unwrap_or_else(|| "default".to_string());
            self.expanded_seasons
                .insert(format!("{series_id}:{season_id}"));
        }
    }

    fn view_ids(&self) -> (Option<String>, Vec<String>) {
        (
            self.selected_season_id.clone(),
            self.episodes.iter().map(|e| e.id.clone()).collect(),
        )
    }

    fn settle_or_wait(&mut self, ctx: &egui::Context) {
        if self.series_settle_waits {
            return;
        }
        if self.cached_view() != self.view_ids() && self.should_hold_series_answer(ctx) {
            self.series_settle_waits = true;
            return;
        }
        self.settle_place(ctx);
    }

    pub(super) fn series_seasons_loaded(
        &mut self,
        series_id: String,
        res: Result<Vec<Season>, String>,
        prefetch: Vec<String>,
        ctx: &egui::Context,
    ) {
        match res {
            Ok(seasons) => {
                self.series_fresh.insert(series_id.clone());
                for season_id in &prefetch {
                    self.episodes_fetching
                        .insert(format!("{series_id}:{season_id}"));
                }
                self.seasons_cache.insert(series_id.clone(), seasons.clone());
                self.mark_series_dirty(&series_id);
                if self.seasons_series_id.as_deref() != Some(series_id.as_str()) {
                    return;
                }
                if let Some(next) = &self.series_next_up {
                    self.series_target = next_up_target(next, &seasons);
                }
                self.settle_or_wait(ctx);
            }
            Err(e) => {
                if self.seasons_series_id.as_deref() != Some(series_id.as_str()) {
                    return;
                }
                if !self.seasons_cache.contains_key(&series_id) {
                    self.episodes_loading = false;
                    self.episodes_error = Some(format!("Impossibile caricare le stagioni. {e}"));
                }
            }
        }
    }

    pub(super) fn series_episodes_loaded(
        &mut self,
        series_id: String,
        season_id: String,
        res: Result<Vec<Episode>, String>,
        ctx: &egui::Context,
    ) {
        let key = format!("{series_id}:{season_id}");
        self.episodes_fetching.remove(&key);
        match res {
            Ok(eps) => {
                self.episodes_cache.insert(key.clone(), eps);
                self.episodes_from_disk.remove(&key);
                self.mark_series_dirty(&series_id);
                if self.seasons_series_id.as_deref() != Some(series_id.as_str()) {
                    return;
                }
                self.settle_or_wait(ctx);
            }
            Err(e) => {
                if self.seasons_series_id.as_deref() != Some(series_id.as_str()) {
                    return;
                }
                let is_current = self.selected_season_id.as_deref() == Some(season_id.as_str());
                if is_current {
                    self.episodes_loading = false;
                    if !self.episodes_cache.contains_key(&key)
                        && !self.episodes_from_disk.contains(&key)
                    {
                        self.episodes.clear();
                        self.episodes_error =
                            Some(format!("Impossibile caricare gli episodi. {e}"));
                    }
                }
            }
        }
    }

    pub(super) fn series_next_up_loaded(
        &mut self,
        series_id: &str,
        res: Result<Option<NextUp>, String>,
        ctx: &egui::Context,
    ) {
        let Ok(Some(next)) = res else {
            return;
        };
        self.series_next_up = Some(next.clone());
        let seasons = self
            .seasons_cache
            .get(series_id)
            .cloned()
            .unwrap_or_default();
        let new_target = next_up_target(&next, &seasons);
        if new_target == self.series_target {
            return;
        }
        self.series_target = new_target;
        if self.seasons_series_id.as_deref() != Some(series_id) {
            return;
        }
        self.settle_or_wait(ctx);
    }

    /// A waiting redraw is applied once from the caches when the pointer leaves the list.
    pub(super) fn release_held_series_if_clear(&mut self, ctx: &egui::Context) {
        if !self.series_settle_waits || self.should_hold_series_answer(ctx) {
            return;
        }
        self.settle_place(ctx);
    }

    fn should_hold_series_answer(&self, ctx: &egui::Context) -> bool {
        if !self.series_list_engaged || !self.show_detail_modal {
            return false;
        }
        let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
            return false;
        };
        self.series_episode_list_rect
            .is_some_and(|rect| rect.contains(pos))
    }

    /// Tracks pointer movement and wheel use over the episode list, and the list's rect.
    pub(super) fn note_series_list_pointer(
        &mut self,
        ctx: &egui::Context,
        list_rect: Option<egui::Rect>,
    ) {
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let old_rect = self.series_episode_list_rect;
        let wheel = ctx.input(|i| {
            i.raw_scroll_delta != egui::Vec2::ZERO
                || i.smooth_scroll_delta != egui::Vec2::ZERO
                || i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::MouseWheel { .. }))
        });
        if wheel {
            self.series_user_scrolled = true;
        }
        if let Some(pos) = pointer {
            let moved = self.series_last_pointer != Some(pos);
            let over = old_rect.is_some_and(|r| r.contains(pos))
                || list_rect.is_some_and(|r| r.contains(pos));
            if over && (moved || wheel) {
                self.series_list_engaged = true;
            }
        }
        self.series_last_pointer = pointer;
        self.series_episode_list_rect = list_rect;
    }

    pub(super) fn episode_ref(&self, item_id: &str) -> Option<(String, u32, u32)> {
        for (series_id, seasons) in &self.seasons_cache {
            for season in seasons {
                let key = format!("{series_id}:{}", season.id);
                if let Some(eps) = self.episodes_cache.get(&key) {
                    if let Some(ep) = eps.iter().find(|e| e.id == item_id) {
                        return Some((
                            series_id.clone(),
                            ep.season_number,
                            ep.episode_number,
                        ));
                    }
                }
            }
        }
        let item = self.items_by_id.get(item_id)?;
        let ep_of = item.episode_of.as_ref()?;
        let (Some(season), Some(number)) = (ep_of.season, ep_of.number) else {
            return None;
        };
        Some((ep_of.series_id.clone(), season, number))
    }

    fn is_episode_item(&self, item_id: &str) -> bool {
        if self.episode_ref(item_id).is_some() {
            return true;
        }
        if let Some(item) = self.items_by_id.get(item_id) {
            if item.episode_of.is_some() || item.media_type.eq_ignore_ascii_case("episode") {
                return true;
            }
        }
        self.reached.values().any(|r| r.episode_id == item_id)
    }

    fn is_series_item(&self, item_id: &str) -> bool {
        if let Some(item) = self.items_by_id.get(item_id) {
            if is_series(&item.media_type) {
                return true;
            }
        }
        self.reached.contains_key(item_id)
    }

    /// Records that `item_id` (an episode) was reached, finished or not.
    pub(super) fn note_reached(&mut self, item_id: &str, finished: bool) {
        let Some((series_id, season, number)) = self.episode_ref(item_id) else {
            return;
        };
        let changed = match self.reached.get(&series_id) {
            Some(r) => {
                r.season != season
                    || r.number != number
                    || r.finished != finished
                    || r.episode_id != item_id
            }
            None => true,
        };
        let dirty = match self.reached.get(&series_id) {
            Some(r) => r.season != season || r.number != number || r.finished != finished,
            None => true,
        };
        if changed {
            self.reached.insert(
                series_id.clone(),
                Reached {
                    season,
                    number,
                    episode_id: item_id.to_string(),
                    finished,
                    at: now_secs(),
                },
            );
            self.people_dirty = true;
        }
        if dirty {
            self.reached_dirty = true;
        }
        self.reached_now.insert(series_id);
    }

    pub(super) fn forget_reached_series(&mut self, series_id: &str) {
        if self.reached.remove(series_id).is_some() {
            self.reached_dirty = true;
            self.people_dirty = true;
        }
        self.reached_now.remove(series_id);
    }

    fn forget_reached_episode(&mut self, item_id: &str) {
        let series_id = self
            .episode_ref(item_id)
            .map(|(series, _, _)| series)
            .or_else(|| {
                self.reached
                    .iter()
                    .find(|(_, r)| r.episode_id == item_id)
                    .map(|(series, _)| series.clone())
            });
        let Some(series_id) = series_id else {
            return;
        };
        if self
            .reached
            .get(&series_id)
            .is_some_and(|r| r.episode_id == item_id)
        {
            self.forget_reached_series(&series_id);
        }
    }

    /// Applies a finished item action of the active profile to the point reached.
    pub(super) fn apply_reached_item_action(&mut self, item_id: &str, action: &ItemAction) {
        let episode = self.is_episode_item(item_id);
        let series = self.is_series_item(item_id);
        match action {
            ItemAction::RemoveResume | ItemAction::Played(false) => {
                if episode {
                    self.forget_reached_episode(item_id);
                } else if series && matches!(action, ItemAction::Played(false)) {
                    self.forget_reached_series(item_id);
                }
            }
            ItemAction::Played(true) => {
                if episode {
                    self.note_reached(item_id, true);
                } else if series {
                    self.forget_reached_series(item_id);
                }
            }
            _ => {}
        }
    }

    fn mark_series_dirty(&mut self, series_id: &str) {
        self.series_dirty.insert(series_id.to_string());
    }

    /// Owner for a reached save; with no owner loaded yet, merges the file so old points stay
    /// (points in memory win).
    fn reached_owner_for_save(&mut self, dir: &Path) -> Option<String> {
        if let Some(owner) = self.reached_owner.clone() {
            return Some(owner);
        }
        let profile = self.active_profile_id.clone()?;
        let owner = title_index::owner_key(&self.base_url, &self.uuid, &profile);
        let mut merged = saved_series::load_reached_in(dir, &owner);
        for (id, r) in &self.reached {
            merged.insert(id.clone(), r.clone());
        }
        self.reached = merged;
        self.reached_owner = Some(owner.clone());
        self.people_dirty = true;
        Some(owner)
    }

    pub(super) fn save_reached_if_idle(&mut self, ctx: &egui::Context) {
        if self.reached_saver.is_some() || !self.reached_dirty || self.reached_discard {
            return;
        }
        let Some(dir) = self.catalogs_dir.clone() else {
            return;
        };
        let Some(owner) = self.reached_owner_for_save(&dir) else {
            return;
        };
        let snapshot = self.reached.clone();
        self.reached_dirty = false;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.reached_saver = Some(thread::spawn(move || {
            saved_series::save_reached_in(&dir, &owner, &snapshot);
            let _ = tx.send(WorkerMsg::ReachedSaved);
            ctx.request_repaint();
        }));
    }

    pub(super) fn on_reached_saved(&mut self, ctx: &egui::Context) {
        self.reached_saver = None;
        if self.reached_discard {
            self.reached_discard = false;
            if let Some(dir) = self.catalogs_dir.as_deref() {
                saved_series::clear_reached_in(dir);
            }
        }
        self.save_reached_if_idle(ctx);
    }

    /// Joins the running point saver; writes what is dirty unless discarded.
    pub(super) fn flush_reached(&mut self, write_dirty: bool) {
        if let Some(handle) = self.reached_saver.take() {
            let _ = handle.join();
        }
        if self.reached_discard {
            self.reached_discard = false;
            if let Some(dir) = self.catalogs_dir.as_deref() {
                saved_series::clear_reached_in(dir);
            }
        } else if write_dirty && self.reached_dirty {
            if let Some(dir) = self.catalogs_dir.clone() {
                if let Some(owner) = self.reached_owner_for_save(&dir) {
                    saved_series::save_reached_in(&dir, &owner, &self.reached);
                }
            }
        }
        self.reached_dirty = false;
    }

    pub(super) fn flush_reached_on_exit(&mut self) {
        self.flush_reached(true);
    }

    pub(super) fn save_series_if_idle(&mut self, ctx: &egui::Context) {
        if self.series_discard || self.series_dirty.is_empty() {
            return;
        }
        let Some(dir) = self.catalogs_dir.clone() else {
            self.series_dirty.clear();
            return;
        };
        let account = saved_home::account_key(&self.base_url, &self.uuid);
        let secrets = vec![self.password.clone()];
        let ids: Vec<String> = self.series_dirty.iter().cloned().collect();
        for series_id in ids {
            if self.series_savers.contains_key(&series_id) {
                continue;
            }
            let Some(seasons) = self.seasons_cache.get(&series_id).cloned() else {
                self.series_dirty.remove(&series_id);
                continue;
            };
            let prefix = format!("{series_id}:");
            let mut episodes = HashMap::new();
            for (key, eps) in &self.episodes_cache {
                if let Some(season_id) = key.strip_prefix(&prefix) {
                    episodes.insert(season_id.to_string(), eps.clone());
                }
            }
            let data = SavedSeries { seasons, episodes };
            self.series_dirty.remove(&series_id);
            let dir = dir.clone();
            let account = account.clone();
            let secrets = secrets.clone();
            let sid = series_id.clone();
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            let handle = thread::spawn(move || {
                saved_series::save_series_in(&dir, &account, &sid, &data, &secrets);
                let _ = tx.send(WorkerMsg::SeriesSaved { series_id: sid });
                ctx.request_repaint();
            });
            self.series_savers.insert(series_id, handle);
        }
    }

    pub(super) fn on_series_saved(&mut self, series_id: &str, ctx: &egui::Context) {
        if let Some(handle) = self.series_savers.remove(series_id) {
            let _ = handle.join();
        }
        if self.series_discard {
            if self.series_savers.is_empty() {
                self.series_discard = false;
            }
            if let Some(dir) = self.catalogs_dir.as_deref() {
                saved_series::clear_series_in(dir);
            }
        } else {
            self.save_series_if_idle(ctx);
        }
    }

    /// Joins the series savers on exit; writes dirty series unless discarded.
    pub(super) fn flush_series_on_exit(&mut self) {
        let ids: Vec<String> = self.series_savers.keys().cloned().collect();
        for id in ids {
            if let Some(handle) = self.series_savers.remove(&id) {
                let _ = handle.join();
            }
        }
        if self.series_discard {
            self.series_discard = false;
            if let Some(dir) = self.catalogs_dir.as_deref() {
                saved_series::clear_series_in(dir);
            }
        } else if let Some(dir) = self.catalogs_dir.clone() {
            let account = saved_home::account_key(&self.base_url, &self.uuid);
            let secrets = vec![self.password.clone()];
            let ids: Vec<String> = self.series_dirty.drain().collect();
            for sid in ids {
                let Some(seasons) = self.seasons_cache.get(&sid).cloned() else {
                    continue;
                };
                let prefix = format!("{sid}:");
                let mut episodes = HashMap::new();
                for (key, eps) in &self.episodes_cache {
                    if let Some(season_id) = key.strip_prefix(&prefix) {
                        episodes.insert(season_id.to_string(), eps.clone());
                    }
                }
                saved_series::save_series_in(
                    &dir,
                    &account,
                    &sid,
                    &SavedSeries { seasons, episodes },
                    &secrets,
                );
            }
        }
        self.series_dirty.clear();
    }

    /// Forgets the in-memory series cache; running savers are discarded.
    pub(super) fn forget_series_memory(&mut self) {
        self.seasons_cache.clear();
        self.episodes_cache.clear();
        self.episodes_from_disk.clear();
        self.episodes_fetching.clear();
        self.series_fresh.clear();
        self.series_account = None;
        self.series_dirty.clear();
        if !self.series_savers.is_empty() {
            self.series_discard = true;
        }
        self.clear_series_state();
    }

    /// Forgets the moment's saved series data without touching the disk files.
    pub(super) fn forget_series_disk_state(&mut self) {
        self.reached_dirty = false;
        if self.reached_saver.is_some() {
            self.reached_discard = true;
        }
        self.series_dirty.clear();
        if !self.series_savers.is_empty() {
            self.series_discard = true;
        }
    }
}
