//! The title's wait for a fence (`VICTORY_FENCE_WAIT=1`; off by default;
//! `VICTORY_AB` can switch it in diagnostics builds).
//!
//! Grand Theft Auto VI's main thread waits for the fence of the frame before
//! the last in a loop of its own (`+0x4fb0ad0`, build 1.0.2.1): `monitorx` on the
//! value, `mwaitx` for a while, a look at it, `Sleep(0)`, and again. On the console it
//! has a processor to itself. Here that is a logical processor taken for 46 % of
//! the time (run LW3: the thread stands there 60 % of it) while six other threads
//! stand ready without one, and each `Sleep(0)` gives it away for as long as
//! whoever takes it likes.
//!
//! The loop's `Sleep(0)` waits here for the value to move (`WaitOnAddress`, a
//! millisecond at most), which whoever moves it says ([`moved`]). The title looks
//! at the value again when it returns, as it does after any sleep: nothing else
//! of it changes.
//!
//! `VICTORY_FENCE_EARLY=1` (with it; off by default; `VICTORY_AB` can switch it):
//! at the end of each frame the title waits for the frame before it to be done
//! (`+0x2474740`: two in the air at most). On the console that is the card's time
//! alone; here the frame goes through the line of ours first, and what the
//! title's next frame waits for is the card's and the landing's time behind
//! that. In that one place the loop ends once all of the frame has been given to
//! the card: the value it waits for is one a flight in the air writes, or a
//! signal behind one sets. (What the submissions read of title memory has been
//! taken by then. Everything else that looks at the fence sees what it is.) And what
//! the title submits after that is not prepared before the card has run that frame
//! ([`settle`]): the host copies it reads are not written to before.
//!
//! In motion the two frames of the title's loop stood close together, 60 ms and 17
//! in turn: half of all presents alternated by more than 8 ms. Runs FE1, PA2, PA3
//! and FC1 (1/12, four seconds on, four off, what reached the screen): 128 to 201
//! of a thousand frames over 50 ms and 20 to 104 with it, the 95th of a hundred
//! 58 to 72 ms and 43 to 58, from one frame to the next 17 to 18 ms of difference
//! and 5 to 7. The seven milliseconds of the card behind the line were what made
//! the loop longer than the line's work; ending the wait when the card is done but
//! nothing has landed yet changed nothing (`VICTORY_FENCE_CARD`, taken out again).
//! Only while the title's frames take [`SLOW_MS`] or more (`VICTORY_FENCE_EARLY_MS`;
//! 0: always): in lighter scenes the title's work beside the line's costs each of
//! them 0.6 to 0.8 ms a frame, and there is little to even out (runs FG4 and PQ1, by
//! the frame without it: up to 27 ms a mean of +0.8 ms and the 90th -1.1; 34 ms and
//! more, -2.1 and -14.9).

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

/// Where the loop's `Sleep(0)` returns to, from the executable's beginning. (The
/// call is of a thunk that jumps on to the import.)
const BACK: usize = 0x4fb_0c27;

/// [`BACK`] as an address (0: not known, or not that executable), and the host's
/// `Sleep`.
static BACK_AT: AtomicUsize = AtomicUsize::new(0);
static REAL: AtomicUsize = AtomicUsize::new(0);

/// The frame limiter's return addresses, from the executable's beginning: of the
/// loop's function, and of the call that waits for the frame before.
const LOOP_BACK: usize = 0x4fb_0ac4;
const LIMITER_BACK: usize = 0x247_47af;
/// Where they stand on the stack, in words from the loop's return address at the
/// `Sleep`: behind its frame (8 registers and 0x58 bytes) and behind the frame of
/// the function that calls it (0x48).
const LOOP_AT: usize = 20;
const LIMITER_AT: usize = 30;

/// Since the last line: waits, those the value's move ended, and nanoseconds.
static WAITS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
/// Since the last line, of the frame limiter: its waits that were seen promised,
/// the nanoseconds from then until the value was there, the waits ended early; and
/// the waits of [`settle`] and their nanoseconds.
static EARLY: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

/// The frame limiter's last waits that ended early: when, and what the host's fence
/// had to reach.
static OWED: std::sync::Mutex<[Option<(std::time::Instant, u64)>; 4]> = std::sync::Mutex::new([None; 4]);

/// How long the title's frames have to take for its frame limiter to end early
/// (milliseconds, the last eight or so of them), and to go on doing so.
const SLOW_MS: f32 = 27.0;
const STILL_MS: f32 = 1.5;

/// The title's present returns: whether its frames are slow now ([`SLOW_MS`]).
pub(crate) fn presented() {
    if !early_asked() {
        return;
    }
    static LAST: std::sync::Mutex<Option<(std::time::Instant, f32)>> = std::sync::Mutex::new(None);
    let now = std::time::Instant::now();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let Some((at, pace)) = *last else {
        *last = Some((now, 0.0));
        return;
    };
    let pace = paced(pace, (now - at).as_secs_f32() * 1000.0);
    *last = Some((now, pace));
    SLOW.store(slow(pace, SLOW.load(Relaxed), slow_ms()), Relaxed);
}

/// The frames' length, after one more of `ms`.
fn paced(pace: f32, ms: f32) -> f32 {
    // (A frame while something loads says nothing.)
    pace + (ms.min(100.0) - pace) / 8.0
}

/// Whether frames of `pace` are slow ones, if they `were`.
fn slow(pace: f32, were: bool, limit: f32) -> bool {
    pace >= if were { limit - STILL_MS } else { limit }
}

fn slow_ms() -> f32 {
    static MS: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *MS.get_or_init(|| std::env::var("VICTORY_FENCE_EARLY_MS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(SLOW_MS))
}

static SLOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn early_asked() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        #[cfg(feature = "diagnostics")]
        if crate::ab::bit("VICTORY_FENCE_EARLY").is_some() {
            return true;
        }
        std::env::var_os("VICTORY_FENCE_EARLY").is_some_and(|v| v == "1" || v == "look")
    })
}

/// (`look`: measured, not done.)
fn early() -> bool {
    #[cfg(feature = "diagnostics")]
    if let Some(on) = crate::ab::pick("VICTORY_FENCE_EARLY") {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_FENCE_EARLY").is_some_and(|v| v == "1"))
}

fn asked() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        #[cfg(feature = "diagnostics")]
        if crate::ab::bit("VICTORY_FENCE_WAIT").is_some() {
            return true;
        }
        std::env::var_os("VICTORY_FENCE_WAIT").is_some_and(|v| v == "1")
    })
}

fn on() -> bool {
    #[cfg(feature = "diagnostics")]
    if let Some(on) = crate::ab::pick("VICTORY_FENCE_WAIT") {
        return on;
    }
    asked()
}

/// What the title's import `name` is bound to: `address`, the host's, or ours.
pub fn import(name: &str, address: usize) -> usize {
    if name != "Sleep" || !asked() {
        return address;
    }
    let real = {
        #[cfg(feature = "diagnostics")]
        {
            crate::timeline::import(name, address)
        }
        #[cfg(not(feature = "diagnostics"))]
        {
            address
        }
    };
    REAL.store(real, Relaxed);
    sleep as *const () as usize
}

/// The title's `Sleep(ms)`: the host's, but for the one place.
#[unsafe(naked)]
unsafe extern "system" fn sleep(ms: u32) {
    core::arch::naked_asm!(
        "test ecx, ecx",
        "jne 2f",
        "mov rax, [rsp]",
        "cmp rax, [rip + {back}]",
        "jne 2f",
        // What the loop keeps: where the value is, and the one wanted (which is
        // what [`wait`] says from here on).
        "mov rcx, rdi",
        "mov rdx, rsi",
        "mov r8, rsp",
        "sub rsp, 40",
        "call {wait}",
        "add rsp, 40",
        "mov rsi, rax",
        "ret",
        "2:",
        "jmp [rip + {real}]",
        back = sym BACK_AT,
        wait = sym wait,
        real = sym REAL,
    )
}

/// Whether the title has what it waits for, as it tests it: the value is past
/// `wanted` (56 bits of it count), or the card was lost.
fn reached(now: u64, wanted: u64) -> bool {
    now == u64::MAX || now.wrapping_sub(wanted) >> 55 & 1 == 0
}

thread_local! {
    /// The frame limiter's wait that was seen promised.
    static PROMISED: std::cell::Cell<Option<Promise>> = const { std::cell::Cell::new(None) };
}

/// A wait of the frame limiter's (the value's address and the one wanted) that was
/// seen promised, and when.
#[derive(Clone, Copy)]
struct Promise {
    of: (usize, u64),
    seen: std::time::Instant,
}

/// The wait is the frame limiter's: `stack` is where the loop's return address
/// stands at its `Sleep`.
///
/// # Safety
/// The title's stack at that place.
unsafe fn limiter(stack: *const usize) -> bool {
    let base = BACK_AT.load(Relaxed) - BACK;
    // SAFETY: the frames of the two functions that called.
    unsafe { *stack.add(LOOP_AT) == base + LOOP_BACK && *stack.add(LIMITER_AT) == base + LIMITER_BACK }
}

/// Waits for the value at `at` to move: what the loop is to wait for from here on.
unsafe extern "system" fn wait(at: *const u64, wanted: u64, stack: *const usize) -> u64 {
    use windows_sys::Win32::System::Threading::WaitOnAddress;
    if !on() || !at.is_aligned() || at.is_null() {
        // SAFETY: the host's `Sleep`, as the title called it.
        unsafe { std::mem::transmute::<usize, unsafe extern "system" fn(u32)>(REAL.load(Relaxed))(0) };
        return wanted;
    }
    // SAFETY: the title read it there a moment ago.
    let now = unsafe { at.read_volatile() };
    if reached(now, wanted) {
        return wanted;
    }
    // SAFETY: the title's stack.
    let limits = early_asked() && unsafe { limiter(stack) };
    let of = (at as usize, wanted);
    if limits {
        let before = PROMISED.get().filter(|p| p.of == of);
        // (Seen before and not to be seen now: it is being landed.)
        if let Some(card) = crate::host::late_brings(at as usize, |value| reached(value, wanted)).or(before.map(|_| 0)) {
            if early() && SLOW.load(Relaxed) {
                let mut owed = OWED.lock().unwrap_or_else(|e| e.into_inner());
                owed.rotate_right(1);
                owed[0] = Some((std::time::Instant::now(), card));
                EARLY[2].fetch_add(1, Relaxed);
                PROMISED.set(None);
                // (The loop's test: the value against this one.)
                return now;
            }
            if before.is_none() {
                EARLY[0].fetch_add(1, Relaxed);
                PROMISED.set(Some(Promise { of, seen: std::time::Instant::now() }));
            }
        }
    }
    let began = std::time::Instant::now();
    // SAFETY: as above; a value of eight bytes to compare with.
    let moved = unsafe { WaitOnAddress(at.cast(), (&raw const now).cast(), 8, 1) } != 0;
    WAITS[0].fetch_add(1, Relaxed);
    WAITS[1].fetch_add(u64::from(moved), Relaxed);
    WAITS[2].fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
    if limits
        && let Some(promise) = PROMISED.get()
        && promise.of == of
        // SAFETY: as above.
        && reached(unsafe { at.read_volatile() }, wanted)
    {
        EARLY[1].fetch_add(promise.seen.elapsed().as_nanos() as u64, Relaxed);
        PROMISED.set(None);
    }
    wanted
}

/// What `owed` says the card has to have reached before anything the title submitted
/// at `pushed` is prepared.
fn due(owed: &[Option<(std::time::Instant, u64)>], pushed: std::time::Instant) -> Option<u64> {
    owed.iter().flatten().filter(|(when, _)| *when <= pushed).map(|o| o.1).max()
}

/// Before something the title submitted at `pushed` is prepared: the card has run the
/// frames the title would have waited for before it.
pub(crate) fn settle(pushed: std::time::Instant) {
    if !early_asked() {
        return;
    }
    let owed = *OWED.lock().unwrap_or_else(|e| e.into_inner());
    let Some(card) = due(&owed, pushed).filter(|&card| !crate::host::card_reached(card)) else {
        return;
    };
    let began = std::time::Instant::now();
    let _waiting = crate::timeline::span("the line waits for the frame the title did not wait for");
    crate::host::card_wait(card);
    EARLY[3].fetch_add(1, Relaxed);
    EARLY[4].fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
}

/// Whether a frame the title did not wait for is still with the card (diagnostics).
#[cfg(feature = "diagnostics")]
pub(crate) fn ahead() -> bool {
    let owed = *OWED.lock().unwrap_or_else(|e| e.into_inner());
    owed.iter().flatten().any(|(when, card)| when.elapsed().as_millis() < 60 || !crate::host::card_reached(*card))
}

/// The eight bytes at `at` will be brought somewhere by what has just joined the
/// line of what is in the air.
#[inline]
pub(crate) fn promised(at: usize) {
    if early_asked() {
        // SAFETY: an address, not looked at.
        unsafe { windows_sys::Win32::System::Threading::WakeByAddressAll(at as *const _) };
    }
}

/// The eight bytes at `at` (a fence's value, or memory a list wrote) have moved.
#[inline]
pub(crate) fn moved(at: *const u64) {
    if asked() {
        // SAFETY: an address, not looked at.
        unsafe { windows_sys::Win32::System::Threading::WakeByAddressAll(at.cast()) };
    }
}

/// The title runs: where its loop is, if it is the executable this is of.
pub(crate) fn find() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    if !asked() {
        return;
    }
    ONCE.call_once(|| {
        let base = crate::host::title_base();
        let at = base.map_or(0, |base| base + BACK);
        // The call before the place, and the thunk's two instructions: `xor ecx, ecx`
        // and a jump through the imports.
        let fits = base.is_some_and(|base| {
            let mut call = [0u8; 5];
            let mut thunk = [0u8; 4];
            crate::host::read_into((base + BACK - 5) as *const u8, &mut call)
                && call[0] == 0xe8
                && {
                    let to = (base + BACK).wrapping_add_signed(i32::from_le_bytes([call[1], call[2], call[3], call[4]]) as isize);
                    crate::host::read_into(to as *const u8, &mut thunk) && (thunk[..2] == [0x31, 0xc9] || thunk[..2] == [0x33, 0xc9])
                }
        });
        tracing::info!(found = fits, at = format_args!("{at:#x}"), "the title's wait for the card sleeps until the fence moves (VICTORY_FENCE_WAIT=1)");
        if fits {
            BACK_AT.store(at, Relaxed);
        }
    });
}

/// [`WAITS`], taken, for the log: per frame.
pub(crate) fn line(frames: f64) {
    let n = WAITS.each_ref().map(|n| n.swap(0, Relaxed) as f64 / frames);
    if n[0] > 0.0 {
        tracing::info!("the title's waits for a fence per frame (VICTORY_FENCE_WAIT): {:.1} of them, {:.1} ended by its move, {:.2} ms", n[0], n[1], n[2] / 1e6);
    }
    let e = EARLY.each_ref().map(|n| n.swap(0, Relaxed) as f64 / frames);
    if early_asked() {
        tracing::info!(
            "the title's frame limiter per frame (VICTORY_FENCE_EARLY): {:.2} waits seen promised, {:.2} ms from then until it was so; {:.2} ended early; the line waited {:.2} times for such a frame, {:.2} ms",
            e[0],
            e[1] / 1e6,
            e[2],
            e[3],
            e[4] / 1e6
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_past_the_one_wanted_is_enough() {
        assert!(reached(5, 5) && reached(6, 5) && reached(u64::MAX, 5));
        assert!(!reached(4, 5) && !reached(0, 1));
        // 56 bits count: they may have gone round.
        assert!(reached((1 << 56) | 1, 1) && reached(1 << 55, (1 << 55) - 3));
    }

    /// Frames of 33 ms become slow ones in a few, 60 and 17 ms in turn too, and
    /// stay so down to the limit less [`STILL_MS`].
    #[test]
    fn slow_frames_are_seen_and_light_ones_let_go() {
        let after = |frames: &mut dyn Iterator<Item = f32>| frames.fold(0.0, paced);
        assert!(slow(after(&mut std::iter::repeat_n(33.0, 24)), false, SLOW_MS));
        assert!(slow(after(&mut [60.0, 17.0].into_iter().cycle().take(24)), false, SLOW_MS));
        let light = after(&mut std::iter::repeat_n(23.0, 40));
        assert!(!slow(light, false, SLOW_MS) && !slow(light, true, SLOW_MS));
        assert!(slow(26.0, true, SLOW_MS) && !slow(26.0, false, SLOW_MS));
        // One long frame among light ones is not enough; 0: always.
        assert!(!slow(paced(23.0, 50.0), false, SLOW_MS));
        assert!(slow(0.0, false, 0.0));
    }

    /// What was submitted before a wait ended early owes nothing to it.
    #[test]
    fn only_what_comes_after_an_early_end_waits_for_its_frame() {
        let t = std::time::Instant::now();
        let ms = |n: u64| t + std::time::Duration::from_millis(n);
        let owed = [Some((ms(30), 9)), Some((ms(10), 7)), None, None];
        assert_eq!(due(&owed, ms(5)), None);
        assert_eq!(due(&owed, ms(10)), Some(7));
        assert_eq!(due(&owed, ms(29)), Some(7));
        assert_eq!(due(&owed, ms(40)), Some(9));
        assert_eq!(due(&[None; 4], ms(40)), None);
    }

    /// The wrapper goes to the host's function but for a `Sleep(0)` that returns to
    /// the place.
    #[test]
    fn only_the_one_place_waits() {
        static CALLED: AtomicU64 = AtomicU64::new(0);
        unsafe extern "system" fn host(ms: u32) {
            CALLED.fetch_add(u64::from(ms) + 1, Relaxed);
        }
        let was = (REAL.load(Relaxed), BACK_AT.load(Relaxed));
        REAL.store(host as *const () as usize, Relaxed);
        BACK_AT.store(1, Relaxed);
        // SAFETY (all): our own functions.
        unsafe {
            sleep(0);
            sleep(7);
        }
        assert_eq!(CALLED.load(Relaxed), 9);
        (REAL.store(was.0, Relaxed), BACK_AT.store(was.1, Relaxed));
    }
}
