use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::ptr::null_mut;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::player::{MediaPlayer, TrackOption};
use crate::types::{
    CodecCapabilities, DynamicRange, MediaTrackInfo, PlaybackState, PlayerStatus, VideoFrame,
};

const MPV_FORMAT_NONE: c_int = 0;
const MPV_FORMAT_STRING: c_int = 1;
const MPV_FORMAT_FLAG: c_int = 3;
const MPV_FORMAT_INT64: c_int = 4;
const MPV_FORMAT_DOUBLE: c_int = 5;
const MPV_FORMAT_NODE: c_int = 6;
const MPV_FORMAT_NODE_ARRAY: c_int = 7;
const MPV_FORMAT_NODE_MAP: c_int = 8;

const MPV_EVENT_LOG_MESSAGE: c_int = 2;
const MPV_EVENT_COMMAND_REPLY: c_int = 5;
const MPV_EVENT_START_FILE: c_int = 6;
const MPV_EVENT_END_FILE: c_int = 7;
const MPV_EVENT_FILE_LOADED: c_int = 8;
const MPV_EVENT_VIDEO_RECONFIG: c_int = 17;
const MPV_EVENT_AUDIO_RECONFIG: c_int = 18;
const MPV_EVENT_PROPERTY_CHANGE: c_int = 22;

const MPV_LOG_LEVEL_ERROR: c_int = 20;

const MPV_END_FILE_REASON_EOF: c_int = 0;
const MPV_END_FILE_REASON_STOP: c_int = 2;
const MPV_END_FILE_REASON_ERROR: c_int = 4;
const MPV_END_FILE_REASON_REDIRECT: c_int = 5;

const MPV_RENDER_PARAM_INVALID: c_int = 0;
const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
#[cfg(any(target_os = "windows", target_os = "linux"))]
const MPV_RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
#[cfg(any(target_os = "windows", target_os = "linux"))]
const MPV_RENDER_PARAM_OPENGL_FBO: c_int = 3;
#[cfg(any(target_os = "windows", target_os = "linux"))]
const MPV_RENDER_PARAM_FLIP_Y: c_int = 4;
const MPV_RENDER_PARAM_NEXT_FRAME_INFO: c_int = 11;
const MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME: c_int = 12;
const MPV_RENDER_PARAM_SKIP_RENDERING: c_int = 13;
const MPV_RENDER_PARAM_SW_SIZE: c_int = 17;
const MPV_RENDER_PARAM_SW_FORMAT: c_int = 18;
const MPV_RENDER_PARAM_SW_STRIDE: c_int = 19;
const MPV_RENDER_PARAM_SW_POINTER: c_int = 20;

const MPV_RENDER_UPDATE_FRAME: u64 = 1 << 0;
const MPV_RENDER_FRAME_INFO_PRESENT: u64 = 1 << 0;

// Observed property userdata IDs
const OBS_TIME_POS: u64 = 1;
const OBS_DURATION: u64 = 2;
const OBS_PAUSE: u64 = 3;
const OBS_EOF_REACHED: u64 = 4;
const OBS_DWIDTH: u64 = 5;
const OBS_DHEIGHT: u64 = 6;
const OBS_WIDTH: u64 = 7;
const OBS_HEIGHT: u64 = 8;
const OBS_TRACK_LIST: u64 = 9;
const OBS_VO_DW: u64 = 10;
const OBS_VO_DH: u64 = 11;
const OBS_VO_CONFIGURED: u64 = 12;
const OBS_FILE_FORMAT: u64 = 13;
const OBS_VIDEO_CODEC: u64 = 14;
const OBS_AUDIO_CODEC: u64 = 15;
const OBS_GAMMA: u64 = 16;
const OBS_COLORMATRIX: u64 = 17;

const CMD_LOADFILE_BASE: u64 = 1_000_000;
const LOG_RING_CAP: usize = 12;
const EMPTY_FIRST_FRAME_FALLBACK: u32 = 12;
const EMPTY_FIRST_FRAME_DEADLINE: Duration = Duration::from_millis(350);
const BLACK_SCREEN_ERR_DELAY: Duration = Duration::from_secs(5);

#[repr(C)]
struct MpvRenderParam {
    param_type: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct MpvRenderFrameInfo {
    flags: u64,
    target_time: i64,
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
#[repr(C)]
struct MpvOpenglInitParams {
    get_proc_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    get_proc_address_ctx: *mut c_void,
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
#[repr(C)]
struct MpvOpenglFbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}

#[repr(C)]
struct MpvEvent {
    event_id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

/// Exact layout matching `struct mpv_event_start_file` in `/usr/include/mpv/client.h`.
#[repr(C)]
struct MpvEventStartFile {
    playlist_entry_id: i64,
}

/// Exact layout matching `struct mpv_event_end_file` in `/usr/include/mpv/client.h`.
#[repr(C)]
struct MpvEventEndFile {
    reason: c_int,
    error: c_int,
    playlist_entry_id: i64,
    playlist_insert_id: i64,
    playlist_insert_num_entries: c_int,
}

/// Exact layout matching `struct mpv_event_log_message` in `/usr/include/mpv/client.h`.
#[repr(C)]
struct MpvEventLogMessage {
    prefix: *const c_char,
    level: *const c_char,
    text: *const c_char,
    log_level: c_int,
}

#[repr(C)]
struct MpvEventProperty {
    name: *const c_char,
    format: c_int,
    data: *mut c_void,
}

/// Read-only union matching `mpv_node.u` in `/usr/include/mpv/client.h`.
#[repr(C)]
union MpvNodeUnion {
    string: *mut c_char,
    flag: c_int,
    int64: i64,
    double_: f64,
    list: *mut MpvNodeList,
}

/// Read-only struct matching `struct mpv_node` in `/usr/include/mpv/client.h`.
#[repr(C)]
struct MpvNode {
    u: MpvNodeUnion,
    format: c_int,
}

/// Read-only struct matching `struct mpv_node_list` in `/usr/include/mpv/client.h`.
#[repr(C)]
struct MpvNodeList {
    num: c_int,
    values: *mut MpvNode,
    keys: *mut *mut c_char,
}

/// 64-byte aligned block so the software render target pointer always satisfies
/// libmpv / zimg / FFmpeg AVX2/AVX-512 SIMD alignment requirements (see render.h).
#[repr(C, align(64))]
#[derive(Clone, Copy)]
struct Align64([u8; 64]);

type FnMpvCreate = unsafe extern "C" fn() -> *mut c_void;
type FnMpvInitialize = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnMpvTerminateDestroy = unsafe extern "C" fn(*mut c_void);
type FnMpvSetOptionString =
    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int;
type FnMpvSetProperty =
    unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut c_void) -> c_int;
type FnMpvSetPropertyAsync =
    unsafe extern "C" fn(*mut c_void, u64, *const c_char, c_int, *mut c_void) -> c_int;
type FnMpvSetPropertyString =
    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int;
type FnMpvObserveProperty = unsafe extern "C" fn(*mut c_void, u64, *const c_char, c_int) -> c_int;
type FnMpvRequestLogMessages = unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int;
type FnMpvCommandAsync = unsafe extern "C" fn(*mut c_void, u64, *const *const c_char) -> c_int;
type FnMpvWaitEvent = unsafe extern "C" fn(*mut c_void, f64) -> *mut MpvEvent;
type FnMpvRenderContextCreate =
    unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *mut MpvRenderParam) -> c_int;
type FnMpvRenderContextRender = unsafe extern "C" fn(*mut c_void, *mut MpvRenderParam) -> c_int;
type FnMpvRenderContextUpdate = unsafe extern "C" fn(*mut c_void) -> u64;
type FnMpvRenderContextGetInfo = unsafe extern "C" fn(*mut c_void, MpvRenderParam) -> c_int;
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
    use std::ffi::{CString, OsStr};
    use std::os::raw::{c_char, c_void};
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, proc_name: *const c_char) -> *mut c_void;
        fn FreeLibrary(module: *mut c_void) -> i32;
    }

    pub struct Lib(*mut c_void);
    unsafe impl Send for Lib {}

    impl Lib {
        pub fn open(name: &str) -> Option<Self> {
            // Use UTF-16 LoadLibraryW so non-ASCII paths in %LOCALAPPDATA% always work.
            let wide: Vec<u16> = OsStr::new(name)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let h = unsafe { LoadLibraryW(wide.as_ptr()) };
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
    loaded_from: String,
    create: FnMpvCreate,
    initialize: FnMpvInitialize,
    terminate_destroy: FnMpvTerminateDestroy,
    set_option_string: FnMpvSetOptionString,
    set_property: FnMpvSetProperty,
    set_property_async: Option<FnMpvSetPropertyAsync>,
    set_property_string: FnMpvSetPropertyString,
    observe_property: Option<FnMpvObserveProperty>,
    request_log_messages: Option<FnMpvRequestLogMessages>,
    command_async: FnMpvCommandAsync,
    wait_event: FnMpvWaitEvent,
    render_context_create: FnMpvRenderContextCreate,
    render_context_render: FnMpvRenderContextRender,
    render_context_update: FnMpvRenderContextUpdate,
    render_context_get_info: Option<FnMpvRenderContextGetInfo>,
    render_context_free: FnMpvRenderContextFree,
}

unsafe impl Send for MpvApi {}

#[cfg(target_os = "windows")]
fn versioned_dll_name() -> String {
    format!("libmpv-2-{}.dll", env!("CARGO_PKG_VERSION"))
}

fn candidate_library_paths() -> Vec<String> {
    let mut paths = Vec::new();

    // Prioritize versioned embedded DLL extracted to %LOCALAPPDATA%\StreamFast\
    // over any stale manual libmpv-2.dll sitting next to the .exe.
    #[cfg(target_os = "windows")]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let dir = std::path::PathBuf::from(local).join("StreamFast");
            paths.push(dir.join(versioned_dll_name()).to_string_lossy().to_string());
            paths.push(dir.join("libmpv-2.dll").to_string_lossy().to_string());
        }
    }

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
    fn from_lib(lib: dynlib::Lib, loaded_from: String) -> Option<Self> {
        unsafe {
            Some(Self {
                create: lib.sym("mpv_create")?,
                initialize: lib.sym("mpv_initialize")?,
                terminate_destroy: lib.sym("mpv_terminate_destroy")?,
                set_option_string: lib.sym("mpv_set_option_string")?,
                set_property: lib.sym("mpv_set_property")?,
                set_property_async: lib.sym("mpv_set_property_async"),
                set_property_string: lib.sym("mpv_set_property_string")?,
                observe_property: lib.sym("mpv_observe_property"),
                request_log_messages: lib.sym("mpv_request_log_messages"),
                command_async: lib.sym("mpv_command_async")?,
                wait_event: lib.sym("mpv_wait_event")?,
                render_context_create: lib.sym("mpv_render_context_create")?,
                render_context_render: lib.sym("mpv_render_context_render")?,
                render_context_update: lib.sym("mpv_render_context_update")?,
                render_context_get_info: lib.sym("mpv_render_context_get_info"),
                render_context_free: lib.sym("mpv_render_context_free")?,
                _lib: lib,
                loaded_from,
            })
        }
    }

    fn load() -> Option<Self> {
        for path in candidate_library_paths() {
            if let Some(lib) = dynlib::Lib::open(&path) {
                if let Some(api) = Self::from_lib(lib, path) {
                    return Some(api);
                }
            }
        }
        None
    }
}

#[cfg(target_os = "windows")]
unsafe extern "C" fn gl_get_proc_address(_ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    if name.is_null() {
        return null_mut();
    }
    #[link(name = "opengl32")]
    extern "system" {
        fn wglGetProcAddress(name: *const c_char) -> *mut c_void;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(name: *const c_char) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, proc_name: *const c_char) -> *mut c_void;
    }
    let p = wglGetProcAddress(name);
    let addr = p as usize;
    if addr != 0 && addr != 1 && addr != 2 && addr != 3 && addr != usize::MAX {
        return p;
    }
    static OPENGL32: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let module = *OPENGL32
        .get_or_init(|| LoadLibraryA(b"opengl32.dll\0".as_ptr().cast()) as usize)
        as *mut c_void;
    if module.is_null() {
        null_mut()
    } else {
        GetProcAddress(module, name)
    }
}

#[cfg(target_os = "linux")]
struct LinuxGlLoader {
    _egl_lib: Option<dynlib::Lib>,
    egl_get_current_context: Option<unsafe extern "C" fn() -> *mut c_void>,
    egl_get_proc_address: Option<unsafe extern "C" fn(*const c_char) -> *mut c_void>,
    _gl_lib: Option<dynlib::Lib>,
    glx_get_proc_address_arb: Option<unsafe extern "C" fn(*const c_char) -> *mut c_void>,
}

#[cfg(target_os = "linux")]
unsafe impl Sync for LinuxGlLoader {}

#[cfg(target_os = "linux")]
unsafe extern "C" fn gl_get_proc_address(_ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    if name.is_null() {
        return null_mut();
    }
    static LINUX_GL: std::sync::OnceLock<LinuxGlLoader> = std::sync::OnceLock::new();
    let loader = LINUX_GL.get_or_init(|| {
        let egl_lib = dynlib::Lib::open("libEGL.so.1");
        let egl_get_current_context = egl_lib
            .as_ref()
            .and_then(|l| l.sym("eglGetCurrentContext"));
        let egl_get_proc_address = egl_lib
            .as_ref()
            .and_then(|l| l.sym("eglGetProcAddress"));
        let gl_lib = dynlib::Lib::open("libGL.so.1");
        let glx_get_proc_address_arb = gl_lib
            .as_ref()
            .and_then(|l| l.sym("glXGetProcAddressARB"));
        LinuxGlLoader {
            _egl_lib: egl_lib,
            egl_get_current_context,
            egl_get_proc_address,
            _gl_lib: gl_lib,
            glx_get_proc_address_arb,
        }
    });
    let is_egl = loader
        .egl_get_current_context
        .is_some_and(|f| !f().is_null());
    if is_egl {
        loader
            .egl_get_proc_address
            .map_or(null_mut(), |f| f(name))
    } else {
        loader
            .glx_get_proc_address_arb
            .map_or(null_mut(), |f| f(name))
    }
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
struct GlShared {
    handle: *mut c_void,
    render_context_create: FnMpvRenderContextCreate,
    render_context_render: FnMpvRenderContextRender,
    render_context_update: FnMpvRenderContextUpdate,
    render_context_get_info: Option<FnMpvRenderContextGetInfo>,
    render_context_free: FnMpvRenderContextFree,
    gl_ctx: *mut c_void,
    fbo: Option<eframe::glow::NativeFramebuffer>,
    fbo_tex: Option<eframe::glow::NativeTexture>,
    fbo_size: (i32, i32),
    want_gl: bool,
    gl_failed: bool,
    can_render: bool,
    rendered_frames: u64,
    last_render_err: Option<c_int>,
    disposed: bool,
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
unsafe impl Send for GlShared {}

#[cfg(any(target_os = "windows", target_os = "linux"))]
impl GlShared {
    fn destroy_fbo(&mut self, gl: &eframe::glow::Context) {
        use eframe::glow::HasContext;
        unsafe {
            if let Some(fbo) = self.fbo.take() {
                gl.delete_framebuffer(fbo);
            }
            if let Some(tex) = self.fbo_tex.take() {
                gl.delete_texture(tex);
            }
        }
        self.fbo_size = (0, 0);
    }

    fn ensure_fbo(
        &mut self,
        gl: &eframe::glow::Context,
        w: i32,
        h: i32,
    ) -> Option<(eframe::glow::NativeFramebuffer, bool)> {
        use eframe::glow::{self, HasContext};
        if w <= 0 || h <= 0 {
            return None;
        }
        if self.fbo_size == (w, h) {
            if let Some(fbo) = self.fbo {
                return Some((fbo, false));
            }
        }
        self.destroy_fbo(gl);
        unsafe {
            let tex = gl.create_texture().ok()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                w,
                h,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                None,
            );
            gl.bind_texture(glow::TEXTURE_2D, None);

            let fbo = match gl.create_framebuffer() {
                Ok(f) => f,
                Err(_) => {
                    gl.delete_texture(tex);
                    return None;
                }
            };
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(tex),
                0,
            );
            if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                gl.delete_framebuffer(fbo);
                gl.delete_texture(tex);
                return None;
            }
            self.fbo = Some(fbo);
            self.fbo_tex = Some(tex);
            self.fbo_size = (w, h);
            Some((fbo, true))
        }
    }

    fn paint(&mut self, info: eframe::egui::PaintCallbackInfo, gl: &eframe::glow::Context) {
        use eframe::glow::{self, HasContext};
        if self.disposed || !self.want_gl || self.gl_failed {
            return;
        }
        let (prev_draw, prev_read, was_scissor, prev_scissor) = unsafe {
            let draw = gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING);
            let read = gl.get_parameter_i32(glow::READ_FRAMEBUFFER_BINDING);
            let scissor = gl.is_enabled(glow::SCISSOR_TEST);
            let mut box_ = [0i32; 4];
            gl.get_parameter_i32_slice(glow::SCISSOR_BOX, &mut box_);
            (
                std::num::NonZeroU32::new(draw as u32).map(glow::NativeFramebuffer),
                std::num::NonZeroU32::new(read as u32).map(glow::NativeFramebuffer),
                scissor,
                box_,
            )
        };
        let restore_fbo = || unsafe {
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, prev_draw);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, prev_read);
            gl.scissor(
                prev_scissor[0],
                prev_scissor[1],
                prev_scissor[2],
                prev_scissor[3],
            );
            if was_scissor {
                gl.enable(glow::SCISSOR_TEST);
            }
        };

        if self.gl_ctx.is_null() {
            if self.handle.is_null() {
                return;
            }
            reset_gl_state_for_mpv(gl);
            let api_type = b"opengl\0";
            let mut init_params = MpvOpenglInitParams {
                get_proc_address: gl_get_proc_address,
                get_proc_address_ctx: null_mut(),
            };
            let mut params = [
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_API_TYPE,
                    data: api_type.as_ptr() as *mut c_void,
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                    data: (&mut init_params as *mut MpvOpenglInitParams).cast(),
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_INVALID,
                    data: null_mut(),
                },
            ];
            let mut rctx: *mut c_void = null_mut();
            let rc =
                unsafe { (self.render_context_create)(&mut rctx, self.handle, params.as_mut_ptr()) };
            restore_fbo();
            if rc < 0 || rctx.is_null() {
                self.gl_failed = true;
                self.want_gl = false;
                self.last_render_err = Some(rc);
                return;
            }
            self.gl_ctx = rctx;
        }

        let flags = unsafe { (self.render_context_update)(self.gl_ctx) };
        let has_update = (flags & MPV_RENDER_UPDATE_FRAME) != 0;

        let skip_pending = |ctx: *mut c_void, render_fn: FnMpvRenderContextRender| {
            let mut skip: c_int = 1;
            let mut no_block: c_int = 0;
            let mut params = [
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_SKIP_RENDERING,
                    data: (&mut skip as *mut c_int).cast(),
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                    data: (&mut no_block as *mut c_int).cast(),
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_INVALID,
                    data: null_mut(),
                },
            ];
            unsafe {
                let _ = render_fn(ctx, params.as_mut_ptr());
            }
        };

        if !self.can_render {
            if has_update {
                skip_pending(self.gl_ctx, self.render_context_render);
                restore_fbo();
            }
            return;
        }

        let vp = info.viewport_in_pixels();
        let w = vp.width_px;
        let h = vp.height_px;
        if w <= 0 || h <= 0 {
            if has_update {
                skip_pending(self.gl_ctx, self.render_context_render);
                restore_fbo();
            }
            return;
        }

        reset_gl_state_for_mpv(gl);

        let Some((fbo, resized)) = self.ensure_fbo(gl, w, h) else {
            if has_update {
                skip_pending(self.gl_ctx, self.render_context_render);
            }
            restore_fbo();
            return;
        };

        let mut next_frame_present = true;
        if has_update {
            if let Some(get_info) = self.render_context_get_info {
                let mut frame_info = MpvRenderFrameInfo {
                    flags: 0,
                    target_time: 0,
                };
                let param = MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_NEXT_FRAME_INFO,
                    data: (&mut frame_info as *mut MpvRenderFrameInfo).cast(),
                };
                let rc = unsafe { get_info(self.gl_ctx, param) };
                if rc >= 0 && (frame_info.flags & MPV_RENDER_FRAME_INFO_PRESENT) == 0 {
                    next_frame_present = false;
                }
            }
        }

        if has_update && !next_frame_present {
            skip_pending(self.gl_ctx, self.render_context_render);
            if resized && self.rendered_frames > 0 {
                unsafe {
                    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                    gl.clear_color(0.0, 0.0, 0.0, 1.0);
                    gl.clear(glow::COLOR_BUFFER_BIT);
                }
            }
        } else if (has_update && next_frame_present) || (resized && self.rendered_frames > 0) {
            unsafe {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                gl.viewport(0, 0, w, h);
            }
            let mut gl_fbo = MpvOpenglFbo {
                fbo: fbo.0.get() as c_int,
                w,
                h,
                internal_format: glow::RGBA8 as c_int,
            };
            // Target is our own RGBA8 FBO texture (same bottom-left origin as OpenGL
            // default framebuffer after glBlitFramebuffer): do not flip vertically.
            let mut flip_y: c_int = 0;
            let mut no_block: c_int = 0;
            let mut params = [
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_OPENGL_FBO,
                    data: (&mut gl_fbo as *mut MpvOpenglFbo).cast(),
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_FLIP_Y,
                    data: (&mut flip_y as *mut c_int).cast(),
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                    data: (&mut no_block as *mut c_int).cast(),
                },
                MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_INVALID,
                    data: null_mut(),
                },
            ];
            let rc = unsafe { (self.render_context_render)(self.gl_ctx, params.as_mut_ptr()) };
            if self.rendered_frames % 15 == 0 {
                eprintln!("DBG pre frame={} has_update={has_update} resized={resized}", self.rendered_frames);
                unsafe { gl.finish(); }
                let mut all = vec![0u8; (w as usize) * (h as usize) * 4];
                let gl_err = unsafe {
                    gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(fbo));
                    gl.read_pixels(0, 0, w, h, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(&mut all));
                    gl.get_error()
                };
                let mut max_rgb = 0u8;
                let mut sum_rgb = 0u64;
                let mut lit = 0usize;
                let (mut minx, mut miny, mut maxx, mut maxy) = (w, h, -1i32, -1i32);
                for (i, px) in all.chunks_exact(4).enumerate() {
                    let mx = px[0].max(px[1]).max(px[2]);
                    max_rgb = max_rgb.max(mx);
                    sum_rgb += (px[0] as u64) + (px[1] as u64) + (px[2] as u64);
                    if mx > 20 {
                        lit += 1;
                        let x = (i % w as usize) as i32;
                        let y = (i / w as usize) as i32;
                        minx = minx.min(x);
                        miny = miny.min(y);
                        maxx = maxx.max(x);
                        maxy = maxy.max(y);
                    }
                }
                let idx = |x: i32, y: i32| {
                    (((y as usize) * (w as usize) + (x as usize)) * 4)
                };
                let p0 = &all[idx(0, 0)..idx(0, 0) + 4];
                let p2 = &all[idx(w / 2, h / 2)..idx(w / 2, h / 2) + 4];
                let p3 = &all[idx(w / 4, h / 2)..idx(w / 4, h / 2) + 4];
                eprintln!("DBG render rc={rc} fbo={:?} size=({w},{h}) err={gl_err:?} max={max_rgb} avg={} lit={lit} bbox=({minx},{miny})-({maxx},{maxy}) p0={p0:?} mid={p2:?} q={p3:?}", fbo.0, sum_rgb / (all.len() / 4 * 3) as u64);
            }
            if rc < 0 {
                self.last_render_err = Some(rc);
            } else {
                self.rendered_frames += 1;
            }
        }

        if self.rendered_frames > 0 {
            unsafe {
                gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(fbo));
                gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, prev_draw);
                gl.scissor(
                    prev_scissor[0],
                    prev_scissor[1],
                    prev_scissor[2],
                    prev_scissor[3],
                );
                if was_scissor {
                    gl.enable(glow::SCISSOR_TEST);
                }
                gl.blit_framebuffer(
                    0,
                    0,
                    w,
                    h,
                    vp.left_px,
                    vp.from_bottom_px,
                    vp.left_px + w,
                    vp.from_bottom_px + h,
                    glow::COLOR_BUFFER_BIT,
                    glow::NEAREST,
                );
                if self.rendered_frames % 15 == 0 {
                    let mut dpx = [0u8; 4];
                    gl.bind_framebuffer(glow::READ_FRAMEBUFFER, prev_draw);
                    gl.read_pixels(vp.left_px + 100, vp.from_bottom_px + 100, 1, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(&mut dpx));
                    eprintln!("DBG blit prev_draw={:?} was_scissor={was_scissor} prev_scissor={prev_scissor:?} vp=({},{},{},{}) err={:?} dpx={:?}", prev_draw.map(|f| format!("{f:?}")), vp.left_px, vp.top_px, vp.width_px, vp.height_px, gl.get_error(), dpx);
                }
            }
        }
        restore_fbo();
    }
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn reset_gl_state_for_mpv(gl: &eframe::glow::Context) {
    use eframe::glow::{self, HasContext};
    // libmpv's OpenGL render API expects OpenGL standard defaults on entry and
    // leaves them on exit. egui_glow leaves its own program/VAO/buffers/textures
    // bound between primitives, so reset the state before handing control to mpv.
    unsafe {
        gl.disable(glow::SCISSOR_TEST);
        gl.disable(glow::BLEND);
        gl.disable(glow::DEPTH_TEST);
        gl.disable(glow::CULL_FACE);
        gl.disable(glow::STENCIL_TEST);
        gl.disable(glow::POLYGON_OFFSET_FILL);
        gl.disable(glow::FRAMEBUFFER_SRGB);
        gl.color_mask(true, true, true, true);
        gl.depth_mask(true);
        gl.use_program(None);
        gl.bind_vertex_array(None);
        gl.bind_buffer(glow::ARRAY_BUFFER, None);
        gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, None);
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.bind_texture(glow::TEXTURE_3D, None);
        gl.bind_texture(glow::TEXTURE_2D_ARRAY, None);
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);
        gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
        gl.pixel_store_i32(glow::PACK_ROW_LENGTH, 0);
    }
}

pub struct MpvPlayer {
    api: MpvApi,
    handle: *mut c_void,
    render_ctx: *mut c_void,
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    gl_shared: Arc<std::sync::Mutex<GlShared>>,
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    gl_hwdec_applied: bool,
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    sw_fallback_attempted: bool,
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    pending_open_url: Option<String>,
    caps: CodecCapabilities,
    state: PlaybackState,
    tracks: MediaTrackInfo,
    frame_buf: Vec<Align64>,
    use_bgr0: bool,
    // Observed non-blocking playback properties (updated via MPV_EVENT_PROPERTY_CHANGE)
    obs_time_pos: f64,
    obs_duration: f64,
    obs_paused: bool,
    obs_eof: bool,
    obs_dwidth: u32,
    obs_dheight: u32,
    obs_vo_dw: u32,
    obs_vo_dh: u32,
    obs_width: u32,
    obs_height: u32,
    obs_vo_configured: bool,
    obs_file_format: String,
    obs_gamma: String,
    obs_colormatrix: String,
    obs_has_video_track: Option<bool>,
    file_loaded: bool,
    // Cached audio & subtitle track lists (populated directly from observed track-list node)
    cached_audio_tracks: Vec<TrackOption>,
    cached_sub_tracks: Vec<TrackOption>,
    // Stale-event protection across open() calls
    load_seq: u64,
    latest_load_reply_id: Option<u64>,
    latest_load_cmd_replied: bool,
    awaiting_new_file: bool,
    active_playlist_entry_id: Option<i64>,
    // Render & release-safe diagnostics
    current_url: String,
    rendered_frames: u64,
    empty_first_frames: u32,
    first_black_candidate_since: Option<Instant>,
    last_render_err: Option<c_int>,
    playing_since: Option<Instant>,
    log_ring: std::collections::VecDeque<String>,
    has_video_error_log: bool,
}

unsafe impl Send for MpvPlayer {}

#[cfg(all(target_os = "windows", embedded_libmpv))]
const EMBEDDED_LIBMPV: &[u8] = include_bytes!(env!("STREAMFAST_EMBEDDED_LIBMPV"));

/// Silently extracts the embedded `libmpv-2.dll` into `%LOCALAPPDATA%\StreamFast\libmpv-2-<ver>.dll`
/// using pure Rust file I/O (zero subprocesses, zero terminal windows).
pub fn ensure_embedded_libmpv() {
    #[cfg(all(target_os = "windows", embedded_libmpv))]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let dir = std::path::PathBuf::from(local).join("StreamFast");
            let dest = dir.join(versioned_dll_name());
            let needs_write = match std::fs::metadata(&dest) {
                Ok(m) => m.len() != EMBEDDED_LIBMPV.len() as u64,
                Err(_) => true,
            };
            if needs_write {
                let _ = std::fs::create_dir_all(&dir);
                let tmp = dir.join(format!(".{}.{}.tmp", versioned_dll_name(), std::process::id()));
                if std::fs::write(&tmp, EMBEDDED_LIBMPV).is_err() {
                    let _ = std::fs::remove_file(&tmp);
                } else if let Err(e) = std::fs::rename(&tmp, &dest) {
                    if e.kind() == std::io::ErrorKind::AlreadyExists {
                        let _ = std::fs::remove_file(&dest);
                        if std::fs::rename(&tmp, &dest).is_err() {
                            let _ = std::fs::remove_file(&tmp);
                        }
                    } else {
                        // Destination may be locked by an existing running instance with valid bytes.
                        let _ = std::fs::remove_file(&tmp);
                    }
                }
            }
        }
    }
}

fn mpv_log_path() -> Option<std::path::PathBuf> {
    if std::env::var_os("STREAMFAST_MPV_LOG").is_none() && !cfg!(debug_assertions) {
        return None;
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(|d| std::path::PathBuf::from(d).join("StreamFast").join("mpv.log"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        Some(std::env::temp_dir().join("streamfast_mpv.log"))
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
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        let gl_shared = Arc::new(std::sync::Mutex::new(GlShared {
            handle,
            render_context_create: api.render_context_create,
            render_context_render: api.render_context_render,
            render_context_update: api.render_context_update,
            render_context_get_info: api.render_context_get_info,
            render_context_free: api.render_context_free,
            gl_ctx: null_mut(),
            fbo: None,
            fbo_tex: None,
            fbo_size: (0, 0),
            want_gl: false,
            gl_failed: false,
            can_render: false,
            rendered_frames: 0,
            last_render_err: None,
            disposed: false,
        }));
        let mut p = Self {
            api,
            handle,
            render_ctx: null_mut(),
            #[cfg(any(target_os = "windows", target_os = "linux"))]
            gl_shared,
            #[cfg(any(target_os = "windows", target_os = "linux"))]
            gl_hwdec_applied: false,
            #[cfg(any(target_os = "windows", target_os = "linux"))]
            sw_fallback_attempted: false,
            #[cfg(any(target_os = "windows", target_os = "linux"))]
            pending_open_url: None,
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
                hardware_accelerated: false,
                details: vec![
                    "libmpv universal decoder (FFmpeg multi-threaded SW render)".into(),
                ],
            },
            state: PlaybackState::Idle,
            tracks: MediaTrackInfo::default(),
            frame_buf: Vec::new(),
            use_bgr0: false,
            obs_time_pos: 0.0,
            obs_duration: 0.0,
            obs_paused: false,
            obs_eof: false,
            obs_dwidth: 0,
            obs_dheight: 0,
            obs_vo_dw: 0,
            obs_vo_dh: 0,
            obs_width: 0,
            obs_height: 0,
            obs_vo_configured: false,
            obs_file_format: String::new(),
            obs_gamma: String::new(),
            obs_colormatrix: String::new(),
            obs_has_video_track: None,
            file_loaded: false,
            cached_audio_tracks: Vec::new(),
            cached_sub_tracks: Vec::new(),
            load_seq: 0,
            latest_load_reply_id: None,
            latest_load_cmd_replied: false,
            awaiting_new_file: false,
            active_playlist_entry_id: None,
            current_url: String::new(),
            rendered_frames: 0,
            empty_first_frames: 0,
            first_black_candidate_since: None,
            last_render_err: None,
            playing_since: None,
            log_ring: std::collections::VecDeque::with_capacity(LOG_RING_CAP),
            has_video_error_log: false,
        };

        // Ignore external user mpv.conf files (a user's vo=gpu or hwdec=d3d11va breaks embedded SW rendering).
        p.set_option("config", "no");
        p.set_option("vo", "libmpv");
        if let Ok(opts) = std::env::var("STREAMFAST_MPV_TEST_OPTS") {
            for kv in opts.split(',') {
                if let Some((k, v)) = kv.split_once('=') {
                    p.set_option(k, v);
                }
            }
        }
        // Use multi-threaded CPU decoding (`hwdec=no`) with MPV_RENDER_API_TYPE_SW.
        // Hardware copy-back (`d3d11va-copy` / `auto-copy`) on Windows frequently fails
        // swscale/zimg format negotiation on 10-bit HEVC/HDR/DV or crashes inside DX11 interop
        // when there is no GPU VO context, causing black video + audio-only playback.
        p.set_option("hwdec", "no");
        p.set_option("vd-lavc-threads", "0");
        p.set_option("vd-lavc-fast", "yes");
        // Fast SW scaling options for both swscale and zimg (mpv prefers zimg when compiled in).
        p.set_option("sws-scaler", "fast-bilinear");
        p.set_option("sws-fast", "yes");
        p.set_option("zimg-scaler", "bilinear");
        p.set_option("zimg-dither", "no");
        p.set_option("zimg-fast", "yes");
        p.set_option("zimg-threads", "auto");
        // Never block the host UI thread waiting for PTS target time inside mpv_render_context_render.
        p.set_option("video-timing-offset", "0");
        p.set_option("idle", "yes");
        p.set_option("keep-open", "yes");
        p.set_option("osc", "no");
        p.set_option("osd-level", "0");
        p.set_option("input-default-bindings", "no");
        p.set_option("input-vo-keyboard", "no");
        p.set_option("cache", "yes");
        p.set_option("demuxer-max-bytes", "150MiB");
        p.set_option("demuxer-max-back-bytes", "50MiB");
        p.set_option("demuxer-readahead-secs", "45");
        p.set_option("network-timeout", "15");
        p.set_option("sub-auto", "fuzzy");
        p.set_option("audio-channels", "auto");
        p.set_option("terminal", "no");
        if let Some(log_file) = mpv_log_path() {
            if let Some(parent) = log_file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            p.set_option("log-file", &log_file.to_string_lossy());
            p.set_option("msg-level", "all=v");
        } else {
            p.set_option("msg-level", "all=error");
        }

        if unsafe { (p.api.initialize)(p.handle) } < 0 {
            return None;
        }

        // Capture release-safe warnings/errors inside the event loop ring buffer (zero terminal/file I/O).
        if let Some(req_log) = p.api.request_log_messages {
            let level = b"warn\0";
            unsafe {
                let _ = req_log(p.handle, level.as_ptr().cast());
            }
        }

        // Observe all playback properties & track-list asynchronously so UI/render threads
        // NEVER execute synchronous mpv_get_property calls that can deadlock/stall vo_libmpv.
        p.observe_prop(OBS_TIME_POS, "time-pos", MPV_FORMAT_DOUBLE);
        p.observe_prop(OBS_DURATION, "duration", MPV_FORMAT_DOUBLE);
        p.observe_prop(OBS_PAUSE, "pause", MPV_FORMAT_FLAG);
        p.observe_prop(OBS_EOF_REACHED, "eof-reached", MPV_FORMAT_FLAG);
        p.observe_prop(OBS_DWIDTH, "dwidth", MPV_FORMAT_INT64);
        p.observe_prop(OBS_DHEIGHT, "dheight", MPV_FORMAT_INT64);
        p.observe_prop(OBS_VO_DW, "video-out-params/dw", MPV_FORMAT_INT64);
        p.observe_prop(OBS_VO_DH, "video-out-params/dh", MPV_FORMAT_INT64);
        p.observe_prop(OBS_WIDTH, "width", MPV_FORMAT_INT64);
        p.observe_prop(OBS_HEIGHT, "height", MPV_FORMAT_INT64);
        p.observe_prop(OBS_VO_CONFIGURED, "vo-configured", MPV_FORMAT_FLAG);
        p.observe_prop(OBS_FILE_FORMAT, "file-format", MPV_FORMAT_STRING);
        p.observe_prop(OBS_VIDEO_CODEC, "video-codec", MPV_FORMAT_STRING);
        p.observe_prop(OBS_AUDIO_CODEC, "audio-codec-name", MPV_FORMAT_STRING);
        p.observe_prop(OBS_GAMMA, "video-params/gamma", MPV_FORMAT_STRING);
        p.observe_prop(OBS_COLORMATRIX, "video-params/colormatrix", MPV_FORMAT_STRING);
        p.observe_prop(OBS_TRACK_LIST, "track-list", MPV_FORMAT_NODE);

        if !p.create_sw_render_context() {
            return None;
        }
        Some(p)
    }

    fn create_sw_render_context(&mut self) -> bool {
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
        if unsafe { (self.api.render_context_create)(&mut rctx, self.handle, params.as_mut_ptr()) }
            < 0
            || rctx.is_null()
        {
            return false;
        }
        self.render_ctx = rctx;
        true
    }

    #[cfg(any(target_os = "windows", target_os = "linux"))]
    fn sync_gl_state(&mut self) -> bool {
        let confirmed_no_video = self.obs_has_video_track == Some(false)
            || (self.file_loaded && self.tracks.video_codec.is_none());
        let has_confirmed_video =
            self.tracks.video_codec.is_some() || self.obs_has_video_track == Some(true);
        let can_render = self.obs_vo_configured
            && !self.awaiting_new_file
            && !confirmed_no_video
            && has_confirmed_video;

        let (want_gl, gl_active, gl_failed, gl_frames, gl_err) = {
            let mut s = self.gl_shared.lock().unwrap_or_else(|e| e.into_inner());
            s.can_render = can_render;
            (
                s.want_gl,
                !s.gl_ctx.is_null(),
                s.gl_failed,
                s.rendered_frames,
                s.last_render_err,
            )
        };

        if gl_active && !self.gl_hwdec_applied {
            self.gl_hwdec_applied = true;
            self.set_prop_str_async("hwdec", "auto-safe");
        }
        if gl_failed && self.render_ctx.is_null() && !self.sw_fallback_attempted {
            self.sw_fallback_attempted = true;
            self.gl_hwdec_applied = false;
            self.set_prop_str_async("hwdec", "no");
            let _ = self.create_sw_render_context();
        }
        if gl_active || (gl_failed && self.sw_fallback_attempted) {
            if let Some(url) = self.pending_open_url.take() {
                let _ = self.dispatch_loadfile(&url);
            }
        }
        if want_gl || gl_active {
            self.rendered_frames = gl_frames;
            self.last_render_err = gl_err;
            return true;
        }
        false
    }

    fn dispatch_loadfile(&mut self, url_or_path: &str) -> Result<(), String> {
        self.load_seq = self.load_seq.wrapping_add(1);
        let reply_id = CMD_LOADFILE_BASE + self.load_seq;
        self.set_flag_async("pause", false);
        // Non-blocking async load so UI never freezes or crashes on slow streams.
        let res = self.command_async_with_id(reply_id, &["loadfile", url_or_path, "replace"]);
        if res.is_ok() {
            self.latest_load_reply_id = Some(reply_id);
            self.latest_load_cmd_replied = false;
            self.awaiting_new_file = true;
            self.active_playlist_entry_id = None;
        } else {
            let _ = self.command_async(&["stop"]);
            self.latest_load_reply_id = None;
            self.latest_load_cmd_replied = false;
            self.awaiting_new_file = false;
            self.active_playlist_entry_id = None;
            self.state = PlaybackState::Error(
                res.as_ref().err().cloned().unwrap_or_default(),
            );
        }
        res
    }

    pub fn loaded_library_path(&self) -> &str {
        &self.api.loaded_from
    }

    pub fn rendered_frames(&self) -> u64 {
        self.rendered_frames
    }

    pub fn last_render_err(&self) -> Option<c_int> {
        self.last_render_err
    }

    pub fn recent_logs(&self) -> Vec<String> {
        self.log_ring.iter().cloned().collect()
    }

    fn observe_prop(&self, id: u64, key: &str, fmt: c_int) {
        if let (Some(obs), Ok(k)) = (self.api.observe_property, CString::new(key)) {
            unsafe {
                let _ = obs(self.handle, id, k.as_ptr(), fmt);
            }
        }
    }

    fn set_option(&self, key: &str, val: &str) {
        if let (Ok(k), Ok(v)) = (CString::new(key), CString::new(val)) {
            unsafe {
                let _ = (self.api.set_option_string)(self.handle, k.as_ptr(), v.as_ptr());
            }
        }
    }

    fn set_prop_str_async(&self, key: &str, val: &str) {
        if let (Ok(k), Ok(v)) = (CString::new(key), CString::new(val)) {
            if let Some(set_async) = self.api.set_property_async {
                let mut ptr: *const c_char = v.as_ptr();
                unsafe {
                    let _ = set_async(
                        self.handle,
                        0,
                        k.as_ptr(),
                        MPV_FORMAT_STRING,
                        (&mut ptr as *mut *const c_char).cast(),
                    );
                }
            } else {
                unsafe {
                    let _ = (self.api.set_property_string)(self.handle, k.as_ptr(), v.as_ptr());
                }
            }
        }
    }

    fn set_flag_async(&self, key: &str, val: bool) {
        if let Ok(k) = CString::new(key) {
            let mut v: c_int = if val { 1 } else { 0 };
            if let Some(set_async) = self.api.set_property_async {
                unsafe {
                    let _ = set_async(
                        self.handle,
                        0,
                        k.as_ptr(),
                        MPV_FORMAT_FLAG,
                        (&mut v as *mut c_int).cast(),
                    );
                }
            } else {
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
    }

    fn set_f64_async(&self, key: &str, val: f64) {
        if let Ok(k) = CString::new(key) {
            let mut v: f64 = val;
            if let Some(set_async) = self.api.set_property_async {
                unsafe {
                    let _ = set_async(
                        self.handle,
                        0,
                        k.as_ptr(),
                        MPV_FORMAT_DOUBLE,
                        (&mut v as *mut f64).cast(),
                    );
                }
            } else {
                unsafe {
                    let _ = (self.api.set_property)(
                        self.handle,
                        k.as_ptr(),
                        MPV_FORMAT_DOUBLE,
                        (&mut v as *mut f64).cast(),
                    );
                }
            }
        }
    }

    fn command_async(&self, args: &[&str]) -> Result<(), String> {
        self.command_async_with_id(0, args)
    }

    fn command_async_with_id(&self, reply_userdata: u64, args: &[&str]) -> Result<(), String> {
        let c_args: Vec<CString> = args
            .iter()
            .map(|a| CString::new(*a).map_err(|e| format!("mpv arg error: {e}")))
            .collect::<Result<Vec<_>, _>>()?;
        let mut ptrs: Vec<*const c_char> = c_args.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        let rc = unsafe { (self.api.command_async)(self.handle, reply_userdata, ptrs.as_ptr()) };
        if rc < 0 {
            Err(format!("mpv command_async error ({rc})"))
        } else {
            Ok(())
        }
    }

    fn push_log(&mut self, prefix: &str, level: &str, text: &str, log_level: c_int) {
        let msg = text.trim_end_matches(|c| c == '\n' || c == '\r');
        if msg.is_empty() {
            return;
        }
        if self.log_ring.len() >= LOG_RING_CAP {
            self.log_ring.pop_front();
        }
        self.log_ring.push_back(format!("[{level}] [{prefix}] {msg}"));
        if log_level <= MPV_LOG_LEVEL_ERROR && !is_audio_only_error_log(prefix, msg) {
            self.has_video_error_log = true;
        }
    }

    fn recompute_dynamic_range(&mut self) {
        self.tracks.dynamic_range = if self.obs_colormatrix.contains("dolbyvision") {
            DynamicRange::DolbyVision
        } else if self.obs_gamma == "pq" {
            DynamicRange::Hdr10
        } else if self.obs_gamma == "hlg" {
            DynamicRange::Hlg
        } else {
            DynamicRange::Sdr
        };
    }

    fn check_invalid_image_demuxer(&mut self) -> bool {
        if self.obs_file_format.is_empty() {
            return false;
        }
        let url_lower = self.current_url.to_ascii_lowercase();
        let video_ext = [".mp4", ".mkv", ".webm", ".mov", ".avi", ".ts", ".m4v"]
            .iter()
            .any(|ext| url_lower.ends_with(ext));
        let is_image_demuxer = matches!(
            self.obs_file_format.as_str(),
            "png_pipe" | "jpeg_pipe" | "webp_pipe" | "bmp_pipe" | "image2"
        );
        if video_ext && is_image_demuxer {
            let _ = self.command_async(&["stop"]);
            self.state = PlaybackState::Error(
                "File video non valido o corrotto (formato immagine)".to_string(),
            );
            self.playing_since = None;
            return true;
        }
        false
    }

    fn reset_observed_state(&mut self) {
        self.tracks = MediaTrackInfo::default();
        self.cached_audio_tracks.clear();
        self.cached_sub_tracks.clear();
        self.obs_time_pos = 0.0;
        self.obs_duration = 0.0;
        self.obs_paused = false;
        self.obs_eof = false;
        // NOTE: Do NOT wipe edge-triggered VO/dimension properties (obs_vo_configured,
        // obs_dwidth/dheight, obs_vo_dw/dh, obs_width/height) here. Because mpv's
        // observe_property only emits on CHANGE, a quick stop()+loadfile or same-resolution
        // reopen can keep vo-configured=true without re-emitting it. Those fields are
        // kept strictly faithful to mpv's actual property events (including MPV_FORMAT_NONE).
        self.obs_file_format.clear();
        self.obs_gamma.clear();
        self.obs_colormatrix.clear();
        self.obs_has_video_track = None;
        self.file_loaded = false;
        self.rendered_frames = 0;
        self.empty_first_frames = 0;
        self.first_black_candidate_since = None;
        self.last_render_err = None;
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        {
            let mut s = self.gl_shared.lock().unwrap_or_else(|e| e.into_inner());
            s.can_render = false;
            s.rendered_frames = 0;
            s.last_render_err = None;
        }
        self.playing_since = None;
        self.log_ring.clear();
        self.has_video_error_log = false;
    }

    fn drain_stale_events(&mut self) {
        for _ in 0..256 {
            let ev = unsafe { (self.api.wait_event)(self.handle, 0.0) };
            if ev.is_null() {
                break;
            }
            let event_id = unsafe { (*ev).event_id };
            if event_id == 0 {
                break;
            }
            let reply_userdata = unsafe { (*ev).reply_userdata };
            let ev_data = unsafe { (*ev).data };
            if event_id == MPV_EVENT_PROPERTY_CHANGE && !ev_data.is_null() {
                // Keep edge-triggered VO/dim properties accurate even while discarding stale playback events.
                let prop = unsafe { &*(ev_data as *const MpvEventProperty) };
                let is_none = prop.format == MPV_FORMAT_NONE || prop.data.is_null();
                match (reply_userdata, prop.format) {
                    (OBS_VO_CONFIGURED, _) if is_none => self.obs_vo_configured = false,
                    (OBS_VO_CONFIGURED, MPV_FORMAT_FLAG) if !is_none => {
                        self.obs_vo_configured = unsafe { *(prop.data as *const c_int) } != 0;
                    }
                    (OBS_DWIDTH, _) if is_none => self.obs_dwidth = 0,
                    (OBS_DWIDTH, MPV_FORMAT_INT64) if !is_none => {
                        self.obs_dwidth = (unsafe { *(prop.data as *const i64) }).max(0) as u32;
                    }
                    (OBS_DHEIGHT, _) if is_none => self.obs_dheight = 0,
                    (OBS_DHEIGHT, MPV_FORMAT_INT64) if !is_none => {
                        self.obs_dheight = (unsafe { *(prop.data as *const i64) }).max(0) as u32;
                    }
                    (OBS_VO_DW, _) if is_none => self.obs_vo_dw = 0,
                    (OBS_VO_DW, MPV_FORMAT_INT64) if !is_none => {
                        self.obs_vo_dw = (unsafe { *(prop.data as *const i64) }).max(0) as u32;
                    }
                    (OBS_VO_DH, _) if is_none => self.obs_vo_dh = 0,
                    (OBS_VO_DH, MPV_FORMAT_INT64) if !is_none => {
                        self.obs_vo_dh = (unsafe { *(prop.data as *const i64) }).max(0) as u32;
                    }
                    (OBS_WIDTH, _) if is_none => self.obs_width = 0,
                    (OBS_WIDTH, MPV_FORMAT_INT64) if !is_none => {
                        self.obs_width = (unsafe { *(prop.data as *const i64) }).max(0) as u32;
                    }
                    (OBS_HEIGHT, _) if is_none => self.obs_height = 0,
                    (OBS_HEIGHT, MPV_FORMAT_INT64) if !is_none => {
                        self.obs_height = (unsafe { *(prop.data as *const i64) }).max(0) as u32;
                    }
                    _ => {}
                }
            }
        }
    }

    fn drain_events(&mut self) {
        // Bound per-tick event draining so a burst can never spin forever on the UI thread.
        for _ in 0..64 {
            let ev = unsafe { (self.api.wait_event)(self.handle, 0.0) };
            if ev.is_null() {
                break;
            }
            let event_id = unsafe { (*ev).event_id };
            if event_id == 0 {
                break;
            }
            let ev_error = unsafe { (*ev).error };
            let reply_userdata = unsafe { (*ev).reply_userdata };
            let ev_data = unsafe { (*ev).data };
            match event_id {
                MPV_EVENT_LOG_MESSAGE => {
                    if !ev_data.is_null() {
                        let log = unsafe { &*(ev_data as *const MpvEventLogMessage) };
                        let prefix = read_cstr_lossy(log.prefix);
                        let level = read_cstr_lossy(log.level);
                        let text = read_cstr_lossy(log.text);
                        self.push_log(&prefix, &level, &text, log.log_level);
                    }
                }
                MPV_EVENT_COMMAND_REPLY => {
                    if self.latest_load_reply_id == Some(reply_userdata) {
                        if ev_error < 0 {
                            self.latest_load_cmd_replied = false;
                            self.awaiting_new_file = false;
                            self.state = PlaybackState::Error(format!(
                                "Errore avvio riproduzione libmpv (codice {ev_error})"
                            ));
                            self.playing_since = None;
                        } else {
                            self.latest_load_cmd_replied = true;
                        }
                    }
                }
                MPV_EVENT_START_FILE => {
                    if !ev_data.is_null() && self.latest_load_cmd_replied {
                        let sf = unsafe { &*(ev_data as *const MpvEventStartFile) };
                        self.active_playlist_entry_id = Some(sf.playlist_entry_id);
                        self.awaiting_new_file = false;
                    }
                }
                MPV_EVENT_FILE_LOADED => {
                    if self.awaiting_new_file {
                        continue;
                    }
                    self.file_loaded = true;
                    // Reject still-image files masquerading as video containers (e.g. corrupt .mp4).
                    if self.check_invalid_image_demuxer() {
                        continue;
                    }
                    if self.obs_paused {
                        self.state = PlaybackState::Paused;
                    } else {
                        self.state = PlaybackState::Playing;
                        if self.playing_since.is_none() {
                            self.playing_since = Some(Instant::now());
                        }
                    }
                }
                MPV_EVENT_VIDEO_RECONFIG | MPV_EVENT_AUDIO_RECONFIG => {
                    // Dimensions, codecs, and track-list arrive via mpv_observe_property without sync IPC.
                }
                MPV_EVENT_PROPERTY_CHANGE => {
                    if !ev_data.is_null() {
                        let prop = unsafe { &*(ev_data as *const MpvEventProperty) };
                        if prop.format == MPV_FORMAT_NONE || prop.data.is_null() {
                            match reply_userdata {
                                OBS_TIME_POS => self.obs_time_pos = 0.0,
                                OBS_DURATION => self.obs_duration = 0.0,
                                OBS_EOF_REACHED => self.obs_eof = false,
                                OBS_DWIDTH => self.obs_dwidth = 0,
                                OBS_DHEIGHT => self.obs_dheight = 0,
                                OBS_VO_DW => self.obs_vo_dw = 0,
                                OBS_VO_DH => self.obs_vo_dh = 0,
                                OBS_WIDTH => {
                                    self.obs_width = 0;
                                    self.tracks.width = 0;
                                }
                                OBS_HEIGHT => {
                                    self.obs_height = 0;
                                    self.tracks.height = 0;
                                }
                                OBS_VO_CONFIGURED => self.obs_vo_configured = false,
                                OBS_FILE_FORMAT => self.obs_file_format.clear(),
                                OBS_VIDEO_CODEC => self.tracks.video_codec = None,
                                OBS_AUDIO_CODEC => {
                                    self.tracks.audio_codec = None;
                                    self.tracks.dolby_atmos = false;
                                }
                                OBS_GAMMA => {
                                    self.obs_gamma.clear();
                                    self.recompute_dynamic_range();
                                }
                                OBS_COLORMATRIX => {
                                    self.obs_colormatrix.clear();
                                    self.recompute_dynamic_range();
                                }
                                OBS_TRACK_LIST => {
                                    self.cached_audio_tracks.clear();
                                    self.cached_sub_tracks.clear();
                                    self.obs_has_video_track = Some(false);
                                }
                                _ => {}
                            }
                            continue;
                        }
                        match (reply_userdata, prop.format) {
                            (OBS_TIME_POS, MPV_FORMAT_DOUBLE) => {
                                if !self.awaiting_new_file {
                                    let v = unsafe { *(prop.data as *const f64) };
                                    if v.is_finite() {
                                        self.obs_time_pos = v.max(0.0);
                                    }
                                }
                            }
                            (OBS_DURATION, MPV_FORMAT_DOUBLE) => {
                                if !self.awaiting_new_file {
                                    let v = unsafe { *(prop.data as *const f64) };
                                    if v.is_finite() {
                                        self.obs_duration = v.max(0.0);
                                    }
                                }
                            }
                            (OBS_PAUSE, MPV_FORMAT_FLAG) => {
                                let v = unsafe { *(prop.data as *const c_int) };
                                self.obs_paused = v != 0;
                            }
                            (OBS_EOF_REACHED, MPV_FORMAT_FLAG) => {
                                if !self.awaiting_new_file {
                                    let v = unsafe { *(prop.data as *const c_int) };
                                    self.obs_eof = v != 0;
                                }
                            }
                            (OBS_DWIDTH, MPV_FORMAT_INT64) => {
                                let v = unsafe { *(prop.data as *const i64) };
                                self.obs_dwidth = v.max(0) as u32;
                            }
                            (OBS_DHEIGHT, MPV_FORMAT_INT64) => {
                                let v = unsafe { *(prop.data as *const i64) };
                                self.obs_dheight = v.max(0) as u32;
                            }
                            (OBS_VO_DW, MPV_FORMAT_INT64) => {
                                let v = unsafe { *(prop.data as *const i64) };
                                self.obs_vo_dw = v.max(0) as u32;
                            }
                            (OBS_VO_DH, MPV_FORMAT_INT64) => {
                                let v = unsafe { *(prop.data as *const i64) };
                                self.obs_vo_dh = v.max(0) as u32;
                            }
                            (OBS_WIDTH, MPV_FORMAT_INT64) => {
                                let v = unsafe { *(prop.data as *const i64) };
                                self.obs_width = v.max(0) as u32;
                                if self.obs_width > 0 {
                                    self.tracks.width = self.obs_width;
                                }
                            }
                            (OBS_HEIGHT, MPV_FORMAT_INT64) => {
                                let v = unsafe { *(prop.data as *const i64) };
                                self.obs_height = v.max(0) as u32;
                                if self.obs_height > 0 {
                                    self.tracks.height = self.obs_height;
                                }
                            }
                            (OBS_VO_CONFIGURED, MPV_FORMAT_FLAG) => {
                                let v = unsafe { *(prop.data as *const c_int) };
                                self.obs_vo_configured = v != 0;
                            }
                            (OBS_FILE_FORMAT, MPV_FORMAT_STRING) => {
                                let ptr = unsafe { *(prop.data as *const *const c_char) };
                                self.obs_file_format =
                                    read_cstr_lossy(ptr).to_ascii_lowercase();
                                if !self.awaiting_new_file
                                    && matches!(
                                        self.state,
                                        PlaybackState::Loading
                                            | PlaybackState::Playing
                                            | PlaybackState::Paused
                                    )
                                {
                                    let _ = self.check_invalid_image_demuxer();
                                }
                            }
                            (OBS_VIDEO_CODEC, MPV_FORMAT_STRING) => {
                                let ptr = unsafe { *(prop.data as *const *const c_char) };
                                let s = read_cstr_lossy(ptr);
                                self.tracks.video_codec = if s.is_empty() { None } else { Some(s) };
                            }
                            (OBS_AUDIO_CODEC, MPV_FORMAT_STRING) => {
                                let ptr = unsafe { *(prop.data as *const *const c_char) };
                                let s = read_cstr_lossy(ptr);
                                if s.is_empty() {
                                    self.tracks.audio_codec = None;
                                    self.tracks.dolby_atmos = false;
                                } else {
                                    let up = s.to_ascii_uppercase();
                                    self.tracks.dolby_atmos =
                                        up.contains("ATMOS") || up.contains("TRUEHD");
                                    self.tracks.audio_codec = Some(s);
                                }
                            }
                            (OBS_GAMMA, MPV_FORMAT_STRING) => {
                                let ptr = unsafe { *(prop.data as *const *const c_char) };
                                self.obs_gamma = read_cstr_lossy(ptr).to_ascii_lowercase();
                                self.recompute_dynamic_range();
                            }
                            (OBS_COLORMATRIX, MPV_FORMAT_STRING) => {
                                let ptr = unsafe { *(prop.data as *const *const c_char) };
                                self.obs_colormatrix = read_cstr_lossy(ptr).to_ascii_lowercase();
                                self.recompute_dynamic_range();
                            }
                            (OBS_TRACK_LIST, MPV_FORMAT_NODE) => {
                                let node = unsafe { &*(prop.data as *const MpvNode) };
                                let (audio, subs, has_video) = parse_track_list_node(node);
                                self.cached_audio_tracks = audio;
                                self.cached_sub_tracks = subs;
                                self.obs_has_video_track = Some(has_video);
                            }
                            _ => {}
                        }
                    }
                }
                MPV_EVENT_END_FILE => {
                    if self.awaiting_new_file || self.state == PlaybackState::Idle {
                        continue;
                    }
                    if !ev_data.is_null() {
                        let data = unsafe { &*(ev_data as *const MpvEventEndFile) };
                        if let Some(active_id) = self.active_playlist_entry_id {
                            if data.playlist_entry_id != 0 && data.playlist_entry_id != active_id {
                                continue;
                            }
                        }
                        if data.reason == MPV_END_FILE_REASON_STOP
                            || data.reason == MPV_END_FILE_REASON_REDIRECT
                        {
                            continue;
                        }
                        if data.reason == MPV_END_FILE_REASON_ERROR || data.error < 0 {
                            self.state = PlaybackState::Error(format!(
                                "Errore riproduzione libmpv (codice {})",
                                data.error
                            ));
                            self.playing_since = None;
                        } else if data.reason == MPV_END_FILE_REASON_EOF
                            && !matches!(self.state, PlaybackState::Error(_))
                        {
                            self.state = PlaybackState::Ended;
                            self.playing_since = None;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn current_video_dims(&self) -> (u32, u32) {
        if self.obs_vo_dw > 0 && self.obs_vo_dh > 0 {
            return (self.obs_vo_dw, self.obs_vo_dh);
        }
        if self.obs_dwidth > 0 && self.obs_dheight > 0 {
            return (self.obs_dwidth, self.obs_dheight);
        }
        if self.obs_width > 0 && self.obs_height > 0 {
            return (self.obs_width, self.obs_height);
        }
        // Safe non-blocking fallback when vo-configured is true before dim events arrive.
        (1280, 720)
    }

    fn skip_pending_render(&self) {
        let mut skip: c_int = 1;
        let mut no_block: c_int = 0;
        let mut params = [
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_SKIP_RENDERING,
                data: (&mut skip as *mut c_int).cast(),
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                data: (&mut no_block as *mut c_int).cast(),
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_INVALID,
                data: null_mut(),
            },
        ];
        unsafe {
            let _ = (self.api.render_context_render)(self.render_ctx, params.as_mut_ptr());
        }
    }

    fn render_sw_surface(&mut self, w: u32, h: u32, stride: usize, fmt: &[u8]) -> c_int {
        let mut size = [w as c_int, h as c_int];
        let mut stride_c = stride;
        let mut no_block: c_int = 0;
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
                param_type: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                data: (&mut no_block as *mut c_int).cast(),
            },
            MpvRenderParam {
                param_type: MPV_RENDER_PARAM_INVALID,
                data: null_mut(),
            },
        ];
        unsafe { (self.api.render_context_render)(self.render_ctx, params.as_mut_ptr()) }
    }
}

fn is_audio_only_error_log(prefix: &str, msg: &str) -> bool {
    let pref_l = prefix.to_ascii_lowercase();
    let msg_l = msg.to_ascii_lowercase();
    pref_l == "ao"
        || pref_l.starts_with("ao/")
        || pref_l.starts_with("ad")
        || pref_l.contains("alsa")
        || pref_l.contains("pipewire")
        || pref_l.contains("pulse")
        || msg_l.contains("audio device")
        || msg_l.contains("no sound")
        || msg_l.contains("could not open/initialize audio")
}

fn read_cstr_lossy(ptr: *const c_char) -> String {
    if ptr.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() }
    }
}

fn parse_track_list_node(node: &MpvNode) -> (Vec<TrackOption>, Vec<TrackOption>, bool) {
    let mut audio = Vec::new();
    let mut subs = Vec::new();
    let mut has_video = false;
    if node.format != MPV_FORMAT_NODE_ARRAY {
        return (audio, subs, has_video);
    }
    let list_ptr = unsafe { node.u.list };
    if list_ptr.is_null() {
        return (audio, subs, has_video);
    }
    let list = unsafe { &*list_ptr };
    if list.values.is_null() || list.num <= 0 {
        return (audio, subs, has_video);
    }
    let count = list.num.min(64) as usize;
    for i in 0..count {
        let entry = unsafe { &*list.values.add(i) };
        if entry.format != MPV_FORMAT_NODE_MAP {
            continue;
        }
        let map_ptr = unsafe { entry.u.list };
        if map_ptr.is_null() {
            continue;
        }
        let map = unsafe { &*map_ptr };
        if map.keys.is_null() || map.values.is_null() || map.num <= 0 {
            continue;
        }
        let mut t_type = String::new();
        let mut id: Option<i64> = None;
        let mut lang = String::new();
        let mut title = String::new();
        let mut codec = String::new();
        let mut selected = false;

        let map_len = map.num.min(64) as usize;
        for j in 0..map_len {
            let key_ptr = unsafe { *map.keys.add(j) };
            if key_ptr.is_null() {
                continue;
            }
            let key = unsafe { CStr::from_ptr(key_ptr).to_string_lossy() };
            let val = unsafe { &*map.values.add(j) };
            match (key.as_ref(), val.format) {
                ("type", MPV_FORMAT_STRING) => t_type = read_cstr_lossy(unsafe { val.u.string }),
                ("id", MPV_FORMAT_INT64) => id = Some(unsafe { val.u.int64 }),
                ("lang", MPV_FORMAT_STRING) => lang = read_cstr_lossy(unsafe { val.u.string }),
                ("title", MPV_FORMAT_STRING) => title = read_cstr_lossy(unsafe { val.u.string }),
                ("codec", MPV_FORMAT_STRING) => codec = read_cstr_lossy(unsafe { val.u.string }),
                ("selected", MPV_FORMAT_FLAG) => selected = unsafe { val.u.flag } != 0,
                _ => {}
            }
        }

        if t_type == "video" {
            has_video = true;
            continue;
        }
        if t_type != "audio" && t_type != "sub" {
            continue;
        }
        let Some(track_id) = id else {
            continue;
        };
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
            format!("Traccia {track_id}")
        } else {
            parts.join(" · ")
        };
        let opt = TrackOption {
            id: track_id,
            label,
            selected,
        };
        if t_type == "audio" {
            audio.push(opt);
        } else {
            subs.push(opt);
        }
    }
    (audio, subs, has_video)
}

impl Drop for MpvPlayer {
    fn drop(&mut self) {
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        {
            let gl_ctx = {
                let mut s = self.gl_shared.lock().unwrap_or_else(|e| e.into_inner());
                s.disposed = true;
                s.want_gl = false;
                s.handle = null_mut();
                s.fbo = None;
                s.fbo_tex = None;
                s.fbo_size = (0, 0);
                std::mem::replace(&mut s.gl_ctx, null_mut())
            };
            if !gl_ctx.is_null() {
                unsafe {
                    (self.api.render_context_free)(gl_ctx);
                }
            }
        }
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

    fn inspect_media(&self, url_or_path: &str) -> Result<MediaTrackInfo, String> {
        inspect_media_header(url_or_path)
    }

    fn open(&mut self, url_or_path: &str) -> Result<(), String> {
        self.drain_stale_events();
        self.reset_observed_state();
        self.current_url = url_or_path.to_string();
        self.state = PlaybackState::Loading;
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        {
            let waiting_for_gl = {
                let s = self.gl_shared.lock().unwrap_or_else(|e| e.into_inner());
                s.want_gl && s.gl_ctx.is_null() && !s.gl_failed && !s.disposed
            };
            if waiting_for_gl {
                self.pending_open_url = Some(url_or_path.to_string());
                self.latest_load_reply_id = None;
                self.latest_load_cmd_replied = false;
                self.awaiting_new_file = false;
                self.active_playlist_entry_id = None;
                return Ok(());
            }
            self.pending_open_url = None;
        }
        self.dispatch_loadfile(url_or_path)
    }

    fn play(&mut self) -> Result<(), String> {
        self.obs_paused = false;
        self.obs_eof = false;
        self.set_flag_async("pause", false);
        if matches!(self.state, PlaybackState::Paused | PlaybackState::Ended) {
            self.state = PlaybackState::Playing;
            self.playing_since = Some(Instant::now());
        }
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        self.obs_paused = true;
        self.set_flag_async("pause", true);
        if matches!(self.state, PlaybackState::Playing) {
            self.state = PlaybackState::Paused;
            self.playing_since = None;
        }
        Ok(())
    }

    fn seek(&mut self, position_secs: f64) -> Result<(), String> {
        if !position_secs.is_finite() {
            return Err("Seek position must be finite".into());
        }
        let pos = position_secs.max(0.0);
        let target = format!("{pos:.3}");
        self.obs_time_pos = if self.obs_duration > 0.0 {
            pos.min(self.obs_duration)
        } else {
            pos
        };
        self.obs_eof = false;
        // Async seek so clicking/dragging the timeline never blocks or freezes the UI thread.
        self.command_async(&["seek", &target, "absolute"])
    }

    fn stop(&mut self) {
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        {
            self.pending_open_url = None;
        }
        let _ = self.command_async(&["stop"]);
        self.state = PlaybackState::Idle;
        self.reset_observed_state();
        self.awaiting_new_file = false;
        self.active_playlist_entry_id = None;
        self.latest_load_reply_id = None;
        self.latest_load_cmd_replied = false;
        self.current_url.clear();
    }

    fn status(&mut self) -> PlayerStatus {
        self.drain_events();
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        let _ = self.sync_gl_state();
        if self.state == PlaybackState::Ended && !self.obs_eof && !self.obs_paused {
            self.state = PlaybackState::Playing;
            if self.playing_since.is_none() {
                self.playing_since = Some(Instant::now());
            }
        }
        if matches!(self.state, PlaybackState::Playing | PlaybackState::Paused) {
            if self.obs_eof {
                self.state = PlaybackState::Ended;
                self.playing_since = None;
            } else if self.obs_paused {
                self.state = PlaybackState::Paused;
                self.playing_since = None;
            } else {
                self.state = PlaybackState::Playing;
                if self.playing_since.is_none() {
                    self.playing_since = Some(Instant::now());
                }
            }
            if self.tracks.width == 0 && self.obs_width > 0 {
                self.tracks.width = self.obs_width;
                self.tracks.height = self.obs_height;
            }
        }

        // Release-safe black-screen diagnostic: if Playing >5s with 0 rendered frames AND
        // a render error or non-audio error log occurred, surface a clear diagnostic message.
        if self.state == PlaybackState::Playing
            && self.rendered_frames == 0
            && (self.last_render_err.is_some() || self.has_video_error_log)
            && self
                .playing_since
                .is_some_and(|t| t.elapsed() >= BLACK_SCREEN_ERR_DELAY)
        {
            let mut details = Vec::new();
            if let Some(rc) = self.last_render_err {
                details.push(format!("render_err={rc}"));
            }
            if let Some(last_log) = self.log_ring.iter().rev().find(|l| l.starts_with("[error]") || l.starts_with("[fatal]")).or_else(|| self.log_ring.back()) {
                details.push(last_log.clone());
            }
            let suffix = if details.is_empty() {
                String::new()
            } else {
                format!(": {}", details.join(" | "))
            };
            self.state = PlaybackState::Error(format!(
                "Errore rendering video libmpv (nessun frame visualizzato){suffix}"
            ));
            self.playing_since = None;
        }

        PlayerStatus {
            state: self.state.clone(),
            position_secs: self.obs_time_pos,
            duration_secs: self.obs_duration,
            tracks: self.tracks.clone(),
        }
    }

    fn poll_video_frame(&mut self) -> Option<VideoFrame> {
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        if self.sync_gl_state() {
            return None;
        }
        if self.render_ctx.is_null() {
            return None;
        }
        let flags = unsafe { (self.api.render_context_update)(self.render_ctx) };
        let has_update = (flags & MPV_RENDER_UPDATE_FRAME) != 0;
        let confirmed_no_video = self.obs_has_video_track == Some(false)
            || (self.file_loaded && self.tracks.video_codec.is_none());
        let has_confirmed_video =
            self.tracks.video_codec.is_some() || self.obs_has_video_track == Some(true);
        let retry_held_black = !has_update
            && self.rendered_frames == 0
            && self.empty_first_frames > 0
            && self.obs_vo_configured
            && !self.awaiting_new_file
            && !confirmed_no_video
            && has_confirmed_video
            && (self.obs_paused
                || self.obs_eof
                || self
                    .first_black_candidate_since
                    .is_some_and(|t| t.elapsed() >= EMPTY_FIRST_FRAME_DEADLINE));

        if !has_update && !retry_held_black {
            return None;
        }

        // Skip rendering until vo-configured is observed, the new file has started, and a video
        // track/codec is present, preventing empty black dummy overwrites or stale video frames
        // when switching to audio-only media.
        if !self.obs_vo_configured
            || self.awaiting_new_file
            || confirmed_no_video
            || !has_confirmed_video
        {
            if has_update {
                self.skip_pending_render();
            }
            return None;
        }

        // Check if mpv actually has a video frame queued (avoid rendering empty black dummy frames).
        if has_update {
            if let Some(get_info) = self.api.render_context_get_info {
                let mut info = MpvRenderFrameInfo {
                    flags: 0,
                    target_time: 0,
                };
                let param = MpvRenderParam {
                    param_type: MPV_RENDER_PARAM_NEXT_FRAME_INFO,
                    data: (&mut info as *mut MpvRenderFrameInfo).cast(),
                };
                let rc = unsafe { get_info(self.render_ctx, param) };
                if rc >= 0 && (info.flags & MPV_RENDER_FRAME_INFO_PRESENT) == 0 {
                    self.skip_pending_render();
                    return None;
                }
            }
        }

        let (src_w, src_h) = self.current_video_dims();

        // Cap software surface to 1280px in both width and height to keep 4K/portrait playback
        // smooth & light inside egui. Force even dimensions >= 2 for swscale / zimg SIMD paths.
        let max_dim = 1280.0_f32;
        let scale = (max_dim / src_w.max(1) as f32)
            .min(max_dim / src_h.max(1) as f32)
            .min(1.0);
        let w = (((src_w as f32 * scale).round() as u32) & !1).max(2);
        let h = (((src_h as f32 * scale).round() as u32) & !1).max(2);

        // Pad stride to a multiple of 64 bytes (render.h requirement for aligned SIMD).
        let row_bytes = (w as usize) * 4;
        let stride = (row_bytes + 63) & !63;
        let needed_bytes = stride * (h as usize);
        let needed_blocks = (needed_bytes + 63) / 64;
        if self.frame_buf.len() < needed_blocks {
            self.frame_buf.resize(needed_blocks, Align64([0u8; 64]));
        }

        let primary_fmt: &[u8] = if self.use_bgr0 { b"bgr0\0" } else { b"rgb0\0" };
        let mut rc = self.render_sw_surface(w, h, stride, primary_fmt);
        if rc < 0 && !self.use_bgr0 {
            // Automatic fallback from rgb0 to bgr0 if swscale/zimg rejects rgb0 on this build.
            rc = self.render_sw_surface(w, h, stride, b"bgr0\0");
            if rc >= 0 {
                self.use_bgr0 = true;
            }
        }
        if rc < 0 {
            self.last_render_err = Some(rc);
            return None;
        }

        let raw_bytes = unsafe {
            std::slice::from_raw_parts(self.frame_buf.as_ptr() as *const u8, needed_bytes)
        };

        // Guard against all-zero black startup redraws from libmpv_sw while still allowing genuine
        // short/paused/EOF black clips to emit once a short deadline, pause/EOF, or frame cap hits.
        if self.rendered_frames == 0 {
            let first_black_since = *self.first_black_candidate_since.get_or_insert_with(Instant::now);
            let allow_black_fallback = self.obs_paused
                || self.obs_eof
                || self.empty_first_frames >= EMPTY_FIRST_FRAME_FALLBACK
                || first_black_since.elapsed() >= EMPTY_FIRST_FRAME_DEADLINE;
            if !allow_black_fallback {
                let mut has_nonzero = false;
                'scan: for y in 0..h as usize {
                    let row = &raw_bytes[y * stride..y * stride + row_bytes];
                    for px in row.chunks_exact(4) {
                        if (px[0] | px[1] | px[2]) != 0 {
                            has_nonzero = true;
                            break 'scan;
                        }
                    }
                }
                if !has_nonzero {
                    self.empty_first_frames += 1;
                    return None;
                }
            }
        }

        self.rendered_frames += 1;
        self.empty_first_frames = 0;
        self.first_black_candidate_since = None;

        let mut rgba = vec![0u8; row_bytes * (h as usize)];
        if self.use_bgr0 {
            for y in 0..h as usize {
                let src_row = &raw_bytes[y * stride..y * stride + row_bytes];
                let dst_row = &mut rgba[y * row_bytes..(y + 1) * row_bytes];
                for (dst, src) in dst_row.chunks_exact_mut(4).zip(src_row.chunks_exact(4)) {
                    dst[0] = src[2];
                    dst[1] = src[1];
                    dst[2] = src[0];
                    dst[3] = 255;
                }
            }
        } else {
            for y in 0..h as usize {
                let src_row = &raw_bytes[y * stride..y * stride + row_bytes];
                let dst_row = &mut rgba[y * row_bytes..(y + 1) * row_bytes];
                dst_row.copy_from_slice(src_row);
                for px in dst_row.chunks_exact_mut(4) {
                    px[3] = 255;
                }
            }
        }

        Some(VideoFrame {
            width: w,
            height: h,
            rgba,
        })
    }

    fn audio_tracks(&mut self) -> Vec<TrackOption> {
        self.cached_audio_tracks.clone()
    }

    fn sub_tracks(&mut self) -> Vec<TrackOption> {
        self.cached_sub_tracks.clone()
    }

    fn set_audio_track(&mut self, id: i64) {
        self.set_prop_str_async("aid", &id.to_string());
        if self.cached_audio_tracks.iter().any(|t| t.id == id) {
            for t in &mut self.cached_audio_tracks {
                t.selected = t.id == id;
            }
        }
    }

    fn set_sub_track(&mut self, id: i64) {
        if id <= 0 {
            self.set_prop_str_async("sid", "no");
        } else {
            self.set_prop_str_async("sid", &id.to_string());
        }
        for t in &mut self.cached_sub_tracks {
            t.selected = id > 0 && t.id == id;
        }
    }

    fn set_volume(&mut self, volume_0_to_100: f64) {
        if !volume_0_to_100.is_finite() {
            return;
        }
        let clamped = volume_0_to_100.clamp(0.0, 100.0);
        self.set_f64_async("volume", clamped);
    }

    fn set_muted(&mut self, muted: bool) {
        self.set_flag_async("mute", muted);
    }

    #[cfg(any(target_os = "windows", target_os = "linux"))]
    fn request_gl(&mut self) {
        if self.state != PlaybackState::Idle {
            return;
        }
        {
            let mut s = self.gl_shared.lock().unwrap_or_else(|e| e.into_inner());
            if s.disposed || s.want_gl || !s.gl_ctx.is_null() || s.gl_failed {
                return;
            }
            s.want_gl = true;
        }
        if !self.render_ctx.is_null() {
            unsafe {
                (self.api.render_context_free)(self.render_ctx);
            }
            self.render_ctx = null_mut();
        }
    }

    #[cfg(any(target_os = "windows", target_os = "linux"))]
    fn gl_paint_callback(
        &mut self,
        rect: eframe::egui::Rect,
    ) -> Option<eframe::egui::PaintCallback> {
        if !rect.is_positive() {
            return None;
        }
        let active = {
            let s = self.gl_shared.lock().unwrap_or_else(|e| e.into_inner());
            !s.disposed && (s.want_gl || !s.gl_ctx.is_null()) && !s.gl_failed
        };
        if !active {
            return None;
        }
        let shared = Arc::clone(&self.gl_shared);
        Some(eframe::egui::PaintCallback {
            rect,
            callback: Arc::new(eframe::egui_glow::CallbackFn::new(move |info, painter| {
                let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                s.paint(info, painter.gl());
            })),
        })
    }

    #[cfg(any(target_os = "windows", target_os = "linux"))]
    fn destroy_gl(&mut self, gl: &eframe::glow::Context) {
        let mut s = self.gl_shared.lock().unwrap_or_else(|e| e.into_inner());
        s.disposed = true;
        s.want_gl = false;
        s.handle = null_mut();
        if !s.gl_ctx.is_null() {
            unsafe {
                (s.render_context_free)(s.gl_ctx);
            }
            s.gl_ctx = null_mut();
        }
        s.destroy_fbo(gl);
    }
}

/// Fast non-destructive header probe for `inspect_media` (HTTP or local file).
/// Reads at most 512 KiB and parses MP4/ISOBMFF codec, resolution, HDR10/HLG/DV, and Atmos atoms.
fn inspect_media_header(url_or_path: &str) -> Result<MediaTrackInfo, String> {
    let data = if url_or_path.starts_with("http://") || url_or_path.starts_with("https://") {
        let crypto = Arc::new(rustls_rustcrypto::provider());
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(4)))
            .timeout_recv_response(Some(Duration::from_secs(6)))
            .timeout_recv_body(Some(Duration::from_secs(6)))
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::Rustls)
                    .unversioned_rustls_crypto_provider(crypto)
                    .build(),
            )
            .build()
            .new_agent();
        let resp = agent
            .get(url_or_path)
            .header("Range", "bytes=0-524287")
            .call()
            .map_err(|e| format!("inspect_media HTTP error: {e}"))?;
        let mut buf = Vec::new();
        use std::io::Read;
        resp.into_body()
            .into_reader()
            .take(524_288)
            .read_to_end(&mut buf)
            .map_err(|e| format!("inspect_media read error: {e}"))?;
        buf
    } else {
        let mut f = std::fs::File::open(url_or_path)
            .map_err(|e| format!("inspect_media open error: {e}"))?;
        let mut buf = Vec::new();
        use std::io::Read;
        f.by_ref()
            .take(524_288)
            .read_to_end(&mut buf)
            .map_err(|e| format!("inspect_media read error: {e}"))?;
        buf
    };

    if data.len() < 12 {
        return Err("inspect_media: file too small".into());
    }
    Ok(parse_mp4_probe(&data))
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn parse_mp4_probe(data: &[u8]) -> MediaTrackInfo {
    let mut info = MediaTrackInfo::default();

    // Video codec
    if find_bytes(data, b"dvh1").is_some()
        || find_bytes(data, b"dvhe").is_some()
        || find_bytes(data, b"hvc1").is_some()
        || find_bytes(data, b"hev1").is_some()
    {
        info.video_codec = Some("HEVC".into());
    } else if find_bytes(data, b"avc1").is_some() || find_bytes(data, b"avc3").is_some() {
        info.video_codec = Some("H.264".into());
    } else if find_bytes(data, b"av01").is_some() {
        info.video_codec = Some("AV1".into());
    } else if find_bytes(data, b"vp09").is_some() {
        info.video_codec = Some("VP9".into());
    }

    // Audio codec & Atmos (dec3 JOC flag or ec-3)
    if let Some(pos) = find_bytes(data, b"dec3") {
        info.audio_codec = Some("E-AC-3".into());
        // Check Dolby Atmos complexity_index / JOC flag in dec3 box payload
        let box_end = if pos >= 4 {
            let sz = u32::from_be_bytes([
                data[pos - 4],
                data[pos - 3],
                data[pos - 2],
                data[pos - 1],
            ]) as usize;
            if sz >= 8 {
                (pos - 4).saturating_add(sz).min(data.len())
            } else {
                0
            }
        } else {
            (pos + 16).min(data.len())
        };
        if box_end >= pos + 4 {
            let payload = &data[pos + 4..box_end];
            // JOC (Dolby Atmos) sets flag_ec3_extension_type_a (bit 0 of byte 5 in 7+ byte dec3 payload)
            if payload.len() >= 7 && (payload[5] & 0x01) != 0 && payload[6] > 0 {
                info.dolby_atmos = true;
            }
        }
    } else if find_bytes(data, b"ec-3").is_some() {
        info.audio_codec = Some("E-AC-3".into());
    } else if find_bytes(data, b"ac-3").is_some() {
        info.audio_codec = Some("AC-3".into());
    } else if find_bytes(data, b"mp4a").is_some() {
        info.audio_codec = Some("AAC".into());
    } else if find_bytes(data, b"Opus").is_some() {
        info.audio_codec = Some("Opus".into());
    } else if find_bytes(data, b"fLaC").is_some() {
        info.audio_codec = Some("FLAC".into());
    }

    // Dynamic range: Dolby Vision > HDR10 (PQ = transfer 16) > HLG (transfer 18)
    if find_bytes(data, b"dvcC").is_some()
        || find_bytes(data, b"dvvC").is_some()
        || find_bytes(data, b"dvh1").is_some()
        || find_bytes(data, b"dvhe").is_some()
    {
        info.dynamic_range = DynamicRange::DolbyVision;
    } else if let Some(pos) = find_bytes(data, b"nclx") {
        if pos + 10 <= data.len() {
            let transfer = u16::from_be_bytes([data[pos + 6], data[pos + 7]]);
            info.dynamic_range = match transfer {
                16 => DynamicRange::Hdr10,
                18 => DynamicRange::Hlg,
                _ => DynamicRange::Sdr,
            };
        }
    }

    // Video dimensions from visual sample entry (skip ftyp compatible-brand occurrences)
    for tag in [
        &b"avc1"[..],
        &b"hvc1"[..],
        &b"hev1"[..],
        &b"dvh1"[..],
        &b"dvhe"[..],
        &b"av01"[..],
        &b"vp09"[..],
    ] {
        let mut search_from = 24usize.min(data.len());
        while search_from + 32 <= data.len() {
            let Some(rel) = find_bytes(&data[search_from..], tag) else {
                break;
            };
            let pos = search_from + rel;
            if pos + 32 <= data.len() {
                let data_ref = u16::from_be_bytes([data[pos + 10], data[pos + 11]]);
                let w = u16::from_be_bytes([data[pos + 28], data[pos + 29]]) as u32;
                let h = u16::from_be_bytes([data[pos + 30], data[pos + 31]]) as u32;
                if data_ref == 1 && (16..=8192).contains(&w) && (16..=4320).contains(&h) {
                    info.width = w;
                    info.height = h;
                    break;
                }
            }
            search_from = pos + 4;
        }
        if info.width > 0 {
            break;
        }
    }

    info
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_mp4_probe_corrupt_dec3_box_no_panic() {
        let info = parse_mp4_probe(b"\x00\x00\x00\x01dec3\x00\x00\x00\x00\x00\x00\x00\x00");
        assert_eq!(info.audio_codec.as_deref(), Some("E-AC-3"));
        assert!(!info.dolby_atmos);

        let short = parse_mp4_probe(b"dec3");
        assert_eq!(short.audio_codec.as_deref(), Some("E-AC-3"));
        assert!(!short.dolby_atmos);

        // Valid dec3 box (size 15 = 8 header + 7 payload) with JOC Atmos flag set.
        let atmos = parse_mp4_probe(b"\x00\x00\x00\x0fdec3\x00\x00\x00\x00\x00\x01\x01");
        assert_eq!(atmos.audio_codec.as_deref(), Some("E-AC-3"));
        assert!(atmos.dolby_atmos);
    }

    #[test]
    fn test_cplayer_audio_init_error_does_not_trigger_video_error() {
        assert!(is_audio_only_error_log(
            "cplayer",
            "Could not open/initialize audio device -> no sound."
        ));
        assert!(is_audio_only_error_log("ao/alsa", "device busy"));
        assert!(!is_audio_only_error_log(
            "vo/gpu",
            "Failed initializing video output"
        ));
        assert!(!is_audio_only_error_log(
            "cplayer",
            "Failed to open video decoder"
        ));
    }
}

