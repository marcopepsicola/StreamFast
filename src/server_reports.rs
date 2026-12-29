use std::time::{Duration, Instant};

use crate::types::{PlaybackState, PlayerStatus};

pub const REPORT_INTERVAL: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Report {
    Started { position: f64 },
    Progress { position: f64, paused: bool },
}

/// Pure timing logic for playback reports sent to the server.
pub struct ReportSchedule {
    started: bool,
    awaiting: bool,
    last_sent: Option<Instant>,
    last_paused: bool,
}

impl ReportSchedule {
    pub fn new() -> Self {
        Self {
            started: false,
            awaiting: false,
            last_sent: None,
            last_paused: false,
        }
    }

    pub fn step(&mut self, status: &PlayerStatus, point: f64, now: Instant) -> Option<Report> {
        if self.awaiting {
            return None;
        }
        let paused = match status.state {
            PlaybackState::Playing => false,
            PlaybackState::Paused => true,
            _ => return None,
        };
        if !point.is_finite() || point < 1.0 {
            return None;
        }
        let interval_elapsed = self
            .last_sent
            .map_or(true, |last| now.saturating_duration_since(last) >= REPORT_INTERVAL);
        let report = if !self.started {
            if paused || !interval_elapsed {
                return None;
            }
            Report::Started { position: point }
        } else if self.last_paused != paused {
            Report::Progress {
                position: point,
                paused,
            }
        } else if !paused && interval_elapsed {
            Report::Progress {
                position: point,
                paused,
            }
        } else {
            return None;
        };
        self.awaiting = true;
        self.last_sent = Some(now);
        self.last_paused = paused;
        Some(report)
    }

    pub fn finished(&mut self, ok: bool) {
        if !self.awaiting {
            return;
        }
        self.awaiting = false;
        if !self.started && ok {
            self.started = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(state: PlaybackState) -> PlayerStatus {
        PlayerStatus {
            state,
            ..Default::default()
        }
    }

    fn playing() -> PlayerStatus {
        status(PlaybackState::Playing)
    }

    fn paused() -> PlayerStatus {
        status(PlaybackState::Paused)
    }

    fn started(pos: f64) -> Option<Report> {
        Some(Report::Started { position: pos })
    }

    fn progress(pos: f64, paused: bool) -> Option<Report> {
        Some(Report::Progress {
            position: pos,
            paused,
        })
    }

    #[test]
    fn test_start_then_progress_every_10s() {
        let t0 = Instant::now();
        let mut s = ReportSchedule::new();
        assert_eq!(s.step(&playing(), 5.0, t0), started(5.0));
        s.finished(true);

        assert_eq!(s.step(&playing(), 15.0, t0 + Duration::from_millis(9900)), None);
        assert_eq!(s.step(&playing(), 15.0, t0 + Duration::from_secs(10)), progress(15.0, false));
        s.finished(true);
        assert_eq!(s.step(&playing(), 25.0, t0 + Duration::from_secs(19)), None);
        assert_eq!(s.step(&playing(), 25.0, t0 + Duration::from_secs(20)), progress(25.0, false));
    }

    #[test]
    fn test_pause_and_resume_fire_at_once_and_reset_interval() {
        let t0 = Instant::now();
        let mut s = ReportSchedule::new();
        assert_eq!(s.step(&playing(), 5.0, t0), started(5.0));
        s.finished(true);

        // Pause fires at once; a long pause sends nothing periodic.
        assert_eq!(s.step(&paused(), 8.0, t0 + Duration::from_secs(1)), progress(8.0, true));
        s.finished(true);
        assert_eq!(s.step(&paused(), 8.0, t0 + Duration::from_secs(2)), None);
        assert_eq!(s.step(&paused(), 8.0, t0 + Duration::from_secs(100)), None);

        // Resume fires at once; the 10 s count restarts from the resume report.
        assert_eq!(s.step(&playing(), 8.0, t0 + Duration::from_secs(101)), progress(8.0, false));
        s.finished(true);
        assert_eq!(s.step(&playing(), 18.0, t0 + Duration::from_secs(110)), None);
        assert_eq!(s.step(&playing(), 18.0, t0 + Duration::from_secs(111)), progress(18.0, false));
    }

    #[test]
    fn test_one_open_report_blocks_until_finished() {
        let t0 = Instant::now();
        let mut s = ReportSchedule::new();
        assert_eq!(s.step(&playing(), 5.0, t0), started(5.0));
        assert_eq!(s.step(&playing(), 5.0, t0 + Duration::from_secs(60)), None);
        s.finished(true);
        assert_eq!(s.step(&playing(), 5.0, t0 + Duration::from_secs(60)), progress(5.0, false));

        // Pause and resume while open add nothing, and nothing is pending afterwards.
        let mut s = ReportSchedule::new();
        assert_eq!(s.step(&playing(), 5.0, t0), started(5.0));
        assert_eq!(s.step(&paused(), 6.0, t0 + Duration::from_secs(1)), None);
        assert_eq!(s.step(&playing(), 6.0, t0 + Duration::from_secs(2)), None);
        s.finished(true);
        assert_eq!(s.step(&playing(), 6.0, t0 + Duration::from_secs(3)), None);
        assert_eq!(s.step(&playing(), 6.0, t0 + Duration::from_secs(9)), None);
        assert_eq!(s.step(&playing(), 6.0, t0 + Duration::from_secs(10)), progress(6.0, false));

        // Pause while open: the pause report leaves after finished.
        let mut s = ReportSchedule::new();
        assert_eq!(s.step(&playing(), 5.0, t0), started(5.0));
        assert_eq!(s.step(&paused(), 6.0, t0 + Duration::from_secs(1)), None);
        s.finished(true);
        assert_eq!(s.step(&paused(), 6.0, t0 + Duration::from_secs(2)), progress(6.0, true));
    }

    #[test]
    fn test_failed_start_and_failed_progress_retry_rules() {
        let t0 = Instant::now();
        let mut s = ReportSchedule::new();
        assert_eq!(s.step(&playing(), 5.0, t0), started(5.0));
        s.finished(false);
        // Failed Started is not queued; retried after 10 s, never a Progress before it.
        assert_eq!(s.step(&playing(), 6.0, t0 + Duration::from_secs(9)), None);
        assert_eq!(s.step(&paused(), 6.0, t0 + Duration::from_secs(9)), None);
        assert_eq!(s.step(&paused(), 6.0, t0 + Duration::from_secs(10)), None);
        assert_eq!(s.step(&playing(), 6.0, t0 + Duration::from_secs(10)), started(6.0));
        s.finished(true);

        // Failed Progress: next one 10 s later.
        assert_eq!(s.step(&playing(), 7.0, t0 + Duration::from_secs(19)), None);
        assert_eq!(s.step(&playing(), 7.0, t0 + Duration::from_secs(20)), progress(7.0, false));
        s.finished(false);
        assert_eq!(s.step(&playing(), 8.0, t0 + Duration::from_secs(29)), None);
        assert_eq!(s.step(&playing(), 8.0, t0 + Duration::from_secs(30)), progress(8.0, false));
    }

    #[test]
    fn test_ignored_states_and_points_and_stray_finished() {
        let t0 = Instant::now();
        let mut s = ReportSchedule::new();
        for st in [
            PlaybackState::Loading,
            PlaybackState::Ended,
            PlaybackState::Idle,
            PlaybackState::Error("boom".into()),
        ] {
            assert_eq!(s.step(&status(st), 10.0, t0), None);
        }
        assert_eq!(s.step(&playing(), 0.5, t0), None);
        assert_eq!(s.step(&playing(), f64::NAN, t0), None);
        assert_eq!(s.step(&paused(), 0.0, t0), None);
        assert_eq!(s.step(&paused(), f64::NAN, t0), None);

        // finished without an open report changes nothing.
        s.finished(true);
        s.finished(false);
        assert_eq!(s.step(&playing(), 5.0, t0), started(5.0));
    }
}
