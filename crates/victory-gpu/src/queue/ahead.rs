//! Copies that shaders only read, brought up to date ahead of the thread that
//! prepares submissions (`VICTORY_READ_AHEAD=<threads>`, 1 to 4; off by default;
//! diagnostics builds: `VICTORY_AB` switches it).
//!
//! What a submission's lists read is known when they are translated; the
//! submission stands in the line some ten milliseconds more. Where the world
//! streams in, some 350 copies a frame of windows and buffers no shader writes
//! have something new, 20 to 45 MB, 10 to 20 ms over all threads, and the
//! preparing thread, which the frame waits for, stands 6 to 9 ms in those
//! updates (runs FW1, VS1). Here threads of ours do them as soon as the title has
//! submitted the lists. The preparing thread then finds them as they should be;
//! what was written meanwhile it takes itself, as before, so nothing of what the
//! card is shown changes but when a copy is filled.
//!
//! Only memory whose pages are guarded (views), whose state any thread may
//! change: no asking of the kernel, whose answers are the submission's. Never a
//! copy that shaders were ever declared to write (`Shadow::update_ahead`).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use crate::list::thin::Recording;

type Recordings = Arc<[Arc<Recording>]>;

/// Title memory of a copy (from, to).
type Range = (Arc<crate::shadow::Shadow>, usize, usize);

static COMING: Mutex<VecDeque<Recordings>> = Mutex::new(VecDeque::new());
static MORE: Condvar = Condvar::new();

/// Since the last line: submissions, ranges looked at, those with something new,
/// bytes, nanoseconds; lists the preparing thread had begun already.
static COUNTS: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

fn threads() -> usize {
    static THREADS: OnceLock<usize> = OnceLock::new();
    *THREADS.get_or_init(|| {
        let n = std::env::var("VICTORY_READ_AHEAD").ok().and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0).min(4);
        #[cfg(feature = "diagnostics")]
        let n = if crate::ab::bit("VICTORY_READ_AHEAD").is_some() { n.max(1) } else { n };
        n
    })
}

pub(crate) fn on() -> bool {
    #[cfg(feature = "diagnostics")]
    if let Some(on) = crate::ab::pick("VICTORY_READ_AHEAD") {
        return on;
    }
    threads() > 0
}

fn coming() -> MutexGuard<'static, VecDeque<Recordings>> {
    COMING.lock().unwrap_or_else(|e| e.into_inner())
}

/// The title submitted `lists`, which are in the line.
pub(super) fn submitted(lists: Recordings) {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let made = (0..threads())
            .filter(|n| std::thread::Builder::new().name(format!("victory-ahead-{n}")).spawn(work).is_ok())
            .count();
        tracing::info!(threads = made, "copies only read are brought up to date ahead by threads of ours (VICTORY_READ_AHEAD)");
    });
    let mut coming = coming();
    // (Nobody takes them: not for long.)
    if coming.len() >= 256 {
        coming.pop_front();
    }
    coming.push_back(lists);
    drop(coming);
    MORE.notify_one();
}

/// The most of a copy brought up to date at once.
const PIECE: usize = 512 << 10;

fn work() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL};
    crate::cores::keep_on_fast_cores("victory-ahead");
    crate::shadow::alone();
    // (The preparing thread waits for a copy this holds: not behind the many
    // threads of normal priority.)
    // SAFETY: a plain call on our own thread.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
    loop {
        let lists = {
            let mut coming = coming();
            loop {
                if let Some(lists) = coming.pop_front() {
                    break lists;
                }
                coming = MORE.wait(coming).unwrap_or_else(|e| e.into_inner());
            }
        };
        COUNTS[0].fetch_add(1, Relaxed);
        for recording in lists.iter() {
            recording.wait();
            // (Its turn has come: the preparing thread does what is left.)
            bring_up(recording.take_refreshes(), || recording.begun());
        }
    }
}

/// Brings `ranges` up to date, until `late`.
fn bring_up(ranges: Vec<Range>, late: impl Fn() -> bool) {
    if ranges.is_empty() {
        return;
    }
    let _ahead = crate::timeline::span("copies only read, ahead");
    let began = Instant::now();
    let (mut looked, mut new, mut bytes) = (0, 0, 0);
    for (shadow, from, to) in ranges {
        if late() {
            COUNTS[5].fetch_add(1, Relaxed);
            break;
        }
        looked += 1;
        // (A piece at a time: who refreshes the copy waits for no more than
        // that.)
        let (mut at, mut any) = (from, false);
        while at < to {
            let next = ((at / PIECE + 1) * PIECE).min(to);
            if let Some(n) = shadow.update_ahead(at, next - at) {
                any = true;
                bytes += n as u64;
            }
            at = next;
        }
        new += u64::from(any);
    }
    for (count, n) in COUNTS[1..].iter().zip([looked, new, bytes, began.elapsed().as_nanos() as u64]) {
        count.fetch_add(n, Relaxed);
    }
}

/// [`COUNTS`], taken, for the log: per frame.
pub(crate) fn line(frames: f64) {
    let n = COUNTS.each_ref().map(|n| n.swap(0, Relaxed) as f64 / frames);
    if n[1] > 0.0 {
        tracing::info!(
            "copies only read, brought up to date ahead per frame (VICTORY_READ_AHEAD): of {:.1} submissions {:.0} ranges, {:.0} with something new, {:.2} MB, {:.2} ms on \
             all its threads; {:.1} lists were begun already",
            n[0],
            n[1],
            n[2],
            n[3] / 1048576.0,
            n[4] / 1e6,
            n[5]
        );
    }
}
