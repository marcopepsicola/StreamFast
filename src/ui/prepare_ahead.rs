//! Asking stream versions ahead for the open sheet or the next episode, and preparing
//! one stream at its address. Never changes anything visible.

use std::sync::Arc;
use std::thread;
use std::time::Instant;

use eframe::egui;

use crate::aiostreams;
use crate::start_timing as timing_log;
use crate::stream_prep::{Gate, Wanted};
use crate::types::{PlaybackState, PlayerStatus, StreamVersion};

use super::{find_last_version, is_series, AppMode, StreamFastApp, View, WorkerMsg};

enum NextPlan {
    Found(String),
    NoNext,
    Missing,
}

impl StreamFastApp {
    /// One frame of preparing ahead: nothing when off or no target, else ask the list
    /// and prepare one ready version. Never blocks and never touches visible state.
    pub(super) fn step_prepare(&mut self, status: &PlayerStatus, ctx: &egui::Context) {
        let target = self.prepare_target(status, ctx);
        let before = self.prep.wanted().cloned();
        let now = Instant::now();
        self.prep.want(target.clone(), now);
        if self.prep.wanted() != before.as_ref() {
            self.prep_list_asked = None;
        }
        let Some(target) = target else {
            return;
        };
        let item_id = target.item_id.clone();
        self.start_timing.target_became(&item_id, now);
        // Runs every frame while the video plays: only the chosen address is copied.
        if let Some(list) = self.streams_cache.get(&item_id) {
            if let Some((idx, url)) = self.version_to_prepare(&item_id, list, now) {
                self.prepare_url(&item_id, idx as u32 + 1, url, now, ctx);
            }
            return;
        }
        if self.prep_list_asked.as_deref() == Some(item_id.as_str())
            || self.streams_fetching_id.as_deref() == Some(item_id.as_str())
        {
            return;
        }
        match self.prep.list_gate(&item_id, now) {
            Gate::Now => {
                self.prep.list_started(&item_id, now);
                self.start_timing
                    .list_asked(&item_id, timing_log::ListSource::Ahead, now);
                self.prep_list_asked = Some(item_id.clone());
                let Some(client) = self.client.as_ref().map(Arc::clone) else {
                    return;
                };
                let gen = self.generation;
                let media_type = target.media_type.clone();
                let tx = self.tx.clone();
                let ctx = ctx.clone();
                thread::spawn(move || {
                    let res = client.fetch_streams(&media_type, &item_id);
                    let _ = tx.send(WorkerMsg::StreamsLoaded {
                        gen,
                        item_id,
                        res,
                    });
                    ctx.request_repaint();
                });
            }
            Gate::At(t) => {
                self.start_timing.not_prepared(
                    &item_id,
                    timing_log::NotPreparedReason::WaitingLimits,
                    now,
                );
                ctx.request_repaint_after(t.saturating_duration_since(now));
            }
            Gate::No => {}
        }
    }

    fn prepare_target(&mut self, status: &PlayerStatus, ctx: &egui::Context) -> Option<Wanted> {
        if !self.prepare_ahead
            || self.client.is_none()
            || self.home_from_disk
            || self.mode == AppMode::SmokeTest
            || self.start_screen.is_some()
        {
            return None;
        }
        if self.view == View::Browse && self.show_detail_modal {
            let item = self
                .selected_item_id
                .as_deref()
                .and_then(|id| self.items_by_id.get(id))?;
            if is_series(&item.media_type) {
                let ep = self.reached_episode_id.clone()?;
                return Some(Wanted {
                    item_id: ep,
                    media_type: "series".to_string(),
                });
            }
            return Some(Wanted {
                item_id: item.id.clone(),
                media_type: item.media_type.clone(),
            });
        }
        if self.view == View::Player {
            let (_, next) = self.next_episode_target(status, ctx)?;
            return Some(Wanted {
                item_id: next,
                media_type: "series".to_string(),
            });
        }
        None
    }

    /// The remembered version, or the first when none is remembered, only if it is ready:
    /// opening one that is not ready would start a real download.
    fn version_to_prepare(
        &self,
        item_id: &str,
        list: &[StreamVersion],
        now: Instant,
    ) -> Option<(usize, String)> {
        let idx = match self.last_version_for(item_id) {
            Some(last) => match find_last_version(list, last) {
                Some(idx) => idx,
                None => {
                    self.start_timing.not_prepared(
                        item_id,
                        timing_log::NotPreparedReason::RememberedMissing,
                        now,
                    );
                    return None;
                }
            },
            None => 0,
        };
        let Some(version) = list.get(idx) else {
            self.start_timing.not_prepared(
                item_id,
                timing_log::NotPreparedReason::NoVersion,
                now,
            );
            return None;
        };
        if !self.start_timing.is_off() {
            let ready = match version.server_cached {
                Some(true) => timing_log::ServerReady::Yes,
                Some(false) => timing_log::ServerReady::No,
                None => timing_log::ServerReady::Unknown,
            };
            let address = super::timing_address_class(&self.base_url, &version.url);
            self.start_timing.prepare_choice(
                item_id,
                idx as u32 + 1,
                ready,
                version.is_cached,
                address,
                now,
            );
        }
        if !aiostreams::ready_on_server(version) {
            self.start_timing.not_prepared(
                item_id,
                timing_log::NotPreparedReason::NotReady,
                now,
            );
            return None;
        }
        Some((idx, version.url.clone()))
    }

    fn prepare_url(
        &mut self,
        item_id: &str,
        version_no: u32,
        url: String,
        now: Instant,
        ctx: &egui::Context,
    ) {
        match self.prep.open_gate(&url, now) {
            Gate::Now => {
                let Some(client) = self.client.as_ref().map(Arc::clone) else {
                    return;
                };
                let (id, cancel) = self.prep.open_started(&url, now);
                self.start_timing
                    .preparation_started(item_id, version_no, id, now);
                let tx = self.tx.clone();
                let ctx = ctx.clone();
                thread::spawn(move || {
                    let outcome = client.prepare_stream(&url, cancel.as_ref());
                    let _ = tx.send(WorkerMsg::StreamPrepared { id, outcome });
                    ctx.request_repaint();
                });
            }
            Gate::At(t) => {
                self.start_timing.not_prepared(
                    item_id,
                    timing_log::NotPreparedReason::WaitingLimits,
                    now,
                );
                ctx.request_repaint_after(t.saturating_duration_since(now));
            }
            Gate::No => {
                self.start_timing.not_prepared(
                    item_id,
                    timing_log::NotPreparedReason::AlreadyPrepared,
                    now,
                );
            }
        }
    }

    /// The next episode to prepare near the end of a playing episode; keeps it in `prep_next`.
    pub(super) fn next_episode_target(
        &mut self,
        status: &PlayerStatus,
        ctx: &egui::Context,
    ) -> Option<(String, String)> {
        if status.state != PlaybackState::Playing {
            self.prep_next = None;
            return None;
        }
        let duration = status.duration_secs;
        let position = status.position_secs;
        let near_end = duration.is_finite()
            && duration >= 60.0
            && position > 0.0
            && duration - position <= 300.0_f64.min(duration * 0.2);
        if !near_end {
            self.prep_next = None;
            return None;
        }
        let Some(playing) = self.active_playback_item_id.clone() else {
            self.prep_next = None;
            return None;
        };
        let Some((series_id, season, number)) = self.episode_ref(&playing) else {
            self.prep_next = None;
            return None;
        };
        if season == 0 {
            self.prep_next = None;
            return None;
        }
        let next = match self.next_episode_in_caches(&series_id, season, number) {
            NextPlan::Found(id) => id,
            NextPlan::NoNext => {
                self.prep_next = None;
                return None;
            }
            NextPlan::Missing => {
                if self.prep_next_loaded_for.as_deref() != Some(playing.as_str()) {
                    self.prep_next_loaded_for = Some(playing.clone());
                    if let Some(saved) = self.load_series_from_disk(&series_id) {
                        if !self.seasons_cache.contains_key(&series_id) {
                            self.seasons_cache
                                .insert(series_id.clone(), saved.seasons);
                        }
                        for (season_id, eps) in saved.episodes {
                            let key = format!("{series_id}:{season_id}");
                            if !self.episodes_cache.contains_key(&key) {
                                self.episodes_cache.insert(key.clone(), eps);
                                self.episodes_from_disk.insert(key);
                            }
                        }
                    }
                    match self.next_episode_in_caches(&series_id, season, number) {
                        NextPlan::Found(id) => id,
                        NextPlan::NoNext => {
                            self.prep_next = None;
                            return None;
                        }
                        NextPlan::Missing => {
                            if let Some(client) = self.client.as_ref().map(Arc::clone) {
                                self.spawn_seasons_fetch(client, &series_id, ctx);
                            }
                            self.prep_next = None;
                            return None;
                        }
                    }
                } else {
                    self.prep_next = None;
                    return None;
                }
            }
        };
        self.prep_next = Some((playing.clone(), next.clone()));
        Some((playing, next))
    }

    fn next_episode_in_caches(
        &self,
        series_id: &str,
        season_number: u32,
        episode_number: u32,
    ) -> NextPlan {
        let Some(seasons) = self.seasons_cache.get(series_id) else {
            return NextPlan::Missing;
        };
        let Some(season) = seasons.iter().find(|s| s.number == season_number) else {
            return NextPlan::Missing;
        };
        let key = format!("{series_id}:{}", season.id);
        let Some(eps) = self.episodes_cache.get(&key) else {
            return NextPlan::Missing;
        };
        if let Some(next) = eps
            .iter()
            .filter(|e| e.episode_number > episode_number)
            .min_by_key(|e| e.episode_number)
        {
            return NextPlan::Found(next.id.clone());
        }
        let Some(next_season) = seasons
            .iter()
            .filter(|s| s.number >= 1 && s.number > season_number)
            .min_by_key(|s| s.number)
        else {
            return NextPlan::NoNext;
        };
        let key = format!("{series_id}:{}", next_season.id);
        let Some(next_eps) = self.episodes_cache.get(&key) else {
            return NextPlan::Missing;
        };
        match next_eps.iter().min_by_key(|e| e.episode_number) {
            Some(ep) => NextPlan::Found(ep.id.clone()),
            None => NextPlan::NoNext,
        }
    }
}
