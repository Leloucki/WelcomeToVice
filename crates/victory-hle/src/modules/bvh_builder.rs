//! `XboxBvhBuilder.dll`, the title's own ray-tracing structure builder: what
//! the title calls to have its structures built is a list of commands that
//! this DLL records (52 compute programs). With the host's builder off
//! (`VICTORY_BVH_BUILDER=0`, the default) each of those commands is dropped
//! after it was recorded, translated and looked at: 280 to 450 a frame, with
//! the barriers and constants around them (a frame of 28/11).
//!
//! `VICTORY_BVH_NOOP=1` (off by default; A/B-able by that name) answers the
//! title's calls at once: nothing is recorded, nothing is built, as now. The
//! DLL stays mapped from the title's folder and keeps its other exports (its
//! programs are made, the sizes of structures are asked of it).
//! `VICTORY_BVH_WATCH=1` counts the calls and the time they take, and passes
//! them on.
//!
//! Nothing of this with the builder on. The title never reads what a
//! structure that was not built would say of itself: it reads sizes that are
//! zero now as before.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use windows_sys::Win32::System::LibraryLoader::GetProcAddress;

use crate::{HleExport, HleModule};

const DLL: &str = "XboxBvhBuilder.dll";

const BUILD: &str = "?BuildRaytracingAccelerationStructureBatched2X@XboxBvhBuilder@@QEAAXPEAUID3D12GraphicsCommandList6@@IPEBUD3D12XBOX_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_BATCHED_DESC2@@@Z";
const COPY: &str = "?CopyRaytracingAccelerationStructure@XboxBvhBuilder@@QEAAXPEAUID3D12GraphicsCommandList4@@_K1W4D3D12_RAYTRACING_ACCELERATION_STRUCTURE_COPY_MODE@@@Z";
const REHYDRATE: &str = "?RehydrateRaytracingAccelerationStructureBatched2X@XboxBvhBuilder@@QEAAJPEAUID3D12GraphicsCommandList8@@IPEBUD3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC@@PEB_K@Z";

fn set(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|v| v == "1")
}

/// Whether the title's calls go through us (either switch, and not with the
/// builder on).
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let asked = set("VICTORY_BVH_WATCH") || set("VICTORY_BVH_NOOP") || victory_gpu::ab_names("VICTORY_BVH_NOOP");
        asked && !set("VICTORY_BVH_BUILDER")
    })
}

/// Whether the calls are answered without recording anything.
fn skips() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    match victory_gpu::ab_pick("VICTORY_BVH_NOOP") {
        Some(on) => on,
        None => *ASKED.get_or_init(|| set("VICTORY_BVH_NOOP")),
    }
}

/// The title DLL's own function.
fn original(name: &'static str, slot: &OnceLock<usize>) -> usize {
    *slot.get_or_init(|| {
        let base = match crate::runtime::image_named(DLL) {
            Some(base) => base,
            None => match crate::runtime::load_title_dll(DLL) {
                Ok(Some(base)) => base,
                _ => return 0,
            },
        };
        let Ok(c) = std::ffi::CString::new(name) else { return 0 };
        // SAFETY: a mapped image and a NUL-terminated name.
        unsafe { GetProcAddress(base as _, c.as_ptr().cast()) }.map_or(0, |f| f as usize)
    })
}

/// Calls, structures asked of them, and nanoseconds in the DLL, by kind
/// (build, copy, rehydrate), since the last line.
static STATS: [[AtomicU64; 3]; 3] = [const { [const { AtomicU64::new(0) }; 3] }; 3];

fn note(kind: usize, structures: u64, ns: u64) {
    let s = &STATS[kind];
    s[0].fetch_add(1, Relaxed);
    s[1].fetch_add(structures, Relaxed);
    s[2].fetch_add(ns, Relaxed);
    static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    let Ok(mut last) = LAST.try_lock() else { return };
    let now = Instant::now();
    let since = last.get_or_insert(now).elapsed();
    if since.as_secs_f64() < 5.0 {
        return;
    }
    *last = Some(now);
    let n: Vec<[f64; 3]> =
        STATS.iter().map(|s| [0, 1, 2].map(|i| s[i].swap(0, Relaxed) as f64 / since.as_secs_f64())).collect();
    tracing::info!(
        "the title's calls to its ray-tracing structure builder, a second (VICTORY_BVH_NOOP={}): build {:.1} calls of {:.0} structures, {:.2} ms in the DLL; copy {:.1}, {:.2} ms; rehydrate {:.1} of {:.0}, {:.2} ms",
        u8::from(skips()),
        n[0][0],
        n[0][1],
        n[0][2] / 1e6,
        n[1][0],
        n[1][2] / 1e6,
        n[2][0],
        n[2][1],
        n[2][2] / 1e6
    );
}

type Build = unsafe extern "system" fn(usize, usize, u32, usize);
type Copy = unsafe extern "system" fn(usize, usize, u64, u64, i32);
type Rehydrate = unsafe extern "system" fn(usize, usize, u32, usize, usize) -> i32;

extern "system" fn build(this: usize, list: usize, count: u32, descs: usize) {
    static ORIGINAL: OnceLock<usize> = OnceLock::new();
    if skips() {
        return note(0, u64::from(count), 0);
    }
    let at = original(BUILD, &ORIGINAL);
    if at == 0 {
        return;
    }
    let began = Instant::now();
    // SAFETY: the DLL's own export of that signature (its mangled name says
    // it), with the title's arguments.
    unsafe { std::mem::transmute::<usize, Build>(at)(this, list, count, descs) };
    note(0, u64::from(count), began.elapsed().as_nanos() as u64);
}

extern "system" fn copy(this: usize, list: usize, to: u64, from: u64, mode: i32) {
    static ORIGINAL: OnceLock<usize> = OnceLock::new();
    if skips() {
        return note(1, 1, 0);
    }
    let at = original(COPY, &ORIGINAL);
    if at == 0 {
        return;
    }
    let began = Instant::now();
    // SAFETY: as in `build`.
    unsafe { std::mem::transmute::<usize, Copy>(at)(this, list, to, from, mode) };
    note(1, 1, began.elapsed().as_nanos() as u64);
}

extern "system" fn rehydrate(this: usize, list: usize, count: u32, descs: usize, more: usize) -> i32 {
    static ORIGINAL: OnceLock<usize> = OnceLock::new();
    if skips() {
        note(2, u64::from(count), 0);
        return 0;
    }
    let at = original(REHYDRATE, &ORIGINAL);
    if at == 0 {
        return 0;
    }
    let began = Instant::now();
    // SAFETY: as in `build`.
    let done = unsafe { std::mem::transmute::<usize, Rehydrate>(at)(this, list, count, descs, more) };
    note(2, u64::from(count), began.elapsed().as_nanos() as u64);
    done
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "bvh builder",
        dlls: if on() { &["xboxbvhbuilder.dll"] } else { &[] },
        exports: if on() {
            vec![
                HleExport { name: BUILD, address: build as *const () as usize },
                HleExport { name: COPY, address: copy as *const () as usize },
                HleExport { name: REHYDRATE, address: rehydrate as *const () as usize },
            ]
        } else {
            Vec::new()
        },
    }
}
