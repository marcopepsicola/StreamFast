use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::ptr::null_mut;

use crate::player::{MediaPlayer, TrackOption};
use crate::types::{
    CodecCapabilities, DynamicRange, MediaTrackInfo, PlaybackState, PlayerStatus, VideoFrame,
};

const MPV_FORMAT_FLAG: c_int = 3;
const MPV_FORMAT_INT64: c_int = 4;
const MPV_FORMAT_DOUBLE: c_int = 5;

const MPV_EVENT_END_FILE: c_int = 7;
const MPV_EVENT_FILE_LOADED: c_int = 8;

const MPV_RENDER_PARAM_INVALID: c_int = 0;
const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
const MPV_RENDER_PARAM_SW_SIZE: c_int = 17;
const MPV_RENDER_PARAM_SW_FORMAT: c_int = 18;
const MPV_RENDER_PARAM_SW_STRIDE: c_int = 19;
const MPV_RENDER_PARAM_SW_POINTER: c_int = 20;

const MPV_RENDER_UPDATE_FRAME: u64 = 1 << 0;

#[repr(C)]
struct MpvRenderParam {
    param_type: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct MpvEvent {
    event_id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

#[repr(C)]
struct MpvEventEndFile {
    reason: c_int,
    error: c_int,
}

type FnMpvCreate = unsafe extern "C" fn() -> *mut c_void;
type FnMpvInitialize = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnMpvTerminateDestroy = unsafe extern "C" fn(*mut c_void);
type FnMpvSetOptionString =
    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int;
type FnMpvSetProperty =
    unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int;
type FnMpvSetPropertyString =
    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int;
type FnMpvGetProperty =
    unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int;
type FnMpvGetPropertyString = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char;
type FnMpvFree = unsafe extern "C" fn(*mut c_void);
type FnMpvCommand = unsafe extern "C" fn(*mut c_void, *const *const c_char) -> c_int;
type FnMpvCommandAsync = unsafe extern "C" fn(*mut c_void, u64, *const *const c_char) -> c_int;
type FnMpvWaitEvent = unsafe extern "C" fn(*mut c_void, f64) -> *mut MpvEvent;
type FnMpvRenderContextCreate =
    unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *mut MpvRenderParam) -> c_int;
type FnMpvRenderContextRender = unsafe extern "C" fn(*mut c_void, *mut MpvRenderParam) -> c_int;
type FnMpvRenderContextUpdate = unsafe extern "C" fn(*mut c_void) -> u64;
type FnMpvRenderContextFree = unsafe extern "C" fn(*mut c_void);

#[cfg(unix)]
mod dynlib {
    use std::ffi::CString;
    use std::os::raw::{c_char, c_int, c_void};

    const RTLD_LAZY: c_int = 1;

    extern "C" {
        fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
    }

    pub struct Lib(*mut c_void);
    unsafe impl Send for Lib {}

    impl Lib {
        pub fn open(name: &str) -> Option<Self> {
            let c = CString::new(name).ok()?;
            let h = unsafe { dlopen(c.as_ptr(), RTLD_LAZY) };
            if h.is_null() {
                None
            } else {
                Some(Self(h))
            }
        }

        pub unsafe fn sym<T: Copy>(&self, name: &str) -> Option<T> {
            let c = CString::new(name).ok()?;
            let p = dlsym(self.0, c.as_ptr());
            if p.is_null() {
                None
            } else {
                Some(std::mem::transmute_copy(&p))
            }
        }
    }

    impl Drop for Lib {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    dlclose(self.0);
                }
            }
        }
    }
}

#[cfg(windows)]
mod dynlib {
    use std::ffi::CString;
    use std::os::raw::{c_char, c_void};

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(name: *const c_char) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, proc_name: *const c_char) -> *mut c_void;
        fn FreeLibrary(module: *mut c_void) -> i32;
    }

    pub struct Lib(*mut c_void);
    unsafe impl Send for Lib {}

    impl Lib {
        pub fn open(name: &str) -> Option<Self> {
            let c = CString::new(name).ok()?;
            let h = unsafe { LoadLibraryA(c.as_ptr()) };
            if h.is_null() {
                None
            } else {
                Some(Self(h))
            }
        }

        pub unsafe fn sym<T: Copy>(&self, name: &str) -> Option<T> {
            let c = CString::new(name).ok()?;
            let p = GetProcAddress(self.0, c.as_ptr());
            if p.is_null() {
                None
            } else {
                Some(std::mem::transmute_copy(&p))
            }
        }
    }

    impl Drop for Lib {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    FreeLibrary(self.0);
                }
            }
        }
    }
}

struct MpvApi {
    _lib: dynlib::Lib,
    create: FnMpvCreate,
    initialize: FnMpvInitialize,
    terminate_destroy: FnMpvTerminateDestroy,
    set_option_string: FnMpvSetOptionString,
    set_property: FnMpvSetProperty,
    set_property_string: FnMpvSetPropertyString,
    get_property: FnMpvGetProperty,
    get_property_string: FnMpvGetPropertyString,
    free: FnMpvFree,
    command: FnMpvCommand,
    command_async: FnMpvCommandAsync,
    wait_event: FnMpvWaitEvent,
    render_context_create: FnMpvRenderContextCreate,
    render_context_render: FnMpvRenderContextRender,
    render_context_update: FnMpvRenderContextUpdate,
    render_context_free: FnMpvRenderContextFree,
}

unsafe impl Send for MpvApi {}

fn candidate_library_paths() -> Vec<String> {
    let mut paths = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            #[cfg(target_os = "windows")]
            paths.push(dir.join("libmpv-2.dll").to_string_lossy().to_string());
            #[cfg(target_os = "macos")]
            paths.push(dir.join("libmpv.2.dylib").to_string_lossy().to_string());
            #[cfg(target_os = "linux")]
            paths.push(dir.join("libmpv.so.2").to_string_lossy().to_string());
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            paths.push(
                std::path::PathBuf::from(local)
                    .join("StreamFast")
                    .join("libmpv-2.dll")
                    .to_string_lossy()
                    .to_string(),
            );
        }
        paths.push("libmpv-2.dll".to_string());
        paths.push("mpv-2.dll".to_string());
    }
    #[cfg(target_os = "macos")]
    {
        paths.push("/opt/homebrew/lib/libmpv.2.dylib".to_string());
        paths.push("/opt/homebrew/lib/libmpv.dylib".to_string());
        paths.push("/usr/local/lib/libmpv.2.dylib".to_string());
        paths.push("/usr/local/lib/libmpv.dylib".to_string());
        paths.push("libmpv.2.dylib".to_string());
        paths.push("libmpv.dylib".to_string());
    }
    #[cfg(target_os = "linux")]
    {
        paths.push("libmpv.so.2".to_string());
        paths.push("libmpv.so.1".to_string());
        paths.push("libmpv.so".to_string());
    }
    paths
}

impl MpvApi {
    fn load() -> Option<Self> {
        for path in candidate_library_paths() {
            if let Some(lib) = dynlib::Lib::open(&path) {
                unsafe {
                    let api = Self {
                        create: lib.sym("mpv_create")?,
                        initialize: lib.sym("mpv_initialize")?,
                        terminate_destroy: lib.sym("mpv_terminate_destroy")?,
                        set_option_string: lib.sym("mpv_set_option_string")?,
                        set_property: lib.sym("mpv_set_property")?,
                        set_property_string: lib.sym("mpv_set_property_string")?,
                        get_property: lib.sym("mpv_get_property")?,
                        get_property_string: lib.sym("mpv_get_property_string")?,
                        free: lib.sym("mpv_free")?,
                        command: lib.sym("mpv_command")?,
                        command_async: lib.sym("mpv_command_async")?,
                        wait_event: lib.sym("mpv_wait_event")?,
                        render_context_create: lib.sym("mpv_render_context_create")?,
                        render_context_render: lib.sym("mpv_render_context_render")?,
                        render_context_update: lib.sym("mpv_render_context_update")?,
                        render_context_free: lib.sym("mpv_render_context_free")?,
                        _lib: lib,
                    };
                    return Some(api);
                }
            }
        }
        None
    }
}

pub struct MpvPlayer {
    api: MpvApi,
    handle: *mut c_void,
    render_ctx: *mut c_void,
    caps: CodecCapabilities,
    state: PlaybackState,
    tracks: MediaTrackInfo,
    frame_buf: Vec<u8>,
}

unsafe impl Send for MpvPlayer {}

#[cfg(all(target_os = "windows", embedded_libmpv))]
const EMBEDDED_LIBMPV: &[u8] = include_bytes!(env!("STREAMFAST_EMBEDDED_LIBMPV"));

/// Silently extracts the embedded `libmpv-2.dll` into `%LOCALAPPDATA%\StreamFast\`
/// using pure Rust file I/O (zero subprocesses, zero terminal windows).
pub fn ensure_embedded_libmpv() {
    #[cfg(all(target_os = "windows", embedded_libmpv))]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let dir = std::path::PathBuf::from(local).join("StreamFast");
            let dest = dir.join("libmpv-2.dll");
            let needs_write = match std::fs::metadata(&dest) {
                Ok(m) => m.len() != EMBEDDED_LIBMPV.len() as u64,
                Err(_) => true,
            };
            if needs_write {
                let _ = std::fs::create_dir_all(&dir);
                let tmp = dir.join(".libmpv-2.dll.tmp");
                if std::fs::write(&tmp, EMBEDDED_LIBMPV).is_ok() {
                    let _ = std::fs::remove_file(&dest);
                    let _ = std::fs::rename(&tmp, &dest);
                }
            }
        }
    }
}

impl MpvPlayer {
    pub fn try_new() -> Option<Self> {
        ensure_embedded_libmpv();
        let api = MpvApi::load()?;
        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return None;
        }
        let mut p = Self {
            api,
            handle,
            render_ctx: null_mut(),
            caps: CodecCapabilities {
                backend_name: "libmpv",
                h264: true,
                hevc: true,
                av1: true,
                vp9: true,
                aac: true,
                opus: true,
                flac: true,
                dolby_digital_ac3: true,
                dolby_digital_plus_eac3: true,
                hdr10: true,
                hlg: true,
                dolby_vision: true,
                dolby_atmos: true,
                hdr_display_eligible: true,
                hardware_accelerated: true,
                details: vec!["libmpv universal decoder (FFmpeg + HWDEC + DV/HDR tone-mapping)".into()],
            },
            state: PlaybackState::Idle,
            tracks: MediaTrackInfo::default(),
            frame_buf: Vec::new(),
        };

        // Universal playback + remux streaming options
        // IMPORTANT: Use `auto-copy` (NOT `auto-safe`) with MPV_RENDER_API_TYPE_SW so
        // hardware-decoded frames are copied back to system RAM instead of staying on a
        // DX11/Vulkan GPU surface (which causes black video + audio only on Windows).
        p.set_option("vo", "libmpv");
        p.set_option("hwdec", "auto-copy");
        p.set_option("hwdec-codecs", "all");
        p.set_option("keep-open", "yes");
        p.set_option("cache", "yes");
        p.set_option("demuxer-max-bytes", "512MiB");
        p.set_option("demuxer-max-back-bytes", "128MiB");
        p.set_option("demuxer-readahead-secs", "60");
        p.set_option("tone-mapping", "auto");
        p.set_option("network-timeout", "15");
        p.set_option("sub-auto", "fuzzy");
        p.set_option("audio-channels", "auto");
        p.set_option("terminal", "no");
        p.set_option("msg-level", "all=error");

        if unsafe { (p.api.initialize)(p.handle) } < 0 {
            return None;
        }

        let api_type = b"sw\0";
        let mut params = [
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_API_TYPE,
                data: api_type.as_ptr() as *mut c_void,
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_INVALID,
                data: null_mut(),
            },
        ];
        let mut rctx: *mut c_void = null_mut();
        if unsafe { (p.api.render_context_create)(&mut rctx, p.handle, params.as_mut_ptr()) } < 0
            || rctx.is_null()
        {
            return None;
        }
        p.render_ctx = rctx;
        Some(p)
    }

    fn set_option(&self, key: &str, val: &str) {
        if let (Ok(k), Ok(v)) = (CString::new(key), CString::new(val)) {
            unsafe {
                let _ = (self.api.set_option_string)(self.handle, k.as_ptr(), v.as_ptr());
            }
        }
    }

    fn set_prop_str(&self, key: &str, val: &str) {
        if let (Ok(k), Ok(v)) = (CString::new(key), CString::new(val)) {
            unsafe {
                let _ = (self.api.set_property_string)(self.handle, k.as_ptr(), v.as_ptr());
            }
        }
    }

    fn set_flag(&self, key: &str, val: bool) {
        if let Ok(k) = CString::new(key) {
            let mut v: c_int = if val { 1 } else { 0 };
            unsafe {
                let _ = (self.api.set_property)(
                    self.handle,
                    k.as_ptr(),
                    MPV_FORMAT_FLAG,
                    (&mut v as *mut c_int).cast(),
                );
            }
        }
    }

    fn get_flag(&self, key: &str) -> Option<bool> {
        let k = CString::new(key).ok()?;
        let mut v: c_int = 0;
        let rc = unsafe {
            (self.api.get_property)(
                self.handle,
                k.as_ptr(),
                MPV_FORMAT_FLAG,
                (&mut v as *mut c_int).cast(),
            )
        };
        if rc >= 0 {
            Some(v != 0)
        } else {
            None
        }
    }

    fn get_i64(&self, key: &str) -> Option<i64> {
        let k = CString::new(key).ok()?;
        let mut v: i64 = 0;
        let rc = unsafe {
            (self.api.get_property)(
                self.handle,
                k.as_ptr(),
                MPV_FORMAT_INT64,
                (&mut v as *mut i64).cast(),
            )
        };
        if rc >= 0 {
            Some(v)
        } else {
            None
        }
    }

    fn get_f64(&self, key: &str) -> Option<f64> {
        let k = CString::new(key).ok()?;
        let mut v: f64 = 0.0;
        let rc = unsafe {
            (self.api.get_property)(
                self.handle,
                k.as_ptr(),
                MPV_FORMAT_DOUBLE,
                (&mut v as *mut f64).cast(),
            )
        };
        if rc >= 0 && v.is_finite() {
            Some(v)
        } else {
            None
        }
    }

    fn get_str(&self, key: &str) -> Option<String> {
        let k = CString::new(key).ok()?;
        let ptr = unsafe { (self.api.get_property_string)(self.handle, k.as_ptr()) };
        if ptr.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() };
        unsafe { (self.api.free)(ptr.cast()) };
        Some(s)
    }

    fn command_async(&self, args: &[&str]) -> Result<(), String> {
        let c_args: Vec<CString> = args
            .iter()
            .map(|a| CString::new(*a).map_err(|e| format!("mpv arg error: {e}")))
            .collect::<Result<Vec<_>, _>>()?;
        let mut ptrs: Vec<*const c_char> = c_args.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        let rc = unsafe { (self.api.command_async)(self.handle, 0, ptrs.as_ptr()) };
        if rc < 0 {
            Err(format!("mpv command_async error ({rc})"))
        } else {
            Ok(())
        }
    }

    fn command(&self, args: &[&str]) -> Result<(), String> {
        let c_args: Vec<CString> = args
            .iter()
            .map(|a| CString::new(*a).map_err(|e| format!("mpv arg error: {e}")))
            .collect::<Result<Vec<_>, _>>()?;
        let mut ptrs: Vec<*const c_char> = c_args.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        let rc = unsafe { (self.api.command)(self.handle, ptrs.as_ptr()) };
        if rc < 0 {
            Err(format!("mpv command error ({rc})"))
        } else {
            Ok(())
        }
    }

    fn drain_events(&mut self) {
        loop {
            let ev = unsafe { (self.api.wait_event)(self.handle, 0.0) };
            if ev.is_null() {
                break;
            }
            let event_id = unsafe { (*ev).event_id };
            if event_id == 0 {
                break;
            }
            match event_id {
                MPV_EVENT_FILE_LOADED => {
                    let paused = self.get_flag("pause").unwrap_or(false);
                    self.state = if paused {
                        PlaybackState::Paused
                    } else {
                        PlaybackState::Playing
                    };
                    self.refresh_track_info();
                }
                MPV_EVENT_END_FILE => {
                    let data = unsafe { (*ev).data as *const MpvEventEndFile };
                    if !data.is_null() {
                        let reason = unsafe { (*data).reason };
                        let err = unsafe { (*data).error };
                        if reason == 4 || err < 0 {
                            self.state = PlaybackState::Error(format!(
                                "Errore riproduzione libmpv (codice {err})"
                            ));
                        } else if reason == 0 {
                            self.state = PlaybackState::Ended;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn refresh_track_info(&mut self) {
        self.tracks.width = self.get_i64("width").unwrap_or(0).max(0) as u32;
        self.tracks.height = self.get_i64("height").unwrap_or(0).max(0) as u32;
        self.tracks.video_codec = self.get_str("video-codec");
        self.tracks.audio_codec = self.get_str("audio-codec-name");
        let gamma = self
            .get_str("video-params/gamma")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let colormatrix = self
            .get_str("video-params/colormatrix")
            .unwrap_or_default()
            .to_ascii_lowercase();
        self.tracks.dynamic_range = if colormatrix.contains("dolbyvision") {
            DynamicRange::DolbyVision
        } else if gamma == "pq" {
            DynamicRange::Hdr10
        } else if gamma == "hlg" {
            DynamicRange::Hlg
        } else {
            DynamicRange::Sdr
        };
        if let Some(ref ac) = self.tracks.audio_codec {
            let up = ac.to_ascii_uppercase();
            self.tracks.dolby_atmos = up.contains("ATMOS") || up.contains("TRUEHD");
        }
    }

    fn list_tracks_of_type(&self, kind: &str) -> Vec<TrackOption> {
        let count = self.get_i64("track-list/count").unwrap_or(0);
        let mut out = Vec::new();
        for i in 0..count {
            let t = self
                .get_str(&format!("track-list/{i}/type"))
                .unwrap_or_default();
            if t != kind {
                continue;
            }
            let Some(id) = self.get_i64(&format!("track-list/{i}/id")) else {
                continue;
            };
            let lang = self
                .get_str(&format!("track-list/{i}/lang"))
                .unwrap_or_default();
            let title = self
                .get_str(&format!("track-list/{i}/title"))
                .unwrap_or_default();
            let codec = self
                .get_str(&format!("track-list/{i}/codec"))
                .unwrap_or_default();
            let selected = self
                .get_flag(&format!("track-list/{i}/selected"))
                .unwrap_or(false);

            let mut parts = Vec::new();
            if !lang.is_empty() {
                parts.push(lang.to_ascii_uppercase());
            }
            if !title.is_empty() {
                parts.push(title);
            }
            if !codec.is_empty() {
                parts.push(codec.to_ascii_uppercase());
            }
            let label = if parts.is_empty() {
                format!("Traccia {id}")
            } else {
                parts.join(" · ")
            };
            out.push(TrackOption {
                id,
                label,
                selected,
            });
        }
        out
    }
}

impl Drop for MpvPlayer {
    fn drop(&mut self) {
        if !self.render_ctx.is_null() {
            unsafe {
                (self.api.render_context_free)(self.render_ctx);
            }
            self.render_ctx = null_mut();
        }
        if !self.handle.is_null() {
            unsafe {
                (self.api.terminate_destroy)(self.handle);
            }
            self.handle = null_mut();
        }
    }
}

impl MediaPlayer for MpvPlayer {
    fn capabilities(&self) -> &CodecCapabilities {
        &self.caps
    }

    fn inspect_media(&self, _url_or_path: &str) -> Result<MediaTrackInfo, String> {
        Ok(self.tracks.clone())
    }

    fn open(&mut self, url_or_path: &str) -> Result<(), String> {
        self.tracks = MediaTrackInfo::default();
        self.state = PlaybackState::Loading;
        self.set_flag("pause", false);
        // Non-blocking async load so UI never freezes or crashes on slow streams
        self.command_async(&["loadfile", url_or_path, "replace"])
    }

    fn play(&mut self) -> Result<(), String> {
        self.set_flag("pause", false);
        if matches!(self.state, PlaybackState::Paused) {
            self.state = PlaybackState::Playing;
        }
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        self.set_flag("pause", true);
        if matches!(self.state, PlaybackState::Playing) {
            self.state = PlaybackState::Paused;
        }
        Ok(())
    }

    fn seek(&mut self, position_secs: f64) -> Result<(), String> {
        if !position_secs.is_finite() {
            return Err("Seek position must be finite".into());
        }
        let target = format!("{:.3}", position_secs.max(0.0));
        self.command(&["seek", &target, "absolute"])
    }

    fn stop(&mut self) {
        let _ = self.command_async(&["stop"]);
        self.state = PlaybackState::Idle;
        self.tracks = MediaTrackInfo::default();
    }

    fn status(&mut self) -> PlayerStatus {
        self.drain_events();
        if matches!(self.state, PlaybackState::Playing | PlaybackState::Paused) {
            if self.get_flag("eof-reached").unwrap_or(false) {
                self.state = PlaybackState::Ended;
            } else if self.get_flag("pause").unwrap_or(false) {
                self.state = PlaybackState::Paused;
            } else {
                self.state = PlaybackState::Playing;
            }
            if self.tracks.width == 0 {
                self.refresh_track_info();
            }
        }
        PlayerStatus {
            state: self.state.clone(),
            position_secs: self.get_f64("time-pos").unwrap_or(0.0).max(0.0),
            duration_secs: self.get_f64("duration").unwrap_or(0.0).max(0.0),
            tracks: self.tracks.clone(),
        }
    }

    fn poll_video_frame(&mut self) -> Option<VideoFrame> {
        if self.render_ctx.is_null() {
            return None;
        }
        let flags = unsafe { (self.api.render_context_update)(self.render_ctx) };
        if (flags & MPV_RENDER_UPDATE_FRAME) == 0 {
            return None;
        }

        let src_w = self.get_i64("width").unwrap_or(0).max(0) as u32;
        let src_h = self.get_i64("height").unwrap_or(0).max(0) as u32;
        if src_w == 0 || src_h == 0 {
            return None;
        }

        // Cap software surface to 1280px wide to keep 4K remux playback smooth & light inside egui
        let max_w = 1280.0_f32;
        let scale = (max_w / src_w as f32).min(1.0);
        let w = ((src_w as f32 * scale).round() as u32).max(2);
        let h = ((src_h as f32 * scale).round() as u32).max(2);
        let stride = (w as usize) * 4;
        let needed = stride * (h as usize);
        if self.frame_buf.len() != needed {
            self.frame_buf.resize(needed, 0);
        }

        let mut size = [w as c_int, h as c_int];
        let fmt = b"rgb0\0";
        let mut stride_c = stride;
        let mut params = [
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_SW_SIZE,
                data: size.as_mut_ptr().cast(),
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_SW_FORMAT,
                data: fmt.as_ptr() as *mut c_void,
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_SW_STRIDE,
                data: (&mut stride_c as *mut usize).cast(),
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_SW_POINTER,
                data: self.frame_buf.as_mut_ptr().cast(),
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_INVALID,
                data: null_mut(),
            },
        ];

        let rc = unsafe { (self.api.render_context_render)(self.render_ctx, params.as_mut_ptr()) };
        if rc < 0 {
            return None;
        }

        // Set alpha byte to 255 for egui ColorImage
        let mut rgba = self.frame_buf.clone();
        for px in rgba.chunks_exact_mut(4) {
            px[3] = 255;
        }
        Some(VideoFrame {
            width: w,
            height: h,
            rgba,
        })
    }

    fn audio_tracks(&mut self) -> Vec<TrackOption> {
        self.list_tracks_of_type("audio")
    }

    fn sub_tracks(&mut self) -> Vec<TrackOption> {
        self.list_tracks_of_type("sub")
    }

    fn set_audio_track(&mut self, id: i64) {
        self.set_prop_str("aid", &id.to_string());
    }

    fn set_sub_track(&mut self, id: i64) {
        if id <= 0 {
            self.set_prop_str("sid", "no");
        } else {
            self.set_prop_str("sid", &id.to_string());
        }
    }

    fn set_volume(&mut self, volume_0_to_100: f64) {
        let clamped = volume_0_to_100.clamp(0.0, 100.0);
        self.set_prop_str("volume", &format!("{clamped:.0}"));
    }

    fn set_muted(&mut self, muted: bool) {
        self.set_flag("mute", muted);
    }
}
