use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::core::{Interface, IUnknown, IUnknown_Vtbl, BSTR, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::{BOOL, E_NOINTERFACE, HMODULE, RECT, S_OK};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BIND_RENDER_TARGET,
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
};
use windows::Win32::Media::MediaFoundation::{
    CLSID_MFMediaEngineClassFactory, IMFActivate, IMFAttributes, IMFDXGIDeviceManager,
    IMFMediaEngine, IMFMediaEngineClassFactory, IMFMediaEngineNotify, IMFMediaEngineNotify_Vtbl,
    IMFMediaSource, IMFPresentationDescriptor, IMFSourceResolver, IMFStreamDescriptor,
    MFAudioFormat_AAC, MFAudioFormat_Dolby_AC3, MFAudioFormat_Dolby_DDPlus, MFAudioFormat_FLAC,
    MFAudioFormat_Opus, MFCreateAttributes, MFCreateDXGIDeviceManager, MFCreateSourceResolver,
    MFMediaType_Audio, MFMediaType_Video, MFShutdown, MFStartup, MFTEnumEx, MFVideoFormat_AV1,
    MFVideoFormat_H264, MFVideoFormat_HEVC, MFVideoFormat_VP90, MFVideoTransFunc_2084,
    MFVideoTransFunc_HLG, MFARGB, MFSTARTUP_LITE, MFT_CATEGORY_AUDIO_DECODER,
    MFT_CATEGORY_VIDEO_DECODER, MFT_ENUM_FLAG_ALL, MFT_ENUM_FLAG_HARDWARE,
    MFT_ENUM_FLAG_SORTANDFILTER, MFT_REGISTER_TYPE_INFO, MF_MEDIA_ENGINE_CALLBACK,
    MF_MEDIA_ENGINE_DXGI_MANAGER, MF_MEDIA_ENGINE_ERR_NOERROR, MF_MEDIA_ENGINE_EVENT_ENDED,
    MF_MEDIA_ENGINE_EVENT_ERROR, MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA,
    MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_MT_TRANSFER_FUNCTION, MF_OBJECT_MEDIASOURCE, MF_OBJECT_TYPE, MF_RESOLUTION_MEDIASOURCE,
    MF_VERSION,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};

use crate::player::MediaPlayer;
use crate::types::{
    CodecCapabilities, DynamicRange, MediaTrackInfo, PlaybackState, PlayerStatus, VideoFrame,
};

const MF_MEDIA_ENGINE_EVENT_CANPLAY: u32 = 12;
const DXGI_FORMAT_B8G8R8A8_UNORM: u32 = 87;
const D3D_DRIVER_TYPE_HARDWARE: i32 = 1;
const D3D_FEATURE_LEVEL_11_0: u32 = 0xb000;
const LOADING_TIMEOUT: Duration = Duration::from_secs(25);
const IID_ID3D10_MULTITHREAD: GUID = GUID::from_u128(0x9b7e4e00_342c_4106_a19f_4f2704f689f0);

unsafe fn enable_d3d11_multithread(device: &ID3D11Device) {
    type FnQueryInterface = unsafe extern "system" fn(
        *mut c_void,
        *const GUID,
        *mut *mut c_void,
    ) -> HRESULT;
    type FnSetMultithreadProtected = unsafe extern "system" fn(*mut c_void, BOOL) -> BOOL;
    type FnRelease = unsafe extern "system" fn(*mut c_void) -> u32;

    let raw = device.as_raw();
    let vtbl = *(raw as *const *const usize);
    let qi: FnQueryInterface = std::mem::transmute(*vtbl);
    let mut mt_ptr: *mut c_void = std::ptr::null_mut();
    if qi(raw, &IID_ID3D10_MULTITHREAD, &mut mt_ptr).is_ok() && !mt_ptr.is_null() {
        let mt_vtbl = *(mt_ptr as *const *const usize);
        // IUnknown: 0..2, Enter: 3, Leave: 4, SetMultithreadProtected: 5
        let set_mt: FnSetMultithreadProtected = std::mem::transmute(*mt_vtbl.add(5));
        let release: FnRelease = std::mem::transmute(*mt_vtbl.add(2));
        let _ = set_mt(mt_ptr, BOOL(1));
        let _ = release(mt_ptr);
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DxgiSampleDesc {
    count: u32,
    quality: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct D3D11Texture2DDesc {
    width: u32,
    height: u32,
    mip_levels: u32,
    array_size: u32,
    format: u32,
    sample_desc: DxgiSampleDesc,
    usage: i32,
    bind_flags: u32,
    cpu_access_flags: u32,
    misc_flags: u32,
}

#[link(name = "d3d11")]
extern "system" {
    fn D3D11CreateDevice(
        adapter: *mut c_void,
        driver_type: i32,
        software: HMODULE,
        flags: u32,
        feature_levels: *const u32,
        num_feature_levels: u32,
        sdk_version: u32,
        device: *mut Option<ID3D11Device>,
        feature_level: *mut u32,
        immediate_context: *mut Option<ID3D11DeviceContext>,
    ) -> HRESULT;
}

unsafe fn d3d11_create_texture_2d(
    device: &ID3D11Device,
    desc: &D3D11Texture2DDesc,
) -> Result<ID3D11Texture2D, HRESULT> {
    type FnCreateTex2D = unsafe extern "system" fn(
        *mut c_void,
        *const D3D11Texture2DDesc,
        *const c_void,
        *mut *mut c_void,
    ) -> HRESULT;
    let raw = device.as_raw();
    let vtbl = *(raw as *const *const usize);
    // ID3D11Device vtable: 0..2 IUnknown, 3 CreateBuffer, 4 CreateTexture1D, 5 CreateTexture2D
    let func: FnCreateTex2D = std::mem::transmute(*vtbl.add(5));
    let mut out: *mut c_void = std::ptr::null_mut();
    let hr = func(raw, desc as *const _, std::ptr::null(), &mut out);
    if hr.is_ok() && !out.is_null() {
        Ok(ID3D11Texture2D::from_raw(out))
    } else {
        Err(hr)
    }
}

unsafe fn resolver_create_object_from_url(
    resolver: &IMFSourceResolver,
    url: PCWSTR,
    flags: u32,
) -> Result<IUnknown, HRESULT> {
    type FnCreateObj = unsafe extern "system" fn(
        *mut c_void,
        PCWSTR,
        u32,
        *mut c_void,
        *mut MF_OBJECT_TYPE,
        *mut *mut c_void,
    ) -> HRESULT;
    let raw = resolver.as_raw();
    let vtbl = *(raw as *const *const usize);
    // IMFSourceResolver vtable: 0..2 IUnknown, 3 CreateObjectFromURL
    let func: FnCreateObj = std::mem::transmute(*vtbl.add(3));
    let mut obj_type = MF_OBJECT_MEDIASOURCE;
    let mut out: *mut c_void = std::ptr::null_mut();
    let hr = func(raw, url, flags, std::ptr::null_mut(), &mut obj_type, &mut out);
    if hr.is_ok() && !out.is_null() {
        Ok(IUnknown::from_raw(out))
    } else {
        Err(hr)
    }
}

#[derive(Default)]
struct NotifyState {
    can_play: AtomicBool,
    ended: AtomicBool,
    error_code: AtomicU32,
}

#[repr(C)]
struct MediaEngineNotify {
    vtable: *const IMFMediaEngineNotify_Vtbl,
    ref_count: AtomicU32,
    state: Arc<NotifyState>,
}

impl MediaEngineNotify {
    const VTABLE: IMFMediaEngineNotify_Vtbl = IMFMediaEngineNotify_Vtbl {
        base__: IUnknown_Vtbl {
            QueryInterface: Self::query_interface,
            AddRef: Self::add_ref,
            Release: Self::release,
        },
        EventNotify: Self::event_notify,
    };

    fn create(state: Arc<NotifyState>) -> IMFMediaEngineNotify {
        let boxed = Box::new(Self {
            vtable: &Self::VTABLE,
            ref_count: AtomicU32::new(1),
            state,
        });
        let raw = Box::into_raw(boxed) as *mut c_void;
        unsafe { IMFMediaEngineNotify::from_raw(raw) }
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        iid: *const GUID,
        interface: *mut *mut c_void,
    ) -> HRESULT {
        if iid.is_null() || interface.is_null() {
            return E_NOINTERFACE;
        }
        let iid = *iid;
        if iid == IUnknown::IID || iid == IMFMediaEngineNotify::IID {
            *interface = this;
            Self::add_ref(this);
            S_OK
        } else {
            *interface = std::ptr::null_mut();
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        let me = &*(this as *const Self);
        me.ref_count.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        let me = &*(this as *const Self);
        let prev = me.ref_count.fetch_sub(1, Ordering::Release);
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            drop(Box::from_raw(this as *mut Self));
        }
        prev - 1
    }

    unsafe extern "system" fn event_notify(
        this: *mut c_void,
        event: u32,
        param1: usize,
        _param2: u32,
    ) -> HRESULT {
        let me = &*(this as *const Self);
        if event == MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA.0 as u32
            || event == MF_MEDIA_ENGINE_EVENT_CANPLAY
        {
            me.state.can_play.store(true, Ordering::Release);
        } else if event == MF_MEDIA_ENGINE_EVENT_ENDED.0 as u32 {
            me.state.ended.store(true, Ordering::Release);
        } else if event == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 {
            me.state.error_code.store(param1 as u32, Ordering::Release);
        }
        S_OK
    }
}

fn has_mft(category: GUID, major: GUID, subtype: GUID, hw_only: bool) -> bool {
    let input = MFT_REGISTER_TYPE_INFO {
        guidMajorType: major,
        guidSubtype: subtype,
    };
    let flags = if hw_only {
        MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER
    } else {
        MFT_ENUM_FLAG_ALL
    };
    let mut activates: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count: u32 = 0;
    let res = unsafe {
        MFTEnumEx(
            category,
            flags,
            Some(&input),
            None,
            &mut activates,
            &mut count,
        )
    };
    if !activates.is_null() {
        unsafe {
            let slice = std::slice::from_raw_parts_mut(activates, count as usize);
            for item in slice {
                *item = None;
            }
            CoTaskMemFree(Some(activates as *const c_void));
        }
    }
    res.is_ok() && count > 0
}

fn probe_capabilities() -> (CodecCapabilities, bool) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let mf_ok = MFStartup(MF_VERSION, MFSTARTUP_LITE).is_ok();
        if !mf_ok {
            return (
                CodecCapabilities {
                    backend_name: "windows-mediafoundation",
                    details: vec!["MFStartup failed".into()],
                    ..Default::default()
                },
                false,
            );
        }
    }

    let h264 = has_mft(MFT_CATEGORY_VIDEO_DECODER, MFMediaType_Video, MFVideoFormat_H264, false);
    let hevc = has_mft(MFT_CATEGORY_VIDEO_DECODER, MFMediaType_Video, MFVideoFormat_HEVC, false);
    let av1 = has_mft(MFT_CATEGORY_VIDEO_DECODER, MFMediaType_Video, MFVideoFormat_AV1, false);
    let vp9 = has_mft(MFT_CATEGORY_VIDEO_DECODER, MFMediaType_Video, MFVideoFormat_VP90, false);

    let hw_h264 = has_mft(MFT_CATEGORY_VIDEO_DECODER, MFMediaType_Video, MFVideoFormat_H264, true);
    let hw_hevc = has_mft(MFT_CATEGORY_VIDEO_DECODER, MFMediaType_Video, MFVideoFormat_HEVC, true);
    let hw_av1 = has_mft(MFT_CATEGORY_VIDEO_DECODER, MFMediaType_Video, MFVideoFormat_AV1, true);
    let hw_vp9 = has_mft(MFT_CATEGORY_VIDEO_DECODER, MFMediaType_Video, MFVideoFormat_VP90, true);

    let aac = has_mft(MFT_CATEGORY_AUDIO_DECODER, MFMediaType_Audio, MFAudioFormat_AAC, false);
    let opus = has_mft(MFT_CATEGORY_AUDIO_DECODER, MFMediaType_Audio, MFAudioFormat_Opus, false);
    let flac = has_mft(MFT_CATEGORY_AUDIO_DECODER, MFMediaType_Audio, MFAudioFormat_FLAC, false);
    let ac3 = has_mft(MFT_CATEGORY_AUDIO_DECODER, MFMediaType_Audio, MFAudioFormat_Dolby_AC3, false);
    let eac3 = has_mft(MFT_CATEGORY_AUDIO_DECODER, MFMediaType_Audio, MFAudioFormat_Dolby_DDPlus, false);

    let details = vec![
        format!("MFTEnumEx Video: H264={h264}(hw={hw_h264}) HEVC={hevc}(hw={hw_hevc}) AV1={av1}(hw={hw_av1}) VP9={vp9}(hw={hw_vp9})"),
        format!("MFTEnumEx Audio: AAC={aac} Opus={opus} FLAC={flac} AC3={ac3} EAC3={eac3}"),
    ];

    (
        CodecCapabilities {
            backend_name: "windows-mediafoundation",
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
            details,
        },
        true,
    )
}

fn guid_to_codec_name(sub: GUID) -> String {
    if sub == MFVideoFormat_H264 {
        "avc1".into()
    } else if sub == MFVideoFormat_HEVC {
        "hvc1".into()
    } else if sub == MFVideoFormat_AV1 {
        "av01".into()
    } else if sub == MFVideoFormat_VP90 {
        "vp09".into()
    } else if sub == MFAudioFormat_AAC {
        "aac".into()
    } else if sub == MFAudioFormat_Opus {
        "opus".into()
    } else if sub == MFAudioFormat_FLAC {
        "flac".into()
    } else if sub == MFAudioFormat_Dolby_AC3 {
        "ac-3".into()
    } else if sub == MFAudioFormat_Dolby_DDPlus {
        "ec-3".into()
    } else {
        format!("{sub:?}")
    }
}

fn describe_mf_error(code: u32) -> String {
    match code {
        1 => "Riproduzione interrotta (ABORTED)".to_string(),
        2 => "Errore di rete durante il caricamento dello stream (NETWORK)".to_string(),
        3 => "Errore decodifica video/audio: codec non supportato (DECODE)".to_string(),
        4 => "Formato o codec non supportato da MediaFoundation (es. MKV/DV/Atmos). Prova una versione MP4/1080p/H.264 oppure installa le estensioni HEVC/AV1 dal Microsoft Store.".to_string(),
        other => format!("Errore MediaFoundation ({other})"),
    }
}

fn to_media_url(url_or_path: &str) -> String {
    if url_or_path.starts_with("http://")
        || url_or_path.starts_with("https://")
        || url_or_path.starts_with("file://")
    {
        url_or_path.to_string()
    } else {
        format!("file:///{}", url_or_path.replace('\\', "/").trim_start_matches('/'))
    }
}

pub struct WindowsPlayer {
    caps: CodecCapabilities,
    mf_started: bool,
    engine: Option<IMFMediaEngine>,
    notify_state: Arc<NotifyState>,
    d3d_device: Option<ID3D11Device>,
    d3d_ctx: Option<ID3D11DeviceContext>,
    _dxgi_mgr: Option<IMFDXGIDeviceManager>,
    render_tex: Option<ID3D11Texture2D>,
    staging_tex: Option<ID3D11Texture2D>,
    tex_size: (u32, u32),
    opened: bool,
    pending_play: bool,
    user_paused: bool,
    loading_started_at: Option<Instant>,
    tracks: MediaTrackInfo,
}

unsafe impl Send for WindowsPlayer {}

impl WindowsPlayer {
    pub fn new() -> Self {
        let (caps, mf_started) = probe_capabilities();
        Self {
            caps,
            mf_started,
            engine: None,
            notify_state: Arc::new(NotifyState::default()),
            d3d_device: None,
            d3d_ctx: None,
            _dxgi_mgr: None,
            render_tex: None,
            staging_tex: None,
            tex_size: (0, 0),
            opened: false,
            pending_play: false,
            user_paused: false,
            loading_started_at: None,
            tracks: MediaTrackInfo::default(),
        }
    }

    fn ensure_textures(&mut self, w: u32, h: u32) -> bool {
        if self.tex_size == (w, h) && self.render_tex.is_some() && self.staging_tex.is_some() {
            return true;
        }
        let Some(dev) = &self.d3d_device else {
            return false;
        };
        let rt_desc = D3D11Texture2DDesc {
            width: w,
            height: h,
            mip_levels: 1,
            array_size: 1,
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            sample_desc: DxgiSampleDesc { count: 1, quality: 0 },
            usage: D3D11_USAGE_DEFAULT.0,
            bind_flags: D3D11_BIND_RENDER_TARGET.0 as u32,
            cpu_access_flags: 0,
            misc_flags: 0,
        };
        let st_desc = D3D11Texture2DDesc {
            usage: D3D11_USAGE_STAGING.0,
            bind_flags: 0,
            cpu_access_flags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..rt_desc
        };
        unsafe {
            let Ok(rt) = d3d11_create_texture_2d(dev, &rt_desc) else {
                return false;
            };
            let Ok(st) = d3d11_create_texture_2d(dev, &st_desc) else {
                return false;
            };
            self.render_tex = Some(rt);
            self.staging_tex = Some(st);
            self.tex_size = (w, h);
        }
        true
    }
}

impl Default for WindowsPlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for WindowsPlayer {
    fn drop(&mut self) {
        self.stop();
        if self.mf_started {
            unsafe {
                let _ = MFShutdown();
            }
        }
    }
}

impl MediaPlayer for WindowsPlayer {
    fn capabilities(&self) -> &CodecCapabilities {
        &self.caps
    }

    fn inspect_media(&self, url_or_path: &str) -> Result<MediaTrackInfo, String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let resolver = MFCreateSourceResolver().map_err(|e| format!("MFCreateSourceResolver: {e}"))?;
            let hurl = HSTRING::from(url_or_path);
            let obj = resolver_create_object_from_url(
                &resolver,
                PCWSTR(hurl.as_ptr()),
                MF_RESOLUTION_MEDIASOURCE.0 as u32,
            )
            .map_err(|e| format!("CreateObjectFromURL: {e}"))?;

            let source: IMFMediaSource = obj
                .cast()
                .map_err(|e| format!("Cast IMFMediaSource: {e}"))?;
            let pd: IMFPresentationDescriptor = source
                .CreatePresentationDescriptor()
                .map_err(|e| format!("CreatePresentationDescriptor: {e}"))?;

            let mut info = MediaTrackInfo::default();
            let count = pd.GetStreamDescriptorCount().unwrap_or(0);
            for i in 0..count {
                let mut selected = BOOL(0);
                let mut sd: Option<IMFStreamDescriptor> = None;
                if pd.GetStreamDescriptorByIndex(i, &mut selected, &mut sd).is_err() {
                    continue;
                }
                let Some(sd) = sd else { continue };
                let Ok(handler) = sd.GetMediaTypeHandler() else { continue };
                let Ok(mt) = handler.GetCurrentMediaType() else { continue };
                let Ok(major) = mt.GetGUID(&MF_MT_MAJOR_TYPE) else { continue };
                let Ok(sub) = mt.GetGUID(&MF_MT_SUBTYPE) else { continue };

                if major == MFMediaType_Video && info.video_codec.is_none() {
                    info.video_codec = Some(guid_to_codec_name(sub));
                    if let Ok(packed) = mt.GetUINT64(&MF_MT_FRAME_SIZE) {
                        info.width = (packed >> 32) as u32;
                        info.height = packed as u32;
                    }
                    if let Ok(tf) = mt.GetUINT32(&MF_MT_TRANSFER_FUNCTION) {
                        if tf == MFVideoTransFunc_2084.0 as u32 {
                            info.dynamic_range = DynamicRange::Hdr10;
                        } else if tf == MFVideoTransFunc_HLG.0 as u32 {
                            info.dynamic_range = DynamicRange::Hlg;
                        }
                    }
                } else if major == MFMediaType_Audio && info.audio_codec.is_none() {
                    info.audio_codec = Some(guid_to_codec_name(sub));
                }
            }
            let _ = source.Shutdown();
            Ok(info)
        }
    }

    fn open(&mut self, url_or_path: &str) -> Result<(), String> {
        self.stop();
        self.notify_state.can_play.store(false, Ordering::Release);
        self.notify_state.ended.store(false, Ordering::Release);
        self.notify_state.error_code.store(0, Ordering::Release);

        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

            let mut dev = None;
            let mut ctx = None;
            let levels = [D3D_FEATURE_LEVEL_11_0];
            let hr = D3D11CreateDevice(
                std::ptr::null_mut(),
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT.0,
                levels.as_ptr(),
                levels.len() as u32,
                D3D11_SDK_VERSION,
                &mut dev,
                std::ptr::null_mut(),
                &mut ctx,
            );
            hr.ok().map_err(|e| format!("D3D11CreateDevice: {e}"))?;
            if let Some(ref d) = dev {
                enable_d3d11_multithread(d);
            }

            let mut reset_token = 0u32;
            let mut dxgi_mgr = None;
            MFCreateDXGIDeviceManager(&mut reset_token, &mut dxgi_mgr)
                .map_err(|e| format!("MFCreateDXGIDeviceManager: {e}"))?;
            if let (Some(mgr), Some(d)) = (&dxgi_mgr, &dev) {
                mgr.ResetDevice(d, reset_token)
                    .map_err(|e| format!("ResetDevice: {e}"))?;
            }

            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 4).map_err(|e| format!("MFCreateAttributes: {e}"))?;
            let attrs = attrs.ok_or_else(|| "Null IMFAttributes".to_string())?;

            let notify = MediaEngineNotify::create(Arc::clone(&self.notify_state));
            attrs
                .SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)
                .map_err(|e| format!("SetUnknown callback: {e}"))?;
            attrs
                .SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM)
                .map_err(|e| format!("SetUINT32 format: {e}"))?;
            if let Some(mgr) = &dxgi_mgr {
                attrs
                    .SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, mgr)
                    .map_err(|e| format!("SetUnknown dxgi: {e}"))?;
            }

            let factory: IMFMediaEngineClassFactory =
                CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| format!("CoCreateInstance MediaEngineClassFactory: {e}"))?;
            let engine = factory
                .CreateInstance(0, &attrs)
                .map_err(|e| format!("CreateInstance IMFMediaEngine: {e}"))?;

            let url = BSTR::from(to_media_url(url_or_path));
            if let Err(e) = engine.SetSource(&url) {
                let _ = engine.Shutdown();
                return Err(format!("IMFMediaEngine::SetSource: {e}"));
            }
            let _ = engine.Load();

            self.d3d_device = dev;
            self.d3d_ctx = ctx;
            self._dxgi_mgr = dxgi_mgr;
            self.engine = Some(engine);
            self.opened = true;
            self.loading_started_at = Some(Instant::now());
            self.tracks = MediaTrackInfo::default();
        }
        Ok(())
    }

    fn play(&mut self) -> Result<(), String> {
        let Some(engine) = &self.engine else {
            return Err("No media opened".into());
        };
        self.pending_play = true;
        self.user_paused = false;
        self.notify_state.ended.store(false, Ordering::Release);
        unsafe { engine.Play() }.map_err(|e| format!("IMFMediaEngine::Play: {e}"))
    }

    fn pause(&mut self) -> Result<(), String> {
        let Some(engine) = &self.engine else {
            return Err("No media opened".into());
        };
        self.pending_play = false;
        self.user_paused = true;
        unsafe { engine.Pause() }.map_err(|e| format!("IMFMediaEngine::Pause: {e}"))
    }

    fn seek(&mut self, position_secs: f64) -> Result<(), String> {
        if !position_secs.is_finite() {
            return Err("Seek position must be finite".into());
        }
        let Some(engine) = &self.engine else {
            return Err("No media opened".into());
        };
        self.notify_state.ended.store(false, Ordering::Release);
        unsafe { engine.SetCurrentTime(position_secs.max(0.0)) }
            .map_err(|e| format!("IMFMediaEngine::SetCurrentTime: {e}"))
    }

    fn stop(&mut self) {
        if let Some(engine) = self.engine.take() {
            // Reset callback state first to prevent post-stop races
            self.notify_state.can_play.store(false, Ordering::Release);
            self.notify_state.ended.store(false, Ordering::Release);
            self.notify_state.error_code.store(0, Ordering::Release);
            unsafe {
                let _ = engine.Pause();
                let _ = engine.Shutdown();
            }
        }
        self.render_tex = None;
        self.staging_tex = None;
        self.tex_size = (0, 0);
        self.d3d_ctx = None;
        self.d3d_device = None;
        self._dxgi_mgr = None;
        self.opened = false;
        self.pending_play = false;
        self.user_paused = false;
        self.loading_started_at = None;
    }

    fn status(&mut self) -> PlayerStatus {
        let Some(engine) = &self.engine else {
            return PlayerStatus::default();
        };
        unsafe {
            let err_code = self.notify_state.error_code.load(Ordering::Acquire);
            if err_code != MF_MEDIA_ENGINE_ERR_NOERROR.0 as u32 && err_code != 0 {
                return PlayerStatus {
                    state: PlaybackState::Error(describe_mf_error(err_code)),
                    tracks: self.tracks.clone(),
                    ..Default::default()
                };
            }
            if let Ok(err) = engine.GetError() {
                let code = err.GetErrorCode();
                if code != 0 {
                    let ext = err.GetExtendedErrorCode();
                    let msg = if let Err(e) = ext {
                        format!("{} [0x{:08X}]", describe_mf_error(code as u32), e.code().0 as u32)
                    } else {
                        describe_mf_error(code as u32)
                    };
                    return PlayerStatus {
                        state: PlaybackState::Error(msg),
                        tracks: self.tracks.clone(),
                        ..Default::default()
                    };
                }
            }

            let ready = engine.GetReadyState();
            let pos = engine.GetCurrentTime().max(0.0);
            let dur_raw = engine.GetDuration();
            let dur = if dur_raw.is_finite() && dur_raw >= 0.0 {
                dur_raw
            } else {
                0.0
            };
            let ended = self.notify_state.ended.load(Ordering::Acquire) || engine.IsEnded().as_bool();

            if ready > 0 || self.notify_state.can_play.load(Ordering::Acquire) {
                self.loading_started_at = None;
            } else if let Some(started) = self.loading_started_at {
                if started.elapsed() > LOADING_TIMEOUT {
                    return PlayerStatus {
                        state: PlaybackState::Error(
                            "Timeout caricamento stream: MediaFoundation non riesce ad aprire questo formato (es. Remux MKV / Dolby Vision / TrueHD). Prova una versione 1080p H.264/MP4.".to_string(),
                        ),
                        tracks: self.tracks.clone(),
                        ..Default::default()
                    };
                }
            }

            let state = if ready == 0 && !self.notify_state.can_play.load(Ordering::Acquire) {
                PlaybackState::Loading
            } else if ended {
                PlaybackState::Ended
            } else if self.pending_play && !self.user_paused {
                PlaybackState::Playing
            } else {
                PlaybackState::Paused
            };

            PlayerStatus {
                state,
                position_secs: pos,
                duration_secs: dur,
                tracks: self.tracks.clone(),
            }
        }
    }

    fn poll_video_frame(&mut self) -> Option<VideoFrame> {
        let engine = self.engine.as_ref()?.clone();
        unsafe {
            // Do not attempt frame transfer before MediaFoundation has loaded enough data
            if engine.GetReadyState() < 2 {
                return None;
            }
            if !engine.HasVideo().as_bool() || engine.OnVideoStreamTick().is_err() {
                return None;
            }
            let mut w = 0u32;
            let mut h = 0u32;
            if engine.GetNativeVideoSize(Some(&mut w), Some(&mut h)).is_err() || w == 0 || h == 0 {
                return None;
            }
            if !self.ensure_textures(w, h) {
                return None;
            }
            let rt = self.render_tex.as_ref()?;
            let st = self.staging_tex.as_ref()?;
            let ctx = self.d3d_ctx.as_ref()?;

            let dst_rect = RECT {
                left: 0,
                top: 0,
                right: w as i32,
                bottom: h as i32,
            };
            let bg = MFARGB {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbAlpha: 255,
            };
            if engine
                .TransferVideoFrame(rt, None, &dst_rect, Some(&bg))
                .is_err()
            {
                return None;
            }

            ctx.CopyResource(st, rt);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if ctx.Map(st, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).is_err() {
                return None;
            }

            let row_bytes = w as usize * 4;
            let row_pitch = mapped.RowPitch as usize;
            if mapped.pData.is_null() || row_pitch < row_bytes {
                ctx.Unmap(st, 0);
                return None;
            }

            let mut rgba = vec![0u8; row_bytes * h as usize];
            let src_base = mapped.pData as *const u8;
            for y in 0..h as usize {
                let src_row = std::slice::from_raw_parts(src_base.add(y * row_pitch), row_bytes);
                let dst_row = &mut rgba[y * row_bytes..(y + 1) * row_bytes];
                for (dst, src) in dst_row.chunks_exact_mut(4).zip(src_row.chunks_exact(4)) {
                    dst[0] = src[2];
                    dst[1] = src[1];
                    dst[2] = src[0];
                    dst[3] = 255;
                }
            }
            ctx.Unmap(st, 0);

            Some(VideoFrame {
                width: w,
                height: h,
                rgba,
            })
        }
    }
}
