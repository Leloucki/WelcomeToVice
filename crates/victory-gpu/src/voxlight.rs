//! The rays of the title's light answered from a world of voxels
//! (`VICTORY_VOXEL_LIGHT=1`; off by default).
//!
//! The title lights by rays: those of its screen probes (the diffuse light), of its
//! reflections, of its probes of the world and of the air. With the ray-tracing
//! structure builder off (`crate::pipeline::builder_runs`) they find nothing, and its
//! programs for the rays that found nothing (`CS_ScreenProbe_RayMiss`, `CS_RayMiss`)
//! answer all of them with the sky or the dark. The title has programs of its own for a
//! world of voxels (`CS_ScreenProbes_TraceRays_Voxels` and others), but it fills none:
//! the volumes they read are no resources (run MP1, 1/12: places 54, 64 and 104 of its
//! table hold null views, 124 a constant buffer of no bytes).
//!
//! Here what the picture shows is kept in such a world: six grids of 128 voxels a side
//! around the eye, the finest of 12.5 cm (16 m across), each next one twice as coarse
//! (512 m). After a frame is lit, the light its surfaces send out (the title keeps it for
//! its own screen traces, `CS_CacheScreenSpaceRadiance`) goes into the voxels they lie
//! in, and voxels seen to be air are emptied. What is behind the eye stays as it was last
//! seen. Right after the title's program for the rays that found nothing, the same rays
//! are walked through the voxels, and those that meet one get its light and how far it
//! is; the rest keep what the title's program gave. All that comes after (filters, the
//! history, the mixing) stays the title's.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{PCSTR, s};

use crate::host::{HostList, host};

/// The title's programs the passes follow.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Role {
    /// Answers the probes' rays that found nothing.
    ProbeMiss,
    /// Resolves the diffuse light: the scene's depth and view are read beside it.
    Keep,
    /// Keeps the light visible surfaces send out.
    Radiance,
    /// Answers the reflections' rays that found nothing.
    ReflectMiss,
    /// Lights the volume transparent things and particles are lit from.
    Air,
}

/// The program's part in this, by its name in the container.
pub(crate) fn role(container: &[u8]) -> Option<Role> {
    let has = |name: &[u8]| container.windows(name.len()).any(|w| w == name);
    if has(b"CS_ScreenProbe_RayMiss") {
        Some(Role::ProbeMiss)
    } else if has(b"CS_ScreenProbes_TemporalResolve") {
        Some(Role::Keep)
    } else if has(b"CS_CacheScreenSpaceRadiance") {
        Some(Role::Radiance)
    } else if has(b"CS_RayMiss_") {
        Some(Role::ReflectMiss)
    } else if has(b"CS_ShadeAlpha_") {
        Some(Role::Air)
    } else {
        None
    }
}

/// What is asked: 0 nothing; 1 the light; 2 and more the light and a look at the voxels
/// in place of the diffuse light (`show`, `show2`, `show3`: their light, how far, which
/// way they face).
fn asked() -> u32 {
    if let Some(v) = crate::live::number("VICTORY_VOXEL_LIGHT") {
        return v as u32;
    }
    #[cfg(feature = "diagnostics")]
    if let Some(on) = crate::ab::pick("VICTORY_VOXEL_LIGHT") {
        return u32::from(on);
    }
    static SET: OnceLock<u32> = OnceLock::new();
    *SET.get_or_init(|| match std::env::var("VICTORY_VOXEL_LIGHT").as_deref().map(str::trim) {
        Ok("1") => 1,
        Ok("show") => 2,
        Ok("show2") => 3,
        Ok("show3") => 4,
        _ => 0,
    })
}

/// Whether the passes were asked for at all (they are made early).
fn wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        watching()
            || std::env::var_os("VICTORY_VOXEL_LIGHT").is_some_and(|v| v != "0" && !v.is_empty())
            || std::env::var("VICTORY_AB").is_ok_and(|v| v.contains("VICTORY_VOXEL_LIGHT"))
    })
}

/// Diagnostics (`VICTORY_VOXEL_WATCH=1`): the light of the picture is measured too when
/// the title's own rays find things, and nothing is answered.
fn watching() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_VOXEL_WATCH").is_some_and(|v| v == "1"))
}

/// Whether the passes run: the rays are answered from the voxels (asked, and the title's
/// find nothing), or the light is measured.
pub(crate) fn on() -> bool {
    answers() || watching()
}

fn answers() -> bool {
    asked() != 0 && !crate::pipeline::builder_runs()
}

/// Whether the title's rays are answered from the voxels: the stand-in for its light
/// ([`crate::ambient`]) does nothing then, whatever it is set to.
pub(crate) fn answering() -> bool {
    wanted() && answers()
}

/// A number from an environment variable, the F1 menu first.
fn number(var: &'static str, set: &OnceLock<f32>, or: f32) -> f32 {
    if let Some(v) = crate::live::number(var) {
        return v;
    }
    *set.get_or_init(|| std::env::var(var).ok().and_then(|v| v.trim().parse().ok()).filter(|v: &f32| v.is_finite()).unwrap_or(or))
}

/// How much of a voxel's light a ray brings back (`VICTORY_VOXEL_BOUNCE`; 1).
fn bounce() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    number("VICTORY_VOXEL_BOUNCE", &SET, 1.0)
}

/// How far from its surface a ray begins, in voxels (`VICTORY_VOXEL_BIAS`; 1.25).
fn bias() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    number("VICTORY_VOXEL_BIAS", &SET, 1.25)
}

/// How many metres of what was never seen a ray may go through and still count as one that
/// left a room by an opening (`VICTORY_VOXEL_UNSEEN`; 1.5).
fn unseen() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    number("VICTORY_VOXEL_UNSEEN", &SET, 1.5)
}

/// The share of the light a probe's other rays found that those that met a surface from
/// behind, or the unseen, bring (`VICTORY_VOXEL_DIM`; 0.6).
fn dim() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    number("VICTORY_VOXEL_DIM", &SET, 0.6)
}

/// The share of the sky a ray in a room gets that left it by what was never seen, where the
/// room is seen to open to the outside (`VICTORY_VOXEL_LEAST`; 1); next to none of it
/// elsewhere. (Level; less of it up and down; and half of what the room's rays find.)
fn least() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    number("VICTORY_VOXEL_LEAST", &SET, 1.0)
}

/// Where among the title's constants of a view the eye is, in float4s
/// (`VICTORY_VOXEL_EYE`).
fn eye_at() -> u32 {
    static SET: OnceLock<f32> = OnceLock::new();
    number("VICTORY_VOXEL_EYE", &SET, 0.0).clamp(0.0, 213.0) as u32
}

const SOURCE: &str = include_str!("voxlight.hlsl");

/// Grids, and the bytes of the buffers: a word a voxel; two words a brick of 64 and the
/// same a brick of bricks; what the passes hand on; a word a ray; the half-size depth
/// (with tiles of it, and normals); counts.
const GRIDS: u64 = 6;
const LIT: u64 = GRIDS * 128 * 128 * 128 * 4;
const BITS: u64 = GRIDS * 32768 * 8 + 3 * GRIDS * 512 * 8;
const STATE: u64 = 16384;
const MARKS: u64 = 16384 * 128 * 4;
const SEEN: u64 = 3 * 1280 * 720 * 4;
const STATS: u64 = 4096;
const DUMP: u64 = 3680 * 128 * 24 + 2048 * 24;
/// Words of the root constants.
const WORDS: usize = 32;

struct Pass {
    root: ID3D12RootSignature,
    keep: ID3D12PipelineState,
    tiles: ID3D12PipelineState,
    scroll: ID3D12PipelineState,
    settle: ID3D12PipelineState,
    carve: ID3D12PipelineState,
    inject: ID3D12PipelineState,
    supers: ID3D12PipelineState,
    tell: ID3D12PipelineState,
    mark: ID3D12PipelineState,
    trace: ID3D12PipelineState,
    reflect: ID3D12PipelineState,
    look: ID3D12PipelineState,
    air: ID3D12PipelineState,
    bits: ID3D12Resource,
    lit: ID3D12Resource,
    state: ID3D12Resource,
    marks: ID3D12Resource,
    seen: ID3D12Resource,
    stats: ID3D12Resource,
    told: ID3D12Resource,
    dump: ID3D12Resource,
    counts: usize,
}
// SAFETY: D3D12 objects are free-threaded; the mapping lives as the buffer.
unsafe impl Send for Pass {}
// SAFETY: as above.
unsafe impl Sync for Pass {}

/// [`crate::host::compile`] for shaders that pick from whole heaps.
fn compile(part: &str, entry: PCSTR) -> windows::core::Result<Vec<u8>> {
    use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_ENABLE_UNBOUNDED_DESCRIPTOR_TABLES, D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
    use windows::Win32::Graphics::Direct3D::ID3DBlob;
    let source = format!("#define {part}\n{SOURCE}");
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    // SAFETY: the source and names live through the call; out pointers ours.
    let compiled = unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            s!("voxlight"),
            None,
            None,
            entry,
            s!("cs_5_1"),
            D3DCOMPILE_ENABLE_UNBOUNDED_DESCRIPTOR_TABLES | D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    // SAFETY: the blobs' own bytes.
    let bytes = |b: &ID3DBlob| unsafe { std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize()).to_vec() };
    if let Err(e) = compiled {
        if let Some(errors) = &errors {
            tracing::warn!(errors = %String::from_utf8_lossy(&bytes(errors)), "a pass of the voxel light does not compile");
        }
        return Err(e);
    }
    code.as_ref().map(bytes).ok_or_else(windows::core::Error::empty)
}

fn make(
    device: &ID3D12Device,
    buffer: impl Fn(u64) -> Option<ID3D12Resource>,
    shared: impl Fn(u64) -> Option<(ID3D12Resource, *mut u8)>,
) -> windows::core::Result<Pass> {
    let mut root: Option<ID3D12RootSignature> = None;
    let mut pipeline = |part: &str, entry| -> windows::core::Result<ID3D12PipelineState> {
        let code = compile(part, entry)?;
        // SAFETY: the root signature is inside the shader; plain creations.
        unsafe {
            if root.is_none() {
                root = Some(device.CreateRootSignature(0, &code)?);
            }
            let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            };
            device.CreateComputePipelineState(&desc)
        }
    };
    let keep = pipeline("KEEP", s!("keep"))?;
    let tiles = pipeline("TILES", s!("tiles"))?;
    let scroll = pipeline("WORLD", s!("scroll"))?;
    let settle = pipeline("WORLD", s!("settle"))?;
    let carve = pipeline("WORLD", s!("carve"))?;
    let inject = pipeline("WORLD", s!("inject"))?;
    let supers = pipeline("WORLD", s!("supers"))?;
    let tell = pipeline("WORLD", s!("tell"))?;
    let mark = pipeline("MARK", s!("mark"))?;
    let trace = pipeline("TRACE", s!("trace"))?;
    let reflect = pipeline("REFLECT", s!("reflect_miss"))?;
    let look = pipeline("SHOW", s!("look"))?;
    let air = pipeline("AIR", s!("air"))?;
    let made = |bytes| buffer(bytes).ok_or_else(windows::core::Error::empty);
    let (told, counts) = shared(STATS).ok_or_else(windows::core::Error::empty)?;
    // SAFETY: the mapping holds the whole buffer.
    unsafe { std::ptr::write_bytes(counts, 0, STATS as usize) };
    Ok(Pass {
        root: root.ok_or_else(windows::core::Error::empty)?,
        keep,
        tiles,
        scroll,
        settle,
        carve,
        inject,
        supers,
        tell,
        mark,
        trace,
        reflect,
        look,
        air,
        bits: made(BITS)?,
        lit: made(LIT)?,
        state: made(STATE)?,
        marks: made(MARKS)?,
        seen: made(SEEN)?,
        stats: made(STATS)?,
        told,
        dump: made(if dumping().is_some() { DUMP } else { 256 })?,
        counts: counts as usize,
    })
}

static PASS: OnceLock<Option<Pass>> = OnceLock::new();

/// The passes, once they are made ([`prepare`]).
fn pass() -> Option<&'static Pass> {
    PASS.get().and_then(Option::as_ref)
}

/// Makes the passes on a thread of their own (they take the system's compiler a second),
/// once, if they were asked for.
pub(crate) fn prepare() {
    static ASKED: std::sync::Once = std::sync::Once::new();
    if !wanted() {
        return;
    }
    ASKED.call_once(|| {
        let _ = std::thread::Builder::new().name("victory-voxel-light".into()).spawn(|| {
            let started = std::time::Instant::now();
            let made = PASS.get_or_init(|| {
                let host = host()?;
                make(&host.device, |bytes| host.uav_buffer(bytes), |bytes| host.shared_buffer(bytes))
                    .inspect_err(|e| tracing::warn!(error = %e, "no voxel light"))
                    .ok()
            });
            if made.is_some() {
                tracing::info!(
                    ms = started.elapsed().as_millis() as u64,
                    mb = (LIT + BITS + MARKS + SEEN) >> 20,
                    "the rays of the title's light are answered from voxels (VICTORY_VOXEL_LIGHT)"
                );
            }
        });
    });
}

fn uav_barrier(list: &ID3D12GraphicsCommandList) {
    let barrier = D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() };
    // SAFETY: an open list; the barrier names no resource.
    unsafe { list.ResourceBarrier(&[barrier]) };
}

/// Where in the view heap a pass finds what it reads and writes (`Set` in the shader: the
/// first 15 words), the size of the picture and how many probes there are.
#[derive(Default, Clone, Copy, Debug)]
pub(crate) struct Places {
    pub(crate) view: u32,
    pub(crate) camera: u32,
    pub(crate) depth: u32,
    pub(crate) exposure: u32,
    pub(crate) rays: u32,
    pub(crate) heads: u32,
    pub(crate) counts: u32,
    pub(crate) ids: u32,
    pub(crate) offsets: u32,
    pub(crate) items: u32,
    pub(crate) list: u32,
    pub(crate) dist: u32,
    pub(crate) out: u32,
    pub(crate) room: u32,
    pub(crate) aux: u32,
    pub(crate) instances: u32,
    pub(crate) things: u32,
    /// Of the half-size picture.
    pub(crate) size: [u32; 2],
    /// The title's root word the list of rays is picked by.
    pub(crate) z_word: u32,
    pub(crate) probes: u32,
}

/// The arguments the title dispatched its program with.
pub(crate) struct Indirect<'a> {
    pub(crate) signature: &'a ID3D12CommandSignature,
    pub(crate) arguments: &'a ID3D12Resource,
    pub(crate) at: u64,
}

/// Which passes run, a bit each in the order below (diagnostics:
/// `VICTORY_VOXEL_STEPS=<seconds>` adds one every so many seconds from the first call on).
const PASSES: [&str; 13] = ["keep", "tiles", "scroll", "settle", "supers", "tell", "inject", "carve", "mark", "trace", "reflect", "air", "look"];

fn passes() -> u32 {
    static STEP: OnceLock<u64> = OnceLock::new();
    static FROM: AtomicU64 = AtomicU64::new(0);
    static SAID: AtomicU32 = AtomicU32::new(0);
    let step = *STEP.get_or_init(|| std::env::var("VICTORY_VOXEL_STEPS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0));
    if step == 0 {
        return u32::MAX;
    }
    let now = crate::host::now_ms();
    let from = match FROM.compare_exchange(0, now, Relaxed, Relaxed) {
        Ok(_) => now,
        Err(from) => from,
    };
    let count = (1 + now.saturating_sub(from) / (step * 1000)).min(PASSES.len() as u64) as u32;
    if SAID.swap(count, Relaxed) != count {
        tracing::info!(count, newest = PASSES[count as usize - 1], "voxel light: one pass more (VICTORY_VOXEL_STEPS)");
    }
    (1 << count) - 1
}

/// Frames whose light went into the voxels.
static FRAMES: AtomicU64 = AtomicU64::new(0);
/// Counts up with every list of rays answered (marks are told apart by it).
static TICK: AtomicU32 = AtomicU32::new(1);

/// Diagnostics (`VICTORY_VOXEL_DUMP=<file>[,<frames>]`): the voxels, the depth and the rays
/// as they are, in a file every so many lit frames (900).
fn dumping() -> Option<&'static (std::path::PathBuf, u64)> {
    static SET: OnceLock<Option<(std::path::PathBuf, u64)>> = OnceLock::new();
    SET.get_or_init(|| {
        let set = std::env::var("VICTORY_VOXEL_DUMP").ok().filter(|v| !v.is_empty())?;
        let (file, frame) = set.rsplit_once(',').map_or((set.as_str(), 900), |(f, n)| (f, n.trim().parse().unwrap_or(900)));
        Some((file.into(), frame))
    })
    .as_ref()
}

/// Has the buffers copied at the frames asked for, and written to a file 60 frames later.
fn write_out(list: &HostList, pass: &Pass) {
    let Some((file, frame)) = dumping() else {
        return;
    };
    static BACK: std::sync::Mutex<Option<ID3D12Resource>> = std::sync::Mutex::new(None);
    let parts = [(&pass.bits, BITS, true), (&pass.state, STATE, true), (&pass.seen, SEEN, true), (&pass.lit, LIT, true), (&pass.dump, DUMP, false)];
    let total: u64 = parts.iter().map(|p| p.1).sum();
    let now = FRAMES.load(Relaxed);
    let mut back = BACK.lock().unwrap_or_else(|e| e.into_inner());
    if now % *frame == 0 && now > 0 && back.is_none() {
        let Some(to) = host().and_then(|h| h.read_back_buffer(total)) else {
            return;
        };
        list.keep(&to);
        let turn = |buffer: &ID3D12Resource, from, into| {
            let barrier = D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                        // SAFETY: the barrier does not own the buffer.
                        pResource: unsafe { std::mem::transmute_copy(buffer) },
                        Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                        StateBefore: from,
                        StateAfter: into,
                    }),
                },
                ..Default::default()
            };
            // SAFETY: an open list; buffers it keeps.
            unsafe { list.list.ResourceBarrier(&[barrier]) };
        };
        let mut at = 0;
        for (buffer, bytes, used) in parts {
            if used {
                turn(buffer, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            }
            // SAFETY: an open list; both hold as many bytes.
            unsafe { list.list.CopyBufferRegion(&to, at, buffer, 0, bytes) };
            if used {
                turn(buffer, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
            }
            at += bytes;
        }
        *back = Some(to);
        tracing::info!(frame, total, "voxel light: the voxels are copied (VICTORY_VOXEL_DUMP)");
    } else if now % *frame == 60
        && let Some(from) = back.take()
    {
        let mut data = std::ptr::null_mut();
        // SAFETY: a read-back buffer the card filled frames ago.
        if unsafe { from.Map(0, None, Some(&mut data)) }.is_ok() {
            // SAFETY: the mapping holds as many bytes.
            let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), total as usize) };
            let written = std::fs::write(file.with_extension(format!("{}.bin", now / frame)), bytes);
            tracing::info!(ok = written.is_ok(), file = %file.display(), bits = BITS, state = STATE, seen = SEEN, lit = LIT, dump = DUMP, "voxel light: the voxels are written");
        }
    }
}

/// Diagnostics (`VICTORY_VOXEL_TIMES=1`): when the passes of each role begin and end on
/// the card, of the last eight frames.
struct Times {
    heap: ID3D12QueryHeap,
    back: ID3D12Resource,
    map: usize,
    ticks_per_ms: f64,
}
// SAFETY: D3D12 objects are free-threaded; the mapping lives as the buffer.
unsafe impl Send for Times {}
// SAFETY: as above.
unsafe impl Sync for Times {}

const ROLES: usize = 5;
const KEPT_TIMES: usize = 8;

fn times() -> Option<&'static Times> {
    static TIMES: OnceLock<Option<Times>> = OnceLock::new();
    TIMES
        .get_or_init(|| {
            if std::env::var_os("VICTORY_VOXEL_TIMES").is_none_or(|v| v != "1") {
                return None;
            }
            let host = host()?;
            let count = 2 * ROLES * KEPT_TIMES;
            let (back, map) = host.shared_buffer(8 * count as u64)?;
            let mut heap: Option<ID3D12QueryHeap> = None;
            let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: count as u32, NodeMask: 0 };
            // SAFETY: a fresh mapping of that size; plain creation and query.
            unsafe {
                std::ptr::write_bytes(map, 0, 8 * count);
                host.device.CreateQueryHeap(&desc, &mut heap).ok()?;
                let ticks_per_ms = host.queue().GetTimestampFrequency().ok()? as f64 / 1000.0;
                Some(Times { heap: heap?, back, map: map as usize, ticks_per_ms })
            }
        })
        .as_ref()
}

/// Takes the times of the oldest frame kept; the mean and the most, every 300 frames.
fn say_times() {
    static SUMS: std::sync::Mutex<([f64; ROLES], [f64; ROLES], u32)> = std::sync::Mutex::new(([0.0; ROLES], [0.0; ROLES], 0));
    let Some(t) = times() else {
        return;
    };
    let slot = (crate::frame::current() as usize + 1) % KEPT_TIMES;
    let mut sums = SUMS.lock().unwrap_or_else(|e| e.into_inner());
    for role in 0..ROLES {
        // SAFETY: the mapping holds as many numbers; the card wrote them frames ago.
        let [from, to] = unsafe { ((t.map as *const u64).add(2 * (slot * ROLES + role)) as *const [u64; 2]).read_volatile() };
        let ms = to.saturating_sub(from) as f64 / t.ticks_per_ms;
        if from != 0 && ms < 100.0 {
            sums.0[role] += ms;
            sums.1[role] = sums.1[role].max(ms);
        }
    }
    sums.2 += 1;
    if sums.2 >= 300 {
        let n = f64::from(sums.2);
        let mean = |role: Role| sums.0[role as usize] / n;
        let most = |role: Role| sums.1[role as usize];
        tracing::info!(
            "voxel light on the card, ms a frame (mean, most): probes' rays {:.2} {:.2}, depth {:.2} {:.2}, voxels {:.2} {:.2}, reflections {:.2} {:.2}, air {:.2} {:.2}; all {:.2}",
            mean(Role::ProbeMiss), most(Role::ProbeMiss), mean(Role::Keep), most(Role::Keep), mean(Role::Radiance), most(Role::Radiance),
            mean(Role::ReflectMiss), most(Role::ReflectMiss), mean(Role::Air), most(Role::Air), sums.0.iter().sum::<f64>() / n
        );
        *sums = ([0.0; ROLES], [0.0; ROLES], 0);
    }
}

/// What the card counted since the last line, every 300 frames.
fn say(pass: &Pass) {
    say_times();
    let n = FRAMES.fetch_add(1, Relaxed);
    if n % 300 != 299 {
        return;
    }
    // SAFETY: the mapping of the means, which the card writes.
    let now: [f32; 64] = unsafe { (pass.counts as *const [f32; 64]).read_volatile() };
    let d = |i: usize| f64::from(now[i]);
    tracing::info!(
        "voxel light, a frame: {:.0} probes; rays {:.0} known, {:.0} from a voxel's front, {:.0} from its back, {:.0} that met none; reflections {:.0}, of them {:.0} from a voxel; cells of the air {:.0}, of them {:.0} from a voxel",
        d(0), d(1), d(2), d(3), d(4), d(8), d(9), d(42), d(43)
    );
    let each = |i: usize| if d(i) > 0.0 { d(i + 1) / d(i) / 4.0 } else { 0.0 };
    tracing::info!(
        "voxel light, in rooms: {:.0} probes (of {:.0} in use); {:.0} rays that met none (the title gave {:.3}; {:.0} of them got out, {:.0} by the unseen), {:.0} from a voxel ({:.3}), {:.0} known ({:.3})",
        d(10), d(48), d(12), each(12), d(50), d(51), d(14), each(14), d(16), each(16)
    );
    let whole = |i: usize| if d(i) > 0.0 { d(i + 1) / d(i) } else { 0.0 };
    tracing::info!("voxel light, in rooms: rays find {:.4}, of colour {:.2} {:.2} {:.2}; open {:.5}; {:.0} rays met what is outdoors", d(56), d(57), d(58), d(59), d(60), d(55));
    tracing::info!(
        "voxel light: how far (to 0.6, 1, 2, 4, 16 m, more): fronts {:.0?}, backs {:.0?}; the picture's sky {:.1}, what the title's rays get of it {:.1}, a voxel's front {:.2}",
        (20..26).map(d).collect::<Vec<_>>(), (28..34).map(d).collect::<Vec<_>>(), whole(36), whole(38), each(40)
    );
    let logs = if d(44) > 0.0 { (d(46) / d(44) - 4096.0) / 256.0 } else { 0.0 };
    tracing::info!("voxel light: the picture's surfaces {:.2} (mean), {:.2} (of the logarithms); sky {:.1}", each(44), logs.exp2(), whole(36));
}

/// After the title's program of that role, in `list` with the program's view heap set
/// (`heap`: where it begins). Replaces the list's compute root signature and pipeline;
/// false if it recorded nothing.
pub(crate) fn after(list: &HostList, role: Role, places: &Places, heap: D3D12_GPU_DESCRIPTOR_HANDLE, indirect: Option<Indirect>) -> bool {
    let Some(pass) = pass() else {
        return false;
    };
    if !answers() && !matches!(role, Role::Keep | Role::Radiance) {
        return false;
    }
    let [w, h] = places.size;
    if matches!(role, Role::Keep | Role::Radiance) && u64::from(w) * u64::from(h) * 12 > SEEN {
        return false;
    }
    if role == Role::ProbeMiss && u64::from(places.probes) * 512 > MARKS {
        return false;
    }
    // (The first of each role.)
    static SAID: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
    if SAID[role as usize].fetch_add(1, Relaxed) < 2 {
        tracing::info!(?role, ?places, indirect = indirect.is_some(), "voxel light");
    }
    for buffer in [&pass.bits, &pass.lit, &pass.state, &pass.marks, &pass.seen, &pass.stats, &pass.told, &pass.dump] {
        list.keep(buffer);
    }
    let tick = TICK.fetch_add(1, Relaxed);
    let mut words = [0u32; WORDS];
    let p = places;
    words[..16].copy_from_slice(&[
        p.view, p.camera, p.depth, p.exposure, p.rays, p.heads, p.counts, p.ids, p.offsets, p.items, p.list, p.dist, p.out, p.room, p.aux,
        crate::frame::current() as u32,
    ]);
    words[16..20].copy_from_slice(&[w, h, p.z_word, tick]);
    words[20..24].copy_from_slice(&[bounce().to_bits(), least().to_bits(), bias().to_bits(), asked().saturating_sub(1)]);
    words[25] = p.probes;
    words[26] = eye_at();
    words[27] = unseen().to_bits();
    words[28] = dim().to_bits();
    words[30] = p.instances;
    words[31] = p.things;
    words[29] = u32::from(dumping().is_some() && u64::from(p.probes) * 128 * 24 <= DUMP);
    let l = &list.list;
    let stamp = times().map(|t| (t, 2 * ((crate::frame::current() as usize % KEPT_TIMES) * ROLES + role as usize) as u32));
    // SAFETY: an open list with the heap of the views set; the title's program has just
    // used the views, so their resources are in the states these passes need; buffers the
    // list keeps.
    unsafe {
        uav_barrier(l);
        if let Some((t, at)) = stamp {
            l.EndQuery(&t.heap, D3D12_QUERY_TYPE_TIMESTAMP, at);
        }
        l.SetComputeRootSignature(&pass.root);
        l.SetComputeRoot32BitConstants(0, WORDS as u32, words.as_ptr().cast(), 0);
        for (i, buffer) in [&pass.bits, &pass.lit, &pass.state, &pass.marks, &pass.seen, &pass.stats, &pass.told, &pass.dump].into_iter().enumerate() {
            l.SetComputeRootUnorderedAccessView(1 + i as u32, buffer.GetGPUVirtualAddress());
        }
        l.SetComputeRootDescriptorTable(9, heap);
        let on = passes();
        let run = |bit: u32, pso: &ID3D12PipelineState, x, y, z| {
            if on >> bit & 1 == 0 {
                return;
            }
            l.SetPipelineState(pso);
            l.Dispatch(x, y, z);
            uav_barrier(l);
        };
        match role {
            Role::ProbeMiss => {
                let Some(i) = indirect else {
                    return false;
                };
                if on >> 8 & 1 != 0 {
                    l.SetPipelineState(&pass.mark);
                    l.ExecuteIndirect(i.signature, 1, i.arguments, i.at, None, 0);
                    uav_barrier(l);
                }
                run(9, &pass.trace, p.probes, 1, 1);
            }
            Role::ReflectMiss => {
                let Some(i) = indirect else {
                    return false;
                };
                if on >> 10 & 1 != 0 {
                    l.SetPipelineState(&pass.reflect);
                    l.ExecuteIndirect(i.signature, 1, i.arguments, i.at, None, 0);
                    uav_barrier(l);
                }
            }
            Role::Keep => {
                run(0, &pass.keep, w.div_ceil(8), h.div_ceil(8), 1);
                for level in 1..=5u32 {
                    l.SetComputeRoot32BitConstants(0, 1, (&raw const level).cast(), 24);
                    let side = |of: u32| of.div_ceil(1 << level).div_ceil(8);
                    run(1, &pass.tiles, side(w), side(h), 1);
                }
                if asked() >= 2 {
                    run(12, &pass.look, (w * 2).div_ceil(8), (h * 2).div_ceil(8), 1);
                }
            }
            Role::Air => {
                let side = |of: u32| of.div_ceil(4);
                run(11, &pass.air, side(w), side(h), side(p.probes));
            }
            Role::Radiance => {
                say(pass);
                run(2, &pass.scroll, (GRIDS * 32768 / 64) as u32, 1, 1);
                run(3, &pass.settle, 1, 1, 1);
                // (A look at the voxels is in the picture: it does not go into them.)
                if asked() < 2 || on >> 12 & 1 == 0 {
                    run(7, &pass.carve, (GRIDS * 32768 / 64) as u32, 1, 1);
                    run(6, &pass.inject, w.div_ceil(8), h.div_ceil(8), 1);
                }
                run(4, &pass.supers, GRIDS as u32, 1, 1);
                run(5, &pass.tell, 1, 1, 1);
                write_out(list, pass);
            }
        }
        if let Some((t, at)) = stamp {
            list.keep(&t.back);
            l.EndQuery(&t.heap, D3D12_QUERY_TYPE_TIMESTAMP, at + 1);
            l.ResolveQueryData(&t.heap, D3D12_QUERY_TYPE_TIMESTAMP, at, 2, &t.back, u64::from(at) * 8);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_by_name() {
        assert_eq!(role(b"..CS_ScreenProbe_RayMiss_80a88544_Wrapped.."), Some(Role::ProbeMiss));
        assert_eq!(role(b"..CS_ScreenProbes_TemporalResolve_ReflectiveCaustics_a911b49c.."), Some(Role::Keep));
        assert_eq!(role(b"..CS_CacheScreenSpaceRadiance_eed2fc35.."), Some(Role::Radiance));
        assert_eq!(role(b"..CS_RayMiss_de6b91a6_Wrapped.."), Some(Role::ReflectMiss));
        assert_eq!(role(b"..CS_RayMissing.."), None);
        assert_eq!(role(b"..CS_ShadeAlpha_68a7b5b7_Wrapped.."), Some(Role::Air));
    }

    /// The passes compile with the system's compiler and the host takes them.
    #[test]
    fn the_passes_build() {
        let Some(host) = host() else {
            return;
        };
        make(&host.device, |bytes| host.uav_buffer(bytes), |bytes| host.shared_buffer(bytes)).expect("the passes");
    }
}
