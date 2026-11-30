//! Every present's time, for frame-time statistics without PresentMon
//! (`VICTORY_PRESENT_LOG=<file>`; off without it). One CSV line a present,
//! in PresentMon's column names so its scripts read it: the milliseconds
//! since the first present and since the one before. Buffered; written out
//! every 64 presents.

use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

struct Log {
    out: std::io::BufWriter<std::fs::File>,
    first: Instant,
    last: Instant,
    count: u64,
}

fn log() -> Option<&'static Mutex<Log>> {
    static LOG: OnceLock<Option<Mutex<Log>>> = OnceLock::new();
    LOG.get_or_init(|| {
        let path = std::env::var_os("VICTORY_PRESENT_LOG").filter(|p| !p.is_empty())?;
        let file = std::fs::File::create(&path).ok()?;
        let mut out = std::io::BufWriter::new(file);
        let _ = writeln!(out, "Application,TimeInMs,MsBetweenPresents,MsGPUTime");
        let now = Instant::now();
        Some(Mutex::new(Log { out, first: now, last: now, count: 0 }))
    })
    .as_ref()
}

/// A present was made.
pub(crate) fn presented() {
    let Some(log) = log() else {
        return;
    };
    let now = Instant::now();
    let mut l = log.lock().unwrap_or_else(|e| e.into_inner());
    let at = now.duration_since(l.first).as_secs_f64() * 1e3;
    let since = now.duration_since(l.last).as_secs_f64() * 1e3;
    l.last = now;
    l.count += 1;
    if l.count > 1 {
        let _ = writeln!(l.out, "victory.exe,{at:.3},{since:.3},NA");
    }
    if l.count.is_multiple_of(64) {
        let _ = l.out.flush();
    }
}
