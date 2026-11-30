//! The card's own ray tracing for the title's ray-tracing structures
//! (`VICTORY_RT_CORES=1` with `VICTORY_BVH_BUILDER=1`; off by default).
//!
//! The title's programs walk structures in the console's node format, which
//! the title's builder makes or unpacks on the card (`memory.rs`). Here the
//! same geometry is made into structures of the host's (DXR): the triangles
//! lie whole in the title's leaf nodes. `victory-shader`'s
//! `emit/intersect.rs` asks them for the way instead of testing boxes; the
//! title's own structures stay what its programs read the hit's data from.
//!
//! - **Bottom levels.** A host structure per title structure, its leaves in
//!   their order, two triangles each (one that is not there, or not a
//!   triangle, has no coordinates): so a triangle's number says its leaf. The
//!   title's vertices come scaled by a power of two per axis (the header's
//!   dword 15); the host's are not scaled.
//! - **Top levels ("scenes").** When a list of the title's has the builder
//!   write to a top level that some program walks, the list's end (or its next
//!   program that walks) turns its instance nodes into the host's instances
//!   and makes the host's structure of them. The builder opens an instance
//!   into up to 16 nodes; they have the same number, which is the instance's
//!   place here. An instance's id here is its node's place there.
//! - **What there is.** The program that turns the instances looks each
//!   bottom level up in a table of those made, by address, and compares its
//!   header with what it was made of (the program that takes its triangles
//!   keeps a signature of the header on the card); what it does not find it
//!   notes, and a few frames later the host makes it. Until then that instance
//!   is not there.
//! - **What changes.** A bottom level that the builder writes to again is made
//!   again where it was, in the same list, with room for some more leaves than
//!   it had: how many there are its header says then (the nodes beside them
//!   change from frame to frame, and a title's ring of addresses has another
//!   structure each time).
//!
//! shortcut: a bottom level that is gone is only found out when its address
//! holds another one.

#[cfg(feature = "diagnostics")]
mod check;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::mem::ManuallyDrop;
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Interface, s};

use crate::descriptor::host::HostHeap;
use crate::host::{Host, HostList, host};

/// Instances of a top level, at most, and nodes of one looked at.
const INSTANCES: u32 = 8192;
const NODES: u32 = 16384;
/// Where in the instances' buffer the claims of their places begin, and its
/// bytes.
const CLAIMS: u32 = INSTANCES * 64;
const INSTANCE_BYTES: u32 = CLAIMS + INSTANCES * 4;
/// Bottom levels noted as not there, a frame.
const NOTES: u32 = 2048;
/// Where in them the bits of the bottom levels found begin.
const FOUND: u64 = 64 + NOTES as u64 * 32;
/// Where the bits of those begin that had leaves in pages that were not there.
const MISSED: u64 = FOUND + BOTTOMS as u64 / 8;
const NOTE_BYTES: u64 = MISSED + BOTTOMS as u64 / 8;
/// Frames after which a bottom level no top level had is let go.
const UNUSED: u64 = 300;
/// Bottom levels compacted in one list, at most.
const COMPACTED: usize = 96;
/// Frames a buffer of notes goes unread, and how many there are.
const AGES: usize = 6;
/// Bottom levels known, at most.
const BOTTOMS: usize = 16384;
/// Bottom levels made in one list, at most, and leaves in all of them.
const BUILDS: usize = 256;
const LEAVES: u32 = 120_000;
/// Leaves of one bottom level, at most.
const LEAVES_EACH: u32 = 1 << 18;
/// Memory of structures is taken by so much at a time.
const BLOCK: u64 = 16 << 20;
/// Frames a block nothing is in stays.
const EMPTY: u64 = 300;
/// Frames after which what the card used is free again.
const LATER: u64 = 8;
/// The same for places of structures: the title's lists run in another order
/// than they were recorded in, some frames late.
const LATER_PLACES: u64 = 30;

/// Whether the card's ray tracing is asked for and there.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        if !victory_shader::emit::rt_cores() || !std::env::var_os("VICTORY_BVH_BUILDER").is_some_and(|v| v == "1") {
            return false;
        }
        let Some(host) = host() else { return false };
        let mut o5 = D3D12_FEATURE_DATA_D3D12_OPTIONS5::default();
        // SAFETY: a feature structure of the requested type and size.
        let asked = unsafe {
            host.device.CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS5,
                (&raw mut o5).cast(),
                size_of_val(&o5) as u32,
            )
        };
        let there = asked.is_ok() && o5.RaytracingTier.0 >= D3D12_RAYTRACING_TIER_1_1.0;
        if there {
            tracing::info!(tier = o5.RaytracingTier.0, "the title's rays go through the card's own ray tracing (VICTORY_RT_CORES)");
        } else {
            tracing::warn!(tier = o5.RaytracingTier.0, "VICTORY_RT_CORES: this card has no ray queries; the title's programs that walk structures will not run");
        }
        there
    })
}

/// A top level of the title's that programs walk.
struct Top {
    result: ID3D12Resource,
    scratch: ID3D12Resource,
    instances: ID3D12Resource,
    table: ID3D12Resource,
    /// The frames a list that makes it was first and last submitted in.
    first: Option<u64>,
    last: u64,
    walked: u64,
    /// Per host view heap (by address): the slot of its view.
    slots: HashMap<usize, u32>,
}

/// A place in the memory of structures.
#[derive(Clone, Copy)]
struct Place {
    block: usize,
    at: u64,
    len: u64,
}

/// The most memory of structures, in bytes (`VICTORY_RT_CORES_MB`): past it
/// those used longest ago are let go.
fn most_memory() -> u64 {
    static MOST: OnceLock<u64> = OnceLock::new();
    *MOST.get_or_init(|| {
        let mb = std::env::var("VICTORY_RT_CORES_MB").ok().and_then(|v| v.trim().parse::<u64>().ok());
        mb.unwrap_or(384).max(64) << 20
    })
}

/// Room for `leaves` leaves of one that is made again and again, and for more.
fn grown(leaves: u32) -> u32 {
    (leaves + leaves / 4 + 32).next_multiple_of(32).min(LEAVES_EACH)
}

/// A place a bottom level is going to.
#[derive(Clone, Copy)]
struct Going {
    place: Place,
    frame: u64,
    /// Which going it is: the list that does it says so when it is submitted.
    number: u64,
    /// Copied there (compacted), not made there.
    copied: bool,
}

struct Bottom {
    /// Which of all there ever were: the same address may hold another by the
    /// time a list is submitted.
    id: u64,
    /// Of the header.
    signature: u32,
    /// The first leaf (a node's number) and how many; nodes in all.
    start: u32,
    leaves: u32,
    nodes: u32,
    /// Leaves there is room for.
    room: u32,
    /// Its number (a bit in the notes), and the frame a top level last had it.
    slot: u32,
    seen: u64,
    /// Its header cannot be one: not made.
    bad: bool,
    /// In the queue of those to be made.
    waits: bool,
    place: Option<Place>,
    /// Where it is going (compacted, or made again and bigger): its place
    /// once a list that does that is submitted.
    next: Option<Going>,
    /// It was made again: not compacted.
    moving: bool,
    /// The frame it was last asked of a list in (first made).
    asked: u64,
    /// The frame a list that makes it was first submitted in: the title's
    /// lists are recorded on many threads and run in another order, some
    /// late, some never.
    made: Option<u64>,
}

struct Block {
    /// None: given back.
    buffer: Option<ID3D12Resource>,
    gpu: u64,
    size: u64,
    /// Free runs (at, bytes), by place.
    free: Vec<(u64, u64)>,
    /// Since when nothing is in it (`u64::MAX`: something is), and whether
    /// what is in it goes elsewhere, since when.
    empty: u64,
    leaving: Option<u64>,
}

impl Block {
    /// Bytes of it that are taken.
    fn taken(&self) -> u64 {
        self.size - self.free.iter().map(|f| f.1).sum::<u64>()
    }
}

/// A buffer the card works in, one for all lists: each writes it before it
/// reads it, and they run one after another.
#[derive(Default)]
struct Work {
    buffer: Option<(ID3D12Resource, u64)>,
    /// The most that was asked for since a frame.
    most: u64,
    since: u64,
}

impl Work {
    fn take(&mut self, host: &Host, bytes: u64) -> Option<ID3D12Resource> {
        self.most = self.most.max(bytes);
        let _making = Making::begin();
        if let Some(b) = self.buffer.as_ref().filter(|b| b.1 >= bytes) {
            return Some(b.0.clone());
        }
        let size = bytes.max(8 << 20).next_power_of_two();
        let buffer = host.uav_buffer(size)?;
        crate::host::name(&buffer, || format!("ray tracing: work {size:#x}"));
        self.buffer = Some((buffer.clone(), size));
        Some(buffer)
    }

    /// One much bigger than what was asked for lately goes.
    fn step(&mut self, frame: u64) {
        if self.since + 240 > frame {
            return;
        }
        if self.buffer.as_ref().is_some_and(|b| b.1 > 8 << 20 && b.1 / 4 > self.most) {
            self.buffer = None;
        }
        (self.most, self.since) = (0, frame);
    }

    fn size(&self) -> u64 {
        self.buffer.as_ref().map_or(0, |b| b.1)
    }
}

/// Microseconds spent making buffers since the last report.
static MAKING: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

struct Making(std::time::Instant);

impl Making {
    fn begin() -> Making {
        Making(std::time::Instant::now())
    }
}

impl Drop for Making {
    fn drop(&mut self) {
        MAKING.fetch_add(self.0.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
    }
}

/// What a list has had the builder write, and where the list's programs find
/// title memory.
struct Wrote {
    heap: ID3D12DescriptorHeap,
    views: D3D12_GPU_DESCRIPTOR_HANDLE,
    directory: u64,
    faults: u64,
    tops: Vec<u64>,
    bottoms: Vec<u32>,
}

// SAFETY: free-threaded D3D12 objects and numbers.
unsafe impl Send for Wrote {}

struct Pass {
    root: ID3D12RootSignature,
    clear: ID3D12PipelineState,
    convert: ID3D12PipelineState,
    extract: ID3D12PipelineState,
}

#[derive(Default)]
struct Stats {
    from: Option<(std::time::Instant, u64)>,
    lists: u64,
    tops: u64,
    built: u64,
    again: u64,
    compacted: u64,
    left: u64,
    missed: u64,
    /// Instances whose number another had, and those there was no place for.
    twice: u64,
    lost: u64,
    leaves: u64,
    notes: u64,
    gone: u64,
    micros: u64,
}

struct Rt {
    device: ID3D12Device5,
    pass: Pass,
    tops: HashMap<u64, Top>,
    /// By address in 256-byte units.
    bottoms: BTreeMap<u32, Bottom>,
    /// (By address and which of all it is.)
    waiting: Vec<(u32, u64)>,
    /// By number: the bottom level that has it. Free ones, with the frame.
    slots: Vec<Option<u32>>,
    free_slots: VecDeque<(u64, u32)>,
    /// Sizes the card was asked for, compacted, by number; which, since when;
    /// those that are known.
    sizes: (ID3D12Resource, *mut u64, u64),
    sizing: VecDeque<(u64, u32, u64)>,
    compacting: VecDeque<(u32, u64, u64)>,
    /// Those to be copied out of a block that is to be empty.
    leaving: VecDeque<(u32, u64)>,
    /// Bytes of structures taken and not free again.
    used: u64,
    blocks: Vec<Block>,
    /// Places given back: the frame, the place.
    back: Vec<(u64, Place)>,
    vertices: Work,
    scratch: Work,
    /// Addresses (on 256 bytes) the builder has been given to write.
    written: HashSet<u64>,
    lists: HashMap<usize, Wrote>,
    notes: Vec<(ID3D12Resource, *mut u32, u64)>,
    frame: u64,
    /// What each bottom level was made of, by number ([`SOURCE`]'s `sign`).
    marks: ID3D12Resource,
    /// The most instances a top level had lately.
    most: u32,
    /// The last number given to a bottom level or a going.
    number: u64,
    stats: Stats,
    #[cfg(feature = "diagnostics")]
    check: Option<check::Check>,
    /// Bottom levels not found since the last report: how often, and what
    /// their headers said (dwords 1, 3, 13 and 15).
    #[cfg(feature = "diagnostics")]
    missed: HashMap<u32, (u32, Vec<[u32; 4]>)>,
}

// SAFETY: the mappings are of memory the struct owns; all access is under
// the mutex.
unsafe impl Send for Rt {}

static RT: Mutex<Option<Rt>> = Mutex::new(None);

const SOURCE: &str = r#"
#define RS "RootConstants(num32BitConstants=12, b0), SRV(t0), SRV(t1), UAV(u0), UAV(u1), UAV(u2), UAV(u3), DescriptorTable(UAV(u0, space=1, numDescriptors=4096))"
cbuffer Set : register(b0) { uint4 a; uint4 b; uint4 c; };
ByteAddressBuffer directory : register(t0);
ByteAddressBuffer table : register(t1);
RWByteAddressBuffer to : register(u0);
RWByteAddressBuffer notes : register(u1);
RWByteAddressBuffer faults : register(u2);
RWByteAddressBuffer marks : register(u3);
RWByteAddressBuffer copies[4096] : register(u0, space1);

// Title memory by address (low, high), 16 bytes on 16.
uint4 title(uint2 at) {
    uint page = min(((at.y & 0xff) << 16) | (at.x >> 16), 0x1fffff);
    uint2 e = directory.Load2(page * 8);
    uint n = e.x & 0x7fffffff;
    if (n == 0) {
        faults.Store((page % 4095 + 1) * 4, page);
        return 0;
    }
    return copies[NonUniformResourceIndex(min(n, 4095))].Load4(e.y + (at.x & 0xffff));
}
uint2 plus(uint2 at, uint n) {
    uint low = at.x + n;
    return uint2(low, at.y + (low < at.x ? 1 : 0));
}
// A bottom level's header (its first and its fourth 16 bytes) as a number.
uint sign(uint4 h0, uint4 h3) {
    return ((h0.y * 0x9E3779B1) ^ h0.z ^ (h0.w * 0x85EBCA6B) ^ (h3.y * 0xC2B2AE35) ^ (h3.w * 0x27D4EB2F)) | 1;
}

#ifdef CLEAR
[RootSignature(RS)]
[numthreads(64, 1, 1)]
void clear(uint i : SV_DispatchThreadID) {
    if (i < a.x) to.Store4(i * 16, uint4(0, 0, 0, 0));
}
#endif

#ifdef CONVERT
// The table's entry of a bottom level (its address in 256-byte units): all
// ones when there is none. Entries of 32 bytes, by address.
uint find(uint key) {
    int low = 0, high = int(a.w) - 1;
    [loop] while (low <= high) {
        int m = (low + high) >> 1;
        uint k = table.Load(uint(m) * 32);
        if (k == key) return uint(m);
        if (k < key) low = m + 1; else high = m - 1;
    }
    return 0xffffffff;
}
// a: the top level's address, instances there is room for, entries of the table; b.x: notes there is room for; b.y: where the bits of those found begin; b.z: where the claims of places begin.
[RootSignature(RS)]
[numthreads(64, 1, 1)]
void convert(uint i : SV_DispatchThreadID) {
    uint2 top = a.xy;
    uint4 h0 = title(top);
    if ((h0.x & 0xffff) != 6 || (h0.x >> 31) != 0 || i >= h0.w) return;
    uint4 h3 = title(plus(top, 48));
    uint at = h3.y + 128 * i;
    uint2 node = plus(top, at);
    uint4 w3 = title(plus(node, 48));
    if ((w3.z & 0x3fffffff) == 0x3fffffff || w3.w == 0) return;
    uint4 q3 = title(plus(node, 112));
    uint place = q3.x;
    uint before;
    if (place < 65536) notes.InterlockedMax(4, place + 1, before);
    if (place >= a.z) return;
    uint key = w3.w;
    uint2 low = uint2(key << 8, key >> 24);
    uint4 b0 = title(low);
    uint4 b3 = title(plus(low, 48));
    // A bottom level as the programs walk it: version 6, its mark, not packed.
    if ((b0.x & 0xffff) != 6 || (b0.x >> 31) == 0 || (b0.x & 0x01000000) != 0) return;
    uint signature = sign(b0, b3);
    uint e = find(key);
    uint4 known = 0;
    uint2 more = 0;
    if (e != 0xffffffff) {
        known = table.Load4(e * 32);
        more = table.Load2(e * 32 + 16);
        notes.InterlockedOr(b.y + (more.y >> 5) * 4, 1u << (more.y & 31), before);
    }
    bool made = (known.z | known.w) != 0;
    if (e == 0xffffffff || (made ? marks.Load(more.y * 4) : known.y) != signature) {
        uint k;
        notes.InterlockedAdd(0, 1, k);
        if (k < b.x) {
            notes.Store4(64 + k * 32, uint4(key, signature, b0.x, b0.y));
            notes.Store4(80 + k * 32, uint4(b0.w, b3.y, b3.w, 0));
        }
        return;
    }
    if (!made) return;
    uint first = b3.y >> 6;
    float4 m0 = asfloat(title(node));
    float4 m1 = asfloat(title(plus(node, 16)));
    float4 m2 = asfloat(title(plus(node, 32)));
    float3 moved = asfloat(title(plus(node, 64)).xyz);
    // The structure's space is (object + offset) times a power of two per
    // axis; the rotation is the object's, the translation that of the way
    // back into the structure, without the scale.
    uint x = q3.z;
    float3 scale = asfloat(uint3(254 - (x & 255), 254 - ((x >> 8) & 255), 254 - ((x >> 16) & 255)) << 23);
    moved *= scale;
    float3 r0 = m0.xyz, r1 = m1.xyz, r2 = m2.xyz;
    if ((w3.z >> 31) != 0) {
        r0 = float3(1, 0, 0);
        r1 = float3(0, 1, 0);
        r2 = float3(0, 0, 1);
    }
    float3 t = float3(-dot(r0, moved), -dot(r1, moved), -dot(r2, moved));
    float det = dot(r0, cross(r1, r2));
    if (!(abs(det) > 1e-12 && abs(det) < 1e12) || !all(abs(t) < 1e7)) return;
    // The place is one node's: up to 16 have the same number, those of one
    // instance, and at times others that are another's. Two that wrote it at
    // once made an address of half of each one's, and the card hung. Another
    // instance takes one of the places left over at the end.
    uint claim = ((key * 0x9E3779B1) ^ (asuint(t.x) * 0x85EBCA6B) ^ (asuint(t.y) * 0xC2B2AE35) ^ (asuint(t.z) * 0x27D4EB2F)) | 1;
    uint had;
    to.InterlockedCompareExchange(b.z + place * 4, 0, claim, had);
    if (had == claim) return;
    if (had != 0) {
        notes.InterlockedAdd(8, 1, before);
        place = a.z - 1 - (claim >> 8) % 64;
        to.InterlockedCompareExchange(b.z + place * 4, 0, claim, had);
        if (had != 0) {
            if (had != claim) notes.InterlockedAdd(12, 1, before);
            return;
        }
    }
    uint out_at = place * 64;
    to.Store4(out_at, asuint(float4(r0, t.x)));
    to.Store4(out_at + 16, asuint(float4(r1, t.y)));
    to.Store4(out_at + 32, asuint(float4(r2, t.z)));
    to.Store4(out_at + 48, uint4(((at >> 6) & 0xffffff) | (w3.x & 0xff000000), first & 0xffffff, known.z, known.w));
}
#endif

#ifdef EXTRACT
// a: the bottom level's address, leaves there is room for; b.x: where to; b.y: its number; b.z: where the bits begin of those with leaves in pages that are not there.
[RootSignature(RS)]
[numthreads(64, 1, 1)]
void extract(uint i : SV_DispatchThreadID) {
    if (i >= a.w) return;
    uint4 h0 = title(a.xy), h3 = title(plus(a.xy, 48));
    uint start = h3.y >> 6, leaves = h0.w;
    bool sane = (h0.x & 0xffff) == 6 && (h0.x >> 31) != 0 && (h0.x & 0x01000000) == 0 && (h3.y & 63) == 0
        && leaves != 0 && leaves <= a.w && start + leaves <= h0.y && h0.y <= 0x1000000;
    // What it is made of, for those that name it.
    if (i == 0) marks.Store(b.y * 4, sane ? sign(h0, h3) : 0);
    bool here = sane && i < leaves;
    // What its header says of how far it goes, with room: some have a list of
    // leaves that something else was written over.
    uint4 e0 = title(plus(a.xy, 16)), e1 = title(plus(a.xy, 32));
    float3 least = asfloat(e0.xyz), most = asfloat(uint3(e0.w, e1.xy));
    float far = max(max(max(abs(least.x), abs(least.y)), abs(least.z)), max(max(abs(most.x), abs(most.y)), abs(most.z)));
    far = far < 50000.0 ? far * 4.0 + 64.0 : 1000.0;
    uint2 at = plus(a.xy, (start + i) * 64);
    if (here) {
        uint page = min(((at.y & 0xff) << 16) | (at.x >> 16), 0x1fffff);
        if ((directory.Load(page * 8) & 0x7fffffff) == 0) {
            uint before;
            notes.InterlockedOr(b.z + (b.y >> 5) * 4, 1u << (b.y & 31), before);
        }
    }
    uint4 w0 = title(at), w1 = title(plus(at, 16)), w2 = title(plus(at, 32)), w3 = title(plus(at, 48));
    float3 v[4];
    v[0] = asfloat(w0.xyz);
    v[1] = asfloat(uint3(w0.w, w1.xy));
    v[2] = asfloat(uint3(w1.zw, w2.x));
    v[3] = asfloat(w2.yzw);
    uint x = h3.w;
    float3 scale = asfloat(uint3(254 - (x & 255), 254 - ((x >> 8) & 255), 254 - ((x >> 16) & 255)) << 23);
    [unroll] for (uint t = 0; t < 2; t++) {
        uint3 of = t == 0 ? uint3(0, 1, 2) : uint3(1, 3, 2);
        uint id = w3.w >> (8 * t);
        uint n1 = id & 3, n2 = (id >> 2) & 3, n0 = (3 - n1 - n2) & 3;
        bool there = here && (t == 0 || (w3.x & 0x80) != 0) && n0 <= 2 && n1 <= 2 && n2 <= 2;
        float3 p0 = v[of[min(n0, 2)]] * scale, p1 = v[of[min(n1, 2)]] * scale, p2 = v[of[min(n2, 2)]] * scale;
        there = there && all(abs(p0) < far) && all(abs(p1) < far) && all(abs(p2) < far);
        uint3 nothing = uint3(0x7fc00000, 0x7fc00000, 0x7fc00000);
        uint out_at = b.x + (i * 2 + t) * 36;
        to.Store3(out_at, there ? asuint(p0) : nothing);
        to.Store3(out_at + 12, there ? asuint(p1) : nothing);
        to.Store3(out_at + 24, there ? asuint(p2) : nothing);
    }
}
#endif
"#;

fn passes(device: &ID3D12Device) -> windows::core::Result<Pass> {
    let mut root: Option<ID3D12RootSignature> = None;
    let mut pipeline = |part: &str, entry| -> windows::core::Result<ID3D12PipelineState> {
        let code = crate::host::compile(&format!("#define {part}\n{SOURCE}"), entry, s!("cs_5_1"))?;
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
    let clear = pipeline("CLEAR", s!("clear"))?;
    let convert = pipeline("CONVERT", s!("convert"))?;
    let extract = pipeline("EXTRACT", s!("extract"))?;
    Ok(Pass { root: root.ok_or_else(windows::core::Error::empty)?, clear, convert, extract })
}

/// Memory of structures.
fn structure_buffer(device: &ID3D12Device, bytes: u64) -> Option<ID3D12Resource> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let mut buffer: Option<ID3D12Resource> = None;
    // SAFETY: plain creation of a device-local buffer.
    unsafe {
        device.CreateCommittedResource(
            &heap,
            D3D12_HEAP_FLAG_CREATE_NOT_ZEROED,
            &desc,
            D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE,
            None,
            &mut buffer,
        )
    }
    .inspect_err(|e| tracing::warn!(error = %e, bytes, "no memory for ray-tracing structures"))
    .ok()?;
    #[cfg(feature = "diagnostics")]
    if let Some(b) = &buffer {
        crate::vram::resource(device, b, || "block of ray-tracing structures".into());
    }
    buffer
}

fn gpu(buffer: &ID3D12Resource) -> u64 {
    // SAFETY: a live buffer.
    unsafe { buffer.GetGPUVirtualAddress() }
}

fn uav_barrier(list: &ID3D12GraphicsCommandList) {
    let barrier = D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() };
    // SAFETY: an open list; the barrier names no resource.
    unsafe { list.ResourceBarrier(&[barrier]) };
}

fn turn(list: &ID3D12GraphicsCommandList, buffer: &ID3D12Resource, before: D3D12_RESOURCE_STATES, after: D3D12_RESOURCE_STATES) {
    let barrier = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: the same pointer, not counted; the buffer outlives
                // the barrier.
                pResource: unsafe { std::mem::transmute_copy(buffer) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    };
    // SAFETY: an open list and a live buffer.
    unsafe { list.ResourceBarrier(&[barrier]) };
}

const COMMON: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_COMMON;
const UAV: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;

/// `moving`: one the title makes again and again.
fn bottom_inputs(triangles: &D3D12_RAYTRACING_GEOMETRY_DESC, moving: bool) -> D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
    D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
        Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL,
        Flags: if moving {
            D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_BUILD
        } else {
            D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE
                | D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_ALLOW_COMPACTION
        },
        NumDescs: 1,
        DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
        Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { pGeometryDescs: triangles },
    }
}

fn top_inputs(instances: u64, count: u32) -> D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
    D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
        Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL,
        Flags: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE,
        NumDescs: count,
        DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
        Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { InstanceDescs: instances },
    }
}

/// The geometry of `leaves` leaves whose vertices are at `vertices`.
fn geometry(vertices: u64, leaves: u32) -> D3D12_RAYTRACING_GEOMETRY_DESC {
    D3D12_RAYTRACING_GEOMETRY_DESC {
        Type: D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES,
        Flags: D3D12_RAYTRACING_GEOMETRY_FLAG_NO_DUPLICATE_ANYHIT_INVOCATION,
        Anonymous: D3D12_RAYTRACING_GEOMETRY_DESC_0 {
            Triangles: D3D12_RAYTRACING_GEOMETRY_TRIANGLES_DESC {
                VertexFormat: DXGI_FORMAT_R32G32B32_FLOAT,
                VertexCount: leaves * 6,
                VertexBuffer: D3D12_GPU_VIRTUAL_ADDRESS_AND_STRIDE { StartAddress: vertices, StrideInBytes: 12 },
                ..Default::default()
            },
        },
    }
}

impl Rt {
    fn new() -> Option<Rt> {
        let host = host()?;
        let device: ID3D12Device5 = host.device.cast().ok()?;
        let pass = passes(&host.device)
            .inspect_err(|e| tracing::warn!(error = %e, "ray tracing: the passes were not made"))
            .ok()?;
        let mut notes = Vec::new();
        for _ in 0..AGES {
            let (buffer, data) = host.shared_buffer(NOTE_BYTES)?;
            crate::host::name(&buffer, || "ray tracing: notes".into());
            // SAFETY: a fresh mapping of that many bytes.
            unsafe { std::ptr::write_bytes(data, 0, NOTE_BYTES as usize) };
            let at = gpu(&buffer);
            notes.push((buffer, data.cast::<u32>(), at));
        }
        let (buffer, data) = host.shared_buffer(BOTTOMS as u64 * 8)?;
        crate::host::name(&buffer, || "ray tracing: compacted sizes".into());
        let at = gpu(&buffer);
        let marks = host.uav_buffer(BOTTOMS as u64 * 4)?;
        crate::host::name(&marks, || "ray tracing: what bottom levels were made of".into());
        Some(Rt {
            device,
            pass,
            tops: HashMap::new(),
            bottoms: BTreeMap::new(),
            waiting: Vec::new(),
            slots: Vec::new(),
            free_slots: VecDeque::new(),
            sizes: (buffer, data.cast::<u64>(), at),
            sizing: VecDeque::new(),
            compacting: VecDeque::new(),
            leaving: VecDeque::new(),
            used: 0,
            blocks: Vec::new(),
            back: Vec::new(),
            vertices: Work::default(),
            scratch: Work::default(),
            written: HashSet::new(),
            lists: HashMap::new(),
            notes,
            frame: 0,
            marks,
            most: INSTANCES,
            number: 0,
            stats: Stats::default(),
            #[cfg(feature = "diagnostics")]
            check: check::Check::new(),
            #[cfg(feature = "diagnostics")]
            missed: HashMap::new(),
        })
    }

    /// A new frame: what the card noted some frames ago, and places that are
    /// free by now.
    fn step(&mut self) {
        let frame = crate::frame::current();
        if frame == self.frame {
            return;
        }
        self.frame = frame;
        #[cfg(feature = "diagnostics")]
        if let Some(check) = &mut self.check {
            check.look(frame);
        }
        // The oldest notes; they are this frame's next.
        let data = self.notes[frame as usize % AGES].1;
        // SAFETY: inside the mapping; the card wrote it AGES frames ago.
        let (count, most) = unsafe { (data.read_volatile(), data.add(1).read_volatile()) };
        // SAFETY: as above.
        let (twice, lost) = unsafe { (data.add(2).read_volatile(), data.add(3).read_volatile()) };
        self.stats.twice += u64::from(twice);
        self.stats.lost += u64::from(lost);
        for n in 0..count.min(NOTES) as usize {
            // SAFETY: as above.
            let w: [u32; 7] = std::array::from_fn(|k| unsafe { data.add(16 + n * 8 + k).read_volatile() });
            self.noted(w);
        }
        self.stats.notes += u64::from(count);
        if most > 0 {
            self.most = (most + 64).next_multiple_of(256).clamp(256, INSTANCES);
        }
        for n in 0..BOTTOMS / 32 {
            // SAFETY: as above.
            let word = unsafe { data.add(FOUND as usize / 4 + n) };
            // SAFETY: as above.
            let mut bits = unsafe { word.read_volatile() };
            if bits == 0 {
                continue;
            }
            // SAFETY: as above.
            unsafe { word.write_volatile(0) };
            while bits != 0 {
                let slot = n * 32 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                if let Some(Some(key)) = self.slots.get(slot)
                    && let Some(b) = self.bottoms.get_mut(key)
                {
                    b.seen = frame;
                }
            }
        }
        // Those that had leaves in pages that were not there (they are by now)
        // are made again.
        for n in 0..BOTTOMS / 32 {
            // SAFETY: as above.
            let word = unsafe { data.add(MISSED as usize / 4 + n) };
            // SAFETY: as above.
            let mut bits = unsafe { word.read_volatile() };
            if bits == 0 {
                continue;
            }
            // SAFETY: as above.
            unsafe { word.write_volatile(0) };
            while bits != 0 {
                let slot = n * 32 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                if let Some(&Some(key)) = self.slots.get(slot)
                    && let Some(b) = self.bottoms.get_mut(&key)
                    && !b.bad
                    && !b.waits
                    && b.asked + 8 < frame
                {
                    b.waits = true;
                    self.stats.missed += 1;
                    self.waiting.push((key, b.id));
                }
            }
        }
        // SAFETY: as above.
        unsafe { std::ptr::write_bytes(data, 0, 16) };
        // What no top level has had for a while.
        if frame.is_multiple_of(128) {
            let gone: Vec<u32> = self
                .bottoms
                .iter()
                .filter(|(_, b)| b.seen.max(b.asked) + UNUSED < frame && b.made.is_none_or(|m| m + UNUSED < frame))
                .map(|(&key, _)| key)
                .collect();
            self.stats.gone += gone.len() as u64;
            for key in gone {
                if let Some(b) = self.bottoms.remove(&key) {
                    self.let_go(b);
                }
            }
        }
        self.compacted_sizes();
        if frame.is_multiple_of(16) {
            self.shrink();
        }
        // Memory of a structure is free when no top level made before it went
        // can be walked any more.
        let oldest = self.tops.values().filter(|t| t.first.is_some() && t.last + 400 > frame).map(|t| t.last).min().unwrap_or(frame);
        let mut kept = Vec::new();
        for (when, place) in std::mem::take(&mut self.back) {
            if when + LATER_PLACES < frame && when + 3 < oldest {
                self.free(place);
            } else {
                kept.push((when, place));
            }
        }
        self.back = kept;
        // What a list was to make that was never submitted.
        if frame.is_multiple_of(64) {
            let mut still = 256;
            for (&key, b) in &mut self.bottoms {
                if b.made.is_none() && !b.bad && b.place.is_some() && b.asked + 300 < frame && !b.waits {
                    b.asked = frame;
                    b.waits = true;
                    self.waiting.push((key, b.id));
                }
                if b.next.is_some_and(|n| n.frame + 600 < frame)
                    && let Some(going) = b.next.take()
                {
                    self.back.push((frame, going.place));
                }
                // One that is not made again any more is made once more, for
                // the rays and to be compacted.
                if b.moving && still > 0 && b.made.is_some() && b.next.is_none() && !b.bad && !b.waits && b.asked + 120 < frame {
                    still -= 1;
                    b.moving = false;
                    b.waits = true;
                    self.waiting.push((key, b.id));
                }
            }
            self.blocks_step();
        }
        self.vertices.step(frame);
        self.scratch.step(frame);
        self.report();
    }

    /// A bottom level the card did not find: its address, its signature, and
    /// of its header dwords 0, 1, 3, 13 and 15.
    fn noted(&mut self, [key, signature, _, nodes, leaves, offset, _scale]: [u32; 7]) {
        #[cfg(feature = "diagnostics")]
        if self.missed.len() < 4096 {
            let m = self.missed.entry(key).or_default();
            m.0 += 1;
            if m.1.last() != Some(&[nodes, leaves, offset, _scale]) && m.1.len() < 12 {
                m.1.push([nodes, leaves, offset, _scale]);
            }
        }
        let start = offset / 64;
        let bad = offset % 64 != 0 || leaves == 0 || leaves > LEAVES_EACH || nodes > 1 << 24 || start.saturating_add(leaves) > nodes;
        let frame = self.frame;
        if let Some(b) = self.bottoms.get_mut(&key) {
            match (b.bad, bad) {
                // As it was then it cannot be one; it is made again when the
                // builder writes it, or stays what it is.
                (_, true) => {
                    b.signature = if b.bad { signature } else { b.signature };
                    return;
                }
                // It is there, or soon: made of something else, or there is
                // more of it than there was room for.
                (false, false) if leaves.saturating_mul(4) + 1024 >= b.room => {
                    (b.signature, b.start, b.leaves, b.nodes) = (signature, start, leaves, nodes);
                    let more = leaves > b.room;
                    if more {
                        b.room = grown(leaves);
                    }
                    if (b.made.is_some() || more) && !b.waits && b.asked + 4 < frame {
                        b.waits = true;
                        self.waiting.push((key, b.id));
                    }
                    return;
                }
                _ => {}
            }
        }
        if self.bottoms.len() >= BOTTOMS {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| tracing::warn!(BOTTOMS, "ray tracing: no more bottom levels are taken"));
            return;
        }
        // (A number is another's when the card has surely written the last
        // size there.)
        let slot = match self.free_slots.front() {
            Some(&(when, slot)) if when + 64 < self.frame => {
                self.free_slots.pop_front();
                slot
            }
            _ if self.slots.len() < BOTTOMS => {
                self.slots.push(None);
                self.slots.len() as u32 - 1
            }
            _ => return,
        };
        self.slots[slot as usize] = Some(key);
        self.number += 1;
        let new = Bottom {
            id: self.number,
            signature,
            start,
            leaves,
            nodes,
            room: leaves,
            slot,
            seen: self.frame,
            bad,
            waits: !bad,
            place: None,
            next: None,
            moving: false,
            asked: self.frame,
            made: None,
        };
        if let Some(old) = self.bottoms.insert(key, new) {
            self.let_go(old);
        }
        if !bad {
            self.waiting.push((key, self.number));
        }
    }

    /// A bottom level that is not known any more.
    fn let_go(&mut self, b: Bottom) {
        for place in b.place.into_iter().chain(b.next.map(|n| n.place)) {
            self.back.push((self.frame, place));
        }
        if self.slots.get(b.slot as usize).is_some_and(Option::is_some) {
            self.slots[b.slot as usize] = None;
            self.free_slots.push_back((self.frame, b.slot));
        }
    }

    /// The compacted sizes the card has written by now.
    fn compacted_sizes(&mut self) {
        for _ in 0..self.sizing.len().min(256) {
            let Some((asked, key, id)) = self.sizing.pop_front() else { break };
            let Some(b) = self.bottoms.get(&key).filter(|b| b.id == id && !b.moving) else { continue };
            if b.made.is_none_or(|m| m + LATER >= self.frame) {
                if asked + 600 > self.frame {
                    self.sizing.push_back((asked, key, id));
                }
                continue;
            }
            // SAFETY: inside the mapping.
            let size = unsafe { self.sizes.1.add(b.slot as usize).read_volatile() };
            if let Some(p) = b.place
                && size > 0
                && size.next_multiple_of(256) * 8 < p.len * 7
            {
                self.compacting.push_back((key, id, size));
            }
        }
    }

    /// Past the most memory there is to be, those go that no top level has had
    /// for longest.
    fn shrink(&mut self) {
        let frame = self.frame;
        let back: u64 = self.back.iter().map(|b| b.1.len).sum();
        let mut now = self.used.saturating_sub(back);
        if now <= most_memory() {
            return;
        }
        let mut old: Vec<(u64, u32, u64)> = self
            .bottoms
            .iter()
            .filter(|(_, b)| b.seen.max(b.asked) + 60 < frame)
            .filter_map(|(&key, b)| Some((b.seen, key, b.place?.len)))
            .collect();
        old.sort_unstable();
        for (_, key, len) in old {
            if now <= most_memory() / 8 * 7 {
                break;
            }
            now = now.saturating_sub(len);
            self.stats.gone += 1;
            if let Some(b) = self.bottoms.remove(&key) {
                self.let_go(b);
            }
        }
    }

    /// Blocks nothing has been in for a while go; with much more memory in
    /// blocks than is taken, what is in the emptiest goes to the others.
    fn blocks_step(&mut self) {
        let frame = self.frame;
        let mut all = 0;
        for b in self.blocks.iter_mut().filter(|b| b.buffer.is_some()) {
            if b.free.first() != Some(&(0, b.size)) {
                b.empty = u64::MAX;
            } else if b.empty == u64::MAX {
                b.empty = frame;
            }
            if b.empty < u64::MAX && (b.leaving.is_some() || b.empty + EMPTY < frame) {
                b.buffer = None;
                b.free.clear();
                b.leaving = None;
                continue;
            }
            if b.leaving.is_some_and(|since| since + 300 < frame) {
                b.leaving = None;
            }
            all += b.size;
        }
        if all < self.used / 5 * 6 + (32 << 20) || self.blocks.iter().any(|b| b.buffer.is_some() && b.leaving.is_some()) {
            return;
        }
        let emptiest = self
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| b.buffer.is_some() && b.size == BLOCK && b.empty == u64::MAX && b.taken() < b.size / 5 * 4)
            .min_by_key(|(_, b)| b.taken())
            .map(|(n, _)| n);
        let Some(n) = emptiest else { return };
        self.blocks[n].leaving = Some(frame);
        for (&key, b) in &self.bottoms {
            if b.place.is_some_and(|p| p.block == n) && b.made.is_some() && !b.moving && b.next.is_none() {
                self.leaving.push_back((key, b.id));
            }
        }
    }

    fn take(&mut self, len: u64) -> Option<Place> {
        let len = len.next_multiple_of(256);
        for (n, b) in self.blocks.iter_mut().enumerate() {
            if b.buffer.is_none() || b.leaving.is_some() {
                continue;
            }
            if let Some(i) = b.free.iter().position(|f| f.1 >= len) {
                let (at, all) = b.free[i];
                if all == len {
                    b.free.remove(i);
                } else {
                    b.free[i] = (at + len, all - len);
                }
                self.used += len;
                return Some(Place { block: n, at, len });
            }
        }
        let size = len.max(BLOCK);
        let host = host()?;
        let making = Making::begin();
        let buffer = structure_buffer(&host.device, size)?;
        drop(making);
        crate::host::name(&buffer, || format!("ray tracing: structures {size:#x}"));
        let at = gpu(&buffer);
        let free = if size > len { vec![(len, size - len)] } else { Vec::new() };
        let new = Block { buffer: Some(buffer), gpu: at, size, free, empty: u64::MAX, leaving: None };
        self.used += len;
        let block = match self.blocks.iter().position(|b| b.buffer.is_none()) {
            Some(n) => {
                self.blocks[n] = new;
                n
            }
            None => {
                self.blocks.push(new);
                self.blocks.len() - 1
            }
        };
        Some(Place { block, at: 0, len })
    }

    fn free(&mut self, p: Place) {
        self.used = self.used.saturating_sub(p.len);
        let free = &mut self.blocks[p.block].free;
        let i = free.partition_point(|f| f.0 < p.at);
        free.insert(i, (p.at, p.len));
        // Joined with the runs beside it.
        if i + 1 < free.len() && free[i].0 + free[i].1 == free[i + 1].0 {
            free[i].1 += free[i + 1].1;
            free.remove(i + 1);
        }
        if i > 0 && free[i - 1].0 + free[i - 1].1 == free[i].0 {
            free[i - 1].1 += free[i].1;
            free.remove(i);
        }
    }

    fn address(&self, p: Place) -> u64 {
        self.blocks[p.block].gpu + p.at
    }

    /// The top level at `address` is one programs walk, if the builder writes
    /// to it.
    fn walked(&mut self, address: u64) {
        let frame = self.frame;
        if let Some(top) = self.tops.get_mut(&address) {
            top.walked = frame;
            return;
        }
        if !self.written.contains(&address) || self.tops.len() >= 16 {
            return;
        }
        let Some(host) = host() else { return };
        let mut info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
        // SAFETY: plain queries.
        unsafe { self.device.GetRaytracingAccelerationStructurePrebuildInfo(&top_inputs(0, INSTANCES), &mut info) };
        let (Some(result), Some(scratch), Some(instances), Some(table)) = (
            structure_buffer(&host.device, info.ResultDataMaxSizeInBytes.next_multiple_of(65536)),
            host.uav_buffer(info.ScratchDataSizeInBytes.next_multiple_of(65536)),
            host.uav_buffer(u64::from(INSTANCE_BYTES)),
            host.uav_buffer(BOTTOMS as u64 * 32),
        ) else {
            return;
        };
        for b in [&result, &scratch, &instances, &table] {
            crate::host::name(b, || format!("ray tracing: top level {address:#x}"));
        }
        tracing::info!(
            address = format_args!("{address:#x}"),
            bytes = info.ResultDataMaxSizeInBytes,
            "ray tracing: a top level of the title's that programs walk"
        );
        self.tops.insert(address, Top { result, scratch, instances, table, first: None, last: 0, walked: frame, slots: HashMap::new() });
    }

    /// Records what the list's builder stages call for: the bottom levels
    /// that were waited for or written again, then the top levels. The list
    /// has the view heap of `w.views` set.
    fn convert(&mut self, list: &HostList, w: &Wrote) -> Option<()> {
        let started = std::time::Instant::now();
        let host = host()?;
        let frame = self.frame;
        if self.gone("before anything was recorded") {
            return None;
        }
        #[cfg(feature = "diagnostics")]
        {
            static NONE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            if *NONE.get_or_init(|| std::env::var_os("VICTORY_RT_NO_BUILDS").is_some_and(|v| v == "1")) {
                return None;
            }
        }
        // (Through the deref: barriers held are recorded first.)
        let l: &ID3D12GraphicsCommandList = &list.list;
        let l4: ID3D12GraphicsCommandList4 = l.cast().ok()?;
        // What is made in this list.
        struct Build {
            key: u32,
            room: u32,
            vertices: u64,
            scratch: u64,
            place: Place,
            /// Not where it was: there once the list is submitted (which
            /// going that is).
            elsewhere: Option<u64>,
            moving: bool,
        }
        let mut builds: Vec<Build> = Vec::new();
        // What the list does, for the check of it.
        #[cfg(feature = "diagnostics")]
        let mut ops: Vec<check::Op> = Vec::new();
        #[cfg(feature = "diagnostics")]
        let number = self.check.as_mut().map_or(0, |c| {
            c.recorded += 1;
            c.recorded
        });
        let (mut vertices, mut scratch, mut leaves) = (0u64, 0u64, 0u32);
        let mut keys: Vec<u32> = Vec::new();
        for &key in &w.bottoms {
            let Some(b) = self.bottoms.get_mut(&key).filter(|b| !b.bad) else { continue };
            if b.made.is_some() {
                if !b.moving {
                    b.moving = true;
                    b.room = b.room.max(grown(b.leaves));
                }
                keys.push(key);
            } else if b.place.is_some() && !b.waits {
                // (Made in a list that was not submitted yet: again here.)
                b.waits = true;
                self.waiting.push((key, b.id));
            }
        }
        let again = keys.len();
        let here_already: HashSet<u32> = keys.iter().copied().collect();
        // (Too much already: the rest waits until something is let go.)
        let full = self.used > most_memory() / 4 * 5;
        let mut left = Vec::new();
        let mut room = !full;
        for (key, id) in std::mem::take(&mut self.waiting) {
            if !room {
                left.push((key, id));
                continue;
            }
            // (What waited may be another structure by now, or none.)
            let Some(b) = self.bottoms.get_mut(&key).filter(|b| !b.bad && b.id == id) else { continue };
            if here_already.contains(&key) {
                b.waits = false;
            } else if keys.len() - again < BUILDS && (leaves == 0 || leaves + b.room <= LEAVES) {
                leaves += b.room;
                b.waits = false;
                keys.push(key);
            } else {
                room = keys.len() - again < BUILDS && leaves < LEAVES / 2;
                left.push((key, id));
            }
        }
        self.waiting = left;
        let mut keys = keys.into_iter();
        while let Some(key) = keys.next() {
            let Some((n, had, moving, made, next)) =
                self.bottoms.get(&key).filter(|b| !b.bad).map(|b| (b.room, b.place, b.moving, b.made.is_some(), b.next))
            else {
                continue;
            };
            let triangles = geometry(0, n);
            let mut info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
            // SAFETY: a description that lives through the call.
            unsafe { self.device.GetRaytracingAccelerationStructurePrebuildInfo(&bottom_inputs(&triangles, moving), &mut info) };
            if info.ScratchDataSizeInBytes > 1 << 30 || info.ResultDataMaxSizeInBytes > 1 << 30 {
                self.gone("after a structure's size was asked");
                tracing::error!(
                    key = format_args!("{key:#x}"),
                    leaves = n,
                    result = info.ResultDataMaxSizeInBytes,
                    scratch = info.ScratchDataSizeInBytes,
                    "ray tracing: a structure that would be too big"
                );
                if let Some(b) = self.bottoms.get_mut(&key) {
                    b.bad = true;
                }
                continue;
            }
            let fits = |p: &Place| p.len >= info.ResultDataMaxSizeInBytes && self.blocks[p.block].leaving.is_none();
            // Where it was is what other lists' top levels name until this
            // list is submitted, and what a list may be copying from that is
            // submitted later than this one: one that is going is made where
            // it goes, if it is made there too.
            let (place, going) = match (had, next) {
                (Some(p), None) if fits(&p) => (p, None),
                (Some(p), Some(_)) if !made && fits(&p) => (p, None),
                (_, Some(g)) if made && !g.copied && fits(&g.place) => (g.place, Some(g)),
                _ => {
                    let Some(place) = self.take(info.ResultDataMaxSizeInBytes) else {
                        // (No memory: what waited goes on waiting.)
                        for key in std::iter::once(key).chain(keys.by_ref()) {
                            if let Some(b) = self.bottoms.get_mut(&key).filter(|b| !b.waits) {
                                b.waits = true;
                                self.waiting.push((key, b.id));
                            }
                        }
                        break;
                    };
                    self.number += 1;
                    (place, made.then_some(Going { place, frame, number: self.number, copied: false }))
                }
            };
            let elsewhere = going.map(|g| g.number);
            let b = self.bottoms.get_mut(&key).expect("there");
            b.asked = frame;
            let gone = match going {
                // (The same going: it stays.)
                Some(g) if b.next.is_some_and(|n| n.number == g.number) => None,
                Some(g) => b.next.replace(g).map(|n| n.place),
                None if b.place.is_some_and(|p| (p.block, p.at) == (place.block, place.at)) => None,
                None => b.place.replace(place),
            };
            if let Some(gone) = gone {
                self.back.push((frame, gone));
            }
            builds.push(Build { key, room: n, vertices, scratch, place, elsewhere, moving });
            vertices += u64::from(n) * 72;
            scratch += info.ScratchDataSizeInBytes.next_multiple_of(256);
        }
        if vertices > 256 << 20 || scratch > 1 << 30 {
            tracing::error!(vertices, scratch, builds = builds.len(), again, "ray tracing: too much to make in one list");
            return None;
        }
        let notes = self.notes[frame as usize % AGES].2;
        // SAFETY (the whole recording): an open list with the heap of the
        // views set; buffers of ours that the list keeps; title memory by
        // address is found as the title's own programs find it.
        unsafe {
            uav_barrier(l);
            self.gone("after the sizes were asked");
            l.SetComputeRootSignature(&self.pass.root);
            l.SetComputeRootShaderResourceView(1, w.directory);
            l.SetComputeRootShaderResourceView(2, w.directory);
            l.SetComputeRootUnorderedAccessView(3, notes);
            l.SetComputeRootUnorderedAccessView(4, notes);
            l.SetComputeRootUnorderedAccessView(5, w.faults);
            l.SetComputeRootUnorderedAccessView(6, gpu(&self.marks));
            l.SetComputeRootDescriptorTable(7, w.views);
        }
        list.keep(&self.marks);
        if !builds.is_empty() {
            let vb = self.vertices.take(host, vertices)?;
            let sb = self.scratch.take(host, scratch)?;
            self.gone("after the work buffers were taken");
            list.keep(&vb);
            list.keep(&sb);
            let (vb_at, sb_at) = (gpu(&vb), gpu(&sb));
            // SAFETY: as above.
            unsafe {
                l.SetPipelineState(&self.pass.extract);
                l.SetComputeRootUnorderedAccessView(3, vb_at);
                for build in &builds {
                    let slot = self.bottoms[&build.key].slot;
                    let words = [build.key << 8, build.key >> 24, 0, build.room, build.vertices as u32, slot, MISSED as u32, 0, 0, 0, 0, 0];
                    l.SetComputeRoot32BitConstants(0, 12, words.as_ptr().cast(), 0);
                    l.Dispatch(build.room.div_ceil(64), 1, 1);
                }
                uav_barrier(l);
                turn(l, &vb, UAV, READ);
                turn(l, &sb, COMMON, UAV);
                for build in &builds {
                    let triangles = geometry(vb_at + build.vertices, build.room);
                    let desc = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
                        DestAccelerationStructureData: self.address(build.place),
                        Inputs: bottom_inputs(&triangles, build.moving),
                        SourceAccelerationStructureData: 0,
                        ScratchAccelerationStructureData: sb_at + build.scratch,
                    };
                    l4.BuildRaytracingAccelerationStructure(&desc, None);
                    #[cfg(feature = "diagnostics")]
                    ops.push(check::Op::Build {
                        va: self.address(build.place),
                        len: build.place.len,
                        key: build.key,
                        leaves: build.room,
                        compacts: !build.moving,
                    });
                }
                uav_barrier(l);
                turn(l, &vb, READ, COMMON);
                turn(l, &sb, UAV, COMMON);
                // How big those that stay would be compacted.
                let mut asked = false;
                for build in builds.iter().filter(|b| !b.moving) {
                    if !asked {
                        turn(l, &self.sizes.0, COMMON, UAV);
                        asked = true;
                    }
                    let b = &self.bottoms[&build.key];
                    self.sizes.1.add(b.slot as usize).write_volatile(0);
                    let info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_DESC {
                        DestBuffer: self.sizes.2 + u64::from(b.slot) * 8,
                        InfoType: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_POSTBUILD_INFO_COMPACTED_SIZE,
                    };
                    l4.EmitRaytracingAccelerationStructurePostbuildInfo(&info, &[self.address(build.place)]);
                    self.sizing.push_back((frame, build.key, b.id));
                }
                if asked {
                    list.keep(&self.sizes.0);
                    turn(l, &self.sizes.0, UAV, COMMON);
                }
            }
            let mut made = Vec::with_capacity(builds.len());
            for build in &builds {
                let b = &self.bottoms[&build.key];
                made.push((build.key, b.id, build.elsewhere));
                self.stats.leaves += u64::from(b.leaves);
            }
            list.defer_host(move || submitted(&made, &[]));
            self.stats.built += (builds.len() - again.min(builds.len())) as u64;
            self.stats.again += again.min(builds.len()) as u64;
        }
        // Those whose compacted size is known go to a smaller place.
        let mut here: HashMap<u32, Place> = builds.iter().map(|b| (b.key, b.place)).collect();
        let mut moved = Vec::new();
        while moved.len() < COMPACTED
            && let Some((key, id, size)) = self.compacting.pop_front()
        {
            let Some(from) = self
                .bottoms
                .get(&key)
                .filter(|b| b.id == id && !b.moving && b.next.is_none() && b.made.is_some() && !here.contains_key(&key))
                .and_then(|b| b.place)
                // (Not one that was compacted since.)
                .filter(|p| size.next_multiple_of(256) * 8 < p.len * 7)
            else {
                continue;
            };
            let Some(to) = self.take(size) else { break };
            // SAFETY: as above; a structure made in a list submitted before,
            // and a place as big as the card said it needs.
            unsafe {
                l4.CopyRaytracingAccelerationStructure(
                    self.address(to),
                    self.address(from),
                    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_COPY_MODE_COMPACT,
                );
            }
            #[cfg(feature = "diagnostics")]
            ops.push(check::Op::Copy { to: self.address(to), len: to.len, from: self.address(from), key, compact: true });
            self.number += 1;
            let number = self.number;
            if let Some(b) = self.bottoms.get_mut(&key) {
                b.next = Some(Going { place: to, frame, number, copied: true });
                moved.push((key, b.id, Some(number)));
            }
            here.insert(key, to);
        }
        let compacted = moved.len();
        // Those of a block that is to be empty go as they are.
        while moved.len() < COMPACTED
            && let Some((key, id)) = self.leaving.pop_front()
        {
            let Some(from) = self
                .bottoms
                .get(&key)
                .filter(|b| b.id == id && !b.moving && b.next.is_none() && b.made.is_some() && !here.contains_key(&key))
                .and_then(|b| b.place)
                .filter(|p| self.blocks[p.block].leaving.is_some())
            else {
                continue;
            };
            let Some(to) = self.take(from.len) else { break };
            // SAFETY: as above.
            unsafe {
                l4.CopyRaytracingAccelerationStructure(
                    self.address(to),
                    self.address(from),
                    D3D12_RAYTRACING_ACCELERATION_STRUCTURE_COPY_MODE_CLONE,
                );
            }
            #[cfg(feature = "diagnostics")]
            ops.push(check::Op::Copy { to: self.address(to), len: to.len, from: self.address(from), key, compact: false });
            self.number += 1;
            let number = self.number;
            if let Some(b) = self.bottoms.get_mut(&key) {
                b.next = Some(Going { place: to, frame, number, copied: true });
                moved.push((key, b.id, Some(number)));
            }
            here.insert(key, to);
        }
        self.stats.left += (moved.len() - compacted) as u64;
        if !moved.is_empty() {
            uav_barrier(l);
            self.stats.compacted += compacted as u64;
            list.defer_host(move || submitted(&moved, &[]));
        }
        // The table: what this list made is there, what others did once they
        // were submitted (a list recorded from then on runs later).
        let entries: Vec<(u32, [u32; 8])> = self
            .bottoms
            .iter()
            .map(|(&key, b)| {
                let va = match (here.get(&key), b.place, b.made) {
                    (Some(&p), ..) | (None, Some(p), Some(_)) => self.address(p),
                    _ => 0,
                };
                (key, [key, b.signature, va as u32, (va >> 32) as u32, b.start, b.slot, 0, 0])
            })
            .collect();
        let bytes = (entries.len() as u64 * 32).max(32);
        let (up, up_at, data) = list.scratch_held(bytes)?;
        for (n, e) in entries.iter().enumerate() {
            // SAFETY: inside the upload memory just taken.
            unsafe { std::ptr::copy_nonoverlapping(e.1.as_ptr(), data.cast::<u32>().add(n * 8), 8) };
        }
        let up_offset = up_at - gpu(&up);
        let count = self.most;
        #[cfg(feature = "diagnostics")]
        let table: check::Table = std::sync::Arc::new(if self.check.is_some() {
            entries.iter().map(|(key, e)| (*key, u64::from(e[2]) | u64::from(e[3]) << 32)).filter(|e| e.1 != 0).collect()
        } else {
            Vec::new()
        });
        // Those the title has not made again for a while, too: programs walk
        // them, and what they name would have to stay.
        let mut tops = w.tops.clone();
        for (&at, top) in &self.tops {
            if !tops.contains(&at) && top.first.is_some() && top.walked + 30 > frame && top.last + 8 < frame {
                tops.push(at);
            }
        }
        for at in &tops {
            let Some(top) = self.tops.get_mut(at) else { continue };
            for b in [&top.result, &top.scratch, &top.instances, &top.table] {
                list.keep(b);
            }
            // SAFETY: as above.
            unsafe {
                turn(l, &top.table, COMMON, D3D12_RESOURCE_STATE_COPY_DEST);
                l.CopyBufferRegion(&top.table, 0, &up, up_offset, bytes);
                turn(l, &top.table, D3D12_RESOURCE_STATE_COPY_DEST, READ);
                l.SetComputeRootShaderResourceView(2, gpu(&top.table));
                l.SetComputeRootUnorderedAccessView(3, gpu(&top.instances));
                l.SetPipelineState(&self.pass.clear);
                let words = [INSTANCE_BYTES / 16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
                l.SetComputeRoot32BitConstants(0, 12, words.as_ptr().cast(), 0);
                l.Dispatch((INSTANCE_BYTES / 16).div_ceil(64), 1, 1);
                uav_barrier(l);
                l.SetPipelineState(&self.pass.convert);
                let words = [*at as u32, (*at >> 32) as u32, count, entries.len() as u32, NOTES, FOUND as u32, CLAIMS, 0, 0, 0, 0, 0];
                l.SetComputeRoot32BitConstants(0, 12, words.as_ptr().cast(), 0);
                l.Dispatch(NODES.div_ceil(64), 1, 1);
                uav_barrier(l);
                turn(l, &top.table, READ, COMMON);
                #[cfg(feature = "diagnostics")]
                let kept = match &mut self.check {
                    Some(c) => {
                        c.keep(l, &top.instances, *at, number, frame, count, &table);
                        ops.push(check::Op::Top { at: *at, table: table.clone() });
                        true
                    }
                    None => false,
                };
                #[cfg(not(feature = "diagnostics"))]
                let kept = false;
                if !kept {
                    turn(l, &top.instances, UAV, READ);
                }
                turn(l, &top.scratch, COMMON, UAV);
                let desc = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
                    DestAccelerationStructureData: gpu(&top.result),
                    Inputs: top_inputs(gpu(&top.instances), count),
                    SourceAccelerationStructureData: 0,
                    ScratchAccelerationStructureData: gpu(&top.scratch),
                };
                l4.BuildRaytracingAccelerationStructure(&desc, None);
                uav_barrier(l);
                turn(l, &top.instances, READ, COMMON);
                turn(l, &top.scratch, UAV, COMMON);
            }
            self.stats.tops += 1;
        }
        if !tops.is_empty() {
            list.defer_host(move || submitted(&[], &tops));
        }
        #[cfg(feature = "diagnostics")]
        if self.check.is_some() && !ops.is_empty() {
            list.defer_host(move || {
                with(|rt| {
                    let now = rt.frame;
                    if let Some(c) = &mut rt.check {
                        c.submitted(number, frame, now, &ops);
                    }
                });
            });
        }
        for b in self.blocks.iter().filter_map(|b| b.buffer.as_ref()) {
            list.keep(b);
        }
        self.stats.lists += 1;
        self.stats.micros += started.elapsed().as_micros() as u64;
        Some(())
    }

    /// Whether the device is gone, said once with where that was noticed.
    fn gone(&self, at: &str) -> bool {
        // SAFETY: a plain query.
        let Err(e) = (unsafe { self.device.GetDeviceRemovedReason() }) else { return false };
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::error!(error = %e, at, "ray tracing: the device is gone"));
        true
    }

    /// Every ten seconds or so.
    fn report(&mut self) {
        let now = std::time::Instant::now();
        let (since, frame) = *self.stats.from.get_or_insert((now, self.frame));
        if now.duration_since(since).as_secs_f64() < 10.0 {
            return;
        }
        let frames = self.frame.wrapping_sub(frame).max(1) as f64;
        let s = std::mem::take(&mut self.stats);
        self.stats.from = Some((now, self.frame));
        let made = self.bottoms.values().filter(|b| b.made.is_some()).count();
        let bad = self.bottoms.values().filter(|b| b.bad).count();
        let leaves: u64 = self.bottoms.values().filter(|b| b.made.is_some()).map(|b| u64::from(b.leaves)).sum();
        let used: u64 = self.bottoms.values().filter_map(|b| b.place).map(|p| p.len).sum();
        tracing::info!(
            "ray tracing: {} top levels, {} bottom levels made of {} known ({} that cannot be one, {} waiting), {} leaves, {} MB of structures ({} taken) in {} blocks of {} MB, {} MB to work in, {} instances at most; \
             per frame {:.1} lists that make them, {:.1} top levels, {:.1} bottom levels made, {:.1} compacted, {:.1} moved and {:.1} made again ({:.0} leaves), {:.1} not found, {:.2} instances with another's number and {:.2} without a place, {} with leaves that were not there, {} let go, {:.2} ms of ours ({:.2} of them making buffers)",
            self.tops.len(),
            made,
            self.bottoms.len(),
            bad,
            self.waiting.len(),
            leaves,
            used >> 20,
            self.used >> 20,
            self.blocks.iter().filter(|b| b.buffer.is_some()).count(),
            self.blocks.iter().filter(|b| b.buffer.is_some()).map(|b| b.size).sum::<u64>() >> 20,
            (self.vertices.size() + self.scratch.size()) >> 20,
            self.most,
            s.lists as f64 / frames,
            s.tops as f64 / frames,
            s.built as f64 / frames,
            s.compacted as f64 / frames,
            s.left as f64 / frames,
            s.again as f64 / frames,
            s.leaves as f64 / frames,
            s.notes as f64 / frames,
            s.twice as f64 / frames,
            s.lost as f64 / frames,
            s.missed,
            s.gone,
            s.micros as f64 / 1000.0 / frames,
            MAKING.swap(0, std::sync::atomic::Ordering::Relaxed) as f64 / 1000.0 / frames,
        );
        #[cfg(feature = "diagnostics")]
        {
            let mut missed: Vec<(u32, (u32, Vec<[u32; 4]>))> = std::mem::take(&mut self.missed).into_iter().collect();
            missed.sort_by_key(|m| std::cmp::Reverse((m.1.1.len(), m.1.0)));
            let many = missed.iter().filter(|m| m.1.1.len() > 1).count();
            let some: Vec<String> = missed
                .iter()
                .take(6)
                .map(|(key, (n, what))| {
                    let moving = self.bottoms.get(key).is_some_and(|b| b.moving);
                    format!("{key:#x} {n}x moving={moving} {what:x?}")
                })
                .collect();
            tracing::info!("ray tracing: not found since: {} bottom levels, {many} of them with other headers: {}", missed.len(), some.join("; "));
        }
    }
}

/// The device is gone (diagnostics, `VICTORY_RT_CORES_CHECK`): what the card
/// was told is written.
#[cfg(feature = "diagnostics")]
pub(crate) fn dump() {
    // (Another thread may be at work; this one may even hold it.)
    let mut guard = None;
    for _ in 0..50 {
        guard = RT.try_lock().ok();
        if guard.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let Some(guard) = guard else { return };
    let Some(rt) = guard.as_ref() else { return };
    let Some(check) = &rt.check else { return };
    let mut lines = vec![format!("frame {} most {} used {} waiting {}", rt.frame, rt.most, rt.used, rt.waiting.len())];
    for (key, b) in &rt.bottoms {
        lines.push(format!(
            "bottom {key:#x} signature={:#x} start={} leaves={} room={} slot={} seen={} bad={} place={:x?} next={:x?} moving={} asked={} made={:?}",
            b.signature,
            b.start,
            b.leaves,
            b.room,
            b.slot,
            b.seen,
            b.bad,
            b.place.map(|p| (rt.address(p), p.len)),
            b.next.map(|n| (rt.address(n.place), n.place.len, n.frame, n.number, n.copied)),
            b.moving,
            b.asked,
            b.made
        ));
    }
    for (when, p) in &rt.back {
        lines.push(format!("back {when} {:#x} {}", rt.address(*p), p.len));
    }
    for (at, t) in &rt.tops {
        lines.push(format!("top {at:#x} result={:#x} first={:?} last={} walked={}", gpu(&t.result), t.first, t.last, t.walked));
    }
    for b in rt.blocks.iter().filter(|b| b.buffer.is_some()) {
        lines.push(format!("block {:#x} {} free={:x?}", b.gpu, b.size, b.free));
    }
    check.dump(&lines);
}

fn with<T>(f: impl FnOnce(&mut Rt) -> T) -> Option<T> {
    let mut guard = RT.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        static FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if FAILED.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        *guard = Rt::new();
        if guard.is_none() {
            FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let rt = guard.as_mut()?;
    rt.step();
    Some(f(rt))
}

/// A list that makes these (bottom levels by address and which of all it is,
/// and the going it does, if it does one; top levels by address) is submitted.
fn submitted(bottoms: &[(u32, u64, Option<u64>)], tops: &[u64]) {
    with(|rt| {
        let frame = rt.frame;
        for (key, id, going) in bottoms {
            if let Some(b) = rt.bottoms.get_mut(key)
                && b.id == *id
            {
                b.made.get_or_insert(frame);
                // (Another list did it already, or it goes elsewhere now.)
                if let Some(next) = b.next.filter(|n| Some(n.number) == *going) {
                    b.next = None;
                    if let Some(old) = b.place.replace(next.place) {
                        rt.back.push((frame, old));
                    }
                }
            }
        }
        for at in tops {
            if let Some(top) = rt.tops.get_mut(at) {
                top.first.get_or_insert(frame);
                top.last = frame;
            }
        }
    });
}

/// A dispatch of the builder in `list` is given `written` to write; title
/// memory is found through `directory`, `faults` and the views from slot
/// `base` of `heap` on. (Under `memory.rs`'s lock.)
pub(crate) fn built(list: &HostList, heap: &HostHeap, base: u32, directory: u64, faults: u64, written: &[u64]) {
    if !on() || written.is_empty() {
        return;
    }
    with(|rt| {
        let (mut tops, mut bottoms) = (Vec::new(), Vec::new());
        for &at in written {
            if at & 0xff != 0 || at >> 40 != 0 {
                continue;
            }
            if rt.written.len() < 1 << 16 {
                rt.written.insert(at);
            }
            if rt.tops.contains_key(&at) {
                tops.push(at);
            } else if rt.bottoms.contains_key(&((at >> 8) as u32)) {
                bottoms.push((at >> 8) as u32);
            }
        }
        if tops.is_empty() && bottoms.is_empty() {
            return;
        }
        let w = rt.lists.entry(std::ptr::from_ref(list) as usize).or_insert_with(|| Wrote {
            heap: heap.heap.clone(),
            views: heap.gpu_handle(base),
            directory,
            faults,
            tops: Vec::new(),
            bottoms: Vec::new(),
        });
        (w.heap, w.views, w.directory, w.faults) = (heap.heap.clone(), heap.gpu_handle(base), directory, faults);
        for at in tops {
            if !w.tops.contains(&at) {
                w.tops.push(at);
            }
        }
        for key in bottoms {
            if !w.bottoms.contains(&key) {
                w.bottoms.push(key);
            }
        }
    });
}

/// A program that walks structures is given these (title addresses).
/// (Under `memory.rs`'s lock.)
pub(crate) fn walked(addresses: &[u64]) {
    if on() && addresses.iter().any(|&a| a != 0) {
        with(|rt| {
            for &a in addresses.iter().filter(|&&a| a != 0) {
                rt.walked(a & !0xff);
            }
        });
    }
}

/// Where in title memory structures lie that a top level had lately (sorted,
/// joined).
pub(crate) fn live() -> Vec<(u64, u64)> {
    with(|rt| {
        let mut at: Vec<(u64, u64)> = Vec::with_capacity(rt.bottoms.len());
        for (&key, b) in &rt.bottoms {
            let from = u64::from(key) << 8;
            let to = from + u64::from(b.nodes.min(1 << 22)) * 64 + 256;
            match at.last_mut() {
                Some(last) if from <= last.1 => last.1 = last.1.max(to),
                _ => at.push((from, to)),
            }
        }
        at
    })
    .unwrap_or_default()
}

/// Before a program that walks structures runs in `list`, whose view heap is
/// `heap` (set): the structures the list's builder stages changed are made.
/// Whether anything was recorded (the list's compute root signature and
/// pipeline are then others).
pub(crate) fn before(list: &HostList, heap: &HostHeap) -> bool {
    if !on() {
        return false;
    }
    let key = std::ptr::from_ref(list) as usize;
    let due = with(|rt| rt.lists.get(&key).is_some_and(|w| !w.tops.is_empty())).unwrap_or(false);
    if !due {
        return false;
    }
    let Some(ready) = crate::memory::ready(list, heap, &[], &[], &[], crate::memory::Use::Reads, None) else {
        return false;
    };
    with(|rt| {
        let Some(mut w) = rt.lists.remove(&key) else { return false };
        (w.views, w.directory, w.faults) = (heap.gpu_handle(ready.base), ready.directory, ready.faults);
        rt.convert(list, &w).is_some()
    })
    .unwrap_or(false)
}

/// `list` is about to be closed.
pub(crate) fn closing(list: &HostList) {
    if !on() {
        return;
    }
    let key = std::ptr::from_ref(list) as usize;
    with(|rt| {
        let Some(w) = rt.lists.remove(&key) else { return };
        if w.tops.is_empty() && w.bottoms.is_empty() {
            return;
        }
        list.keep(&w.heap);
        // SAFETY: an open list at its end and a shader-visible heap.
        unsafe { list.list.SetDescriptorHeaps(&[Some(w.heap.clone())]) };
        rt.convert(list, &w);
    });
}

/// What was noted of `list` goes (it is reset).
pub(crate) fn reset(list: &HostList) {
    if on() {
        with(|rt| rt.lists.remove(&(std::ptr::from_ref(list) as usize)));
    }
}

/// The slot of `heap` that shows the scene of the title's top level at
/// `address`; all ones when there is none (yet).
pub(crate) fn scene(heap: &HostHeap, address: u64) -> u32 {
    if !on() || address == 0 {
        return u32::MAX;
    }
    with(|rt| {
        let frame = rt.frame;
        let Some(top) = rt.tops.get_mut(&(address & !0xff)) else { return u32::MAX };
        // (One that was not made for long names memory that is others' now.)
        if top.first.is_none() || top.last + 300 < frame {
            return u32::MAX;
        }
        let at = gpu(&top.result);
        let key = std::ptr::from_ref(heap) as usize;
        if let Some(&slot) = top.slots.get(&key) {
            return slot;
        }
        let Some(slot) = heap.dynamic(1) else { return u32::MAX };
        heap.scene_at(slot, at);
        top.slots.insert(key, slot);
        slot
    })
    .unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The passes compile with the system's compiler and the host takes them.
    #[test]
    fn the_passes_build() {
        let Some(host) = host() else {
            return;
        };
        passes(&host.device).expect("the passes");
    }

    #[test]
    fn places_join_again() {
        let mut free: Vec<(u64, u64)> = vec![(0, 256), (1024, 256)];
        let p = (256u64, 768u64);
        let i = free.partition_point(|f| f.0 < p.0);
        free.insert(i, p);
        assert_eq!(free, [(0, 256), (256, 768), (1024, 256)]);
    }
}
