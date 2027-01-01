use crate::types::{CodecCapabilities, MediaTrackInfo, PlayerStatus, VideoFrame};

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "windows")]
pub mod windows;
#[cfg(target_os = "linux")]
pub mod linux;
pub mod mpv;
pub mod track_menu;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrackOption {
    pub id: i64,
    pub lang: String,
    pub title: String,
    pub codec: String,
    pub codec_profile: String,
    pub channels: i64,
    pub forced: bool,
    pub default: bool,
    pub hearing_impaired: bool,
    pub visual_impaired: bool,
    pub commentary: bool,
    pub selected: bool,
}

pub trait MediaPlayer: Send {
    fn capabilities(&self) -> &CodecCapabilities;
    fn inspect_media(&self, url_or_path: &str) -> Result<MediaTrackInfo, String>;
    fn open(&mut self, url_or_path: &str) -> Result<(), String>;
    fn play(&mut self) -> Result<(), String>;
    fn pause(&mut self) -> Result<(), String>;
    fn seek(&mut self, position_secs: f64) -> Result<(), String>;
    fn stop(&mut self);
    fn status(&mut self) -> PlayerStatus;
    fn poll_video_frame(&mut self) -> Option<VideoFrame>;
    fn audio_tracks(&mut self) -> Vec<TrackOption> {
        Vec::new()
    }
    fn sub_tracks(&mut self) -> Vec<TrackOption> {
        Vec::new()
    }
    fn set_audio_track(&mut self, _id: i64) {}
    fn set_sub_track(&mut self, _id: i64) {}
    fn set_volume(&mut self, _volume_0_to_100: f64) {}
    fn set_muted(&mut self, _muted: bool) {}
    fn request_gl(&mut self) {}
    fn gl_paint_callback(
        &mut self,
        _rect: eframe::egui::Rect,
    ) -> Option<eframe::egui::PaintCallback> {
        None
    }
    fn destroy_gl(&mut self, _gl: &eframe::glow::Context) {}
    /// True once the open file has put a frame on screen, for players that draw by themselves.
    fn frame_shown(&self) -> bool {
        false
    }
}

pub fn create_player() -> Box<dyn MediaPlayer> {
    if let Some(mpv_player) = mpv::MpvPlayer::try_new() {
        return Box::new(mpv_player);
    }
    create_native_player()
}

pub fn create_native_player() -> Box<dyn MediaPlayer> {
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::MacOsPlayer::new())
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsPlayer::new())
    }
    #[cfg(target_os = "linux")]
    {
        Box::new(linux::LinuxPlayer::new())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        compile_error!("Unsupported target OS")
    }
}
