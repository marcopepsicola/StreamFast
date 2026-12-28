use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::ptr::null_mut;

use crate::player::MediaPlayer;
use crate::types::{
    CodecCapabilities, DynamicRange, MediaTrackInfo, PlaybackState, PlayerStatus, VideoFrame,
};

const RTLD_LAZY: c_int = 1;
const RTLD_GLOBAL: c_int = 0x100;

const GST_STATE_NULL: c_int = 1;
const GST_STATE_PAUSED: c_int = 3;
const GST_STATE_PLAYING: c_int = 4;

const GST_STATE_CHANGE_FAILURE: c_int = 0;

const GST_FORMAT_TIME: c_int = 3;
const GST_SEEK_FLAG_FLUSH: c_int = 1 << 0;
const GST_SEEK_FLAG_KEY_UNIT: c_int = 1 << 2;

const GST_MESSAGE_EOS: u32 = 1 << 0;
const GST_MESSAGE_ERROR: u32 = 1 << 1;
const GST_MAP_READ: c_int = 1;

#[repr(C)]
struct GError {
    domain: u32,
    code: c_int,
    message: *mut c_char,
}

#[repr(C)]
struct GstMapInfo {
    memory: *mut c_void,
    flags: c_int,
    data: *mut u8,
    size: usize,
    maxsize: usize,
    user_data: [*mut c_void; 4],
    _gst_reserved: [*mut c_void; 4],
}

impl Default for GstMapInfo {
    fn default() -> Self {
        Self {
            memory: null_mut(),
            flags: 0,
            data: null_mut(),
            size: 0,
            maxsize: 0,
            user_data: [null_mut(); 4],
            _gst_reserved: [null_mut(); 4],
        }
    }
}

extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> c_int;
}

type FnGstInitCheck = unsafe extern "C" fn(*mut c_int, *mut *mut *mut c_char, *mut *mut GError) -> c_int;
type FnGstElementFactoryFind = unsafe extern "C" fn(*const c_char) -> *mut c_void;
type FnGstElementFactoryMake = unsafe extern "C" fn(*const c_char, *const c_char) -> *mut c_void;
type FnGstElementSetState = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type FnGstElementGetState = unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int, u64) -> c_int;
type FnGstElementQueryPosition = unsafe extern "C" fn(*mut c_void, c_int, *mut i64) -> c_int;
type FnGstElementQueryDuration = unsafe extern "C" fn(*mut c_void, c_int, *mut i64) -> c_int;
type FnGstElementSeekSimple = unsafe extern "C" fn(*mut c_void, c_int, c_int, i64) -> c_int;
type FnGstObjectUnref = unsafe extern "C" fn(*mut c_void);
type FnGstElementGetBus = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type FnGstBusPopFiltered = unsafe extern "C" fn(*mut c_void, u32) -> *mut c_void;
type FnGstMessageParseError = unsafe extern "C" fn(*mut c_void, *mut *mut GError, *mut *mut c_char);
type FnGstMiniObjectUnref = unsafe extern "C" fn(*mut c_void);
type FnGstCapsFromString = unsafe extern "C" fn(*const c_char) -> *mut c_void;
type FnGstCapsUnref = unsafe extern "C" fn(*mut c_void);
type FnGstCapsGetStructure = unsafe extern "C" fn(*const c_void, u32) -> *const c_void;
type FnGstStructureGetName = unsafe extern "C" fn(*const c_void) -> *const c_char;
type FnGstStructureGetString = unsafe extern "C" fn(*const c_void, *const c_char) -> *const c_char;
type FnGstStructureGetInt = unsafe extern "C" fn(*const c_void, *const c_char, *mut c_int) -> c_int;
type FnGstPadGetCurrentCaps = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type FnGstSampleGetBuffer = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type FnGstSampleGetCaps = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type FnGstBufferMap = unsafe extern "C" fn(*mut c_void, *mut GstMapInfo, c_int) -> c_int;
type FnGstBufferUnmap = unsafe extern "C" fn(*mut c_void, *mut GstMapInfo);
type FnGObjectSetPtr = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_void, ...);
type FnGObjectSetBool = unsafe extern "C" fn(*mut c_void, *const c_char, c_int, ...);
type FnGSignalEmitGetPad = unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut *mut c_void, ...);
type FnGErrorFree = unsafe extern "C" fn(*mut GError);
type FnGFree = unsafe extern "C" fn(*mut c_void);
type FnGstAppSinkTryPullSample = unsafe extern "C" fn(*mut c_void, u64) -> *mut c_void;

struct LibHandles {
    lib_gst: *mut c_void,
    lib_gobj: *mut c_void,
    lib_glib: *mut c_void,
    lib_app: *mut c_void,
}

impl Drop for LibHandles {
    fn drop(&mut self) {
        unsafe {
            if !self.lib_app.is_null() {
                dlclose(self.lib_app);
            }
            if !self.lib_glib.is_null() {
                dlclose(self.lib_glib);
            }
            if !self.lib_gobj.is_null() {
                dlclose(self.lib_gobj);
            }
            if !self.lib_gst.is_null() {
                dlclose(self.lib_gst);
            }
        }
    }
}

struct GstApi {
    _libs: LibHandles,
    gst_element_factory_find: FnGstElementFactoryFind,
    gst_element_factory_make: FnGstElementFactoryMake,
    gst_element_set_state: FnGstElementSetState,
    gst_element_get_state: FnGstElementGetState,
    gst_element_query_position: FnGstElementQueryPosition,
    gst_element_query_duration: FnGstElementQueryDuration,
    gst_element_seek_simple: FnGstElementSeekSimple,
    gst_object_unref: FnGstObjectUnref,
    gst_element_get_bus: Option<FnGstElementGetBus>,
    gst_bus_pop_filtered: Option<FnGstBusPopFiltered>,
    gst_message_parse_error: Option<FnGstMessageParseError>,
    gst_mini_object_unref: Option<FnGstMiniObjectUnref>,
    gst_caps_from_string: Option<FnGstCapsFromString>,
    gst_caps_unref: Option<FnGstCapsUnref>,
    gst_caps_get_structure: Option<FnGstCapsGetStructure>,
    gst_structure_get_name: Option<FnGstStructureGetName>,
    gst_structure_get_string: Option<FnGstStructureGetString>,
    gst_structure_get_int: Option<FnGstStructureGetInt>,
    gst_pad_get_current_caps: Option<FnGstPadGetCurrentCaps>,
    gst_sample_get_buffer: Option<FnGstSampleGetBuffer>,
    gst_sample_get_caps: Option<FnGstSampleGetCaps>,
    gst_buffer_map: Option<FnGstBufferMap>,
    gst_buffer_unmap: Option<FnGstBufferUnmap>,
    g_object_set_ptr: Option<FnGObjectSetPtr>,
    g_object_set_bool: Option<FnGObjectSetBool>,
    g_signal_emit_get_pad: Option<FnGSignalEmitGetPad>,
    g_error_free: Option<FnGErrorFree>,
    g_free: Option<FnGFree>,
    gst_app_sink_try_pull_sample: Option<FnGstAppSinkTryPullSample>,
}

unsafe impl Send for GstApi {}

unsafe fn sym<T: Copy>(handle: *mut c_void, name: &[u8]) -> Option<T> {
    if handle.is_null() {
        return None;
    }
    let ptr = dlsym(handle, name.as_ptr() as *const c_char);
    if ptr.is_null() {
        None
    } else {
        Some(std::mem::transmute_copy(&ptr))
    }
}

unsafe fn open_first(names: &[&[u8]]) -> *mut c_void {
    for &n in names {
        let h = dlopen(n.as_ptr() as *const c_char, RTLD_LAZY | RTLD_GLOBAL);
        if !h.is_null() {
            return h;
        }
    }
    null_mut()
}

impl GstApi {
    fn load() -> Result<Self, String> {
        unsafe {
            let lib_gst = open_first(&[b"libgstreamer-1.0.so.0\0", b"libgstreamer-1.0.so\0"]);
            if lib_gst.is_null() {
                return Err("Could not load libgstreamer-1.0.so.0".into());
            }
            let libs = LibHandles {
                lib_gst,
                lib_gobj: open_first(&[b"libgobject-2.0.so.0\0", b"libgobject-2.0.so\0"]),
                lib_glib: open_first(&[b"libglib-2.0.so.0\0", b"libglib-2.0.so\0"]),
                lib_app: open_first(&[b"libgstapp-1.0.so.0\0", b"libgstapp-1.0.so\0"]),
            };

            let Some(gst_init_check) = sym::<FnGstInitCheck>(libs.lib_gst, b"gst_init_check\0")
            else {
                return Err("Missing gst_init_check".into());
            };
            let Some(gst_element_factory_find) =
                sym::<FnGstElementFactoryFind>(libs.lib_gst, b"gst_element_factory_find\0")
            else {
                return Err("Missing gst_element_factory_find".into());
            };
            let Some(gst_element_factory_make) =
                sym::<FnGstElementFactoryMake>(libs.lib_gst, b"gst_element_factory_make\0")
            else {
                return Err("Missing gst_element_factory_make".into());
            };
            let Some(gst_element_set_state) =
                sym::<FnGstElementSetState>(libs.lib_gst, b"gst_element_set_state\0")
            else {
                return Err("Missing gst_element_set_state".into());
            };
            let Some(gst_element_get_state) =
                sym::<FnGstElementGetState>(libs.lib_gst, b"gst_element_get_state\0")
            else {
                return Err("Missing gst_element_get_state".into());
            };
            let Some(gst_element_query_position) =
                sym::<FnGstElementQueryPosition>(libs.lib_gst, b"gst_element_query_position\0")
            else {
                return Err("Missing gst_element_query_position".into());
            };
            let Some(gst_element_query_duration) =
                sym::<FnGstElementQueryDuration>(libs.lib_gst, b"gst_element_query_duration\0")
            else {
                return Err("Missing gst_element_query_duration".into());
            };
            let Some(gst_element_seek_simple) =
                sym::<FnGstElementSeekSimple>(libs.lib_gst, b"gst_element_seek_simple\0")
            else {
                return Err("Missing gst_element_seek_simple".into());
            };
            let Some(gst_object_unref) =
                sym::<FnGstObjectUnref>(libs.lib_gst, b"gst_object_unref\0")
            else {
                return Err("Missing gst_object_unref".into());
            };

            let mut err: *mut GError = null_mut();
            let ok = gst_init_check(null_mut(), null_mut(), &mut err);
            if ok == 0 {
                let msg = if !err.is_null() && !(*err).message.is_null() {
                    CStr::from_ptr((*err).message).to_string_lossy().into_owned()
                } else {
                    "gst_init_check failed".into()
                };
                if let Some(free_err) = sym::<FnGErrorFree>(libs.lib_glib, b"g_error_free\0") {
                    if !err.is_null() {
                        free_err(err);
                    }
                }
                return Err(msg);
            }

            let gobj_h = if !libs.lib_gobj.is_null() {
                libs.lib_gobj
            } else {
                libs.lib_gst
            };
            let glib_h = if !libs.lib_glib.is_null() {
                libs.lib_glib
            } else {
                libs.lib_gst
            };

            Ok(Self {
                gst_element_factory_find,
                gst_element_factory_make,
                gst_element_set_state,
                gst_element_get_state,
                gst_element_query_position,
                gst_element_query_duration,
                gst_element_seek_simple,
                gst_object_unref,
                gst_element_get_bus: sym(libs.lib_gst, b"gst_element_get_bus\0"),
                gst_bus_pop_filtered: sym(libs.lib_gst, b"gst_bus_pop_filtered\0"),
                gst_message_parse_error: sym(libs.lib_gst, b"gst_message_parse_error\0"),
                gst_mini_object_unref: sym(libs.lib_gst, b"gst_mini_object_unref\0"),
                gst_caps_from_string: sym(libs.lib_gst, b"gst_caps_from_string\0"),
                gst_caps_unref: sym(libs.lib_gst, b"gst_caps_unref\0"),
                gst_caps_get_structure: sym(libs.lib_gst, b"gst_caps_get_structure\0"),
                gst_structure_get_name: sym(libs.lib_gst, b"gst_structure_get_name\0"),
                gst_structure_get_string: sym(libs.lib_gst, b"gst_structure_get_string\0"),
                gst_structure_get_int: sym(libs.lib_gst, b"gst_structure_get_int\0"),
                gst_pad_get_current_caps: sym(libs.lib_gst, b"gst_pad_get_current_caps\0"),
                gst_sample_get_buffer: sym(libs.lib_gst, b"gst_sample_get_buffer\0"),
                gst_sample_get_caps: sym(libs.lib_gst, b"gst_sample_get_caps\0"),
                gst_buffer_map: sym(libs.lib_gst, b"gst_buffer_map\0"),
                gst_buffer_unmap: sym(libs.lib_gst, b"gst_buffer_unmap\0"),
                g_object_set_ptr: sym(gobj_h, b"g_object_set\0"),
                g_object_set_bool: sym(gobj_h, b"g_object_set\0"),
                g_signal_emit_get_pad: sym(gobj_h, b"g_signal_emit_by_name\0"),
                g_error_free: sym(glib_h, b"g_error_free\0"),
                g_free: sym(glib_h, b"g_free\0"),
                gst_app_sink_try_pull_sample: sym(libs.lib_app, b"gst_app_sink_try_pull_sample\0"),
                _libs: libs,
            })
        }
    }

    fn has_factory(&self, name: &str) -> bool {
        let Ok(c) = CString::new(name) else {
            return false;
        };
        unsafe {
            let f = (self.gst_element_factory_find)(c.as_ptr());
            if f.is_null() {
                false
            } else {
                (self.gst_object_unref)(f);
                true
            }
        }
    }

    fn has_any(&self, names: &[&str]) -> bool {
        names.iter().any(|n| self.has_factory(n))
    }

    fn pop_bus_error(&self, element: *mut c_void) -> Option<String> {
        let (Some(get_bus), Some(pop), Some(parse_err), Some(unref_msg)) = (
            self.gst_element_get_bus,
            self.gst_bus_pop_filtered,
            self.gst_message_parse_error,
            self.gst_mini_object_unref,
        ) else {
            return None;
        };
        unsafe {
            let bus = get_bus(element);
            if bus.is_null() {
                return None;
            }
            let mut found = None;
            loop {
                let msg = pop(bus, GST_MESSAGE_ERROR);
                if msg.is_null() {
                    break;
                }
                let mut gerr: *mut GError = null_mut();
                let mut dbg: *mut c_char = null_mut();
                parse_err(msg, &mut gerr, &mut dbg);
                if !gerr.is_null() {
                    let text = if !(*gerr).message.is_null() {
                        CStr::from_ptr((*gerr).message).to_string_lossy().into_owned()
                    } else {
                        "GStreamer playback error".into()
                    };
                    if found.is_none() {
                        found = Some(text);
                    }
                    if let Some(free_err) = self.g_error_free {
                        free_err(gerr);
                    }
                }
                if !dbg.is_null() {
                    if let Some(free_fn) = self.g_free {
                        free_fn(dbg as *mut c_void);
                    }
                }
                unref_msg(msg);
            }
            (self.gst_object_unref)(bus);
            found
        }
    }

    fn pop_bus_eos(&self, element: *mut c_void) -> bool {
        let (Some(get_bus), Some(pop), Some(unref_msg)) = (
            self.gst_element_get_bus,
            self.gst_bus_pop_filtered,
            self.gst_mini_object_unref,
        ) else {
            return false;
        };
        unsafe {
            let bus = get_bus(element);
            if bus.is_null() {
                return false;
            }
            let mut eos = false;
            loop {
                let msg = pop(bus, GST_MESSAGE_EOS);
                if msg.is_null() {
                    break;
                }
                eos = true;
                unref_msg(msg);
            }
            (self.gst_object_unref)(bus);
            eos
        }
    }

    fn read_playbin_tracks(&self, pb: *mut c_void) -> MediaTrackInfo {
        let mut info = MediaTrackInfo::default();
        let (
            Some(emit_pad),
            Some(pad_caps),
            Some(caps_struct),
            Some(caps_unref),
            Some(struct_name),
            Some(struct_int),
            Some(struct_str),
        ) = (
            self.g_signal_emit_get_pad,
            self.gst_pad_get_current_caps,
            self.gst_caps_get_structure,
            self.gst_caps_unref,
            self.gst_structure_get_name,
            self.gst_structure_get_int,
            self.gst_structure_get_string,
        )
        else {
            return info;
        };

        unsafe {
            let mut vpad: *mut c_void = null_mut();
            emit_pad(pb, b"get-video-pad\0".as_ptr() as *const c_char, 0, &mut vpad);
            if !vpad.is_null() {
                let caps = pad_caps(vpad);
                if !caps.is_null() {
                    let s = caps_struct(caps, 0);
                    if !s.is_null() {
                        let mut w: c_int = 0;
                        let mut h: c_int = 0;
                        let _ = struct_int(s, b"width\0".as_ptr() as *const c_char, &mut w);
                        let _ = struct_int(s, b"height\0".as_ptr() as *const c_char, &mut h);
                        if w > 0 && h > 0 {
                            info.width = w as u32;
                            info.height = h as u32;
                        }
                        let name_ptr = struct_name(s);
                        if !name_ptr.is_null() {
                            info.video_codec =
                                Some(CStr::from_ptr(name_ptr).to_string_lossy().into_owned());
                        }
                        let color_ptr =
                            struct_str(s, b"colorimetry\0".as_ptr() as *const c_char);
                        if !color_ptr.is_null() {
                            let color = CStr::from_ptr(color_ptr).to_string_lossy();
                            if color.contains("smpte2084") || color.contains("bt2100-pq") {
                                info.dynamic_range = DynamicRange::Hdr10;
                            } else if color.contains("arib-std-b67") || color.contains("bt2100-hlg") {
                                info.dynamic_range = DynamicRange::Hlg;
                            }
                        }
                    }
                    caps_unref(caps);
                }
                (self.gst_object_unref)(vpad);
            }

            let mut apad: *mut c_void = null_mut();
            emit_pad(pb, b"get-audio-pad\0".as_ptr() as *const c_char, 0, &mut apad);
            if !apad.is_null() {
                let caps = pad_caps(apad);
                if !caps.is_null() {
                    let s = caps_struct(caps, 0);
                    if !s.is_null() {
                        let name_ptr = struct_name(s);
                        if !name_ptr.is_null() {
                            info.audio_codec =
                                Some(CStr::from_ptr(name_ptr).to_string_lossy().into_owned());
                        }
                    }
                    caps_unref(caps);
                }
                (self.gst_object_unref)(apad);
            }
        }
        info
    }
}

fn to_uri(url_or_path: &str) -> Result<String, String> {
    if url_or_path.starts_with("http://") || url_or_path.starts_with("https://") {
        return Ok(url_or_path.to_string());
    }
    if let Some(p) = url_or_path.strip_prefix("file://") {
        if !std::path::Path::new(p).exists() {
            return Err(format!("File not found: {p}"));
        }
        return Ok(url_or_path.to_string());
    }
    let path = std::path::Path::new(url_or_path);
    if !path.exists() {
        return Err(format!("File not found: {url_or_path}"));
    }
    if url_or_path.starts_with('/') {
        Ok(format!("file://{url_or_path}"))
    } else {
        let abs = std::env::current_dir()
            .map(|d| d.join(url_or_path))
            .unwrap_or_else(|_| path.to_path_buf());
        Ok(format!("file://{}", abs.display()))
    }
}

pub struct LinuxPlayer {
    api: Option<GstApi>,
    caps: CodecCapabilities,
    playbin: *mut c_void,
    appsink: *mut c_void,
    opened: bool,
    pending_play: bool,
    ended: bool,
    last_error: Option<String>,
    tracks: MediaTrackInfo,
}

unsafe impl Send for LinuxPlayer {}

impl LinuxPlayer {
    pub fn new() -> Self {
        match GstApi::load() {
            Ok(api) => {
                let has_playbin = api.has_factory("playbin");
                let hw_h264 = api.has_any(&["vaapih264dec", "vah264dec", "nvh264dec"]);
                let hw_hevc = api.has_any(&["vaapihevcdec", "vahevcdec", "nvh265dec"]);
                let hw_av1 = api.has_any(&["vaapiav1dec", "vaav1dec", "nvav1dec"]);
                let hw_vp9 = api.has_any(&["vaapivp9dec", "vavp9dec", "nvvp9dec"]);

                let h264 = hw_h264 || api.has_any(&["avdec_h264", "openh264dec"]);
                let hevc = hw_hevc || api.has_factory("avdec_h265");
                let av1 = hw_av1 || api.has_any(&["dav1ddec", "av1dec", "avdec_av1"]);
                let vp9 = hw_vp9 || api.has_any(&["vp9dec", "avdec_vp9"]);

                let aac = api.has_any(&["faad", "avdec_aac"]);
                let opus = api.has_any(&["opusdec", "avdec_opus"]);
                let flac = api.has_any(&["flacdec", "avdec_flac"]);
                let ac3 = api.has_any(&["a52dec", "avdec_ac3"]);
                let eac3 = api.has_factory("avdec_eac3");

                let caps = CodecCapabilities {
                    backend_name: "linux-gstreamer",
                    h264,
                    hevc,
                    av1,
                    vp9,
                    aac,
                    opus,
                    flac,
                    dolby_digital_ac3: ac3,
                    dolby_digital_plus_eac3: eac3,
                    hdr10: hevc,
                    hlg: hevc,
                    dolby_vision: false,
                    dolby_atmos: eac3,
                    hdr_display_eligible: false,
                    hardware_accelerated: hw_h264 || hw_hevc || hw_av1 || hw_vp9,
                    details: vec![
                        format!("GStreamer playbin={has_playbin} H264={h264} HEVC={hevc} AV1={av1} VP9={vp9}"),
                        format!("GStreamer Audio: AAC={aac} Opus={opus} FLAC={flac} AC3={ac3} EAC3={eac3}"),
                    ],
                };

                Self {
                    api: Some(api),
                    caps,
                    playbin: null_mut(),
                    appsink: null_mut(),
                    opened: false,
                    pending_play: false,
                    ended: false,
                    last_error: None,
                    tracks: MediaTrackInfo::default(),
                }
            }
            Err(err) => Self {
                api: None,
                caps: CodecCapabilities {
                    backend_name: "linux-gstreamer-unavailable",
                    details: vec![err],
                    ..Default::default()
                },
                playbin: null_mut(),
                appsink: null_mut(),
                opened: false,
                pending_play: false,
                ended: false,
                last_error: None,
                tracks: MediaTrackInfo::default(),
            },
        }
    }

    fn drain_bus(&mut self) {
        let Some(api) = &self.api else { return };
        if self.playbin.is_null() {
            return;
        }
        if let Some(err) = api.pop_bus_error(self.playbin) {
            self.last_error = Some(err);
            self.pending_play = false;
        }
        if api.pop_bus_eos(self.playbin) {
            self.ended = true;
            self.pending_play = false;
        }
    }
}

impl Default for LinuxPlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for LinuxPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

impl MediaPlayer for LinuxPlayer {
    fn capabilities(&self) -> &CodecCapabilities {
        &self.caps
    }

    fn inspect_media(&self, url_or_path: &str) -> Result<MediaTrackInfo, String> {
        let Some(api) = &self.api else {
            return Err("GStreamer (libgstreamer-1.0.so.0) not available".into());
        };
        let uri_str = to_uri(url_or_path)?;
        let uri = CString::new(uri_str).map_err(|_| "Invalid NUL in URI")?;
        unsafe {
            let pb = (api.gst_element_factory_make)(
                b"playbin\0".as_ptr() as *const c_char,
                b"sf_probe\0".as_ptr() as *const c_char,
            );
            if pb.is_null() {
                return Err("Failed to create GStreamer playbin".into());
            }
            if let Some(set_ptr) = api.g_object_set_ptr {
                set_ptr(
                    pb,
                    b"uri\0".as_ptr() as *const c_char,
                    uri.as_ptr() as *const c_void,
                    null_mut::<c_void>(),
                );
            }
            let set_ret = (api.gst_element_set_state)(pb, GST_STATE_PAUSED);
            if set_ret == GST_STATE_CHANGE_FAILURE {
                let err_msg = api
                    .pop_bus_error(pb)
                    .unwrap_or_else(|| "GStreamer failed to preroll media".into());
                let _ = (api.gst_element_set_state)(pb, GST_STATE_NULL);
                (api.gst_object_unref)(pb);
                return Err(err_msg);
            }
            let mut cur: c_int = 0;
            let mut pend: c_int = 0;
            let get_ret = (api.gst_element_get_state)(pb, &mut cur, &mut pend, 3_000_000_000);
            if let Some(err_msg) = api.pop_bus_error(pb) {
                let _ = (api.gst_element_set_state)(pb, GST_STATE_NULL);
                (api.gst_object_unref)(pb);
                return Err(err_msg);
            }
            if get_ret == GST_STATE_CHANGE_FAILURE {
                let _ = (api.gst_element_set_state)(pb, GST_STATE_NULL);
                (api.gst_object_unref)(pb);
                return Err("GStreamer failed to reach PAUSED state during inspect".into());
            }
            let info = api.read_playbin_tracks(pb);
            let _ = (api.gst_element_set_state)(pb, GST_STATE_NULL);
            (api.gst_object_unref)(pb);
            Ok(info)
        }
    }

    fn open(&mut self, url_or_path: &str) -> Result<(), String> {
        self.stop();
        let Some(api) = &self.api else {
            return Err("GStreamer (libgstreamer-1.0.so.0) not available".into());
        };
        let uri_str = to_uri(url_or_path)?;
        let uri = CString::new(uri_str).map_err(|_| "Invalid NUL in URI")?;

        unsafe {
            let pb = (api.gst_element_factory_make)(
                b"playbin\0".as_ptr() as *const c_char,
                b"sf_playbin\0".as_ptr() as *const c_char,
            );
            if pb.is_null() {
                return Err("Failed to create GStreamer playbin".into());
            }
            if let Some(set_ptr) = api.g_object_set_ptr {
                set_ptr(
                    pb,
                    b"uri\0".as_ptr() as *const c_char,
                    uri.as_ptr() as *const c_void,
                    null_mut::<c_void>(),
                );
            }

            let mut sink: *mut c_void = null_mut();
            if api.gst_app_sink_try_pull_sample.is_some() && api.g_object_set_ptr.is_some() {
                sink = (api.gst_element_factory_make)(
                    b"appsink\0".as_ptr() as *const c_char,
                    b"sf_appsink\0".as_ptr() as *const c_char,
                );
                if !sink.is_null() {
                    if let (Some(caps_from_str), Some(caps_unref), Some(set_ptr), Some(set_bool)) = (
                        api.gst_caps_from_string,
                        api.gst_caps_unref,
                        api.g_object_set_ptr,
                        api.g_object_set_bool,
                    ) {
                        let caps =
                            caps_from_str(b"video/x-raw,format=RGBA\0".as_ptr() as *const c_char);
                        if !caps.is_null() {
                            set_ptr(
                                sink,
                                b"caps\0".as_ptr() as *const c_char,
                                caps,
                                null_mut::<c_void>(),
                            );
                            caps_unref(caps);
                        }
                        set_bool(sink, b"sync\0".as_ptr() as *const c_char, 1, null_mut::<c_void>());
                        set_bool(sink, b"drop\0".as_ptr() as *const c_char, 1, null_mut::<c_void>());
                        set_bool(
                            sink,
                            b"max-buffers\0".as_ptr() as *const c_char,
                            2,
                            null_mut::<c_void>(),
                        );
                    }
                    if let Some(set_ptr) = api.g_object_set_ptr {
                        set_ptr(
                            pb,
                            b"video-sink\0".as_ptr() as *const c_char,
                            sink,
                            null_mut::<c_void>(),
                        );
                    }
                }
            }

            let ret = (api.gst_element_set_state)(pb, GST_STATE_PAUSED);
            if ret == GST_STATE_CHANGE_FAILURE {
                (api.gst_object_unref)(pb);
                return Err("GStreamer playbin failed to enter PAUSED".into());
            }

            self.playbin = pb;
            self.appsink = sink;
            self.opened = true;
            self.pending_play = false;
            self.ended = false;
            self.last_error = None;
            self.tracks = MediaTrackInfo::default();
        }
        Ok(())
    }

    fn play(&mut self) -> Result<(), String> {
        let Some(api) = &self.api else {
            return Err("GStreamer not available".into());
        };
        if !self.opened || self.playbin.is_null() {
            return Err("No media opened".into());
        }
        let ret = unsafe { (api.gst_element_set_state)(self.playbin, GST_STATE_PLAYING) };
        if ret == GST_STATE_CHANGE_FAILURE {
            return Err("GStreamer failed to transition to PLAYING".into());
        }
        self.pending_play = true;
        self.ended = false;
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        let Some(api) = &self.api else {
            return Err("GStreamer not available".into());
        };
        if !self.opened || self.playbin.is_null() {
            return Err("No media opened".into());
        }
        let ret = unsafe { (api.gst_element_set_state)(self.playbin, GST_STATE_PAUSED) };
        if ret == GST_STATE_CHANGE_FAILURE {
            return Err("GStreamer failed to transition to PAUSED".into());
        }
        self.pending_play = false;
        Ok(())
    }

    fn seek(&mut self, position_secs: f64) -> Result<(), String> {
        if !position_secs.is_finite() {
            return Err("Seek position must be finite".into());
        }
        let Some(api) = &self.api else {
            return Err("GStreamer not available".into());
        };
        if !self.opened || self.playbin.is_null() {
            return Err("No media opened".into());
        }
        let ns = (position_secs.max(0.0) * 1_000_000_000.0) as i64;
        let ok = unsafe {
            (api.gst_element_seek_simple)(
                self.playbin,
                GST_FORMAT_TIME,
                GST_SEEK_FLAG_FLUSH | GST_SEEK_FLAG_KEY_UNIT,
                ns,
            )
        };
        if ok == 0 {
            return Err("GStreamer seek failed".into());
        }
        self.ended = false;
        Ok(())
    }

    fn stop(&mut self) {
        if let Some(api) = &self.api {
            if !self.playbin.is_null() {
                unsafe {
                    let _ = (api.gst_element_set_state)(self.playbin, GST_STATE_NULL);
                    (api.gst_object_unref)(self.playbin);
                }
            }
        }
        self.playbin = null_mut();
        self.appsink = null_mut();
        self.opened = false;
        self.pending_play = false;
        self.ended = false;
        self.last_error = None;
    }

    fn status(&mut self) -> PlayerStatus {
        self.drain_bus();
        let Some(api) = &self.api else {
            return PlayerStatus::default();
        };
        if !self.opened || self.playbin.is_null() {
            return PlayerStatus::default();
        }
        if let Some(err) = &self.last_error {
            return PlayerStatus {
                state: PlaybackState::Error(err.clone()),
                tracks: self.tracks.clone(),
                ..Default::default()
            };
        }

        let mut cur_state: c_int = 0;
        let mut pend_state: c_int = 0;
        let mut pos_ns: i64 = 0;
        let mut dur_ns: i64 = 0;
        unsafe {
            let _ = (api.gst_element_get_state)(self.playbin, &mut cur_state, &mut pend_state, 0);
            let _ = (api.gst_element_query_position)(self.playbin, GST_FORMAT_TIME, &mut pos_ns);
            let _ = (api.gst_element_query_duration)(self.playbin, GST_FORMAT_TIME, &mut dur_ns);
        }

        if (cur_state == GST_STATE_PAUSED || cur_state == GST_STATE_PLAYING)
            && self.tracks.video_codec.is_none()
            && self.tracks.audio_codec.is_none()
        {
            self.tracks = api.read_playbin_tracks(self.playbin);
        }

        let state = if self.ended {
            PlaybackState::Ended
        } else if cur_state == GST_STATE_PLAYING || self.pending_play {
            PlaybackState::Playing
        } else if cur_state == GST_STATE_PAUSED {
            PlaybackState::Paused
        } else {
            PlaybackState::Loading
        };

        PlayerStatus {
            state,
            position_secs: (pos_ns.max(0) as f64) / 1e9,
            duration_secs: (dur_ns.max(0) as f64) / 1e9,
            tracks: self.tracks.clone(),
        }
    }

    fn poll_video_frame(&mut self) -> Option<VideoFrame> {
        let api = self.api.as_ref()?;
        if !self.opened || self.appsink.is_null() {
            return None;
        }
        let pull = api.gst_app_sink_try_pull_sample?;
        let get_buf = api.gst_sample_get_buffer?;
        let get_caps = api.gst_sample_get_caps?;
        let get_struct = api.gst_caps_get_structure?;
        let get_int = api.gst_structure_get_int?;
        let buf_map = api.gst_buffer_map?;
        let buf_unmap = api.gst_buffer_unmap?;
        let unref = api.gst_mini_object_unref?;

        unsafe {
            let sample = pull(self.appsink, 0);
            if sample.is_null() {
                return None;
            }
            let caps = get_caps(sample);
            let buf = get_buf(sample);
            let mut w: c_int = 0;
            let mut h: c_int = 0;
            if !caps.is_null() {
                let s = get_struct(caps, 0);
                if !s.is_null() {
                    let _ = get_int(s, b"width\0".as_ptr() as *const c_char, &mut w);
                    let _ = get_int(s, b"height\0".as_ptr() as *const c_char, &mut h);
                }
            }
            let mut frame = None;
            if w > 0 && h > 0 && !buf.is_null() {
                let mut map = GstMapInfo::default();
                if buf_map(buf, &mut map, GST_MAP_READ) != 0 {
                    let expected = w as usize * h as usize * 4;
                    if !map.data.is_null() && map.size >= expected {
                        let rgba = std::slice::from_raw_parts(map.data, expected).to_vec();
                        frame = Some(VideoFrame {
                            width: w as u32,
                            height: h as u32,
                            rgba,
                        });
                    }
                    buf_unmap(buf, &mut map);
                }
            }
            unref(sample);
            frame
        }
    }
}
