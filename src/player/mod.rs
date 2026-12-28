use crate::types::{CodecCapabilities, MediaTrackInfo, PlayerStatus, VideoFrame};

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "windows")]
pub mod windows;
#[cfg(target_os = "linux")]
pub mod linux;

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
}

pub fn create_player() -> Box<dyn MediaPlayer> {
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
