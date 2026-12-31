use eframe::egui::{self, Align, FontId, Layout, Rounding, TextureHandle};
use eframe::egui::text::LayoutJob;

use crate::types::{PlaybackState, PlayerStatus};
use crate::theme::{
    self, BG, BUTTON_HEIGHT, FONT_BODY, FONT_HERO_TITLE_LONG, IMAGE_TINT, SPINNER, SPINNER_GAP,
    SQUARE, START_SCRIM, START_SCREEN_BUTTON_GAP, START_SCREEN_TITLE_GAP, START_TITLE_MARGIN,
    START_TITLE_MAX_W, START_TITLE_MIN_W, START_TOP_MIN, TEXT_MUTED, TEXT_PRIMARY,
};
use crate::widgets::{cover_uv, loading_line, secondary_button};

/// The "Avvio del video..." screen shown between clicking a "Continua a guardare" card
/// and the first video frame. No player or network code lives here.
pub struct StartScreen {
    pub item_id: String,
    pub title: String,
    /// false: waiting for the versions list; true: a version was handed to the player.
    pub opened: bool,
    pub start_secs: Option<f64>,
    last_pos: Option<f64>,
    advanced: f64,
}

impl StartScreen {
    pub fn new(item_id: String, title: String) -> Self {
        Self {
            item_id,
            title,
            opened: false,
            start_secs: None,
            last_pos: None,
            advanced: 0.0,
        }
    }

    pub fn mark_opened(&mut self, start_secs: Option<f64>) {
        self.opened = true;
        self.start_secs = start_secs;
    }

    /// True once the start screen must give way to the player or the versions window.
    pub fn is_over(&mut self, status: &PlayerStatus, has_error: bool, frame_shown: bool) -> bool {
        if !self.opened {
            return false;
        }
        if has_error || frame_shown {
            return true;
        }
        match status.state {
            PlaybackState::Error(_) | PlaybackState::Ended => true,
            PlaybackState::Playing => {
                let pos = status.position_secs;
                if pos.is_finite() {
                    if let Some(prev) = self.last_pos {
                        let delta = pos - prev;
                        // A larger jump is the resume seek, not playback progress.
                        if delta > 0.0 && delta < 1.0 {
                            self.advanced += delta;
                        }
                    }
                    self.last_pos = Some(pos);
                }
                self.advanced >= 3.0
            }
            _ => false,
        }
    }
}

/// Draws the start screen over the whole UI rect. Returns true if "Annulla" was clicked.
pub fn draw(ui: &mut egui::Ui, title: &str, picture: Option<&TextureHandle>) -> bool {
    let rect = ui.max_rect();
    let painter = ui.painter().clone();
    painter.rect_filled(rect, Rounding::same(SQUARE), BG);
    if let Some(tex) = picture {
        let uv = cover_uv(tex.size_vec2(), rect.size(), 0.5);
        painter.image(tex.id(), rect, uv, IMAGE_TINT);
        painter.rect_filled(rect, Rounding::same(SQUARE), START_SCRIM);
    }

    let max_title_w = (rect.width() - START_TITLE_MARGIN).clamp(START_TITLE_MIN_W, START_TITLE_MAX_W);
    let mut job = LayoutJob::simple(
        title.to_string(),
        FontId::new(FONT_HERO_TITLE_LONG, theme::bold_family(ui.ctx())),
        TEXT_PRIMARY,
        max_title_w,
    );
    job.wrap.max_rows = 3;
    job.wrap.overflow_character = Some('…');
    let title_galley = painter.layout_job(job);
    let title_h = title_galley.size().y;

    let loading_font = FontId::new(FONT_BODY, egui::FontFamily::Proportional);
    let loading_w = (rect.width() - SPINNER - SPINNER_GAP).max(0.0);
    let loading_h = SPINNER.max(
        painter
            .layout_job(LayoutJob::simple(
                "Avvio del video...".to_owned(),
                loading_font,
                TEXT_MUTED,
                loading_w,
            ))
            .size()
            .y,
    );
    let total_h =
        title_h + START_SCREEN_TITLE_GAP + loading_h + START_SCREEN_BUTTON_GAP + BUTTON_HEIGHT;
    let top_pad = ((rect.height() - total_h) * 0.5).max(START_TOP_MIN);

    let mut content = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Center)),
    );
    content.add_space(top_pad);
    content.add(egui::Label::new(title_galley));
    content.add_space(START_SCREEN_TITLE_GAP);
    loading_line(&mut content, "Avvio del video...");
    content.add_space(START_SCREEN_BUTTON_GAP);
    secondary_button(&mut content, "Annulla", None).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::MediaTrackInfo;

    fn status(state: PlaybackState, pos: f64) -> PlayerStatus {
        PlayerStatus {
            state,
            position_secs: pos,
            duration_secs: 3600.0,
            tracks: MediaTrackInfo::default(),
        }
    }

    fn opened() -> StartScreen {
        let mut s = StartScreen::new("m1".into(), "Film".into());
        s.mark_opened(None);
        s
    }

    #[test]
    fn not_opened_never_over() {
        let mut s = StartScreen::new("m1".into(), "Film".into());
        let st = status(PlaybackState::Playing, 10.0);
        assert!(!s.is_over(&st, true, true));
        let ended = status(PlaybackState::Ended, 10.0);
        assert!(!s.is_over(&ended, false, false));
        let err = status(PlaybackState::Error("boom".into()), 0.0);
        assert!(!s.is_over(&err, false, false));
    }

    #[test]
    fn error_and_frame_end_it() {
        let mut s = opened();
        assert!(s.is_over(&status(PlaybackState::Loading, 0.0), true, false));
        let mut s = opened();
        assert!(s.is_over(&status(PlaybackState::Loading, 0.0), false, true));
        let mut s = opened();
        assert!(s.is_over(&status(PlaybackState::Error("x".into()), 0.0), false, false));
        let mut s = opened();
        assert!(s.is_over(&status(PlaybackState::Ended, 10.0), false, false));
    }

    #[test]
    fn playing_alone_does_not_end_it() {
        let mut s = opened();
        for _ in 0..100 {
            assert!(!s.is_over(&status(PlaybackState::Playing, 10.0), false, false));
        }
        assert!(!s.is_over(&status(PlaybackState::Paused, 10.0), false, false));
        assert!(!s.is_over(&status(PlaybackState::Loading, 10.0), false, false));
        assert!(!s.is_over(&status(PlaybackState::Idle, 10.0), false, false));
    }

    #[test]
    fn audio_only_progress_ends_after_three_seconds() {
        let mut s = opened();
        assert!(!s.is_over(&status(PlaybackState::Playing, 10.0), false, false));
        let mut accepted = 0.0;
        for step in 1..=5 {
            let pos = 10.0 + step as f64 * 0.5;
            accepted += 0.5;
            let over = s.is_over(&status(PlaybackState::Playing, pos), false, false);
            assert_eq!(over, false, "advanced={accepted}");
        }
        // 2.5 s so far; next 0.5 reaches 3.0.
        assert!(s.is_over(&status(PlaybackState::Playing, 13.0), false, false));
    }

    #[test]
    fn resume_seek_and_backwards_steps_are_ignored() {
        let mut s = opened();
        assert!(!s.is_over(&status(PlaybackState::Playing, 5.0), false, false));
        // The resume seek: a jump bigger than a second is not playback progress.
        assert!(!s.is_over(&status(PlaybackState::Playing, 125.0), false, false));
        assert!(!s.is_over(&status(PlaybackState::Playing, 125.0), false, false));
        assert!(!s.is_over(&status(PlaybackState::Playing, 124.0), false, false));
        for pos in [124.5, 125.0, 125.5, 126.0, 126.5] {
            assert!(!s.is_over(&status(PlaybackState::Playing, pos), false, false), "pos={pos}");
        }
        // 2.5 s counted after the seek; this step reaches 3.0.
        assert!(s.is_over(&status(PlaybackState::Playing, 127.0), false, false));
    }

    #[test]
    fn non_finite_positions_are_ignored() {
        let mut s = opened();
        assert!(!s.is_over(&status(PlaybackState::Playing, 10.0), false, false));
        assert!(!s.is_over(&status(PlaybackState::Playing, f64::NAN), false, false));
        assert!(!s.is_over(&status(PlaybackState::Playing, f64::INFINITY), false, false));
        // Still measured from 10.0.
        assert!(!s.is_over(&status(PlaybackState::Playing, 10.5), false, false));
        assert!(!s.is_over(&status(PlaybackState::Playing, 11.0), false, false));
    }
}
