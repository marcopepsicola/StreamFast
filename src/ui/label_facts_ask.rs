//! TMDB facts for poster labels: loading and saving the facts file, asking the
//! questions of the posters in view and handling their answers.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui;

use crate::label_facts::FactsFile;
use crate::tmdb::TmdbKeyState;
use crate::tmdb_search::{FactsOutcome, FactsQuery};

use super::{StreamFastApp, WorkerMsg};

const LABEL_SAVE_WAIT: Duration = Duration::from_secs(5);

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl StreamFastApp {
    /// Reads the facts file once labels are on and a profile owns the view.
    pub(super) fn open_label_facts(&mut self) {
        if !self.poster_labels_enabled
            || self.label_file_open
            || self.catalogs_dir.is_none()
            || self.title_owner.is_none()
        {
            return;
        }
        if self.label_file.is_none() {
            let Some(dir) = self.catalogs_dir.as_deref() else {
                return;
            };
            self.label_file = Some(FactsFile::new(dir));
        }
        let Some(file) = self.label_file.as_ref() else {
            return;
        };
        let facts = file.load(now_secs());
        self.poster_labels.set_facts(facts);
        self.label_file_open = true;
    }

    /// Asks TMDB about the posters seen long enough, when nothing else blocks the way.
    pub(super) fn ask_label_facts(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let client = self.tmdb_client.clone();
        let key_ok = self.poster_labels_enabled
            && client.is_some()
            && matches!(self.tmdb_key, TmdbKeyState::Present(_))
            && self.client.is_some();
        let pause = self.tmdb_searches.paused_for(now);
        let pictures_busy = self.images.in_flight() > 0 || !self.tmdb_searches.is_idle();
        let can_ask = key_ok && pause.is_none() && !pictures_busy;
        let due = self.poster_labels.due(now_secs(), can_ask);
        if let Some(remaining) = pause {
            if due.waiting {
                ctx.request_repaint_after(remaining);
            }
        }
        if let Some(next_in) = due.next_in {
            if key_ok && pause.is_none() && !pictures_busy {
                ctx.request_repaint_after(next_in);
            }
        }
        let Some(client) = client else {
            for query in &due.ask {
                self.poster_labels.drop_open(query);
            }
            return;
        };
        let gen = self.generation;
        let read = self.tmdb_read;
        let tx = self.tx.clone();
        for query in due.ask {
            let client = Arc::clone(&client);
            let tx = tx.clone();
            let ctx = ctx.clone();
            let asked = query.clone();
            thread::spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    client.ask_facts(&asked)
                }));
                let outcome = result.unwrap_or(FactsOutcome::Failed);
                let _ = tx.send(WorkerMsg::LabelFacts {
                    read,
                    gen,
                    query: asked,
                    outcome,
                });
                ctx.request_repaint();
            });
        }
    }

    /// Handles an answer of a facts question: stale ones are only dropped.
    pub(super) fn on_label_facts(
        &mut self,
        read: u64,
        gen: u64,
        query: FactsQuery,
        outcome: FactsOutcome,
    ) {
        if gen != self.generation || read != self.tmdb_read {
            self.poster_labels.drop_open(&query);
            return;
        }
        let now = Instant::now();
        match &outcome {
            FactsOutcome::Rejected => {
                self.tmdb_key = TmdbKeyState::Rejected;
                self.tmdb_client = None;
            }
            FactsOutcome::Limited(d) => {
                self.tmdb_searches.pause(*d, now);
            }
            _ => {}
        }
        // A profile change without a new connection keeps the key: its 429 and 401 count
        // above, its data are dropped and the new profile asks again.
        if !self.poster_labels.answer_is_current(&query) {
            self.poster_labels.drop_open(&query);
            return;
        }
        self.poster_labels.finish(&query, &outcome, now_secs(), now);
    }

    fn label_file_secrets(&self) -> Vec<String> {
        let mut secrets = vec![self.password.clone()];
        if let TmdbKeyState::Present(key) = &self.tmdb_key {
            if let Some(api_key) = key.api_key() {
                secrets.push(api_key.to_string());
            }
            if let Some(token) = key.access_token() {
                secrets.push(token.to_string());
            }
        }
        secrets
    }

    /// Writes the facts file when something changed, no question is open and
    /// five seconds passed since the last save.
    pub(super) fn save_label_facts_if_idle(&mut self, ctx: &egui::Context) {
        if !self.label_file_open
            || !self.poster_labels.facts().is_dirty()
            || self.poster_labels.facts().open_count() > 0
        {
            return;
        }
        let Some(file) = self.label_file.clone() else {
            return;
        };
        if let Some(at) = self.label_saved_at {
            let elapsed = at.elapsed();
            if elapsed < LABEL_SAVE_WAIT {
                ctx.request_repaint_after(LABEL_SAVE_WAIT - elapsed);
                return;
            }
        }
        let secrets = self.label_file_secrets();
        let ticket = self
            .poster_labels
            .ticket_facts(&file, now_secs(), &secrets);
        self.label_saved_at = Some(Instant::now());
        thread::spawn(move || {
            let _ = file.write(ticket);
        });
    }

    /// Writes the facts file at once on exit when something changed.
    pub(super) fn write_label_facts_on_exit(&mut self) {
        if !self.poster_labels.facts().is_dirty() {
            return;
        }
        let Some(file) = self.label_file.clone() else {
            return;
        };
        let secrets = self.label_file_secrets();
        let ticket = self
            .poster_labels
            .ticket_facts(&file, now_secs(), &secrets);
        let _ = file.write(ticket);
    }
}
