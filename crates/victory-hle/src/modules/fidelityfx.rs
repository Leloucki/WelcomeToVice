//! `amd_fidelityfx_loader_xbox.dll`, the title's own AMD FidelityFX (FSR 4
//! on this console): its calls go through us to the title's DLL. The first
//! step of DLSS in FSR's place (`colab/dlss-desenho.md`, as OptiScaler does
//! on the PC): with `VICTORY_FFX_WATCH=1` what the title asks of the
//! upscaler is noted, and nothing is changed. Off, the title binds its DLL
//! directly, as before.
//!
//! The title imports four of the FidelityFX API's functions (checked in
//! v1.0.2.1): `ffxCreateContext`, `ffxDestroyContext`, `ffxQuery` and
//! `ffxDispatch`. Each takes a chain of descriptions, each beginning with a
//! header: its type (64 bits) and the next one.
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use windows_sys::Win32::System::LibraryLoader::GetProcAddress;

use crate::{HleModule, hle_export};

const DLL: &str = "amd_fidelityfx_loader_xbox.dll";

/// The API's code for an error with no other name.
const FFX_ERROR: i32 = 1;

/// Description types of the upscaler: its context, its dispatch.
const CREATE_UPSCALE: u64 = 0x0001_0000;
const DISPATCH_UPSCALE: u64 = 0x0001_0001;

/// `VICTORY_FFX_WATCH=1`: the title's FidelityFX calls go through us and
/// are noted. So they do with `VICTORY_FRAMEGEN=1`: its inputs come from
/// the upscale (`victory_gpu::upscale_dispatch`); and with the panel
/// (`VICTORY_PANEL`), which shows the upscale's sizes
/// (`victory_gpu::upscale_seen`).
fn watch() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        ["VICTORY_FFX_WATCH", "VICTORY_FRAMEGEN"].iter().any(|k| std::env::var_os(k).is_some_and(|v| v == "1"))
            || std::env::var_os("VICTORY_PANEL").is_some_and(|v| !v.is_empty() && v != "0")
            || victory_gpu::dlss_replaces_fsr()
    })
}

/// The title's DLL, mapped (0 if it cannot be). With the title's imports of
/// it all ours, nothing else maps it: it is mapped here, once, as the
/// title's own `LoadLibrary` would.
fn title_dll() -> usize {
    static BASE: OnceLock<usize> = OnceLock::new();
    *BASE.get_or_init(|| {
        if let Some(base) = crate::runtime::image_named(DLL) {
            return base;
        }
        match crate::runtime::load_title_dll(DLL) {
            Ok(Some(base)) => {
                tracing::info!(base = format_args!("{base:#x}"), "FidelityFX: the title's {DLL} mapped for its calls");
                base
            }
            Ok(None) => {
                tracing::warn!("FidelityFX: no {DLL} among the title's files");
                0
            }
            Err(e) => {
                tracing::warn!(error = %e, "FidelityFX: the title's {DLL} could not be mapped");
                0
            }
        }
    })
}

/// The title DLL's own export `name` (0 if there is none), looked up once.
fn original(name: &std::ffi::CStr, slot: &OnceLock<usize>) -> usize {
    *slot.get_or_init(|| {
        let base = title_dll();
        if base == 0 {
            return 0;
        }
        // SAFETY: a mapped image and a NUL-terminated name.
        let at = unsafe { GetProcAddress(base as _, name.as_ptr().cast()) }.map_or(0, |f| f as usize);
        if at == 0 {
            tracing::warn!("FidelityFX: the title's {DLL} has no {name:?}");
        }
        at
    })
}

type Call2 = unsafe extern "system" fn(usize, usize) -> i32;
type Call3 = unsafe extern "system" fn(usize, usize, usize) -> i32;

/// With DLSS in the FidelityFX's place (`victory_gpu::dlss_replaces_fsr`):
/// the context handed to the title (any non-null value; it only gives it
/// back to us).
static OUR_CONTEXT: u64 = 0x0D15_5000;

/// The API's code for a description type it does not know.
const FFX_UNKNOWN_DESCTYPE: i32 = 2;

/// Query types of the upscaler: the scale of a quality mode, the render size
/// of one, the jitter's phases, a jitter offset.
const QUERY_RATIO: u64 = 0x0001_0002;
const QUERY_RENDER_SIZE: u64 = 0x0001_0003;
const QUERY_JITTER_PHASES: u64 = 0x0001_0004;
const QUERY_JITTER_OFFSET: u64 = 0x0001_0005;

/// FidelityFX's scale of each quality mode (native, quality, balanced,
/// performance, ultra performance).
fn mode_ratio(mode: u32) -> f32 {
    [1.0, 1.5, 1.7, 2.0, 3.0].get(mode as usize).copied().unwrap_or(1.0)
}

/// FidelityFX's jitter phases for a scale: 8 times its square.
fn jitter_phases(render_width: u32, display_width: u32) -> i32 {
    (8.0 * (display_width as f32 / render_width.max(1) as f32).powi(2)) as i32
}

/// The Halton sequence's `index`th value in `base`.
fn halton(index: i32, base: i32) -> f32 {
    let (mut f, mut result, mut i) = (1.0f32, 0.0f32, index);
    while i > 0 {
        f /= base as f32;
        result += f * (i % base) as f32;
        i = (i as f32 / base as f32).floor() as i32;
    }
    result
}

/// FidelityFX's jitter offset (pixels) of phase `index` of `phases`.
fn jitter_offset(index: i32, phases: i32) -> (f32, f32) {
    let i = index.rem_euclid(phases.max(1)) + 1;
    (halton(i, 2) - 0.5, halton(i, 3) - 0.5)
}

/// What a query of ours answers (DLSS in the FidelityFX's place), as
/// FidelityFX's own upscaler does.
fn answer_query(desc: *mut u8) -> i32 {
    if desc.is_null() {
        return FFX_ERROR;
    }
    let kind = at::<u64>(desc, 0);
    // SAFETY (each write): an out pointer of the description the title
    // passed, of the type its header names.
    match kind {
        QUERY_JITTER_PHASES => {
            let out = at::<*mut i32>(desc, 24);
            if !out.is_null() {
                unsafe { out.write_unaligned(jitter_phases(at(desc, 16), at(desc, 20))) };
            }
        }
        QUERY_JITTER_OFFSET => {
            let (x, y) = jitter_offset(at(desc, 16), at(desc, 20));
            let (out_x, out_y) = (at::<*mut f32>(desc, 24), at::<*mut f32>(desc, 32));
            if !out_x.is_null() {
                unsafe { out_x.write_unaligned(x) };
            }
            if !out_y.is_null() {
                unsafe { out_y.write_unaligned(y) };
            }
        }
        QUERY_RATIO => {
            let out = at::<*mut f32>(desc, 24);
            if !out.is_null() {
                unsafe { out.write_unaligned(mode_ratio(at(desc, 16))) };
            }
        }
        QUERY_RENDER_SIZE => {
            let ratio = mode_ratio(at(desc, 24));
            let (out_w, out_h) = (at::<*mut u32>(desc, 32), at::<*mut u32>(desc, 40));
            if !out_w.is_null() {
                unsafe { out_w.write_unaligned((at::<u32>(desc, 16) as f32 / ratio) as u32) };
            }
            if !out_h.is_null() {
                unsafe { out_h.write_unaligned((at::<u32>(desc, 20) as f32 / ratio) as u32) };
            }
        }
        _ => return FFX_UNKNOWN_DESCTYPE,
    }
    0
}

pub extern "system" fn ffxCreateContext(context: *mut c_void, desc: *const u8, memory: *const c_void) -> i32 {
    if victory_gpu::dlss_replaces_fsr() {
        if context.is_null() {
            return FFX_ERROR;
        }
        // SAFETY: the title's out pointer for its context.
        unsafe { context.cast::<usize>().write_unaligned(std::ptr::from_ref(&OUR_CONTEXT) as usize) };
        note_create(desc, 0);
        tracing::info!("FidelityFX: the context is ours, DLSS upscales in its place (VICTORY_DLSS=1; the AMD DLLs are not mapped)");
        return 0;
    }
    static AT: OnceLock<usize> = OnceLock::new();
    let at = original(c"ffxCreateContext", &AT);
    if at == 0 {
        return FFX_ERROR;
    }
    // SAFETY: the title DLL's function of this type, with the title's arguments.
    let made = unsafe { std::mem::transmute::<usize, Call3>(at)(context as usize, desc as usize, memory as usize) };
    note_create(desc, made);
    made
}

pub extern "system" fn ffxDestroyContext(context: *mut c_void, memory: *const c_void) -> i32 {
    if victory_gpu::dlss_replaces_fsr() {
        tracing::info!(context = format_args!("{context:p}"), "FidelityFX: our context destroyed");
        return 0;
    }
    static AT: OnceLock<usize> = OnceLock::new();
    let at = original(c"ffxDestroyContext", &AT);
    if at == 0 {
        return FFX_ERROR;
    }
    tracing::info!(context = format_args!("{context:p}"), "FidelityFX: a context destroyed");
    // SAFETY: as above.
    unsafe { std::mem::transmute::<usize, Call2>(at)(context as usize, memory as usize) }
}

pub extern "system" fn ffxQuery(context: *mut c_void, desc: *mut u8) -> i32 {
    if victory_gpu::dlss_replaces_fsr() {
        let answered = answer_query(desc);
        static N: AtomicU64 = AtomicU64::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed) + 1;
        if n <= 8 || n.is_power_of_two() || answered != 0 {
            tracing::info!("FidelityFX: query {n} answered by us, {} -> {answered}", if desc.is_null() { "null".into() } else { chain(desc) });
        }
        return answered;
    }
    static AT: OnceLock<usize> = OnceLock::new();
    let at = original(c"ffxQuery", &AT);
    if at == 0 {
        return FFX_ERROR;
    }
    // SAFETY: as above.
    let answered = unsafe { std::mem::transmute::<usize, Call2>(at)(context as usize, desc as usize) };
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed) + 1;
    if n <= 16 || n.is_power_of_two() {
        tracing::info!("FidelityFX: query {n}, {} -> {answered}", chain(desc));
    }
    answered
}

pub extern "system" fn ffxDispatch(context: *mut c_void, desc: *const u8) -> i32 {
    if victory_gpu::dlss_replaces_fsr() {
        if desc.is_null() {
            return FFX_ERROR;
        }
        if at::<u64>(desc, 0) == DISPATCH_UPSCALE {
            let inputs = upscale_inputs(desc);
            victory_gpu::upscale_seen(&inputs);
            victory_gpu::upscale_dispatch(&inputs);
        }
        note_dispatch(context, desc, 0);
        return 0;
    }
    static AT: OnceLock<usize> = OnceLock::new();
    let address = original(c"ffxDispatch", &AT);
    if address == 0 {
        return FFX_ERROR;
    }
    // SAFETY: as above.
    let done = unsafe { std::mem::transmute::<usize, Call2>(address)(context as usize, desc as usize) };
    note_dispatch(context, desc, done);
    if done == 0 && !desc.is_null() && at::<u64>(desc, 0) == DISPATCH_UPSCALE {
        let inputs = upscale_inputs(desc);
        victory_gpu::upscale_seen(&inputs);
        victory_gpu::upscale_dispatch(&inputs);
    }
    done
}

/// What an upscale dispatch gave (offsets as in [`note_dispatch`]).
fn upscale_inputs(desc: *const u8) -> victory_gpu::UpscaleInputs {
    let resource = |i: usize| at::<usize>(desc, 24 + 48 * i);
    let c = 24 + 48 * 7;
    victory_gpu::UpscaleInputs {
        list: at(desc, 16),
        color: resource(0),
        depth: resource(1),
        motion: resource(2),
        output: resource(6),
        jitter: [at(desc, c), at(desc, c + 4)],
        motion_scale: [at(desc, c + 8), at(desc, c + 12)],
        render: [at(desc, c + 16), at(desc, c + 20)],
        output_size: [at(desc, c + 24), at(desc, c + 28)],
        near: at(desc, c + 52),
        far: at(desc, c + 56),
        fov: at(desc, c + 60),
        frame_ms: at(desc, c + 40),
        reset: at::<u8>(desc, c + 48) != 0,
        pre_exposure: at(desc, c + 44),
    }
}

/// Reads `T` at `offset` into a description the title passed.
fn at<T: Copy>(desc: *const u8, offset: usize) -> T {
    // SAFETY: inside the description of the type its header names (the
    // offsets below are those of the API's structures).
    unsafe { desc.add(offset).cast::<T>().read_unaligned() }
}

/// The types of a chain of descriptions, as text.
fn chain(desc: *const u8) -> String {
    let mut types = Vec::new();
    let mut next = desc;
    while !next.is_null() && types.len() < 8 {
        types.push(format!("{:#x}", at::<u64>(next, 0)));
        next = at::<*const u8>(next, 8);
    }
    types.join(" > ")
}

fn note_create(desc: *const u8, made: i32) {
    if desc.is_null() {
        return;
    }
    let mut text = format!("FidelityFX: create {} -> {made}", chain(desc));
    if at::<u64>(desc, 0) == CREATE_UPSCALE {
        text.push_str(&format!(
            "; upscale: flags {:#x}, render size up to {}x{}, output up to {}x{}",
            at::<u32>(desc, 16),
            at::<u32>(desc, 20),
            at::<u32>(desc, 24),
            at::<u32>(desc, 28),
            at::<u32>(desc, 32),
        ));
    }
    tracing::info!("{text}");
}

/// A resource of a dispatch (the API's `FfxApiResource`: the resource,
/// then its type, format, width, height, depth, levels, flags, usage, then
/// its state), as text.
fn resource(desc: *const u8, offset: usize) -> String {
    let r: usize = at(desc, offset);
    if r == 0 {
        return "none".into();
    }
    let w = |i: usize| at::<u32>(desc, offset + 8 + 4 * i);
    format!(
        "{r:#x} type {} format {} {}x{}x{} levels {} flags {:#x} usage {:#x} state {:#x}",
        w(0),
        w(1),
        w(2),
        w(3),
        w(4),
        w(5),
        w(6),
        w(7),
        at::<u32>(desc, offset + 40)
    )
}

/// Upscale dispatches noted, and dispatches of other kinds.
static DISPATCHES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn note_dispatch(context: *mut c_void, desc: *const u8, done: i32) {
    if desc.is_null() {
        return;
    }
    let upscale = at::<u64>(desc, 0) == DISPATCH_UPSCALE;
    let n = DISPATCHES[usize::from(!upscale)].fetch_add(1, Ordering::Relaxed) + 1;
    if !(n <= 3 || n.is_power_of_two()) {
        return;
    }
    if !upscale {
        tracing::info!("FidelityFX: dispatch {n} of another kind, {} -> {done}", chain(desc));
        return;
    }
    // The upscale dispatch: header (16), command list, seven resources of
    // 48 bytes (colour, depth, motion vectors, exposure, reactive mask,
    // transparency and composition mask, output), then the constants.
    const NAMES: [&str; 7] = ["colour", "depth", "motion", "exposure", "reactive", "transparency", "output"];
    let resources: Vec<String> = NAMES.iter().enumerate().map(|(i, name)| format!("{name} {}", resource(desc, 24 + 48 * i))).collect();
    let c = 24 + 48 * 7;
    tracing::info!(
        "FidelityFX: upscale dispatch {n} (context {context:p}, {}) -> {done}: list {:#x}; {}; jitter {:.3},{:.3}, motion scale {:.1},{:.1}, render {}x{}, output {}x{}, sharpen {} {:.2}, frame {:.2} ms, pre-exposure {:.3}, reset {}, near {:.3} far {:.1} fov {:.3}, metres {:.3}, flags {:#x}",
        chain(desc),
        at::<usize>(desc, 16),
        resources.join("; "),
        at::<f32>(desc, c),
        at::<f32>(desc, c + 4),
        at::<f32>(desc, c + 8),
        at::<f32>(desc, c + 12),
        at::<u32>(desc, c + 16),
        at::<u32>(desc, c + 20),
        at::<u32>(desc, c + 24),
        at::<u32>(desc, c + 28),
        at::<u8>(desc, c + 32),
        at::<f32>(desc, c + 36),
        at::<f32>(desc, c + 40),
        at::<f32>(desc, c + 44),
        at::<u8>(desc, c + 48),
        at::<f32>(desc, c + 52),
        at::<f32>(desc, c + 56),
        at::<f32>(desc, c + 60),
        at::<f32>(desc, c + 64),
        at::<u32>(desc, c + 68),
    );
    if n == 1 {
        // Once, whole: to check the offsets above against the title's.
        let bytes: Vec<String> = (0..c + 72).step_by(8).map(|o| format!("{:016x}", at::<u64>(desc, o))).collect();
        tracing::info!("FidelityFX: the first upscale dispatch's description, 8 bytes at a time: {}", bytes.join(" "));
    }
}

pub(crate) fn module() -> HleModule {
    // Off, no DLL is named: the title binds its own, as before. On, the DLL
    // stays the title's too (`crate::registry::INTERPOSED`).
    HleModule {
        name: "fidelityfx",
        dlls: if watch() { &["amd_fidelityfx_loader_xbox.dll"] } else { &[] },
        exports: if watch() {
            vec![
                hle_export!(ffxCreateContext),
                hle_export!(ffxDestroyContext),
                hle_export!(ffxQuery),
                hle_export!(ffxDispatch),
            ]
        } else {
            Vec::new()
        },
    }
}
