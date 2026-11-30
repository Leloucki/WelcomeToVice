//! The title memory of textures that are on the card, in the PC's memory.
//!
//! On the console a texture is in memory once. Here it is there twice: where
//! the title put it, and in the host copy on the card, which is filled from
//! that and is what shaders read. Once filled, nothing reads the first again
//! but looks at whether it changed (a texture draws read through tables, its
//! first seconds' rechecks), until the title writes it or the host copy is
//! let go and made anew. Windows keeps its pages among the process's until it
//! is short of memory, and then takes pages as it finds them, those the next
//! frame needs among them.
//!
//! - `VICTORY_TEXTURE_RAM=<seconds>` (diagnostics builds; off by default):
//!   every so many seconds a line of how much of that memory is in the PC's,
//!   by what the texture is, and how often our own looks bring pages back.
//! - `VICTORY_TEXTURE_TRIM=<seconds>` (off by default): the pages of a texture
//!   that has been filled, and not looked at by a list's check, for so many
//!   seconds leave the process's working set (`VirtualUnlock`: their bytes
//!   stay, in the system's hands, and a touch brings them back).

use std::collections::HashMap;
#[cfg(feature = "diagnostics")]
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

const PAGE: usize = 4096;
const K64: usize = 64 << 10;

/// The number a variable says; 0: none.
fn number(name: &str) -> u64 {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0)
}

/// Called once a second: starts the thread that does what the variables ask.
pub(crate) fn tick() {
    #[cfg(feature = "diagnostics")]
    crate::vram::trace();
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let (census, trim) = (
            if cfg!(feature = "diagnostics") { number("VICTORY_TEXTURE_RAM") } else { 0 },
            number("VICTORY_TEXTURE_TRIM"),
        );
        if crate::resource::orphans_go() {
            let spawned = std::thread::Builder::new().name("victory-orphans".into()).spawn(|| {
                lowest();
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                    crate::resource::find_orphans();
                }
            });
            tracing::info!(ok = spawned.is_ok(), "host copies of textures whose title memory is gone go at once (VICTORY_TEXTURE_ORPHANS=1)");
        }
        if census == 0 && trim == 0 {
            return;
        }
        let spawned = std::thread::Builder::new().name("victory-texram".into()).spawn(move || work(census, trim));
        tracing::info!(census, trim, ok = spawned.is_ok(), "the title memory of textures on the card (VICTORY_TEXTURE_RAM, VICTORY_TEXTURE_TRIM)");
    });
}

/// This thread waits behind the others.
fn lowest() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST};
    // SAFETY: a plain call on this thread.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST) };
}

fn work(census: u64, trim: u64) {
    lowest();
    let mut trimmer = Trimmer::default();
    #[cfg(feature = "diagnostics")]
    let mut looked = Instant::now();
    loop {
        std::thread::sleep(Duration::from_secs(2));
        if trim > 0 {
            trimmer.look(Duration::from_secs(trim));
        }
        #[cfg(feature = "diagnostics")]
        if census > 0 && looked.elapsed() >= Duration::from_secs(census) {
            looked = Instant::now();
            log(&trimmer);
        }
        #[cfg(not(feature = "diagnostics"))]
        let _ = census;
    }
}

/// What is known of a texture: its copy's number, the hash it was filled from,
/// since when, whether its pages were taken out, and in which look it was met.
struct Known {
    serial: u64,
    hash: u128,
    at: usize,
    len: usize,
    since: Instant,
    out: bool,
    met: u64,
}

#[derive(Default)]
struct Trimmer {
    known: HashMap<usize, Known>,
    looks: u64,
    /// Textures taken out since the start, their bytes, the calls that took
    /// them and those that failed, and the microseconds of those calls.
    done: [u64; 5],
}

impl Trimmer {
    fn look(&mut self, after: Duration) {
        /// At most so many bytes a look.
        const MOST: u64 = 512 << 20;
        self.looks += 1;
        let staged = crate::texture::staged_keys();
        let mut left = MOST;
        for t in crate::resource::filled_textures(true) {
            if t.state != 3 || staged.contains(&t.key) {
                continue;
            }
            let k = self.known.entry(t.key).or_insert_with(|| Known {
                serial: t.serial,
                hash: t.hash,
                at: t.at,
                len: t.len,
                since: Instant::now(),
                out: false,
                met: 0,
            });
            k.met = self.looks;
            if (k.serial, k.hash, k.at, k.len) != (t.serial, t.hash, t.at, t.len) {
                (k.serial, k.hash, k.at, k.len) = (t.serial, t.hash, t.at, t.len);
                k.since = Instant::now();
                k.out = false;
            }
            if k.out || left == 0 || k.since.elapsed() < after {
                continue;
            }
            k.out = true;
            left = left.saturating_sub(t.len as u64);
            let (calls, failed, took) = take_out(t.at, t.len);
            self.done[0] += 1;
            self.done[1] += t.len as u64;
            self.done[2] += calls;
            self.done[3] += failed;
            self.done[4] += took.as_micros() as u64;
        }
        let looks = self.looks;
        self.known.retain(|_, k| k.met == looks);
    }
}

/// The whole pages of `[at, at + len)` leave the working set, where the title
/// shows them elsewhere too there as well. Returns the calls, those that
/// failed and their time.
fn take_out(at: usize, len: usize) -> (u64, u64, Duration) {
    use windows_sys::Win32::Foundation::{ERROR_NOT_LOCKED, GetLastError};
    use windows_sys::Win32::System::Memory::VirtualUnlock;
    let began = Instant::now();
    let (first, last) = (at.next_multiple_of(PAGE), (at + len) & !(PAGE - 1));
    let (mut calls, mut failed) = (0, 0);
    let mut one = |from: usize, bytes: usize| {
        calls += 1;
        // SAFETY: touches no bytes; memory not locked leaves the working set,
        // and memory that is not there is an error.
        if unsafe { VirtualUnlock(from as *const _, bytes) } == 0 && unsafe { GetLastError() } != ERROR_NOT_LOCKED {
            failed += 1;
        }
    };
    let mut from = first;
    while from < last {
        let block = from & !(K64 - 1);
        let to = (block + K64).min(last);
        one(from, to - from);
        for other in crate::inplace::every_address(block) {
            if other != block {
                one(other + (from - block), to - from);
            }
        }
        from = to;
    }
    (calls, failed, began.elapsed())
}

/// Why our own code touched title memory of a texture.
#[cfg(feature = "diagnostics")]
#[derive(Clone, Copy)]
pub(crate) enum Why {
    /// Whether a page is there ([`crate::texture`]'s `readable`).
    Readable,
    /// The fingerprint of 48 KiB of a texture.
    Print,
    /// Whether the memory is what the copy holds.
    Same,
}

/// Since the last line, by [`Why`]: times, those answered yes, pages,
/// microseconds, the longest one's.
#[cfg(feature = "diagnostics")]
static TOUCHED: [[AtomicU64; 5]; 3] = [const { [const { AtomicU64::new(0) }; 5] }; 3];

#[cfg(feature = "diagnostics")]
pub(crate) fn touched(why: Why, yes: bool, pages: u64, took: Duration) {
    let c = &TOUCHED[why as usize];
    let us = took.as_micros() as u64;
    c[0].fetch_add(1, Relaxed);
    c[1].fetch_add(u64::from(yes), Relaxed);
    c[2].fetch_add(pages, Relaxed);
    c[3].fetch_add(us, Relaxed);
    c[4].fetch_max(us, Relaxed);
}

/// The hard page faults of our process so far (`NtQuerySystemInformation`).
#[cfg(feature = "diagnostics")]
fn hard_faults() -> Option<u64> {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    type Query = unsafe extern "system" fn(u32, *mut u8, u32, *mut u32) -> i32;
    // SAFETY: plain lookups in ntdll, always loaded; its own signature.
    let query: Query = unsafe {
        let ntdll = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
        std::mem::transmute::<unsafe extern "system" fn() -> isize, Query>(GetProcAddress(ntdll, c"NtQuerySystemInformation".as_ptr().cast())?)
    };
    // (Words, for their alignment.)
    let mut buffer = vec![0u64; (4 << 20) / 8];
    let mut got = 0u32;
    // SAFETY: the buffer and its size.
    if unsafe { query(5, buffer.as_mut_ptr().cast(), (buffer.len() * 8) as u32, &mut got) } < 0 {
        return None;
    }
    // SAFETY: the same bytes.
    let bytes = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), buffer.len() * 8) };
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap_or_default());
    // SAFETY: a plain call.
    let ours = u64::from(unsafe { GetCurrentProcessId() });
    let mut at = 0usize;
    loop {
        // The next one's distance, threads, private working set, hard faults;
        // further on the process's number.
        let id = u64::from(word(at + 0x50)) | u64::from(word(at + 0x54)) << 32;
        if id == ours {
            return Some(u64::from(word(at + 0x10)));
        }
        let next = word(at) as usize;
        if next == 0 || at + next + 0x58 > bytes.len() {
            return None;
        }
        at += next;
    }
}

/// Pages of a kind of texture, in 4 KiB: all; in the working set; of those
/// with a share count of 1, 2, 3 and more; not there but in it through another
/// view; in the PC's memory out of it; on the pagefile; what else.
#[cfg(feature = "diagnostics")]
#[derive(Default, Clone, Copy)]
struct Pages {
    textures: u64,
    all: u64,
    here: u64,
    shared: [u64; 3],
    elsewhere: u64,
    standby: u64,
    modified: u64,
    pagefile: u64,
    other: u64,
}

/// Puts the pages in `asked` to the kernel.
#[cfg(feature = "diagnostics")]
fn ask(asked: &mut [[usize; 2]]) -> bool {
    use windows_sys::Win32::System::ProcessStatus::K32QueryWorkingSetEx;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: our own process; that many entries of two words, as the call fills them.
    unsafe { K32QueryWorkingSetEx(GetCurrentProcess(), asked.as_mut_ptr().cast(), size_of_val(asked) as u32) != 0 }
}

#[cfg(feature = "diagnostics")]
fn count(pages: &mut Pages, batch: &mut Vec<[usize; 2]>) {
    if batch.is_empty() {
        return;
    }
    if !ask(batch) {
        pages.other += batch.len() as u64;
        batch.clear();
        return;
    }
    let mut away: Vec<[usize; 2]> = Vec::new();
    for &[at, flags] in batch.iter() {
        if flags & 1 != 0 {
            pages.here += 1;
            pages.shared[((flags >> 1) & 7).clamp(1, 3) - 1] += 1;
        } else {
            away.push([at, flags]);
        }
    }
    // Those not in it at the texture's address: at the other addresses that
    // show the same page.
    let mut others: Vec<[usize; 2]> = Vec::new();
    let mut whose: Vec<usize> = Vec::new();
    let mut block = (usize::MAX, Vec::new());
    for (i, &[at, _]) in away.iter().enumerate() {
        let base = at & !(K64 - 1);
        if block.0 != base {
            block = (base, crate::inplace::every_address(base));
        }
        for &other in block.1.iter().filter(|&&o| o != base).take(5) {
            others.push([other + (at - base), 0]);
            whose.push(i);
        }
    }
    let mut there = vec![false; away.len()];
    for (part, who) in others.chunks_mut(4096).zip(whose.chunks(4096)) {
        if ask(part) {
            for (&[_, flags], &i) in part.iter().zip(who) {
                there[i] |= flags & 1 != 0;
            }
        }
    }
    for (&[_, flags], &there) in away.iter().zip(&there) {
        if there {
            pages.elsewhere += 1;
        } else {
            match (flags >> 22) & 3 {
                1 if flags & (1 << 27) != 0 => pages.modified += 1,
                1 => pages.standby += 1,
                2 => pages.pagefile += 1,
                _ => pages.other += 1,
            }
        }
    }
    batch.clear();
}

#[cfg(feature = "diagnostics")]
fn log(trimmer: &Trimmer) {
    const KINDS: [&str; 5] = [
        "filled, no staging buffer (nothing reads the memory again)",
        "filled, with a staging buffer (checked by lists)",
        "a host copy not filled yet",
        "a host copy let go",
        "never a host copy",
    ];
    let began = Instant::now();
    let staged = crate::texture::staged_keys();
    let textures = crate::resource::filled_textures(false);
    let noted = began.elapsed();
    let kind = |t: &crate::resource::Filled| match t.state {
        3 if staged.contains(&t.key) => 1usize,
        3 => 0,
        2 => 2,
        1 => 3,
        _ => 4,
    };
    // Pages counted already, a bit each, by 2 MiB.
    let mut seen: HashMap<usize, [u64; 8]> = HashMap::new();
    let mut all = [Pages::default(); 5];
    let mut batch: Vec<[usize; 2]> = Vec::with_capacity(4096);
    for (k, pages) in all.iter_mut().enumerate() {
        for t in textures.iter().filter(|t| kind(t) == k) {
            pages.textures += 1;
            // (Textures without a copy: their number alone. Their memory is
            // mostly not there.)
            if k >= 4 {
                continue;
            }
            for page in t.at / PAGE..=(t.at + t.len - 1) / PAGE {
                let bits = seen.entry(page >> 9).or_default();
                let (word, bit) = ((page >> 6) & 7, 1u64 << (page & 63));
                if bits[word] & bit != 0 {
                    continue;
                }
                bits[word] |= bit;
                pages.all += 1;
                batch.push([page * PAGE, 0]);
                if batch.len() == 4096 {
                    count(pages, &mut batch);
                }
            }
        }
        count(pages, &mut batch);
    }
    let mb = |pages: u64| (pages * 4) >> 10;
    let text: Vec<String> = all
        .iter()
        .zip(KINDS)
        .map(|(p, kind)| {
            format!(
                "{kind}: {} textures, {} MB of title memory: {} MB in the working set (mapped once {}, twice {}, more {}), {} in it by another view \
                 only, {} on standby, {} modified, {} on the pagefile, {} else",
                p.textures,
                mb(p.all),
                mb(p.here),
                mb(p.shared[0]),
                mb(p.shared[1]),
                mb(p.shared[2]),
                mb(p.elsewhere),
                mb(p.standby),
                mb(p.modified),
                mb(p.pagefile),
                mb(p.other)
            )
        })
        .collect();
    tracing::info!(
        "textures' title memory in the PC's (noted in {} ms, asked in {} ms): {}",
        noted.as_millis(),
        began.elapsed().as_millis(),
        text.join("; ")
    );
    // Per second since the last line.
    static LAST: std::sync::Mutex<Option<(Instant, u64)>> = std::sync::Mutex::new(None);
    let faults = hard_faults().unwrap_or(0);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let (seconds, hard) = match last.replace((Instant::now(), faults)) {
        Some((at, before)) => (at.elapsed().as_secs_f64().max(0.001), faults.saturating_sub(before)),
        None => (1.0, 0),
    };
    let what: Vec<String> = ["pages asked about that were not in the working set", "fingerprints", "looks at whether a copy holds the memory"]
        .iter()
        .zip(&TOUCHED)
        .map(|(name, c)| {
            let [times, yes, pages, us, longest] = [0, 1, 2, 3, 4].map(|i| c[i].swap(0, Relaxed) as f64);
            format!(
                "{name} {:.0} ({:.0} yes, {:.0} pages, {:.1} ms, the longest {:.1} ms)",
                times / seconds,
                yes / seconds,
                pages / seconds,
                us / 1e3 / seconds,
                longest / 1e3
            )
        })
        .collect();
    let (working, _, available, ..) = crate::host::ram_sample().unwrap_or_default();
    tracing::info!(
        "textures' title memory, a second since the last line ({seconds:.0} s): {:.0} hard page faults of the process; {}; working set {} MB, {} MB of \
         the PC's memory available; taken out of the working set since the start (VICTORY_TEXTURE_TRIM): {} textures {} MB in {} calls, {} failed, {} ms",
        hard as f64 / seconds,
        what.join("; "),
        working >> 20,
        available >> 20,
        trimmer.done[0],
        trimmer.done[1] >> 20,
        trimmer.done[2],
        trimmer.done[3],
        trimmer.done[4] / 1000
    );
}
