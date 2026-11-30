//! Diagnostics: what the frame's time hangs on, by dose. A stage is made
//! slower by a known time and the frame is watched: a stage the frame waits
//! for answers one for one, one with time to spare not at all.
//!
//! `VICTORY_DOSE=<seconds>,<place>:<us>[,<place>:<us>..]`: phases of so many
//! seconds, at presents: none, the first place, none, the second, and so on,
//! again and again. In a place's phase its threads spin `us` microseconds a
//! frame (in pieces, at the place's calls; the frame's threads of one kind
//! each their own; `fault`: at each fault; `burn`: that many threads of ours
//! do nothing but spin). Each phase's frame times are logged at its end (the
//! frames of its first second and a half left out), with what was spun.
//!
//! `s-<group>:<percent>` holds a group of threads still for that part of
//! every two milliseconds instead (the card's work goes on): what the frame
//! gains in length, as a part of `percent`, is the part of it the group's
//! running is. Groups: `game` (the title's threads), `submit`, `lists`,
//! `send`, `relay`, `sync` (the heaps' records), `helpers` (the other threads
//! of ours), `ours` (all of those), `driver` (the rest of the process), and
//! `t<n>`, the title's n-th busiest thread alone.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The places, by number.
pub(crate) const SUBMIT: u32 = 1;
pub(crate) const SEND: u32 = 2;
pub(crate) const RELAY: u32 = 3;
pub(crate) const LIST: u32 = 4;
pub(crate) const PRESENT: u32 = 5;
pub(crate) const FAULT: u32 = 6;
pub(crate) const BURN: u32 = 7;
pub(crate) const EXECUTE: u32 = 8;
/// So many gigabytes a second of writes past the caches into memory of ours
/// (two threads), which cost the processor next to nothing else.
const WRITES: u32 = 9;
const NAMES: [&str; 10] = ["none", "submit", "send", "relay", "list", "present", "fault", "burn", "execute", "ntw"];

/// Held groups: their numbers from here on ([`GROUPS`]), then the title's
/// busiest threads one by one.
const HELD: u32 = 100;
const GROUPS: [&str; 9] = ["game", "submit", "lists", "send", "relay", "sync", "helpers", "ours", "driver"];
const BUSIEST: u32 = 200;

fn name_of(place: u32) -> String {
    match place {
        BUSIEST.. => format!("s-t{}", place - BUSIEST),
        HELD.. => format!("s-{}", GROUPS.get((place - HELD) as usize).unwrap_or(&"?")),
        _ => NAMES.get(place as usize).unwrap_or(&"?").to_string(),
    }
}

fn place_of(name: &str) -> Option<u32> {
    if let Some(group) = name.strip_prefix("s-") {
        if let Some(n) = group.strip_prefix('t').and_then(|n| n.parse::<u32>().ok()) {
            return Some(BUSIEST + n);
        }
        return Some(HELD + GROUPS.iter().position(|g| *g == group)? as u32);
    }
    Some(NAMES.iter().position(|n| *n == name)? as u32)
}

/// What a call spins at most, where a place is called often in a frame.
const PIECE: u32 = 300;

struct Asked {
    seconds: f64,
    doses: Vec<(u32, u32)>,
}

fn parse(text: &str) -> Option<Asked> {
    let mut parts = text.split(',').map(str::trim);
    let seconds = parts.next()?.parse::<f64>().ok().filter(|s| *s >= 3.0)?;
    let doses: Vec<(u32, u32)> = parts
        .filter_map(|p| {
            let (place, us) = p.split_once(':')?;
            Some((place_of(place)?, us.trim().parse().ok()?))
        })
        .collect();
    (!doses.is_empty()).then_some(Asked { seconds, doses })
}

fn asked() -> Option<&'static Asked> {
    static ASKED: OnceLock<Option<Asked>> = OnceLock::new();
    ASKED.get_or_init(|| parse(&std::env::var("VICTORY_DOSE").ok()?)).as_ref()
}

/// The place whose phase it is (0: none), and its microseconds.
static PLACE: AtomicU32 = AtomicU32::new(0);
static DOSE: AtomicU32 = AtomicU32::new(0);
/// Presents so far.
static FRAME: AtomicU64 = AtomicU64::new(0);
/// What was spun in this phase, all threads, in nanoseconds, and how often.
static SPUN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn spin(us: u32) {
    let began = Instant::now();
    let long = Duration::from_micros(u64::from(us));
    while began.elapsed() < long {
        std::hint::spin_loop();
    }
    SPUN[0].fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
    SPUN[1].fetch_add(1, Relaxed);
}

/// A thread is at `place`.
#[inline]
pub(crate) fn at(place: u32) {
    if PLACE.load(Relaxed) == place {
        dose(place);
    }
}

#[cold]
fn dose(place: u32) {
    let us = DOSE.load(Relaxed);
    if us == 0 {
        return;
    }
    match place {
        // (Each call, the whole of it: these come once a frame, or their
        // number is what is asked about.)
        FAULT | PRESENT => return spin(us),
        _ => {}
    }
    thread_local! {
        static LEFT: std::cell::Cell<(u64, u32)> = const { std::cell::Cell::new((u64::MAX, 0)) };
    }
    let frame = FRAME.load(Relaxed);
    let left = LEFT.with(|l| {
        let (at, left) = l.get();
        let left = if at == frame { left } else { us };
        let piece = left.min(PIECE);
        l.set((frame, left - piece));
        piece
    });
    if left != 0 {
        spin(left);
    }
}

struct Phase {
    started: Instant,
    number: u64,
    began: Instant,
    last: Instant,
    drawn: u64,
    draws: u64,
    frames: Vec<f32>,
}

/// Which dose phase `number` is in, if any.
fn of(doses: &[(u32, u32)], number: u64) -> (u32, u32) {
    let n = (number % (2 * doses.len() as u64)) as usize;
    if n % 2 == 0 { (0, 0) } else { doses[n / 2] }
}

/// The title's present is over.
pub(crate) fn presented() {
    let Some(asked) = asked() else { return };
    FRAME.fetch_add(1, Relaxed);
    burners(asked);
    writers(asked);
    holder(asked);
    static PHASE: Mutex<Option<Phase>> = Mutex::new(None);
    let now = Instant::now();
    let drawn = crate::draw::drawn();
    let mut phase = PHASE.lock().unwrap_or_else(|e| e.into_inner());
    let p = phase.get_or_insert_with(|| Phase { started: now, number: 0, began: now, last: now, drawn, draws: 0, frames: Vec::new() });
    if (now - p.began).as_secs_f64() > 1.5 {
        p.frames.push((now - p.last).as_secs_f32() * 1000.0);
        p.draws += drawn.saturating_sub(p.drawn);
    }
    (p.last, p.drawn) = (now, drawn);
    let number = ((now - p.started).as_secs_f64() / asked.seconds) as u64;
    if number == p.number {
        return;
    }
    let (place, us) = of(&asked.doses, p.number);
    let n = p.frames.len().max(1) as f64;
    let mean = p.frames.iter().sum::<f32>() as f64 / n;
    p.frames.sort_by(f32::total_cmp);
    let pick = |q: usize| p.frames.get(p.frames.len() * q / 100).copied().unwrap_or(0.0);
    let (spun, calls) = (SPUN[0].swap(0, Relaxed), SPUN[1].swap(0, Relaxed));
    tracing::info!(
        "dose phase {} {}:{us}: {} frames, mean {mean:.2} ms, median {:.2}, p90 {:.2}, {:.0} draws a frame, spun {:.2} ms a frame in {:.1} calls (all threads)",
        p.number,
        name_of(place),
        p.frames.len(),
        pick(50),
        pick(90),
        p.draws as f64 / n,
        spun as f64 / 1e6 / n,
        calls as f64 / n
    );
    let (place, us) = of(&asked.doses, number);
    PLACE.store(0, Relaxed);
    DOSE.store(us, Relaxed);
    PLACE.store(place, Relaxed);
    (p.number, p.began, p.draws) = (number, now, 0);
    p.frames.clear();
}

/// The threads that write past the caches in the phases of [`WRITES`].
fn writers(asked: &Asked) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if asked.doses.iter().all(|d| d.0 != WRITES) {
            return;
        }
        for i in 0..2 {
            let _ = std::thread::Builder::new().name(format!("victory-dose-write-{i}")).spawn(move || {
                const BYTES: usize = 32 << 20;
                let mut memory: Vec<u64> = Vec::new();
                let mut at = 0usize;
                loop {
                    if PLACE.load(Relaxed) != WRITES {
                        std::thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    if memory.is_empty() {
                        memory = vec![0; BYTES / 8 + 16];
                    }
                    let began = Instant::now();
                    // Half of the rate asked for, in pieces of 256 KiB.
                    const PIECE: usize = 256 << 10;
                    let rate = f64::from(DOSE.load(Relaxed).max(1)) * 1e9 / 2.0;
                    let base = memory.as_mut_ptr().cast::<u8>().align_offset(64);
                    // SAFETY: within the memory, aligned for the store; SSE2
                    // is there on every processor of 64 bits.
                    unsafe {
                        use std::arch::x86_64::{_mm_set1_epi64x, _mm_sfence, _mm_stream_si128};
                        let value = _mm_set1_epi64x(at as i64);
                        let from = memory.as_mut_ptr().cast::<u8>().add(base + at);
                        for k in (0..PIECE).step_by(16) {
                            _mm_stream_si128(from.add(k).cast(), value);
                        }
                        _mm_sfence();
                    }
                    at = (at + PIECE) % (BYTES - PIECE - 64);
                    at -= at % 64;
                    SPUN[0].fetch_add(PIECE as u64, Relaxed);
                    SPUN[1].fetch_add(1, Relaxed);
                    let due = PIECE as f64 / rate;
                    while began.elapsed().as_secs_f64() < due {
                        std::hint::spin_loop();
                    }
                }
            });
        }
    });
}

/// The threads that spin in the phases of `burn` (as many as the most of
/// those asks; each works in a phase that asks for more than its number).
fn burners(asked: &Asked) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let most = asked.doses.iter().filter(|d| d.0 == BURN).map(|d| d.1).max().unwrap_or(0).min(8);
        for i in 0..most {
            let _ = std::thread::Builder::new().name(format!("victory-burn-{i}")).spawn(move || loop {
                if PLACE.load(Relaxed) == BURN && DOSE.load(Relaxed) > i {
                    let began = Instant::now();
                    while began.elapsed() < Duration::from_millis(2) {
                        std::hint::spin_loop();
                    }
                } else {
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
        }
    });
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryThreadCycleTime(thread: *mut std::ffi::c_void, cycles: *mut u64) -> i32;
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryInformationThread(thread: *mut std::ffi::c_void, class: i32, out: *mut std::ffi::c_void, len: u32, returned: *mut u32) -> i32;
}

/// A thread of the process: its number, name, cycles so far and whether it
/// began in the title's image.
struct One {
    id: u32,
    name: String,
    cycles: u64,
    title: bool,
}

fn threads() -> Vec<One> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE, LocalFree};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcessId, GetThreadDescription, OpenThread, THREAD_QUERY_INFORMATION,
    };
    const START: i32 = 9;
    let mut all = Vec::new();
    // SAFETY: as `timeline::report::Threads::now`.
    unsafe {
        let own = GetCurrentProcessId();
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return all;
        }
        let mut entry = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
        let mut more = Thread32First(snapshot, &mut entry) != 0;
        while more {
            if entry.th32OwnerProcessID == own {
                let thread = OpenThread(THREAD_QUERY_INFORMATION, 0, entry.th32ThreadID);
                if !thread.is_null() {
                    let (mut cycles, mut start, mut name) = (0, 0usize, std::ptr::null_mut());
                    QueryThreadCycleTime(thread, &mut cycles);
                    NtQueryInformationThread(thread, START, (&raw mut start).cast(), 8, std::ptr::null_mut());
                    let mut text = String::new();
                    if GetThreadDescription(thread, &mut name) >= 0 && !name.is_null() {
                        let len = (0..).take_while(|&i| *name.add(i) != 0).count();
                        text = String::from_utf16_lossy(std::slice::from_raw_parts(name, len));
                        LocalFree(name.cast());
                    }
                    CloseHandle(thread);
                    let mut module = std::ptr::null_mut();
                    let mut file = [0u16; 260];
                    let mut title = false;
                    if GetModuleHandleExW(
                        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                        start as *const u16,
                        &mut module,
                    ) != 0
                    {
                        let n = GetModuleFileNameW(module, file.as_mut_ptr(), file.len() as u32) as usize;
                        title = String::from_utf16_lossy(&file[..n.min(file.len())]).contains("victory-image");
                    }
                    all.push(One { id: entry.th32ThreadID, name: text, cycles, title });
                }
            }
            more = Thread32Next(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    all
}

/// Whether a thread is of group number `group`.
fn in_group(group: &str, t: &One) -> bool {
    let ours = t.name.starts_with("victory");
    let starts = |names: &[&str]| names.iter().any(|n| t.name.starts_with(n));
    match group {
        "game" => t.title && !ours,
        "submit" => t.name == "victory-submit",
        "lists" => starts(&["victory-list"]),
        "send" => t.name == "victory-send",
        "relay" => t.name == "victory-relay",
        "sync" => t.name == "victory-heap-sync",
        "helpers" => starts(&[
            "victory-wide", "victory-under", "victory-aside", "victory-records", "victory-views", "victory-land", "victory-late",
        ]),
        "ours" => ours && !starts(&["victory-dose", "victory-burn", "victory-sample", "victory-timeline"]),
        "driver" => !ours && !t.title,
        _ => false,
    }
}

/// The threads to hold in `place`'s phase.
fn chosen(place: u32) -> Vec<One> {
    if place >= BUSIEST {
        let before = threads();
        std::thread::sleep(Duration::from_millis(300));
        let mut busy: Vec<One> = threads()
            .into_iter()
            .filter(|t| t.title && !t.name.starts_with("victory"))
            .map(|mut t| {
                let was = before.iter().find(|b| b.id == t.id).map_or(t.cycles, |b| b.cycles);
                t.cycles = t.cycles.saturating_sub(was);
                t
            })
            .collect();
        busy.sort_by_key(|t| std::cmp::Reverse(t.cycles));
        return busy.into_iter().skip((place - BUSIEST) as usize).take(1).collect();
    }
    let group = GROUPS.get((place - HELD) as usize).copied().unwrap_or("");
    threads().into_iter().filter(|t| in_group(group, t)).collect()
}

/// The thread that holds others still ([`chosen`]), in the phases that ask.
fn holder(asked: &'static Asked) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        GetCurrentThreadId, OpenThread, ResumeThread, SuspendThread, THREAD_SUSPEND_RESUME,
    };
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if asked.doses.iter().all(|d| d.0 < HELD) {
            return;
        }
        let _ = std::thread::Builder::new().name("victory-dose".into()).spawn(|| loop {
            let place = PLACE.load(Relaxed);
            if place < HELD {
                std::thread::sleep(Duration::from_millis(3));
                continue;
            }
            // SAFETY: plain calls; a handle each, closed below.
            let own = unsafe { GetCurrentThreadId() };
            let held: Vec<One> = chosen(place).into_iter().filter(|t| t.id != own).collect();
            tracing::info!(
                "dose: {} holds {} threads: {}",
                name_of(place),
                held.len(),
                held.iter().take(12).map(|t| format!("{} \"{}\" {}", t.id, t.name, t.cycles >> 20)).collect::<Vec<_>>().join(", ")
            );
            // SAFETY: as above.
            let handles: Vec<_> =
                held.iter().map(|t| unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, t.id) }).filter(|h| !h.is_null()).collect();
            const PERIOD: Duration = Duration::from_millis(2);
            let mut next = Instant::now();
            while PLACE.load(Relaxed) == place {
                let slice = PERIOD * DOSE.load(Relaxed).min(90) / 100;
                next += PERIOD;
                let now = Instant::now();
                if next < now {
                    next = now;
                }
                while Instant::now() < next {
                    std::hint::spin_loop();
                }
                // Nothing here may take a lock a held thread may have: calls
                // of the kernel's and a spin only.
                let began = Instant::now();
                for &h in &handles {
                    // SAFETY: a live handle.
                    unsafe { SuspendThread(h) };
                }
                let stood = Instant::now();
                while stood.elapsed() < slice {
                    std::hint::spin_loop();
                }
                for &h in &handles {
                    // SAFETY: as above.
                    unsafe { ResumeThread(h) };
                }
                SPUN[0].fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
                SPUN[1].fetch_add(1, Relaxed);
            }
            for h in handles {
                // SAFETY: ours.
                unsafe { CloseHandle(h) };
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doses_are_read_and_take_turns_with_none() {
        let a = parse("8, submit:3000,burn:2").unwrap();
        assert_eq!((a.seconds, a.doses.clone()), (8.0, vec![(SUBMIT, 3000), (BURN, 2)]));
        let turns: Vec<_> = (0..5).map(|n| of(&a.doses, n)).collect();
        assert_eq!(turns, [(0, 0), (SUBMIT, 3000), (0, 0), (BURN, 2), (0, 0)]);
        assert!(parse("8").is_none());
        assert!(parse("1,submit:5").is_none());
        assert!(parse("8,nowhere:5").is_none());
        let b = parse("8,s-game:20,s-t3:25").unwrap();
        assert_eq!(b.doses, [(HELD, 20), (BUSIEST + 3, 25)]);
        assert_eq!((name_of(HELD).as_str(), name_of(BUSIEST + 3).as_str()), ("s-game", "s-t3"));
    }
}
