//! NVIDIA Streamline (DLSS, DLSS Frame Generation), from NVIDIA's own SDK
//! (`colab/dlss-desenho.md`). Loaded from `VICTORY_STREAMLINE_DIR` only once
//! the signature of its `sl.interposer.dll` checks out, and started with
//! manual hooking (it sees only what we hand it) and without downloads of
//! its own.
//!
//! First step (`VICTORY_STREAMLINE=1`): it is started on the host's device
//! and asked what this card, driver and system support; nothing of it
//! reaches the picture yet.
//!
//! The structures below are those of the SDK's headers (`sl_struct.h`,
//! `sl_core_types.h`, `sl_core_api.h`, SDK 2.14.16): each begins with a
//! chain pointer, a type GUID and a version.

use std::ffi::{CStr, c_char, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::ID3D12Device;
use windows::core::Interface;

/// The SDK version the structures below are of (`kSDKVersion`).
const SDK_VERSION: u64 = (2 << 48) | (14 << 32) | (16 << 16) | 0xfedc;

/// Features (`sl::kFeature*`).
pub(crate) const DLSS: u32 = 0;
pub(crate) const REFLEX: u32 = 3;
pub(crate) const PCL: u32 = 4;
pub(crate) const DLSS_G: u32 = 1000;

/// Preference flags (`sl::PreferenceFlags`).
const DISABLE_CL_STATE_TRACKING: u64 = 1 << 0;
const DISABLE_DEBUG_TEXT: u64 = 1 << 1;
const USE_MANUAL_HOOKING: u64 = 1 << 2;
const USE_DXGI_FACTORY_PROXY: u64 = 1 << 5;
const USE_FRAME_BASED_RESOURCE_TAGGING: u64 = 1 << 7;

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    d1: u32,
    d2: u16,
    d3: u16,
    d4: [u8; 8],
}

/// `sl::BaseStructure`.
#[repr(C)]
struct Base {
    next: *mut c_void,
    kind: Guid,
    version: usize,
}

impl Base {
    const fn new(kind: Guid, version: usize) -> Base {
        Base { next: std::ptr::null_mut(), kind, version }
    }
}

/// `sl::Version`.
#[repr(C)]
#[derive(Default, Clone, Copy, Debug)]
struct Version {
    major: u32,
    minor: u32,
    build: u32,
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.build)
    }
}

/// `sl::Preferences` (version 1).
#[repr(C)]
struct Preferences {
    base: Base,
    show_console: bool,
    log_level: u32,
    paths_to_plugins: *const *const u16,
    num_paths_to_plugins: u32,
    path_to_logs_and_data: *const u16,
    allocate_callback: *const c_void,
    release_callback: *const c_void,
    log_message_callback: Option<unsafe extern "C" fn(u32, *const c_char)>,
    flags: u64,
    features_to_load: *const u32,
    num_features_to_load: u32,
    application_id: u32,
    engine: u32,
    engine_version: *const c_char,
    project_id: *const c_char,
    render_api: u32,
}

const PREFERENCES: Guid = Guid { d1: 0x1ca1_0965, d2: 0xbf8e, d3: 0x432b, d4: [0x8d, 0xa1, 0x67, 0x16, 0xd8, 0x79, 0xfb, 0x14] };

/// `sl::AdapterInfo` (version 1).
#[repr(C)]
struct AdapterInfo {
    base: Base,
    luid: *const u8,
    luid_size: u32,
    vk_physical_device: *mut c_void,
}

const ADAPTER_INFO: Guid = Guid { d1: 0x0677_315f, d2: 0xa746, d3: 0x4492, d4: [0x9f, 0x42, 0xcb, 0x61, 0x42, 0xc9, 0xc3, 0xd4] };

/// `sl::FeatureVersion` (version 1).
#[repr(C)]
struct FeatureVersion {
    base: Base,
    sl: Version,
    ngx: Version,
}

const FEATURE_VERSION: Guid = Guid { d1: 0x6d5b_51f0, d2: 0x076b, d3: 0x486d, d4: [0x99, 0x95, 0x5a, 0x56, 0x10, 0x43, 0xf5, 0xc1] };

/// `sl::FeatureRequirements` (version 2).
#[repr(C)]
struct FeatureRequirements {
    base: Base,
    flags: u32,
    max_cpu_threads: u32,
    max_viewports: u32,
    num_required_tags: u32,
    required_tags: *const u32,
    os_detected: Version,
    os_required: Version,
    driver_detected: Version,
    driver_required: Version,
    vk_compute_queues: u32,
    vk_graphics_queues: u32,
    vk_num_device_extensions: u32,
    vk_device_extensions: *const *const c_char,
    vk_num_instance_extensions: u32,
    vk_instance_extensions: *const *const c_char,
    vk_num_features12: u32,
    vk_features12: *const *const c_char,
    vk_num_features13: u32,
    vk_features13: *const *const c_char,
    vk_optical_flow_queues: u32,
}

const FEATURE_REQUIREMENTS: Guid = Guid { d1: 0x6671_4097, d2: 0xac6d, d3: 0x4bc6, d4: [0x89, 0x15, 0x1e, 0x0f, 0x55, 0xa6, 0xb6, 0x1f] };

type SlInit = unsafe extern "C" fn(*const Preferences, u64) -> i32;
type SlSetD3DDevice = unsafe extern "C" fn(*mut c_void) -> i32;
type SlIsFeatureSupported = unsafe extern "C" fn(u32, *const AdapterInfo) -> i32;
type SlGetFeatureVersion = unsafe extern "C" fn(u32, *mut FeatureVersion) -> i32;
type SlGetFeatureRequirements = unsafe extern "C" fn(u32, *mut FeatureRequirements) -> i32;
/// `slGetNewFrameToken(FrameToken*&, const uint32_t*)`: the token is
/// Streamline's own object, passed back to it by pointer.
type SlGetNewFrameToken = unsafe extern "C" fn(*mut *const c_void, *const u32) -> i32;
type SlSetConstants = unsafe extern "C" fn(*const Constants, *const c_void, *const Viewport) -> i32;
type SlSetTagForFrame = unsafe extern "C" fn(*const c_void, *const Viewport, *const ResourceTag, u32, *mut c_void) -> i32;
type SlGetFeatureFunction = unsafe extern "C" fn(u32, *const c_char, *mut *mut c_void) -> i32;
type SlUpgradeInterface = unsafe extern "C" fn(*mut *mut c_void) -> i32;
type SlGetNativeInterface = unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> i32;
/// `slEvaluateFeature(Feature, const FrameToken&, const BaseStructure**,
/// uint32_t, CommandBuffer*)`.
type SlEvaluateFeature = unsafe extern "C" fn(u32, *const c_void, *const *const Base, u32, *mut c_void) -> i32;
/// `slDLSSSetOptions(const ViewportHandle&, const DLSSOptions&)` (a
/// feature function, `slGetFeatureFunction`).
type SlDlssSetOptions = unsafe extern "C" fn(*const Viewport, *const DlssOptions) -> i32;

/// The functions of `sl.interposer.dll` we use.
pub(crate) struct Api {
    is_feature_supported: SlIsFeatureSupported,
    get_feature_version: SlGetFeatureVersion,
    get_feature_requirements: SlGetFeatureRequirements,
    get_new_frame_token: SlGetNewFrameToken,
    set_constants: SlSetConstants,
    set_tag_for_frame: SlSetTagForFrame,
    #[allow(dead_code)]
    get_feature_function: SlGetFeatureFunction,
    #[allow(dead_code)]
    upgrade_interface: SlUpgradeInterface,
    #[allow(dead_code)]
    get_native_interface: SlGetNativeInterface,
    evaluate_feature: Option<SlEvaluateFeature>,
}

/// `sl::ViewportHandle`.
#[repr(C)]
struct Viewport {
    base: Base,
    value: u32,
}

const VIEWPORT: Guid = Guid { d1: 0x171b_6435, d2: 0x9b3c, d3: 0x4fc8, d4: [0x99, 0x94, 0xfb, 0xe5, 0x25, 0x69, 0xaa, 0xa4] };

/// The one viewport we use.
fn viewport() -> Viewport {
    Viewport { base: Base::new(VIEWPORT, 1), value: 0 }
}

/// `sl::Resource` (version 1).
#[repr(C)]
struct Resource {
    base: Base,
    kind: i8,
    native: *mut c_void,
    memory: *mut c_void,
    view: *mut c_void,
    state: u32,
    width: u32,
    height: u32,
    native_format: u32,
    mip_levels: u32,
    array_layers: u32,
    gpu_virtual_address: u64,
    flags: u32,
    usage: u32,
    internal_flags: u16,
    reserved: u16,
}

const RESOURCE: Guid = Guid { d1: 0x3a9d_70cf, d2: 0x2418, d3: 0x4b72, d4: [0x83, 0x91, 0x13, 0xf8, 0x72, 0x1c, 0x72, 0x61] };

/// `sl::Extent`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Extent {
    top: u32,
    left: u32,
    width: u32,
    height: u32,
}

/// `sl::ResourceTag` (version 1).
#[repr(C)]
struct ResourceTag {
    base: Base,
    resource: *mut Resource,
    kind: u32,
    lifecycle: u32,
    extent: Extent,
}

const RESOURCE_TAG: Guid = Guid { d1: 0x4c6a_5aad, d2: 0xb445, d3: 0x496c, d4: [0x87, 0xff, 0x1a, 0xf3, 0x84, 0x5b, 0xe6, 0x53] };

/// Buffer types (`sl::kBufferType*`) and life-cycles (`sl::ResourceLifecycle`).
const BUFFER_DEPTH: u32 = 0;
const BUFFER_MOTION_VECTORS: u32 = 1;
const ONLY_VALID_NOW: u32 = 0;
const VALID_UNTIL_EVALUATE: u32 = 2;

/// Whether what DLSS alone reads is tagged as good until its evaluation,
/// recorded right after the tags in the same list (`VICTORY_DLSS_NO_COPIES=1`;
/// off by default), and not as good only now. Of the latter Streamline copies
/// depth, motion vectors and colour each frame, into textures of its own that
/// it takes back once the frame's present marker came: without frame
/// generation nothing sends the markers, and the copies of all 32 frames of
/// its ring stay (`ResourceTaggingForFrame`; 465 MB of the card's memory at
/// 1280x720, and the copies' time).
fn no_copies() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_DLSS_NO_COPIES").is_some_and(|v| v == "1"))
}

/// How long the resource tagged as `kind` stays as it is, for Streamline: what
/// frame generation (`generating`) reads at the present has changed by then.
fn lifecycle(no_copies: bool, kind: u32, generating: bool) -> u32 {
    let at_present = generating && matches!(kind, BUFFER_DEPTH | BUFFER_MOTION_VECTORS);
    if no_copies && !at_present { VALID_UNTIL_EVALUATE } else { ONLY_VALID_NOW }
}

/// `sl::Constants` (version 2): row-major matrices without the jitter.
#[repr(C)]
struct Constants {
    base: Base,
    camera_view_to_clip: [f32; 16],
    clip_to_camera_view: [f32; 16],
    clip_to_lens_clip: [f32; 16],
    clip_to_prev_clip: [f32; 16],
    prev_clip_to_clip: [f32; 16],
    jitter_offset: [f32; 2],
    mvec_scale: [f32; 2],
    camera_pinhole_offset: [f32; 2],
    camera_pos: [f32; 3],
    camera_up: [f32; 3],
    camera_right: [f32; 3],
    camera_fwd: [f32; 3],
    camera_near: f32,
    camera_far: f32,
    camera_fov: f32,
    camera_aspect_ratio: f32,
    motion_vectors_invalid_value: f32,
    depth_inverted: u8,
    camera_motion_included: u8,
    motion_vectors_3d: u8,
    reset: u8,
    orthographic_projection: u8,
    motion_vectors_dilated: u8,
    motion_vectors_jittered: u8,
    min_relative_linear_depth_object_separation: f32,
}

const CONSTANTS: Guid = Guid { d1: 0xdcd3_5ad7, d2: 0x4e4a, d3: 0x4bad, d4: [0xa9, 0x0c, 0xe0, 0xc4, 0x9e, 0xb2, 0x3a, 0xfe] };

/// `sl::Boolean`.
const FALSE: u8 = 0;
const TRUE: u8 = 1;
/// `INVALID_FLOAT`.
const INVALID_FLOAT: f32 = f32::MAX;

static API: OnceLock<Option<Api>> = OnceLock::new();

/// `VICTORY_STREAMLINE=1`: Streamline is started on the host's device.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_STREAMLINE").is_some_and(|v| v == "1"))
}

/// Streamline, if it was started ([`start`]).
#[allow(dead_code)]
pub(crate) fn api() -> Option<&'static Api> {
    API.get().and_then(Option::as_ref)
}

/// The name of a Streamline result (`sl::Result`, in the order of `sl_result.h`).
fn result_name(code: i32) -> String {
    const NAMES: [&str; 42] = [
        "eOk",
        "eErrorIO",
        "eErrorDriverOutOfDate",
        "eErrorOSOutOfDate",
        "eErrorOSDisabledHWS",
        "eErrorDeviceNotCreated",
        "eErrorNoSupportedAdapterFound",
        "eErrorAdapterNotSupported",
        "eErrorNoPlugins",
        "eErrorVulkanAPI",
        "eErrorDXGIAPI",
        "eErrorNRDAPI",
        "eErrorNVAPI",
        "eErrorReflexAPI",
        "eErrorNGXFailed",
        "eErrorJSONParsing",
        "eErrorMissingProxy",
        "eErrorMissingResourceState",
        "eErrorInvalidIntegration",
        "eErrorMissingInputParameter",
        "eErrorNotInitialized",
        "eErrorComputeFailed",
        "eErrorInitNotCalled",
        "eErrorExceptionHandler",
        "eErrorInvalidParameter",
        "eErrorMissingConstants",
        "eErrorDuplicatedConstants",
        "eErrorMissingOrInvalidAPI",
        "eErrorCommonConstantsMissing",
        "eErrorUnsupportedInterface",
        "eErrorFeatureMissing",
        "eErrorFeatureNotSupported",
        "eErrorFeatureMissingHooks",
        "eErrorFeatureFailedToLoad",
        "eErrorFeatureWrongPriority",
        "eErrorFeatureMissingDependency",
        "eErrorFeatureManagerInvalidState",
        "eErrorInvalidState",
        "eWarnOutOfVRAM",
        "?",
        "?",
        "?",
    ];
    match usize::try_from(code).ok().and_then(|i| NAMES.get(i)) {
        Some(name) if *name != "?" => (*name).to_string(),
        _ => format!("result {code}"),
    }
}

/// Streamline's log, into ours.
unsafe extern "C" fn log_message(kind: u32, message: *const c_char) {
    if message.is_null() {
        return;
    }
    // SAFETY: a NUL-terminated message, for the length of this call.
    let text = unsafe { CStr::from_ptr(message) }.to_string_lossy();
    let text = text.trim_end();
    if let Some(model) = driver_model_in(text) {
        DRIVER_MODEL.store(model, std::sync::atomic::Ordering::Relaxed);
    }
    match kind {
        0 => tracing::info!("Streamline: {text}"),
        1 => tracing::warn!("Streamline: {text}"),
        _ => tracing::error!("Streamline: {text}"),
    }
}

/// Whether `file` carries a valid Authenticode signature (no revocation
/// check online), as Streamline's own `verifyEmbeddedSignature` asks.
fn signed(file: &Path) -> bool {
    use windows_sys::Win32::Security::WinTrust::{
        WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CHOICE_FILE,
        WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE, WinVerifyTrust,
    };
    let wide: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: wide.as_ptr(),
        hFile: std::ptr::null_mut(),
        pgKnownSubject: std::ptr::null_mut(),
    };
    // SAFETY: plain data; zero is valid for every member left unset.
    let mut data: WINTRUST_DATA = unsafe { std::mem::zeroed() };
    data.cbStruct = size_of::<WINTRUST_DATA>() as u32;
    data.dwUIChoice = WTD_UI_NONE;
    data.fdwRevocationChecks = WTD_REVOKE_NONE;
    data.dwUnionChoice = WTD_CHOICE_FILE;
    data.Anonymous = WINTRUST_DATA_0 { pFile: &mut info };
    data.dwStateAction = WTD_STATEACTION_VERIFY;
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: the structures above outlive the calls; no window.
    let verdict = unsafe { WinVerifyTrust(std::ptr::null_mut(), &mut action, (&raw mut data).cast()) };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: as above, closing the state of the first call.
    unsafe { WinVerifyTrust(std::ptr::null_mut(), &mut action, (&raw mut data).cast()) };
    if verdict != 0 {
        tracing::warn!(file = %file.display(), verdict = format_args!("{verdict:#x}"), "Streamline: not loaded, its signature does not check out");
    }
    verdict == 0
}

/// A NUL-terminated UTF-16 copy of `path`, kept for the run (Streamline may
/// keep the pointer).
fn wide_forever(path: &Path) -> *const u16 {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    Box::leak(wide.into_boxed_slice()).as_ptr()
}

/// Starts Streamline on `device` (with [`on`]) and says what it supports;
/// once.
pub(crate) fn start(device: &ID3D12Device) {
    if !on() {
        return;
    }
    let _ = API.get_or_init(|| started(device));
}

fn started(device: &ID3D12Device) -> Option<Api> {
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    let Some(dir) = std::env::var_os("VICTORY_STREAMLINE_DIR").map(PathBuf::from) else {
        tracing::warn!("Streamline: VICTORY_STREAMLINE_DIR (the SDK's bin\\x64) is not set; not loaded");
        return None;
    };
    let interposer = dir.join("sl.interposer.dll");
    if !interposer.is_file() {
        tracing::warn!(file = %interposer.display(), "Streamline: no sl.interposer.dll there; not loaded");
        return None;
    }
    if !signed(&interposer) {
        return None;
    }
    let wide: Vec<u16> = interposer.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: a NUL-terminated path; its folder and System32 only.
    let module = unsafe {
        LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32)
    };
    if module.is_null() {
        tracing::warn!(error = %std::io::Error::last_os_error(), "Streamline: sl.interposer.dll could not be loaded");
        return None;
    }
    let get = |name: &CStr| {
        // SAFETY: a loaded module and a NUL-terminated name.
        let f = unsafe { GetProcAddress(module, name.as_ptr().cast()) };
        if f.is_none() {
            tracing::warn!("Streamline: sl.interposer.dll has no {name:?}");
        }
        f.map(|f| f as usize)
    };
    // SAFETY: the SDK's functions of these types (`sl_core_api.h`).
    let (init, set_device, is_supported, version, requirements) = unsafe {
        (
            std::mem::transmute::<usize, SlInit>(get(c"slInit")?),
            std::mem::transmute::<usize, SlSetD3DDevice>(get(c"slSetD3DDevice")?),
            std::mem::transmute::<usize, SlIsFeatureSupported>(get(c"slIsFeatureSupported")?),
            std::mem::transmute::<usize, SlGetFeatureVersion>(get(c"slGetFeatureVersion")?),
            std::mem::transmute::<usize, SlGetFeatureRequirements>(get(c"slGetFeatureRequirements")?),
        )
    };
    // SAFETY: as above.
    let (token, constants, tag, feature_function, upgrade, native) = unsafe {
        (
            std::mem::transmute::<usize, SlGetNewFrameToken>(get(c"slGetNewFrameToken")?),
            std::mem::transmute::<usize, SlSetConstants>(get(c"slSetConstants")?),
            std::mem::transmute::<usize, SlSetTagForFrame>(get(c"slSetTagForFrame")?),
            std::mem::transmute::<usize, SlGetFeatureFunction>(get(c"slGetFeatureFunction")?),
            std::mem::transmute::<usize, SlUpgradeInterface>(get(c"slUpgradeInterface")?),
            std::mem::transmute::<usize, SlGetNativeInterface>(get(c"slGetNativeInterface")?),
        )
    };
    let paths: &'static [*const u16] = Box::leak(vec![wide_forever(&dir)].into_boxed_slice());
    static FEATURES: [u32; 4] = [DLSS, DLSS_G, REFLEX, PCL];
    let preferences = Preferences {
        base: Base::new(PREFERENCES, 1),
        show_console: false,
        log_level: 1,
        paths_to_plugins: paths.as_ptr(),
        num_paths_to_plugins: paths.len() as u32,
        path_to_logs_and_data: std::ptr::null(),
        allocate_callback: std::ptr::null(),
        release_callback: std::ptr::null(),
        log_message_callback: Some(log_message),
        // Manual hooking, no downloads (OTA): only what is in the folder runs.
        flags: DISABLE_CL_STATE_TRACKING
            | DISABLE_DEBUG_TEXT
            | USE_MANUAL_HOOKING
            | USE_DXGI_FACTORY_PROXY
            | USE_FRAME_BASED_RESOURCE_TAGGING,
        features_to_load: FEATURES.as_ptr(),
        num_features_to_load: FEATURES.len() as u32,
        application_id: 0,
        engine: 0,
        engine_version: c"victory".as_ptr(),
        project_id: c"5f3a9c2e-7b41-4d8a-9e60-2c1b7d4e8a31".as_ptr(),
        render_api: 1,
    };
    // SAFETY: a filled structure of the SDK's layout; Streamline keeps a copy.
    let initialised = unsafe { init(&preferences, SDK_VERSION) };
    tracing::info!(dir = %dir.display(), "Streamline: slInit {}", result_name(initialised));
    if initialised != 0 {
        return None;
    }
    // SAFETY: the host's device, alive for the run.
    let set = unsafe { set_device(device.as_raw()) };
    tracing::info!("Streamline: slSetD3DDevice {}", result_name(set));
    if set != 0 {
        return None;
    }
    let api = Api {
        is_feature_supported: is_supported,
        get_feature_version: version,
        get_feature_requirements: requirements,
        get_new_frame_token: token,
        set_constants: constants,
        set_tag_for_frame: tag,
        get_feature_function: feature_function,
        upgrade_interface: upgrade,
        get_native_interface: native,
        // SAFETY: the SDK's function of this type (`sl_core_api.h`).
        evaluate_feature: get(c"slEvaluateFeature").map(|f| unsafe { std::mem::transmute::<usize, SlEvaluateFeature>(f) }),
    };
    // SAFETY: a plain query of a live device.
    let luid = unsafe { device.GetAdapterLuid() };
    let luid_bytes: [u8; 8] = {
        let mut b = [0u8; 8];
        b[..4].copy_from_slice(&luid.LowPart.to_le_bytes());
        b[4..].copy_from_slice(&luid.HighPart.to_le_bytes());
        b
    };
    for (feature, name) in [(DLSS, "DLSS"), (DLSS_G, "DLSS Frame Generation"), (REFLEX, "Reflex"), (PCL, "PC latency")] {
        api.describe(feature, name, &luid_bytes);
    }
    Some(api)
}

impl Api {
    /// Says whether `feature` runs on the adapter `luid`, its versions and
    /// what it needs.
    fn describe(&self, feature: u32, name: &str, luid: &[u8; 8]) {
        let adapter = AdapterInfo {
            base: Base::new(ADAPTER_INFO, 1),
            luid: luid.as_ptr(),
            luid_size: 8,
            vk_physical_device: std::ptr::null_mut(),
        };
        // SAFETY: filled structures of the SDK's layout, for these calls.
        let supported = unsafe { (self.is_feature_supported)(feature, &adapter) };
        let mut version = FeatureVersion { base: Base::new(FEATURE_VERSION, 1), sl: Version::default(), ngx: Version::default() };
        // SAFETY: as above.
        let versioned = unsafe { (self.get_feature_version)(feature, &mut version) };
        // SAFETY: zero is valid for every member; the header is set below.
        let mut needs: FeatureRequirements = unsafe { std::mem::zeroed() };
        needs.base = Base::new(FEATURE_REQUIREMENTS, 2);
        // SAFETY: as above.
        let required = unsafe { (self.get_feature_requirements)(feature, &mut needs) };
        tracing::info!(
            "Streamline: {name}: supported here: {}; version {} (NGX {}) [{}]; needs: flags {:#x} (bit 3: V-sync off, bit 4: hardware scheduling), driver {} (found {}), Windows {} (found {}), {} tags [{}]",
            result_name(supported),
            version.sl,
            version.ngx,
            result_name(versioned),
            needs.flags,
            needs.driver_required,
            needs.driver_detected,
            needs.os_required,
            needs.os_detected,
            needs.num_required_tags,
            result_name(required),
        );
    }
}

/// `VICTORY_FRAMEGEN=1` (with [`on`]): DLSS Frame Generation. So far its
/// inputs alone (first part): at each upscale the title asks of its
/// FidelityFX, the frame's token and constants are set, and the depth and
/// motion vectors are tagged in the list at that place. No frame is made.
pub(crate) fn framegen() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| on() && std::env::var_os("VICTORY_FRAMEGEN").is_some_and(|v| v == "1"))
}

/// What the title's upscale (FidelityFX) was given: the title list, its
/// resources (colour, depth, motion vectors, output; title objects) and
/// constants (jitter and motion vector scale in render pixels, sizes, near
/// and far as given, the vertical field of view in radians, the frame's
/// time, whether the history was reset, the colour's pre-exposure).
#[derive(Clone, Copy, Debug, Default)]
pub struct UpscaleInputs {
    pub list: usize,
    pub color: usize,
    pub depth: usize,
    pub motion: usize,
    pub output: usize,
    pub jitter: [f32; 2],
    pub motion_scale: [f32; 2],
    pub render: [u32; 2],
    pub output_size: [u32; 2],
    pub near: f32,
    pub far: f32,
    pub fov: f32,
    pub frame_ms: f32,
    pub reset: bool,
    pub pre_exposure: f32,
}

/// The title's last upscale: its render and output sizes, and when (for the
/// panel, `host/panel.rs`; only while the title's FidelityFX calls go
/// through us, `victory_hle`'s `fidelityfx`).
static UPSCALE_SEEN: std::sync::Mutex<Option<([u32; 2], [u32; 2], std::time::Instant)>> = std::sync::Mutex::new(None);

/// The title's upscaler ran with `inputs` (any frame, frame generation or not).
pub fn upscale_seen(inputs: &UpscaleInputs) {
    *UPSCALE_SEEN.lock().unwrap_or_else(|e| e.into_inner()) = Some((inputs.render, inputs.output_size, std::time::Instant::now()));
}

/// The last upscale's render and output sizes, if one ran in the last two
/// seconds.
#[cfg(feature = "diagnostics")]
pub(crate) fn upscale_sizes() -> Option<([u32; 2], [u32; 2])> {
    let seen = *UPSCALE_SEEN.lock().unwrap_or_else(|e| e.into_inner());
    seen.filter(|s| s.2.elapsed() < std::time::Duration::from_secs(2)).map(|s| (s.0, s.1))
}

/// Upscales seen (the frames' numbers).
static FRAMES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Since the start: frames given a token, constants set, tags set, and each
/// of them that failed.
static STATS: [std::sync::atomic::AtomicU64; 6] = [const { std::sync::atomic::AtomicU64::new(0) }; 6];

/// Says the `n`th outcome of `what` (the first ones, then by powers of two,
/// and every failure up to 16).
fn note(what: &str, n: u64, code: i32, failures: u64) {
    if (code == 0 && (n <= 3 || n.is_power_of_two())) || (code != 0 && failures <= 16) {
        tracing::info!("Streamline: {what} {n}: {}", result_name(code));
    }
}

/// The title's upscale (from `amd_fidelityfx_loader_xbox.dll`'s
/// `ffxDispatch`, with [`framegen`] or [`dlss`]). With [`dlss`] it is DLSS
/// that upscales, in the title's list at the place of the call, and the
/// title's FidelityFX is not there at all (`victory_hle`'s `fidelityfx`).
pub fn upscale_dispatch(inputs: &UpscaleInputs) {
    use std::sync::atomic::Ordering::Relaxed;
    let upscales = dlss();
    // (Frame generation started but making no frames, `VICTORY_FRAMEGEN_X=0`
    // or the menu: neither its markers nor its tags.)
    let generating = framegen() && frames_to_make() > 0;
    if !generating && !upscales {
        return;
    }
    let Some(api) = api() else {
        if upscales {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| tracing::error!("Streamline did not start: DLSS cannot upscale and the title's FidelityFX is not there (VICTORY_DLSS=1); the picture stays as it was"));
        }
        return;
    };
    let frame = FRAMES.fetch_add(1, Relaxed) + 1;
    let mut token: *const c_void = std::ptr::null();
    // SAFETY: an out pointer and the frame's number, for this call.
    let got = unsafe { (api.get_new_frame_token)(&mut token, &frame) };
    let n = STATS[0].fetch_add(1, Relaxed) + 1;
    let failed = if got != 0 { STATS[3].fetch_add(1, Relaxed) + 1 } else { 0 };
    note("frame token", n, got, failed);
    if got != 0 || token.is_null() {
        return;
    }
    remember_token(frame, token as usize);
    *LAST_RENDER.lock().unwrap_or_else(|e| e.into_inner()) = inputs.render;
    // (The title's frame is made by now; its lists go to the queue next.)
    if generating {
        for m in [SIMULATION_START, SIMULATION_END, RENDER_SUBMIT_START] {
            marker(m, token as usize);
        }
    }
    if upscales {
        dlss_options(inputs);
    }
    let constants = constants(inputs);
    let view = viewport();
    // SAFETY: filled structures of the SDK's layout; Streamline keeps a copy.
    let set = unsafe { (api.set_constants)(&constants, token, &view) };
    let n = STATS[1].fetch_add(1, Relaxed) + 1;
    let failed = if set != 0 { STATS[4].fetch_add(1, Relaxed) + 1 } else { 0 };
    note("constants", n, set, failed);
    let (token, inputs) = (token as usize, *inputs);
    let step: crate::list::thin::Step = Box::new(move |list| tag(list, token, frame, &inputs, upscales, generating));
    // (Lists whose calls are made at once: here, at this place too.)
    if !crate::list::thin::ours(inputs.list as crate::object::This, step) {
        tag(inputs.list as crate::object::This, token, frame, &inputs, upscales, generating);
    }
}

/// In title list `list` (or the list of ours its calls go to), at the place
/// of the upscale: depth and motion vectors readable, tagged for frame
/// `token` (Streamline copies them in this list: they change before the
/// present), and the title's pipeline, root signatures and heaps set again
/// by the next draw or dispatch (Streamline sets its own; it does not put
/// them back with manual hooking). With `upscales` ([`dlss`]) the colour
/// (readable) and the output (unordered access, as the title gave it) too,
/// and DLSS writes the output here, in the list.
fn tag(list: crate::object::This, token: usize, frame: u32, inputs: &UpscaleInputs, upscales: bool, generating: bool) {
    use std::sync::atomic::Ordering::Relaxed;
    let Some(api) = api() else {
        return;
    };
    let Some(host) = crate::list::host_list(list) else {
        return;
    };
    const READ: u32 = 0x40 | 0x80;
    const UNORDERED: u32 = 0x8;
    let [width, height] = inputs.render;
    let mut wanted = vec![(inputs.depth, BUFFER_DEPTH, READ, inputs.render), (inputs.motion, BUFFER_MOTION_VECTORS, READ, inputs.render)];
    if upscales {
        wanted.push((inputs.color, BUFFER_SCALING_INPUT_COLOR, READ, inputs.render));
        wanted.push((inputs.output, BUFFER_SCALING_OUTPUT_COLOR, UNORDERED, inputs.output_size));
    }
    let mut resources = Vec::with_capacity(wanted.len());
    for &(title, kind, want, [width, height]) in &wanted {
        crate::list::ensure_state(host, title as crate::object::This, want);
        let Some(copy) = crate::resource::host_copy(title as crate::object::This) else {
            continue;
        };
        let state = crate::host::legal_state(&copy.texture, want);
        resources.push((
            (kind, [width, height]),
            Resource {
                base: Base::new(RESOURCE, 1),
                kind: 0,
                native: copy.texture.as_raw(),
                memory: std::ptr::null_mut(),
                view: std::ptr::null_mut(),
                state,
                width,
                height,
                native_format: 0,
                mip_levels: 1,
                array_layers: 1,
                gpu_virtual_address: 0,
                flags: 0,
                usage: 0,
                internal_flags: 0,
                reserved: 0,
            },
        ));
    }
    if resources.len() < wanted.len() {
        let n = STATS[5].fetch_add(1, Relaxed) + 1;
        if n <= 4 || n.is_power_of_two() {
            tracing::warn!(n, "Streamline: a resource of the upscale without a host copy; not tagged");
        }
        return;
    }
    let _ = (width, height);
    let tags: Vec<ResourceTag> = resources
        .iter_mut()
        .map(|((kind, [width, height]), resource)| ResourceTag {
            base: Base::new(RESOURCE_TAG, 1),
            resource,
            kind: *kind,
            lifecycle: lifecycle(no_copies(), *kind, generating),
            extent: Extent { top: 0, left: 0, width: *width, height: *height },
        })
        .collect();
    let view = viewport();
    // The list, with the barriers held so far recorded first.
    let commands: &windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList = &host.list;
    // SAFETY: Streamline's token, filled structures alive for the call, and
    // an open list of ours.
    let set = unsafe { (api.set_tag_for_frame)(token as *const c_void, &view, tags.as_ptr(), tags.len() as u32, commands.as_raw()) };
    let n = STATS[2].fetch_add(1, Relaxed) + 1;
    let failed = if set != 0 { STATS[5].fetch_add(1, Relaxed) + 1 } else { 0 };
    note("tags in the list", n, set, failed);
    if upscales && set == 0 {
        evaluate_dlss(api, token, frame, commands.as_raw());
    }
    crate::list::replay_state(list);
    if set == 0 {
        tagged_in(host, frame);
    }
}

// ---- DLSS in the place of the title's FidelityFX (`VICTORY_DLSS=1`) ----

/// `sl::DLSSOptions` (version 3).
#[repr(C)]
struct DlssOptions {
    base: Base,
    mode: u32,
    output_width: u32,
    output_height: u32,
    sharpness: f32,
    pre_exposure: f32,
    exposure_scale: f32,
    color_buffers_hdr: u8,
    indicator_invert_x: u8,
    indicator_invert_y: u8,
    dlaa_preset: u32,
    quality_preset: u32,
    balanced_preset: u32,
    performance_preset: u32,
    ultra_performance_preset: u32,
    ultra_quality_preset: u32,
    use_auto_exposure: u8,
    alpha_upscaling_enabled: u8,
}

const DLSS_OPTIONS: Guid = Guid { d1: 0x6ac8_26e4, d2: 0x4c61, d3: 0x4101, d4: [0xa9, 0x2d, 0x63, 0x8d, 0x42, 0x10, 0x57, 0xb8] };

/// Buffer types (`sl::kBufferType*`) DLSS reads and writes.
const BUFFER_SCALING_INPUT_COLOR: u32 = 3;
const BUFFER_SCALING_OUTPUT_COLOR: u32 = 4;

/// `VICTORY_DLSS=1` (with `VICTORY_STREAMLINE=1`): DLSS upscales the
/// title's picture where it asks its FidelityFX for it, and the title's
/// FidelityFX DLLs are not mapped at all (the user, 28/11: "quero remover o
/// FSR por completo"). Read before Streamline starts (`victory_hle` asks it
/// while the title's DLLs are mapped).
pub fn dlss_replaces_fsr() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_DLSS").is_some_and(|v| v == "1"))
}

/// DLSS upscales ([`dlss_replaces_fsr`], and Streamline is asked for).
pub(crate) fn dlss() -> bool {
    on() && dlss_replaces_fsr()
}

/// The DLSS model (`sl::DLSSPreset`: 0 the default, 10 to 13 J, K, L, M),
/// from `VICTORY_DLSS_PRESET` (a letter) and the menu (F1).
static PRESET: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

pub(crate) fn dlss_preset() -> u32 {
    use std::sync::atomic::Ordering::Relaxed;
    let p = PRESET.load(Relaxed);
    if p != u32::MAX {
        return p;
    }
    let from_env = match std::env::var("VICTORY_DLSS_PRESET").ok().as_deref().map(str::trim) {
        Some("J" | "j") => 10,
        Some("K" | "k") => 11,
        Some("L" | "l") => 12,
        Some("M" | "m") => 13,
        _ => 0,
    };
    PRESET.store(from_env, Relaxed);
    from_env
}

/// The model the driver has put in the place of the one asked for (NVIDIA's
/// app, for the program or for all; `dlss_preset`'s numbers, 0: none so far).
static DRIVER_MODEL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// What a line of NGX's log says of it.
fn driver_model_in(text: &str) -> Option<u32> {
    let (_, rest) = text.split_once("[SuperSampling] Override Reported: ModelPreset, Value: ")?;
    let (value, rest) = rest.split_once(',')?;
    rest.contains("Applied: Yes").then(|| value.trim().parse().ok())?
}

/// Its letter ("": the driver leaves the model alone, or it is not known).
pub(crate) fn driver_model() -> &'static str {
    dlss_preset_name(DRIVER_MODEL.load(std::sync::atomic::Ordering::Relaxed))
}

/// The model's letter ("" for the default).
pub(crate) fn dlss_preset_name(p: u32) -> &'static str {
    match p {
        10 => "J",
        11 => "K",
        12 => "L",
        13 => "M",
        _ => "",
    }
}

/// The DLSS mode (`sl::DLSSMode`) whose scale is the title's: the title
/// picks its render size (DLSS only follows it).
fn dlss_mode(render: [u32; 2], output: [u32; 2]) -> u32 {
    let ratio = output[0] as f32 / render[0].max(1) as f32;
    match ratio {
        r if r < 1.05 => 6,  // DLAA
        r if r < 1.55 => 3,  // quality
        r if r < 1.75 => 2,  // balanced
        r if r < 2.2 => 1,   // performance
        _ => 4,              // ultra performance
    }
}

/// The mode's name, for the panel and the log.
pub(crate) fn dlss_mode_name(mode: u32) -> &'static str {
    match mode {
        6 => "DLAA",
        3 => "QUALIDADE",
        2 => "BALANCEADO",
        1 => "DESEMPENHO",
        4 => "ULTRA DESEMPENHO",
        _ => "--",
    }
}

/// The last options DLSS was given (mode, output, preset, pre-exposure bits):
/// set again only when they change.
static OPTIONS_SET: std::sync::Mutex<Option<(u32, [u32; 2], u32, u32)>> = std::sync::Mutex::new(None);
/// The mode in use, for the panel.
static MODE_NOW: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub(crate) fn dlss_mode_now() -> u32 {
    MODE_NOW.load(std::sync::atomic::Ordering::Relaxed)
}

/// DLSS's options for this frame (`slDLSSSetOptions`): the title's scale,
/// its output size, the colour as HDR with its exposure found by DLSS (the
/// title's upscaler context asks for both: flags 0x29), the model.
fn dlss_options(inputs: &UpscaleInputs) {
    use std::sync::atomic::Ordering::Relaxed;
    static SET: OnceLock<Option<SlDlssSetOptions>> = OnceLock::new();
    let Some(set) = *SET.get_or_init(|| {
        let api = api()?;
        let mut f: *mut c_void = std::ptr::null_mut();
        // SAFETY: a NUL-terminated name and an out pointer.
        let got = unsafe { (api.get_feature_function)(DLSS, c"slDLSSSetOptions".as_ptr(), &mut f) };
        tracing::info!("Streamline: slDLSSSetOptions found: {}", result_name(got));
        // SAFETY: the SDK's function of this type (`sl_dlss.h`).
        (got == 0 && !f.is_null()).then(|| unsafe { std::mem::transmute::<*mut c_void, SlDlssSetOptions>(f) })
    }) else {
        return;
    };
    let mode = dlss_mode(inputs.render, inputs.output_size);
    let preset = dlss_preset();
    let exposure = if inputs.pre_exposure > 0.0 { inputs.pre_exposure } else { 1.0 };
    let key = (mode, inputs.output_size, preset, exposure.to_bits());
    let mut last = OPTIONS_SET.lock().unwrap_or_else(|e| e.into_inner());
    if *last == Some(key) {
        return;
    }
    let options = DlssOptions {
        base: Base::new(DLSS_OPTIONS, 3),
        mode,
        output_width: inputs.output_size[0],
        output_height: inputs.output_size[1],
        sharpness: 0.0,
        pre_exposure: exposure,
        exposure_scale: 1.0,
        color_buffers_hdr: TRUE,
        indicator_invert_x: FALSE,
        indicator_invert_y: FALSE,
        dlaa_preset: preset,
        quality_preset: preset,
        balanced_preset: preset,
        performance_preset: preset,
        ultra_performance_preset: preset,
        ultra_quality_preset: preset,
        use_auto_exposure: TRUE,
        alpha_upscaling_enabled: FALSE,
    };
    let view = viewport();
    // SAFETY: filled structures of the SDK's layout; Streamline keeps a copy.
    let done = unsafe { set(&view, &options) };
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, Relaxed) + 1;
    if done != 0 || n <= 8 || n.is_power_of_two() {
        tracing::info!(
            "Streamline: DLSS options {n}: {} {}x{} > {}x{}, model {}, pre-exposure {exposure:.3}: {}",
            dlss_mode_name(mode),
            inputs.render[0],
            inputs.render[1],
            inputs.output_size[0],
            inputs.output_size[1],
            match dlss_preset_name(preset) {
                "" => "default",
                p => p,
            },
            result_name(done)
        );
    }
    if done == 0 {
        *last = Some(key);
        MODE_NOW.store(mode, Relaxed);
    }
}

/// Since the start: DLSS evaluations, and those that failed.
static EVALUATED: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

/// DLSS, recorded into `commands` (an open list of ours) for frame
/// `token`, out of what was tagged for it just now.
fn evaluate_dlss(api: &Api, token: usize, frame: u32, commands: *mut c_void) {
    use std::sync::atomic::Ordering::Relaxed;
    let Some(evaluate) = api.evaluate_feature else {
        return;
    };
    let view = viewport();
    let inputs: [*const Base; 1] = [std::ptr::from_ref(&view).cast()];
    // One at a time: the frames' lists are made by threads of ours side by
    // side, and Streamline does not keep them apart. One came while another
    // made the feature anew (40 ms), found the old one gone, made it again,
    // and so on every frame: 62 evaluations failed and 5 GB of the card's
    // memory were gone (a player's run of 1/12, the model changed).
    // (The frame evaluated last: the history NGX keeps goes from one to the
    // next in the order they are recorded.)
    static LAST: std::sync::Mutex<u32> = std::sync::Mutex::new(0);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: Streamline's token, a viewport alive for the call, an open list.
    let done = unsafe { evaluate(DLSS, token as *const c_void, inputs.as_ptr(), 1, commands) };
    if frame != last.wrapping_add(1) && *last != 0 {
        static OUT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = OUT.fetch_add(1, Relaxed) + 1;
        if n <= 8 || n.is_power_of_two() {
            tracing::warn!(n, frame, after = *last, "Streamline: DLSS evaluated frames out of order");
        }
    }
    *last = frame;
    drop(last);
    let n = EVALUATED[0].fetch_add(1, Relaxed) + 1;
    let failed = if done != 0 { EVALUATED[1].fetch_add(1, Relaxed) + 1 } else { 0 };
    note("DLSS evaluated", n, done, failed);
}

/// The frame's constants: a perspective projection made of the vertical
/// field of view, the render size's aspect and near and far (depth
/// inverted, as the title's upscaler is told), no camera matrices of the
/// title's own (camera motion is in the motion vectors), motion vectors in
/// render pixels.
fn constants(i: &UpscaleInputs) -> Constants {
    let [width, height] = [i.render[0].max(1) as f32, i.render[1].max(1) as f32];
    let (near, far) = (i.near.min(i.far).max(1e-4), i.near.max(i.far));
    let aspect = width / height;
    let y = 1.0 / (i.fov.max(1e-3) * 0.5).tan();
    let x = y / aspect;
    // Row vectors (v * M), z from 1 at near to 0 at far.
    let a = near / (near - far);
    let b = -far * near / (near - far);
    let view_to_clip = [x, 0.0, 0.0, 0.0, 0.0, y, 0.0, 0.0, 0.0, 0.0, a, 1.0, 0.0, 0.0, b, 0.0];
    let identity = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    Constants {
        base: Base::new(CONSTANTS, 2),
        camera_view_to_clip: view_to_clip,
        clip_to_camera_view: inverse(&view_to_clip).unwrap_or(identity),
        clip_to_lens_clip: identity,
        clip_to_prev_clip: identity,
        prev_clip_to_clip: identity,
        jitter_offset: i.jitter,
        mvec_scale: [i.motion_scale[0] / width, i.motion_scale[1] / height],
        camera_pinhole_offset: [0.0, 0.0],
        camera_pos: [0.0, 0.0, 0.0],
        camera_up: [0.0, 1.0, 0.0],
        camera_right: [1.0, 0.0, 0.0],
        camera_fwd: [0.0, 0.0, 1.0],
        camera_near: near,
        camera_far: far,
        camera_fov: i.fov,
        camera_aspect_ratio: aspect,
        motion_vectors_invalid_value: INVALID_FLOAT,
        depth_inverted: TRUE,
        camera_motion_included: TRUE,
        motion_vectors_3d: FALSE,
        reset: if i.reset { TRUE } else { FALSE },
        orthographic_projection: FALSE,
        motion_vectors_dilated: FALSE,
        motion_vectors_jittered: FALSE,
        min_relative_linear_depth_object_separation: 40.0,
    }
}

/// The inverse of a 4x4 matrix (rows of four), if it has one.
fn inverse(m: &[f32; 16]) -> Option<[f32; 16]> {
    let mut a = [[0f64; 8]; 4];
    for r in 0..4 {
        for c in 0..4 {
            a[r][c] = f64::from(m[r * 4 + c]);
        }
        a[r][4 + r] = 1.0;
    }
    for c in 0..4 {
        let pivot = (c..4).max_by(|&p, &q| a[p][c].abs().total_cmp(&a[q][c].abs()))?;
        if a[pivot][c].abs() < 1e-12 {
            return None;
        }
        a.swap(c, pivot);
        let d = a[c][c];
        for k in 0..8 {
            a[c][k] /= d;
        }
        for r in 0..4 {
            if r != c {
                let f = a[r][c];
                for k in 0..8 {
                    a[r][k] -= f * a[c][k];
                }
            }
        }
    }
    let mut out = [0f32; 16];
    for r in 0..4 {
        for c in 0..4 {
            out[r * 4 + c] = a[r][4 + c] as f32;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drivers_model_is_read_from_the_log() {
        let line = "[Unknown(32765)] [2026-12-01 12:09:47] [NGXOverrideStatusCallback:2325] Feature [SuperSampling] Override Reported: ModelPreset, Value: 11, Requested: Yes, Applied: Yes, Is Latest: Yes";
        assert_eq!(driver_model_in(line), Some(11));
        assert_eq!(driver_model_in(&line.replace("Applied: Yes", "Applied: No")), None);
        assert_eq!(driver_model_in("Feature [SuperSampling] Override Reported: ScalingFactor, Value: 0.000000, Requested: Yes"), None);
        assert_eq!((dlss_preset_name(11), dlss_preset_name(0)), ("K", ""));
    }

    /// The structures are the SDK's sizes (x64, SDK 2.14.16).
    #[test]
    fn structures_have_the_sdk_layout() {
        assert_eq!(size_of::<Base>(), 32);
        assert_eq!(size_of::<Preferences>(), 144);
        assert_eq!(size_of::<AdapterInfo>(), 56);
        assert_eq!(size_of::<FeatureVersion>(), 56);
        assert_eq!(size_of::<FeatureRequirements>(), 184);
        assert_eq!(size_of::<Viewport>(), 40);
        assert_eq!(size_of::<Resource>(), 112);
        assert_eq!(size_of::<ResourceTag>(), 64);
        assert_eq!(size_of::<Constants>(), 456);
        assert_eq!(std::mem::offset_of!(Constants, jitter_offset), 352);
        assert_eq!(std::mem::offset_of!(Constants, camera_near), 424);
        assert_eq!(std::mem::offset_of!(Constants, depth_inverted), 444);
        assert_eq!(std::mem::offset_of!(Constants, min_relative_linear_depth_object_separation), 452);
        assert_eq!(std::mem::offset_of!(Resource, native), 40);
        assert_eq!(std::mem::offset_of!(Resource, state), 64);
        assert_eq!(std::mem::offset_of!(Resource, gpu_virtual_address), 88);
        assert_eq!(size_of::<DlssOptions>(), 88);
        assert_eq!(std::mem::offset_of!(DlssOptions, color_buffers_hdr), 56);
        assert_eq!(std::mem::offset_of!(DlssOptions, dlaa_preset), 60);
        assert_eq!(std::mem::offset_of!(DlssOptions, use_auto_exposure), 84);
    }

    /// What DLSS alone reads need not be copied; what frame generation reads
    /// at the present must be.
    #[test]
    fn only_what_is_read_at_the_present_is_copied() {
        let kinds = [BUFFER_DEPTH, BUFFER_MOTION_VECTORS, BUFFER_SCALING_INPUT_COLOR, BUFFER_SCALING_OUTPUT_COLOR];
        for kind in kinds {
            assert_eq!(lifecycle(false, kind, false), ONLY_VALID_NOW);
            assert_eq!(lifecycle(false, kind, true), ONLY_VALID_NOW);
            assert_eq!(lifecycle(true, kind, false), VALID_UNTIL_EVALUATE);
        }
        assert_eq!(kinds.map(|k| lifecycle(true, k, true)), [ONLY_VALID_NOW, ONLY_VALID_NOW, VALID_UNTIL_EVALUATE, VALID_UNTIL_EVALUATE]);
    }

    /// The title's scale picks the mode: 1280x720 to 1920x1080 is quality.
    #[test]
    fn the_mode_follows_the_titles_scale() {
        assert_eq!(dlss_mode([1280, 720], [1920, 1080]), 3);
        assert_eq!(dlss_mode([1920, 1080], [1920, 1080]), 6);
        assert_eq!(dlss_mode([960, 540], [1920, 1080]), 1);
        assert_eq!(dlss_mode([1129, 635], [1920, 1080]), 2);
        assert_eq!(dlss_mode([640, 360], [1920, 1080]), 4);
    }

    /// The projection maps near to depth 1 and far to 0 (inverted), and
    /// its inverse undoes it.
    #[test]
    fn the_projection_is_inverted_depth() {
        let i = UpscaleInputs { render: [1280, 720], near: 10000.0, far: 0.1, fov: 0.866, motion_scale: [1.0, 1.0], ..Default::default() };
        let c = constants(&i);
        let m = &c.camera_view_to_clip;
        let depth = |z: f32| (z * m[10] + m[14]) / (z * m[11] + m[15]);
        assert!((depth(0.1) - 1.0).abs() < 1e-4);
        assert!(depth(10000.0).abs() < 1e-4);
        let inv = &c.clip_to_camera_view;
        for r in 0..4 {
            for col in 0..4 {
                let v: f32 = (0..4).map(|k| m[r * 4 + k] * inv[k * 4 + col]).sum();
                assert!((v - if r == col { 1.0 } else { 0.0 }).abs() < 1e-3, "{r} {col} {v}");
            }
        }
        assert!((c.mvec_scale[0] - 1.0 / 1280.0).abs() < 1e-9);
        assert_eq!((c.camera_near, c.camera_far), (0.1, 10000.0));
    }
}

// ---- Second part: frames made (with `VICTORY_FRAMEGEN=1`) ----

/// `sl::DLSSGOptions` (version 5).
#[repr(C)]
struct DlssgOptions {
    base: Base,
    mode: u32,
    num_frames_to_generate: u32,
    flags: u32,
    dynamic_res_width: u32,
    dynamic_res_height: u32,
    num_back_buffers: u32,
    mvec_depth_width: u32,
    mvec_depth_height: u32,
    color_width: u32,
    color_height: u32,
    color_buffer_format: u32,
    mvec_buffer_format: u32,
    depth_buffer_format: u32,
    hud_less_buffer_format: u32,
    ui_buffer_format: u32,
    on_error_callback: *const c_void,
    reserved15: u8,
    queue_parallelism_mode: u32,
    enable_user_interface_recomposition: u8,
    dynamic_target_frame_rate: f32,
}

const DLSSG_OPTIONS: Guid = Guid { d1: 0xfac5_f1cb, d2: 0x2dfd, d3: 0x4f36, d4: [0xa1, 0xe6, 0x3a, 0x9e, 0x86, 0x52, 0x56, 0xc5] };

/// `sl::DLSSGState` (version 4).
#[repr(C)]
struct DlssgState {
    base: Base,
    estimated_vram_usage_in_bytes: u64,
    status: u32,
    min_width_or_height: u32,
    num_frames_actually_presented: u32,
    num_frames_to_generate_max: u32,
    reserved4: u8,
    is_vsync_support_available: u8,
    inputs_processing_completion_fence: *mut c_void,
    last_present_inputs_processing_completion_fence_value: u64,
    is_dynamic_mfg_supported: u8,
}

const DLSSG_STATE: Guid = Guid { d1: 0xcc8a_c8e1, d2: 0xa179, d3: 0x44f5, d4: [0x97, 0xfa, 0xe7, 0x41, 0x12, 0xf9, 0xbc, 0x61] };

/// `sl::ReflexOptions` (version 1).
#[repr(C)]
struct ReflexOptions {
    base: Base,
    mode: u32,
    frame_limit_us: u32,
    use_markers_to_optimize: bool,
    virtual_key: u16,
    id_thread: u32,
}

const REFLEX_OPTIONS: Guid = Guid { d1: 0xf03a_f81a, d2: 0x6d0b, d3: 0x4902, d4: [0xa6, 0x51, 0xc4, 0x96, 0x5e, 0x21, 0x54, 0x34] };

/// Latency markers (`sl::PCLMarker`).
const SIMULATION_START: u32 = 0;
const SIMULATION_END: u32 = 1;
const RENDER_SUBMIT_START: u32 = 2;
const RENDER_SUBMIT_END: u32 = 3;
const PRESENT_START: u32 = 4;
const PRESENT_END: u32 = 5;

type SlDlssgSetOptions = unsafe extern "C" fn(*const Viewport, *const DlssgOptions) -> i32;
type SlDlssgGetState = unsafe extern "C" fn(*const Viewport, *mut DlssgState, *const DlssgOptions) -> i32;
type SlReflexSetOptions = unsafe extern "C" fn(*const ReflexOptions) -> i32;
type SlPclSetMarker = unsafe extern "C" fn(u32, *const c_void) -> i32;

/// The features' functions frame generation needs.
struct Frames {
    set_options: SlDlssgSetOptions,
    get_state: SlDlssgGetState,
    set_marker: SlPclSetMarker,
}

static FRAMES_API: OnceLock<Option<Frames>> = OnceLock::new();

/// [`Frames`], fetched once (after the device was set), with Reflex on.
fn frames_api() -> Option<&'static Frames> {
    FRAMES_API
        .get_or_init(|| {
            let api = api()?;
            let function = |feature: u32, name: &CStr| {
                let mut f: *mut c_void = std::ptr::null_mut();
                // SAFETY: a NUL-terminated name and an out pointer.
                let got = unsafe { (api.get_feature_function)(feature, name.as_ptr(), &mut f) };
                if got != 0 || f.is_null() {
                    tracing::warn!("Streamline: no {name:?}: {}", result_name(got));
                    return None;
                }
                Some(f as usize)
            };
            // SAFETY: the SDK's functions of these types (`sl_dlss_g.h`, `sl_reflex.h`, `sl_pcl.h`).
            let (set_options, get_state, reflex, set_marker) = unsafe {
                (
                    std::mem::transmute::<usize, SlDlssgSetOptions>(function(DLSS_G, c"slDLSSGSetOptions")?),
                    std::mem::transmute::<usize, SlDlssgGetState>(function(DLSS_G, c"slDLSSGGetState")?),
                    std::mem::transmute::<usize, SlReflexSetOptions>(function(REFLEX, c"slReflexSetOptions")?),
                    std::mem::transmute::<usize, SlPclSetMarker>(function(PCL, c"slPCLSetMarker")?),
                )
            };
            // Frame generation needs Reflex on.
            let options = ReflexOptions {
                base: Base::new(REFLEX_OPTIONS, 1),
                mode: 1,
                frame_limit_us: 0,
                use_markers_to_optimize: false,
                virtual_key: 0,
                id_thread: 0,
            };
            // SAFETY: a filled structure of the SDK's layout.
            let set = unsafe { reflex(&options) };
            tracing::info!("Streamline: Reflex low latency on: {}", result_name(set));
            Some(Frames { set_options, get_state, set_marker })
        })
        .as_ref()
}

/// The frames' tokens by number (the last few).
static TOKENS: std::sync::Mutex<[(u32, usize); 16]> = std::sync::Mutex::new([(0, 0); 16]);

fn remember_token(frame: u32, token: usize) {
    TOKENS.lock().unwrap_or_else(|e| e.into_inner())[frame as usize % 16] = (frame, token);
}

fn token_of(frame: u32) -> Option<usize> {
    let tokens = TOKENS.lock().unwrap_or_else(|e| e.into_inner());
    let (n, token) = tokens[frame as usize % 16];
    (n == frame && token != 0).then_some(token)
}

/// Sets latency marker `marker` for frame `token`.
fn marker(marker: u32, token: usize) {
    if let Some(frames) = frames_api() {
        // SAFETY: Streamline's token.
        unsafe { (frames.set_marker)(marker, token as *const c_void) };
    }
}

/// Host lists tagged for a frame and not submitted yet: (list, frame).
static TAGGED: std::sync::Mutex<Vec<(usize, u32)>> = std::sync::Mutex::new(Vec::new());
/// The newest frame whose lists were submitted (in the title's order).
static SUBMITTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// The frame the last present showed.
static PRESENTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Host list `list` was tagged for `frame`. (Known by its D3D12 list: the
/// host list itself moves when a submission takes it, `crate::list::Detached`.)
fn tagged_in(list: &crate::host::HostList, frame: u32) {
    let at = list.list.identity();
    let mut tagged = TAGGED.lock().unwrap_or_else(|e| e.into_inner());
    tagged.retain(|&(l, _)| l != at);
    tagged.push((at, frame));
    // (Lists recorded and never submitted.)
    if tagged.len() > 64 {
        tagged.remove(0);
    }
}

/// A submission of `runs` goes to the queue (in the title's order): the
/// frame its tagged lists belong to is the one the next present shows.
pub(crate) fn submitted(runs: &[&crate::host::HostList]) {
    if !framegen() {
        return;
    }
    let mut tagged = TAGGED.lock().unwrap_or_else(|e| e.into_inner());
    if tagged.is_empty() {
        return;
    }
    for run in runs {
        let at = run.list.identity();
        if let Some(i) = tagged.iter().position(|&(l, _)| l == at) {
            let (_, frame) = tagged.swap_remove(i);
            SUBMITTED.fetch_max(frame, std::sync::atomic::Ordering::Relaxed);
            if let Some(token) = token_of(frame) {
                marker(RENDER_SUBMIT_END, token);
            }
        }
    }
}

/// Frames to make between two of the title's: `VICTORY_FRAMEGEN_X` at the
/// start (1: twice the frames; up to what the card can, [`FRAMES_MOST`]; 0:
/// started but off, for the menu to switch on), then the menu's
/// ([`set_frames`]); 0: frame generation off.
static FRAMES_WANTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);
/// The most frames the card makes per frame (`numFramesToGenerateMax`, as
/// last said; 1 until then).
static FRAMES_MOST: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

fn frames_to_make() -> u32 {
    use std::sync::atomic::Ordering::Relaxed;
    let n = FRAMES_WANTED.load(Relaxed);
    if n != u32::MAX {
        return n;
    }
    let asked = std::env::var("VICTORY_FRAMEGEN_X").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(1u32).min(5);
    let _ = FRAMES_WANTED.compare_exchange(u32::MAX, asked, Relaxed, Relaxed);
    FRAMES_WANTED.load(Relaxed)
}

/// The menu: frames to make between two of the title's (0: off), from the
/// next present on. Only with frame generation started ([`framegen`]).
pub(crate) fn set_frames(n: u32) {
    FRAMES_WANTED.store(n.min(5), std::sync::atomic::Ordering::Relaxed);
}

/// For the menu: whether frame generation was started (it needs a start
/// with `VICTORY_FRAMEGEN=1`), the frames it makes per frame now (0: off),
/// and the most the card can.
pub(crate) fn frames_now() -> (bool, u32, u32) {
    use std::sync::atomic::Ordering::Relaxed;
    let started = framegen() && present_queue().is_some();
    let most = FRAMES_MOST.load(Relaxed).max(1);
    (started, if started { frames_to_make().min(most) } else { 0 }, most)
}

/// Whether frame generation is on now, the sizes it was last told, and the
/// frames it makes.
static GENERATING: std::sync::Mutex<(bool, [u32; 4], u32)> = std::sync::Mutex::new((false, [0; 4], 0));
/// Presents seen, for the state line.
static PRESENTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Right before the present of a swap chain made through Streamline
/// ([`present_queue`]) of `width` x `height` with `buffers` buffers: frame
/// generation on for the frame being shown, if its inputs were tagged,
/// else off (menus and loading screens: the title's upscale does not run).
/// Returns that frame's token for [`presented`].
pub(crate) fn presenting(width: u32, height: u32, buffers: u32) -> Option<usize> {
    use std::sync::atomic::Ordering::Relaxed;
    if !framegen() {
        return None;
    }
    let frames = frames_api()?;
    let frame = SUBMITTED.load(Relaxed);
    let fresh = frame != 0 && frame != PRESENTED.swap(frame, Relaxed);
    let token = fresh.then(|| token_of(frame)).flatten();
    let render = *LAST_RENDER.lock().unwrap_or_else(|e| e.into_inner());
    let made = frames_to_make().min(FRAMES_MOST.load(Relaxed).max(1));
    let wanted = token.is_some() && made > 0;
    let sizes = [width, height, render[0], render[1]];
    let mut generating = GENERATING.lock().unwrap_or_else(|e| e.into_inner());
    if generating.0 != wanted || (wanted && (generating.1 != sizes || generating.2 != made)) {
        let options = DlssgOptions {
            base: Base::new(DLSSG_OPTIONS, 5),
            mode: u32::from(wanted),
            num_frames_to_generate: made.max(1),
            // `eRetainResourcesWhenOff`: menus switch it off and on.
            flags: 1 << 3,
            dynamic_res_width: 0,
            dynamic_res_height: 0,
            num_back_buffers: buffers,
            mvec_depth_width: render[0],
            mvec_depth_height: render[1],
            color_width: width,
            color_height: height,
            color_buffer_format: 0,
            mvec_buffer_format: 0,
            depth_buffer_format: 0,
            hud_less_buffer_format: 0,
            ui_buffer_format: 0,
            on_error_callback: std::ptr::null(),
            reserved15: 2,
            queue_parallelism_mode: 0,
            enable_user_interface_recomposition: 0,
            dynamic_target_frame_rate: 0.0,
        };
        let view = viewport();
        // SAFETY: a filled structure of the SDK's layout; on the presenting thread only.
        let set = unsafe { (frames.set_options)(&view, &options) };
        tracing::info!(
            on = wanted,
            frames = made,
            width,
            height,
            render = format_args!("{}x{}", render[0], render[1]),
            "Streamline: frame generation set: {}",
            result_name(set)
        );
        *generating = (wanted, sizes, made);
    }
    drop(generating);
    let n = PRESENTS.fetch_add(1, Relaxed) + 1;
    // (Once early, for the most frames the card makes; then now and then.)
    if n == 2 || n % 300 == 0 {
        state_line(frames);
    }
    let token = token?;
    marker(PRESENT_START, token);
    Some(token)
}

/// Right after that present.
pub(crate) fn presented(token: Option<usize>) {
    if let Some(token) = token {
        marker(PRESENT_END, token);
    }
}

/// What frame generation says of itself.
fn state_line(frames: &Frames) {
    // SAFETY: zero is valid for every member; the header is set below.
    let mut state: DlssgState = unsafe { std::mem::zeroed() };
    state.base = Base::new(DLSSG_STATE, 4);
    let view = viewport();
    // SAFETY: a filled structure of the SDK's layout; on the presenting thread.
    let got = unsafe { (frames.get_state)(&view, &mut state, std::ptr::null()) };
    if got == 0 && state.num_frames_to_generate_max > 0 {
        FRAMES_MOST.store(state.num_frames_to_generate_max, std::sync::atomic::Ordering::Relaxed);
    }
    tracing::info!(
        "Streamline: frame generation state [{}]: status {:#x} (1 resolution too low, 2 Reflex not seen, 4 HDR format, 8 constants invalid, 16 back buffer index not asked), {} frames presented since the last look, up to {} made per frame, about {} MB",
        result_name(got),
        state.status,
        state.num_frames_actually_presented,
        state.num_frames_to_generate_max,
        state.estimated_vram_usage_in_bytes >> 20
    );
}

/// The render size of the last upscale.
static LAST_RENDER: std::sync::Mutex<[u32; 2]> = std::sync::Mutex::new([0; 2]);

/// The direct queue Streamline knows (made through its device), for the
/// swap chain; set by [`make_queue`].
static PRESENT_QUEUE: OnceLock<windows::Win32::Graphics::Direct3D12::ID3D12CommandQueue> = OnceLock::new();

/// With [`framegen`]: the host's direct queue, made through Streamline's
/// device so that it knows it; the queue it returns is ours (its native
/// one), the proxy is kept for the swap chain ([`present_queue`]). `None`:
/// made as before.
pub(crate) fn make_queue(
    device: &ID3D12Device,
    desc: &windows::Win32::Graphics::Direct3D12::D3D12_COMMAND_QUEUE_DESC,
) -> Option<windows::Win32::Graphics::Direct3D12::ID3D12CommandQueue> {
    use windows::Win32::Graphics::Direct3D12::ID3D12CommandQueue;
    if !framegen() {
        return None;
    }
    let api = api()?;
    let mut raw = device.clone().into_raw();
    // SAFETY: a pointer to an interface we hold a reference of.
    let upgraded = unsafe { (api.upgrade_interface)(&mut raw) };
    if upgraded != 0 || raw.is_null() {
        tracing::warn!("Streamline: the device was not upgraded: {}", result_name(upgraded));
        return None;
    }
    // SAFETY: the proxy Streamline gave, with a reference for us.
    let proxy = unsafe { ID3D12Device::from_raw(raw) };
    // SAFETY: a plain creation, through the proxy.
    let queue: ID3D12CommandQueue = match unsafe { proxy.CreateCommandQueue(desc) } {
        Ok(q) => q,
        Err(e) => {
            tracing::warn!(error = %e, "Streamline: no queue through its device");
            return None;
        }
    };
    let mut native: *mut c_void = std::ptr::null_mut();
    // SAFETY: a live interface and an out pointer.
    let got = unsafe { (api.get_native_interface)(queue.as_raw(), &mut native) };
    // SAFETY: borrowed, given a reference of our own.
    let ours = (got == 0 && !native.is_null())
        .then(|| unsafe { ID3D12CommandQueue::from_raw_borrowed(&native) }.cloned())
        .flatten()
        .unwrap_or_else(|| queue.clone());
    tracing::info!(native = got == 0, "Streamline: the host's queue made through its device");
    let _ = PRESENT_QUEUE.set(queue);
    std::mem::forget(proxy);
    Some(ours)
}

/// The queue the swap chain is made on ([`make_queue`]), if frame
/// generation is on.
pub(crate) fn present_queue() -> Option<&'static windows::Win32::Graphics::Direct3D12::ID3D12CommandQueue> {
    PRESENT_QUEUE.get()
}

/// `factory`, upgraded to Streamline's proxy (it makes the swap chain whose
/// presents it takes over).
pub(crate) fn upgrade_factory(
    factory: &windows::Win32::Graphics::Dxgi::IDXGIFactory2,
) -> Option<windows::Win32::Graphics::Dxgi::IDXGIFactory2> {
    let api = api()?;
    let mut raw = factory.clone().into_raw();
    // SAFETY: a pointer to an interface we hold a reference of.
    let upgraded = unsafe { (api.upgrade_interface)(&mut raw) };
    if upgraded != 0 || raw.is_null() {
        tracing::warn!("Streamline: the DXGI factory was not upgraded: {}", result_name(upgraded));
        return None;
    }
    // SAFETY: the proxy Streamline gave, with a reference for us.
    Some(unsafe { windows::Win32::Graphics::Dxgi::IDXGIFactory2::from_raw(raw) })
}

#[cfg(test)]
mod frames_tests {
    use super::*;

    /// The structures of the second part are the SDK's sizes too.
    #[test]
    fn frame_generation_structures_have_the_sdk_layout() {
        assert_eq!(size_of::<DlssgOptions>(), 120);
        assert_eq!(std::mem::offset_of!(DlssgOptions, on_error_callback), 96);
        assert_eq!(std::mem::offset_of!(DlssgOptions, queue_parallelism_mode), 108);
        assert_eq!(std::mem::offset_of!(DlssgOptions, dynamic_target_frame_rate), 116);
        assert_eq!(size_of::<DlssgState>(), 88);
        assert_eq!(std::mem::offset_of!(DlssgState, inputs_processing_completion_fence), 64);
        assert_eq!(size_of::<ReflexOptions>(), 48);
        assert_eq!(std::mem::offset_of!(ReflexOptions, virtual_key), 42);
    }
}
