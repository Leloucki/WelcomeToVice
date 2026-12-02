//! The write watch asked ahead of the thread that prepares submissions
//! (`VICTORY_ASK_THREAD=1`; off by default; diagnostics builds: `VICTORY_AB`
//! can switch it).
//!
//! What a submission asks about is known when its lists are translated; it
//! stands in the line some ten milliseconds more, behind eleven others. An
//! asking begun after the title made it holds for it (`crate::watch`,
//! `ask_epoch`), so a thread of ours asks for several of them at once, every few
//! milliseconds, and the preparing thread, which a frame waits for, finds the
//! answers in the journal: it stood 5 to 6 ms a frame in those askings (run LW1).
//! What is not covered when its turn comes it asks about itself, as before.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use crate::list::thin::Recording;

type Recordings = Arc<[Arc<Recording>]>;

static COMING: Mutex<VecDeque<Recordings>> = Mutex::new(VecDeque::new());
static MORE: Condvar = Condvar::new();

pub(super) fn on() -> bool {
    crate::watch::ask_thread()
}

/// From the start of a round to the start of the next, at least
/// (`VICTORY_ASK_THREAD_MS`; 3).
fn every() -> Duration {
    static EVERY: OnceLock<Duration> = OnceLock::new();
    *EVERY.get_or_init(|| {
        let ms = std::env::var("VICTORY_ASK_THREAD_MS").ok().and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(3.0);
        Duration::try_from_secs_f64(ms / 1000.0).unwrap_or(Duration::from_millis(3))
    })
}

fn coming() -> MutexGuard<'static, VecDeque<Recordings>> {
    COMING.lock().unwrap_or_else(|e| e.into_inner())
}

/// The title submitted `lists`, which are in the line.
pub(super) fn submitted(lists: Recordings) {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let made = std::thread::Builder::new().name("victory-ask".into()).spawn(work);
        tracing::info!(ok = made.is_ok(), every = ?every(), "the write watch is asked ahead by a thread of ours (VICTORY_ASK_THREAD=1)");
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

fn work() {
    crate::cores::keep_on_fast_cores("victory-ask");
    let mut began = Instant::now();
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    loop {
        crate::cores::apply_priority(crate::cores::Role::Helper);
        {
            let mut coming = coming();
            while coming.is_empty() {
                coming = MORE.wait(coming).unwrap_or_else(|e| e.into_inner());
            }
        }
        // Several submissions to a round.
        if let Some(rest) = every().checked_sub(began.elapsed()).filter(|r| !r.is_zero()) {
            std::thread::sleep(rest);
        }
        began = Instant::now();
        let mut taken: Vec<Recordings> = Vec::new();
        let first = {
            let mut coming = coming();
            coming.retain(|lists| {
                let translated = lists.iter().all(|r| r.done());
                if translated {
                    taken.push(lists.clone());
                }
                !translated
            });
            coming.front().cloned()
        };
        if taken.is_empty() {
            // Being translated still.
            if let Some(lists) = first {
                lists.iter().for_each(|r| r.wait());
            }
            continue;
        }
        ranges.clear();
        for lists in &taken {
            for recording in lists.iter() {
                ranges.extend(recording.asks());
            }
        }
        drop(taken);
        let _asking = crate::timeline::span("asking ahead");
        crate::watch::ask_coming(&ranges);
    }
}
