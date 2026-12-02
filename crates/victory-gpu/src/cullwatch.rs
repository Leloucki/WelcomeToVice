//! Diagnostics (`VICTORY_CULL_WATCH=1`, diagnostics builds): the title's
//! culling on the card, to learn whether its work records are the CPU's and
//! name where the culling programs write in the title's 174 MB heap.
//!
//! Nothing is changed: it only reads and logs.
//! - The title's `InstanceCulling` settings (one byte a kind: prop, tree,
//!   grass, simple, slod, at image +0x8f02dc8, and the words around them,
//!   +0x8f02db0 to +0x8f02dd3), at the first culling dispatch and again
//!   once the world is on the screen.
//! - The first [`MOST`] dispatches of each culling program once the world is
//!   on the screen: the groups, the root constants, every buffer the
//!   program reads or writes (address, length, the host copy it lies in, its
//!   first 256 bytes, whether shaders' writes landed there lately, whether
//!   it was written since a host copy took it) and the return address in
//!   the title of the call that recorded the dispatch.
//! - Per frame, the pages of 4 KiB shaders' writes landed in, in the
//!   title's 174 MB heap (lowest, highest, how many, in how many runs, and
//!   the first runs), for frames [`FRAMES`] after the heap is known, then one
//!   frame in [`EVERY`].

use std::cell::Cell;
use std::fmt::Write as _;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};

/// The culling programs by shader hash, with the names in their containers.
const PROGRAMS: [(&str, &str); 8] = [
    ("55679a0547649d0b", "CS_Tree_BatchCull"),
    ("89d08e561897d4e5", "CS_Tree_BatchCull_ImposterOnly"),
    ("17af15c4015cb4b6", "CS_Prop_BatchCull"),
    ("fdd56d97a806bcca", "CS_Prop_BatchNoCull"),
    ("9209777e8face9dd", "CS_Grass_BatchCull"),
    ("42f717f1b4d18e94", "CS_Simple_BatchCull"),
    ("1c4b3c0547e3e6fa", "CS_Slod_BatchCull"),
    ("9146291b38ea9ce1", "CS_BatchCullInitArgs"),
];

/// Dispatches of each program logged.
const MOST: u32 = 20;
/// Bytes shown of each buffer.
const SHOWN: u64 = 256;
/// The title's heap the culling programs write through a view of all of it
/// (`port.rs`): its length in every run so far.
const HEAP_LEN: u64 = 182_452_224;
/// Frames of landed pages logged one by one, then one in [`EVERY`].
const FRAMES: u64 = 120;
const EVERY: u64 = 300;
/// The title's image and the offsets of its culling settings.
const TITLE: &str = "game_scarlett_master.exe";
const SETTINGS: usize = 0x8f0_2db0;
const SETTINGS_LEN: usize = 0x24;
const KINDS: usize = 0x8f0_2dc8;

/// Whether the watch is on (`VICTORY_CULL_WATCH=1`).
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("VICTORY_CULL_WATCH").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!("culling watch on (VICTORY_CULL_WATCH): reads and logs only");
        }
        on
    })
}

/// The culling program a shader hash is, if it is one.
pub(crate) fn program(hash: &str) -> Option<usize> {
    PROGRAMS.iter().position(|p| p.0 == hash)
}

thread_local! {
    /// The groups of the dispatch being recorded on this thread (`None`:
    /// indirect, or not a dispatch).
    static GROUPS: Cell<Option<[u32; 3]>> = const { Cell::new(None) };
}

/// A direct dispatch of `groups` is being recorded on this thread.
pub(crate) fn groups(groups: [u32; 3]) {
    GROUPS.set(Some(groups));
}

static COUNTS: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];

/// A culling program `program` is being bound for a dispatch: the settings
/// are logged when due, and whether its dispatch is to be logged.
pub(crate) fn wanted(program: usize) -> bool {
    settings_when_due();
    crate::host::menu::in_world() && COUNTS[program].load(Relaxed) < MOST
}

/// Logs a dispatch of `program`: `roots` (root constants and what has no
/// buffer, in words) and `buffers` (label, title address, length; 0: not
/// known, a root view).
pub(crate) fn dispatch(program: usize, roots: Vec<String>, buffers: Vec<(String, u64, u64)>) {
    let n = COUNTS[program].fetch_add(1, Relaxed);
    if n >= MOST {
        return;
    }
    let groups = GROUPS.take();
    let mut text = String::new();
    for (label, at, len) in &buffers {
        let shown = if *len == 0 { SHOWN } else { (*len).min(SHOWN) };
        let copy = crate::shadow::find_any(*at, 1).map(|s| s.span());
        if *len == HEAP_LEN {
            heap_is(*at);
        } else if let Some((s, HEAP_LEN)) = copy {
            heap_is(s);
        }
        let landed = crate::watch::landed_lately(*at as usize, shown as usize, 600);
        let since = crate::watch::written_since_taken(*at as usize, shown as usize);
        let bytes = read(*at as usize, shown as usize).map_or_else(|| "unreadable".to_owned(), |b| hex(&b));
        let _ = write!(
            text,
            "\n    {label}: {at:#x}+{len:#x}; in the host copy {}; shaders' writes landed in its first {shown} bytes in the last 600 frames: {landed}; \
             written since a host copy took them: {since}; first {shown} bytes: {bytes}",
            copy.map_or_else(|| "none".to_owned(), |(s, l)| format!("{s:#x}+{l:#x}")),
        );
    }
    tracing::info!(
        program = PROGRAMS[program].1,
        hash = PROGRAMS[program].0,
        n = n + 1,
        frame = crate::frame::current(),
        caller = %callers(),
        groups = ?groups,
        roots = ?roots,
        "culling watch (VICTORY_CULL_WATCH): a dispatch{text}"
    );
}

/// The title's image: its base and length, once a call from it is seen.
static IMAGE: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];

/// The return addresses in the title's image on this thread's stack, up to
/// three, as offsets into it (finding the image on the first call).
pub(crate) fn callers() -> String {
    use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;
    let mut frames = [std::ptr::null_mut(); 48];
    // SAFETY: room for 48 frames.
    let got = unsafe { RtlCaptureStackBackTrace(1, 48, frames.as_mut_ptr(), std::ptr::null_mut()) };
    let mut out = Vec::new();
    for &frame in &frames[..usize::from(got)] {
        let at = frame as usize;
        if IMAGE[0].load(Relaxed) == 0 {
            find_image(at);
        }
        let (base, len) = (IMAGE[0].load(Relaxed), IMAGE[1].load(Relaxed));
        if base != 0 && (base..base + len).contains(&at) {
            out.push(format!("+{:#x}", at - base));
            if out.len() == 6 {
                break;
            }
        }
    }
    if out.is_empty() {
        // Once: the stack as it was, by module, to see where the walk ends.
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            let all: Vec<String> = frames[..usize::from(got)].iter().map(|&f| module_offset(f as usize)).collect();
            tracing::info!(frames = ?all, "culling watch: no return address in the title's image on the stack");
        }
        "not found".to_owned()
    } else {
        out.join(" < ")
    }
}

/// `at` as `name+offset` in its module, or the bare address.
fn module_offset(at: usize) -> String {
    match module_of(at) {
        Some((base, name)) => format!("{}+{:#x}", name.rsplit('\\').next().unwrap_or(&name), at - base),
        None => format!("{at:#x}"),
    }
}

/// The module holding `at`: its base and file name.
fn module_of(at: usize) -> Option<(usize, String)> {
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW,
        GetModuleHandleExW,
    };
    let mut module = std::ptr::null_mut();
    // SAFETY: looks up the module holding the address, no reference.
    let found = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            at as *const u16,
            &mut module,
        )
    };
    if found == 0 {
        return None;
    }
    let mut name = [0u16; 512];
    // SAFETY: a module handle and room for the name.
    let n = unsafe { GetModuleFileNameW(module, name.as_mut_ptr(), name.len() as u32) } as usize;
    Some((module as usize, String::from_utf16_lossy(&name[..n.min(name.len())])))
}

/// Notes the title's image if `at` lies in it: the loader maps the title's
/// images from copies named `victory-image-<hash>.dll`; the executable is
/// the one long enough to hold the settings.
fn find_image(at: usize) {
    use windows_sys::Win32::System::ProcessStatus::{GetModuleInformation, MODULEINFO};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let Some((base, name)) = module_of(at) else {
        return;
    };
    let lower = name.to_ascii_lowercase();
    if !lower.ends_with(TITLE) && !lower.contains("victory-image-") {
        return;
    }
    let module = base as windows_sys::Win32::Foundation::HMODULE;
    // SAFETY: plain data, all zeros a valid value.
    let mut info: MODULEINFO = unsafe { std::mem::zeroed() };
    // SAFETY: this process, a module handle, room for its information.
    if unsafe { GetModuleInformation(GetCurrentProcess(), module, &mut info, std::mem::size_of::<MODULEINFO>() as u32) } == 0 {
        return;
    }
    // The title's DLLs are small; the executable holds the settings.
    if (info.SizeOfImage as usize) < SETTINGS + SETTINGS_LEN {
        return;
    }
    IMAGE[1].store(info.SizeOfImage as usize, Relaxed);
    IMAGE[0].store(module as usize, Relaxed);
    tracing::info!(base = format_args!("{:#x}", module as usize), len = info.SizeOfImage, "culling watch: the title's image");
}

/// Looks for the title's image among the process's modules (once).
fn find_image_among_modules() {
    use windows_sys::Win32::System::ProcessStatus::EnumProcessModules;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    static LOOKED: AtomicBool = AtomicBool::new(false);
    if LOOKED.swap(true, Relaxed) {
        return;
    }
    let mut modules = vec![std::ptr::null_mut(); 1024];
    let mut needed = 0u32;
    // SAFETY: this process and room for 1,024 module handles.
    let ok = unsafe {
        EnumProcessModules(
            GetCurrentProcess(),
            modules.as_mut_ptr(),
            (modules.len() * std::mem::size_of::<windows_sys::Win32::Foundation::HMODULE>()) as u32,
            &mut needed,
        )
    };
    if ok == 0 {
        return;
    }
    let count = (needed as usize / std::mem::size_of::<windows_sys::Win32::Foundation::HMODULE>()).min(modules.len());
    for &module in &modules[..count] {
        find_image(module as usize);
        if IMAGE[0].load(Relaxed) != 0 {
            return;
        }
    }
}

/// The settings, logged at the first culling dispatch (the image found from
/// its stack) and once the world is on the screen.
fn settings_when_due() {
    static FIRST: AtomicBool = AtomicBool::new(false);
    static WORLD: AtomicBool = AtomicBool::new(false);
    if IMAGE[0].load(Relaxed) == 0 {
        let _ = callers();
    }
    if IMAGE[0].load(Relaxed) == 0 {
        // Recorded on a thread of ours (`VICTORY_THIN=1`): no title frame on
        // the stack; the process's modules instead.
        find_image_among_modules();
    }
    let base = IMAGE[0].load(Relaxed);
    if base == 0 {
        return;
    }
    let when = if !FIRST.swap(true, Relaxed) {
        "at the first culling dispatch"
    } else if crate::host::menu::in_world() && !WORLD.swap(true, Relaxed) {
        "with the world on the screen"
    } else {
        return;
    };
    let words = read(base + SETTINGS, SETTINGS_LEN);
    let kinds = read(base + KINDS, 5);
    tracing::info!(
        when,
        kinds_prop_tree_grass_simple_slod = ?kinds,
        words_from_0x8f02db0 = ?words.as_ref().map(|w| w.chunks(4).map(|c| format!("{:#010x}", u32::from_le_bytes([c[0], c[1], c[2], c[3]]))).collect::<Vec<_>>()),
        bytes_from_0x8f02db0 = %words.as_ref().map_or_else(|| "unreadable".to_owned(), |w| hex(w)),
        "culling watch: the title's InstanceCulling settings (image +0x8f02dc8: prop, tree, grass, simple, slod)"
    );
}

/// `len` bytes at `at` of this process, if they can be read.
fn read(at: usize, len: usize) -> Option<Vec<u8>> {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut out = vec![0u8; len];
    let mut got = 0usize;
    // SAFETY: reads this process's memory into a buffer of `len` bytes; an
    // address not readable fails the call instead of faulting.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at as *const _, out.as_mut_ptr().cast(), len, &mut got) };
    (ok != 0 && got == len).then_some(out)
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2 + bytes.len() / 4);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 && i % 4 == 0 {
            s.push(' ');
        }
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// The title's heap: its start, once a culling dispatch binds it.
static HEAP: AtomicU64 = AtomicU64::new(0);

fn heap_is(start: u64) {
    if HEAP.swap(start, Relaxed) != start {
        tracing::info!(start = format_args!("{start:#x}"), len = HEAP_LEN, "culling watch: the title's heap the culling programs write");
    }
}

/// The landed pages of the current frame in the heap, and the frames logged.
static LANDED: Mutex<(u64, Vec<u64>, u64)> = Mutex::new((u64::MAX, Vec::new(), 0));

/// Shaders' writes landed in pages `first..=last` (of 4 KiB, by number).
pub(crate) fn landed(first: usize, last: usize) {
    if !on() {
        return;
    }
    landed_each((first..=last).map(|p| p as u64));
}

/// Shaders' writes landed in `pages` (of 4 KiB, by number).
pub(crate) fn landed_pages(pages: &[usize]) {
    if !on() {
        return;
    }
    landed_each(pages.iter().map(|&p| p as u64));
}

fn landed_each(pages: impl Iterator<Item = u64>) {
    let start = HEAP.load(Relaxed);
    if start == 0 {
        return;
    }
    let (low, high) = (start / 4096, (start + HEAP_LEN - 1) / 4096);
    let frame = crate::frame::current();
    let mut l = LANDED.lock().unwrap_or_else(|e| e.into_inner());
    if l.0 != frame {
        if l.0 != u64::MAX && !l.1.is_empty() {
            let logged = l.2;
            l.2 += 1;
            if logged < FRAMES || logged % EVERY == 0 {
                let previous = l.0;
                summarize(previous, &mut l.1, low);
            }
        }
        l.0 = frame;
        l.1.clear();
    }
    l.1.extend(pages.filter(|p| (low..=high).contains(p)));
}

fn summarize(frame: u64, pages: &mut Vec<u64>, low: u64) {
    pages.sort_unstable();
    pages.dedup();
    let mut runs: Vec<(u64, u64)> = Vec::new();
    for &p in pages.iter() {
        match runs.last_mut() {
            Some((_, end)) if *end + 1 == p => *end = p,
            _ => runs.push((p, p)),
        }
    }
    let first: Vec<String> = runs
        .iter()
        .take(12)
        .map(|&(a, b)| format!("+{:#x}..+{:#x}", (a - low) * 4096, (b - low + 1) * 4096))
        .collect();
    tracing::info!(
        frame,
        pages = pages.len(),
        runs = runs.len(),
        lowest = format_args!("+{:#x}", (pages[0] - low) * 4096),
        highest = format_args!("+{:#x}", (pages[pages.len() - 1] - low + 1) * 4096),
        first_runs = ?first,
        "culling watch: pages of 4 KiB shaders' writes landed in, in the title's heap, in a frame (offsets in the heap)"
    );
}

/// Diagnostics (`VICTORY_DRAW_CALLERS=1`): where in the title the draws come
/// from. One draw in [`DRAW_SAMPLE`] has its stack walked; the counts go by
/// the three nearest return addresses in the title's image (the routine
/// that recorded the draw and the two that called it) and, under each, by
/// the first stage's shader. Every [`DRAW_EVERY`] the heaviest are logged
/// as draws a frame. Needs the draws recorded on the title's threads
/// (`VICTORY_THIN=0`); with them recorded on ours no title frame is on the
/// stack, and they are counted as "not found".
pub(crate) fn draw_callers_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("VICTORY_DRAW_CALLERS").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!(sample = DRAW_SAMPLE, "draw callers on (VICTORY_DRAW_CALLERS): counts draws by where in the title they come from");
        }
        on
    })
}

const DRAW_SAMPLE: u64 = 4;
const DRAW_EVERY: std::time::Duration = std::time::Duration::from_secs(5);
const DRAW_SHOWN: usize = 30;

type Chain = [usize; 3];
struct DrawCounts {
    since: Option<std::time::Instant>,
    frame: u64,
    sampled: u64,
    by: std::collections::BTreeMap<Chain, Counted>,
}

/// Draws sampled from a place, by first stage's shader and by pass.
type Counted = (u64, std::collections::HashMap<String, u64>, std::collections::BTreeMap<String, u64>);

static DRAWS: Mutex<DrawCounts> =
    Mutex::new(DrawCounts { since: None, frame: 0, sampled: 0, by: std::collections::BTreeMap::new() });

/// A draw with `shader` as its first stage's hash is being recorded, into
/// `pass` (its colour targets and whether it has a depth target, e.g. `0+d`:
/// depth only, a shadow or depth pass).
pub(crate) fn draw_caller(shader: &str, pass: &str) {
    static N: AtomicU64 = AtomicU64::new(0);
    if N.fetch_add(1, Relaxed) % DRAW_SAMPLE != 0 {
        return;
    }
    if IMAGE[0].load(Relaxed) == 0 {
        find_image_among_modules();
    }
    let chain = title_chain();
    let mut d = DRAWS.lock().unwrap_or_else(|e| e.into_inner());
    let now = std::time::Instant::now();
    let frame = crate::frame::current();
    let since = *d.since.get_or_insert(now);
    if d.frame == 0 {
        d.frame = frame;
    }
    d.sampled += 1;
    let entry = d.by.entry(chain).or_default();
    entry.0 += 1;
    *entry.1.entry(shader.to_owned()).or_default() += 1;
    *entry.2.entry(pass.to_owned()).or_default() += 1;
    if now.duration_since(since) >= DRAW_EVERY && crate::host::menu::in_world() {
        let frames = frame.saturating_sub(d.frame).max(1) as f64;
        let total = d.sampled as f64 * DRAW_SAMPLE as f64 / frames;
        let mut rows: Vec<(&Chain, &Counted)> = d.by.iter().collect();
        rows.sort_unstable_by_key(|r| std::cmp::Reverse(r.1.0));
        let mut text = String::new();
        for (chain, (n, shaders, passes)) in rows.iter().take(DRAW_SHOWN) {
            let mut ps: Vec<(&String, &u64)> = passes.iter().collect();
            ps.sort_unstable_by_key(|x| std::cmp::Reverse(*x.1));
            let ps: Vec<String> = ps.iter().take(3).map(|(p, k)| format!("{p} {:.0}%", **k as f64 * 100.0 / *n as f64)).collect();
            let mut s: Vec<(&String, &u64)> = shaders.iter().collect();
            s.sort_unstable_by_key(|x| std::cmp::Reverse(*x.1));
            let s: Vec<String> = s.iter().take(3).map(|(h, k)| format!("{h} {:.0}%", **k as f64 * 100.0 / *n as f64)).collect();
            let at: Vec<String> = chain.iter().map(|&o| if o == 0 { "?".to_owned() } else { format!("+{o:#x}") }).collect();
            let _ = write!(
                text,
                "\n    {:6.0} draws a frame ({:4.1}%) from {} (targets: {}; first stage: {})",
                *n as f64 * DRAW_SAMPLE as f64 / frames,
                *n as f64 * 100.0 / d.sampled as f64,
                at.join(" < "),
                ps.join(", "),
                s.join(", ")
            );
        }
        tracing::info!(
            frames = frames as u64,
            draws_a_frame = total as u64,
            places = d.by.len(),
            "draw callers (VICTORY_DRAW_CALLERS): where the draws come from, heaviest first{text}"
        );
        d.since = Some(now);
        d.frame = frame;
        d.sampled = 0;
        d.by.clear();
    }
}

/// The three nearest return addresses in the title's image on this
/// thread's stack, as offsets into it (0: none).
fn title_chain() -> Chain {
    use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;
    let mut out = [0usize; 3];
    let (base, len) = (IMAGE[0].load(Relaxed), IMAGE[1].load(Relaxed));
    if base == 0 {
        return out;
    }
    let mut frames = [std::ptr::null_mut(); 32];
    // SAFETY: room for 32 frames.
    let got = unsafe { RtlCaptureStackBackTrace(2, 32, frames.as_mut_ptr(), std::ptr::null_mut()) };
    let mut k = 0;
    for &frame in &frames[..usize::from(got)] {
        let at = frame as usize;
        if (base..base + len).contains(&at) {
            out[k] = at - base;
            k += 1;
            if k == 3 {
                break;
            }
        }
    }
    out
}
