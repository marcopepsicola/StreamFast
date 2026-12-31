//! Watched people for poster labels: the profile's base set, daily request and label sources.

use std::collections::HashMap;
use std::thread;

use eframe::egui;

use crate::poster_labels::WatchedTitles;
use crate::saved_home;
use crate::tmdb_titles::today;
use crate::types::CatalogItem;

use super::{is_series, StreamFastApp, WorkerMsg};

fn add_title_or_series(
    all: &mut WatchedTitles,
    items_by_id: &HashMap<String, CatalogItem>,
    item: &CatalogItem,
) {
    if let Some(ep) = item.episode_of.as_ref() {
        match items_by_id.get(&ep.series_id) {
            Some(series) => {
                all.add(series);
            }
            None => {
                all.add_id(&ep.series_id);
            }
        }
    } else {
        all.add(item);
    }
}

impl StreamFastApp {
    /// Loads the watched base of the current owner when it changed since the last call.
    pub(super) fn open_seen(&mut self) {
        if self.seen_owner == self.title_owner {
            return;
        }
        let owner = self.title_owner.clone();
        self.seen = match (&self.catalogs_dir, owner.as_deref()) {
            (Some(dir), Some(key)) => saved_home::load_watched_in(dir, key),
            _ => WatchedTitles::default(),
        };
        self.seen_owner = owner;
        self.poster_labels.forget();
        self.people_dirty = true;
    }

    fn save_watched_for(&self, owner: &str, watched: &WatchedTitles) {
        let Some(dir) = self.catalogs_dir.as_deref() else {
            return;
        };
        saved_home::save_watched_in(dir, owner, watched, &[self.password.clone()]);
    }

    /// Writes the base set for its owner on the UI thread: no late saver can bring back
    /// a file deleted meanwhile.
    pub(super) fn save_seen(&self) {
        if let Some(owner) = self.seen_owner.as_deref() {
            self.save_watched_for(owner, &self.seen);
        }
    }

    pub(super) fn ask_watched_if_due(&mut self, ctx: &egui::Context) {
        if !self.poster_labels_enabled
            || !self.profile_picked
            || self.seen_owner.is_none()
            || self.manifest.is_none()
            || self.home_from_disk
            || self.is_loading()
        {
            return;
        }
        let Some(client) = self.client.clone() else {
            return;
        };
        if !client.is_jellyfin() {
            return;
        }
        let Some(profile_id) = self.active_profile_id.as_deref().filter(|p| !p.is_empty()) else {
            return;
        };
        let Some(owner) = self.seen_owner.as_deref() else {
            return;
        };
        if self.seen_asking.iter().any(|o| o == owner) {
            return;
        }
        let day = today();
        if self.seen.day == day {
            return;
        }
        // One request a day per profile at most, also when it fails or the app closes.
        let profile = profile_id.to_string();
        let owner = owner.to_string();
        self.seen.day = day.clone();
        self.save_seen();
        self.seen_asking.push(owner.clone());
        let epoch = self.seen_epoch;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let res = client.fetch_watched_movies(Some(profile.as_str()));
            let _ = tx.send(WorkerMsg::WatchedLoaded {
                owner,
                epoch,
                day,
                res,
            });
            ctx.request_repaint();
        });
    }

    pub(super) fn on_watched_loaded(
        &mut self,
        owner: String,
        epoch: u64,
        day: String,
        res: Result<Vec<CatalogItem>, String>,
    ) {
        self.seen_asking.retain(|o| o != &owner);
        let mut changes: Vec<(String, CatalogItem, bool)> = Vec::new();
        self.seen_changes.retain(|(o, item, watched)| {
            if o == &owner {
                changes.push((o.clone(), item.clone(), *watched));
                false
            } else {
                true
            }
        });
        let Ok(items) = res else {
            return;
        };
        let mut result = WatchedTitles::from_items(&day, &items);
        for (_, item, watched) in changes {
            if watched {
                result.add(&item);
            } else {
                result.remove(&item);
            }
        }
        if epoch == self.seen_epoch {
            self.save_watched_for(&owner, &result);
        }
        if self.seen_owner.as_deref() == Some(owner.as_str()) {
            self.seen = result;
            self.people_dirty = true;
        }
    }

    /// Notes that a film was finished or marked not watched in this session.
    pub(super) fn note_film_watched(&mut self, item_id: &str, watched: bool) {
        let Some(item) = self.items_by_id.get(item_id).cloned() else {
            return;
        };
        if is_series(&item.media_type) || item.episode_of.is_some() {
            return;
        }
        let changed = if watched {
            self.seen.add(&item)
        } else {
            self.seen.remove(&item)
        };
        if !changed {
            return;
        }
        self.save_seen();
        self.people_dirty = true;
        if let Some(owner) = self.seen_owner.as_deref() {
            if self.seen_asking.iter().any(|o| o == owner) {
                self.seen_changes.push((owner.to_string(), item, watched));
            }
        }
    }

    /// Rebuilds the watched titles the poster labels read from, when a source changed.
    pub(super) fn refresh_label_people(&mut self) {
        if !self.people_dirty || !self.poster_labels_enabled {
            return;
        }
        let mut all = self.seen.clone();
        for item in &self.resume_items {
            add_title_or_series(&mut all, &self.items_by_id, item);
        }
        let mut reached: Vec<&String> = self.reached.keys().collect();
        reached.sort();
        for id in reached {
            match self.items_by_id.get(id) {
                Some(item) => {
                    all.add(item);
                }
                None => {
                    all.add_id(id);
                }
            }
        }
        let mut started: Vec<&String> = self.resume_positions.keys().collect();
        started.sort();
        for id in started {
            match self.items_by_id.get(id) {
                Some(item) => add_title_or_series(&mut all, &self.items_by_id, item),
                None => {
                    all.add_id(id);
                }
            }
        }
        self.poster_labels.set_watched(all);
        self.people_dirty = false;
    }
}
