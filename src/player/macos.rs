use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_void};

use crate::player::MediaPlayer;
use crate::types::{
    CodecCapabilities, DynamicRange, MediaTrackInfo, PlaybackState, PlayerStatus, VideoFrame,
};

#[repr(C)]
struct SfCodecCaps {
    h264: u8,
    hevc: u8,
    av1: u8,
    vp9: u8,
    aac: u8,
    opus: u8,
    flac: u8,
    ac3: u8,
    eac3: u8,
    hdr10: u8,
    hlg: u8,
    dolby_vision: u8,
    dolby_atmos: u8,
    hdr_display_eligible: u8,
    hardware_accelerated: u8,
    details: [c_char; 1024],
}

impl Default for SfCodecCaps {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Default)]
struct SfTrackInfo {
    video_codec: [c_char; 16],
    audio_codec: [c_char; 16],
    width: u32,
    height: u32,
    dynamic_range: i32,
    dolby_atmos: u8,
}

#[repr(C)]
struct SfPlayerStatus {
    state: i32,
    position_secs: f64,
    duration_secs: f64,
    tracks: SfTrackInfo,
    error_msg: [c_char; 512],
}

impl Default for SfPlayerStatus {
    fn default() -> Self {
        Self {
            state: 0,
            position_secs: 0.0,
            duration_secs: 0.0,
            tracks: SfTrackInfo::default(),
            error_msg: [0; 512],
        }
    }
}

extern "C" {
    fn sf_avf_probe_capabilities(out: *mut SfCodecCaps);
    fn sf_avf_inspect_media(
        url_or_path: *const c_char,
        out: *mut SfTrackInfo,
        err_buf: *mut c_char,
        err_len: usize,
    ) -> i32;
    fn sf_avf_create() -> *mut c_void;
    fn sf_avf_destroy(ptr: *mut c_void);
    fn sf_avf_open(
        ptr: *mut c_void,
        url_or_path: *const c_char,
        err_buf: *mut c_char,
        err_len: usize,
    ) -> i32;
    fn sf_avf_play(ptr: *mut c_void, err_buf: *mut c_char, err_len: usize) -> i32;
    fn sf_avf_pause(ptr: *mut c_void, err_buf: *mut c_char, err_len: usize) -> i32;
    fn sf_avf_seek(
        ptr: *mut c_void,
        position_secs: f64,
        err_buf: *mut c_char,
        err_len: usize,
    ) -> i32;
    fn sf_avf_stop(ptr: *mut c_void);
    fn sf_avf_status(ptr: *mut c_void, out: *mut SfPlayerStatus);
    fn sf_avf_poll_frame(
        ptr: *mut c_void,
        out_w: *mut u32,
        out_h: *mut u32,
        out_rgba: *mut *mut u8,
        out_len: *mut usize,
    ) -> u8;
    fn sf_avf_free_buffer(ptr: *mut c_void);
}

fn cstr_to_string(buf: &[c_char]) -> String {
    unsafe { CStr::from_ptr(buf.as_ptr()) }
        .to_string_lossy()
        .into_owned()
}

fn opt_codec(buf: &[c_char]) -> Option<String> {
    let s = cstr_to_string(buf);
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn map_dynamic_range(code: i32) -> DynamicRange {
    match code {
        1 => DynamicRange::Hdr10,
        2 => DynamicRange::Hdr10Plus,
        3 => DynamicRange::Hlg,
        4 => DynamicRange::DolbyVision,
        _ => DynamicRange::Sdr,
    }
}

fn map_track_info(t: &SfTrackInfo) -> MediaTrackInfo {
    MediaTrackInfo {
        video_codec: opt_codec(&t.video_codec),
        audio_codec: opt_codec(&t.audio_codec),
        width: t.width,
        height: t.height,
        dynamic_range: map_dynamic_range(t.dynamic_range),
        dolby_atmos: t.dolby_atmos != 0,
    }
}

pub struct MacOsPlayer {
    handle: *mut c_void,
    caps: CodecCapabilities,
}

unsafe impl Send for MacOsPlayer {}

impl MacOsPlayer {
    pub fn new() -> Self {
        let mut raw_caps = SfCodecCaps::default();
        unsafe { sf_avf_probe_capabilities(&mut raw_caps) };
        let details_str = cstr_to_string(&raw_caps.details);
        let details = details_str
            .lines()
            .filter(|l| !l.is_empty())
            .map(|l| l.to_string())
            .collect();

        let caps = CodecCapabilities {
            backend_name: "macos-avfoundation",
            h264: raw_caps.h264 != 0,
            hevc: raw_caps.hevc != 0,
            av1: raw_caps.av1 != 0,
            vp9: raw_caps.vp9 != 0,
            aac: raw_caps.aac != 0,
            opus: raw_caps.opus != 0,
            flac: raw_caps.flac != 0,
            dolby_digital_ac3: raw_caps.ac3 != 0,
            dolby_digital_plus_eac3: raw_caps.eac3 != 0,
            hdr10: raw_caps.hdr10 != 0,
            hlg: raw_caps.hlg != 0,
            dolby_vision: raw_caps.dolby_vision != 0,
            dolby_atmos: raw_caps.dolby_atmos != 0,
            hdr_display_eligible: raw_caps.hdr_display_eligible != 0,
            hardware_accelerated: raw_caps.hardware_accelerated != 0,
            details,
        };

        let handle = unsafe { sf_avf_create() };
        Self { handle, caps }
    }
}

impl Default for MacOsPlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for MacOsPlayer {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe { sf_avf_destroy(self.handle) };
            self.handle = std::ptr::null_mut();
        }
    }
}

impl MediaPlayer for MacOsPlayer {
    fn capabilities(&self) -> &CodecCapabilities {
        &self.caps
    }

    fn inspect_media(&self, url_or_path: &str) -> Result<MediaTrackInfo, String> {
        let c_url = CString::new(url_or_path).map_err(|_| "Invalid NUL byte in path/URL")?;
        let mut info = SfTrackInfo::default();
        let mut err = [0 as c_char; 512];
        let rc = unsafe {
            sf_avf_inspect_media(c_url.as_ptr(), &mut info, err.as_mut_ptr(), err.len())
        };
        if rc != 0 {
            let msg = cstr_to_string(&err);
            return Err(if msg.is_empty() {
                "Failed to inspect media".into()
            } else {
                msg
            });
        }
        Ok(map_track_info(&info))
    }

    fn open(&mut self, url_or_path: &str) -> Result<(), String> {
        let c_url = CString::new(url_or_path).map_err(|_| "Invalid NUL byte in path/URL")?;
        let mut err = [0 as c_char; 512];
        let rc = unsafe {
            sf_avf_open(self.handle, c_url.as_ptr(), err.as_mut_ptr(), err.len())
        };
        if rc != 0 {
            let msg = cstr_to_string(&err);
            return Err(if msg.is_empty() {
                "Failed to open media".into()
            } else {
                msg
            });
        }
        Ok(())
    }

    fn play(&mut self) -> Result<(), String> {
        let mut err = [0 as c_char; 512];
        let rc = unsafe { sf_avf_play(self.handle, err.as_mut_ptr(), err.len()) };
        if rc != 0 {
            let msg = cstr_to_string(&err);
            return Err(if msg.is_empty() {
                "Failed to play media".into()
            } else {
                msg
            });
        }
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        let mut err = [0 as c_char; 512];
        let rc = unsafe { sf_avf_pause(self.handle, err.as_mut_ptr(), err.len()) };
        if rc != 0 {
            let msg = cstr_to_string(&err);
            return Err(if msg.is_empty() {
                "Failed to pause media".into()
            } else {
                msg
            });
        }
        Ok(())
    }

    fn seek(&mut self, position_secs: f64) -> Result<(), String> {
        if !position_secs.is_finite() {
            return Err("Seek position must be finite".into());
        }
        let mut err = [0 as c_char; 512];
        let rc = unsafe {
            sf_avf_seek(self.handle, position_secs, err.as_mut_ptr(), err.len())
        };
        if rc != 0 {
            let msg = cstr_to_string(&err);
            return Err(if msg.is_empty() {
                "Failed to seek media".into()
            } else {
                msg
            });
        }
        Ok(())
    }

    fn stop(&mut self) {
        unsafe { sf_avf_stop(self.handle) };
    }

    fn status(&mut self) -> PlayerStatus {
        let mut raw = SfPlayerStatus::default();
        unsafe { sf_avf_status(self.handle, &mut raw) };
        let state = match raw.state {
            1 => PlaybackState::Loading,
            2 => PlaybackState::Playing,
            3 => PlaybackState::Paused,
            4 => PlaybackState::Ended,
            5 => {
                let msg = cstr_to_string(&raw.error_msg);
                PlaybackState::Error(if msg.is_empty() {
                    "Playback error".into()
                } else {
                    msg
                })
            }
            _ => PlaybackState::Idle,
        };
        PlayerStatus {
            state,
            position_secs: raw.position_secs,
            duration_secs: raw.duration_secs,
            tracks: map_track_info(&raw.tracks),
        }
    }

    fn poll_video_frame(&mut self) -> Option<VideoFrame> {
        let mut w: u32 = 0;
        let mut h: u32 = 0;
        let mut ptr: *mut u8 = std::ptr::null_mut();
        let mut len: usize = 0;
        let got = unsafe { sf_avf_poll_frame(self.handle, &mut w, &mut h, &mut ptr, &mut len) };
        if got == 0 || ptr.is_null() || len == 0 {
            return None;
        }
        let rgba = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
        unsafe { sf_avf_free_buffer(ptr as *mut c_void) };
        Some(VideoFrame {
            width: w,
            height: h,
            rgba,
        })
    }
}
