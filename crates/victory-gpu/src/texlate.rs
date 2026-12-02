//! How long textures take to be shown as the title asks (always counted; a
//! line every few seconds with the memory lines): from the moment a title
//! slot of a texture picked by index is written (or its memory is mapped or
//! written) to the moment the pass brought it up to date, apart for slots
//! whose memory was there at the first look and those that waited for it
//! (the title's streaming, or ours of its files); and from an upload's
//! recording to the slot that shows it being made from it, for a slot that
//! showed another level of the texture meanwhile (a sharper level arriving)
//! and for one that showed nothing of it (a texture new to the slot).

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// What is timed.
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    /// Slot written to brought up to date, its memory there at once.
    Ready = 0,
    /// The same, after waiting for its memory.
    Waited = 1,
    /// Upload recorded to the slot showing its sharper level.
    Sharper = 2,
    /// Upload recorded to the slot showing a texture new to it.
    New = 3,
    /// A texture first viewed from a smaller level to its first view of its
    /// whole level 0 (the title's streaming, ours of its files, and ours),
    /// or to a list that copied its larger levels from the store being sent.
    Full = 4,
    /// The last look that found a slot's memory away to its upload: how
    /// late its memory's arrival was noticed, at most.
    Noticed = 5,
}

const KINDS: usize = 6;
/// Upper bounds of the buckets, in ms (the last is open).
const BOUNDS: [u64; 14] = [16, 33, 66, 100, 166, 250, 500, 1000, 2000, 4000, 8000, 16000, 32000, u64::MAX];

static COUNTS: [[AtomicU64; BOUNDS.len()]; KINDS] =
    [const { [const { AtomicU64::new(0) }; BOUNDS.len()] }; KINDS];
static SUMS: [AtomicU64; KINDS] = [const { AtomicU64::new(0) }; KINDS];

/// One of `kind` that took from `since` (`crate::host::now_ms`) to now.
pub(crate) fn note(kind: Kind, since: u64) {
    if since == 0 {
        return;
    }
    let ms = crate::host::now_ms().saturating_sub(since);
    let bucket = BOUNDS.iter().position(|&b| ms < b).unwrap_or(BOUNDS.len() - 1);
    COUNTS[kind as usize][bucket].fetch_add(1, Relaxed);
    SUMS[kind as usize].fetch_add(ms, Relaxed);
}

/// Textures viewed from a level other than 0 so far: since when, and from
/// which level.
static PARTLY: std::sync::Mutex<Option<std::collections::HashMap<usize, u64>>> = std::sync::Mutex::new(None);

/// A view of placed texture `texture` from level `first` is made.
pub(crate) fn viewed(texture: usize, first: u32) {
    let mut partly = PARTLY.lock().unwrap_or_else(|e| e.into_inner());
    let partly = partly.get_or_insert_with(std::collections::HashMap::new);
    if first == 0 {
        if let Some(since) = partly.remove(&texture) {
            note(Kind::Full, since);
        }
    } else if partly.len() < 1 << 20 {
        partly.entry(texture).or_insert_with(crate::host::now_ms);
    }
}

/// Texture `texture`'s larger levels were copied from the store (the list
/// that did it has been sent): shown whole from now on.
pub(crate) fn whole(texture: usize) {
    let since = PARTLY.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|p| p.remove(&texture));
    if let Some(since) = since {
        note(Kind::Full, since);
    }
}

/// A texture is let go: no longer waited for.
pub(crate) fn gone(texture: usize) {
    if let Some(partly) = PARTLY.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        partly.remove(&texture);
    }
}

/// A texture brought up to date, and how it waited ([`slow`]).
#[cfg(feature = "diagnostics")]
pub(crate) struct Slow {
    pub(crate) slot: u32,
    pub(crate) address: u64,
    pub(crate) bytes: u64,
    pub(crate) first: u32,
    /// When it began to wait, and when a look last found its memory away.
    pub(crate) since: u64,
    pub(crate) away: u64,
    /// `how` of the queue's record; what the slot showed meanwhile.
    pub(crate) how: u8,
    pub(crate) shows: usize,
    /// Frames since it was written last, and since it was due.
    pub(crate) frames: u64,
    pub(crate) late: u64,
    pub(crate) mapped: u64,
}

#[cfg(feature = "diagnostics")]
const SHOWED: [&str; 4] = ["nothing", "gray", "another", "itself, empty"];
#[cfg(feature = "diagnostics")]
const CAUSES: [&str; 6] = ["plain", "a table's grace", "found by a look", "told of", "no room", "a pass ended before it"];

/// Of what the slots showed meanwhile (nothing, gray, another) and why they waited:
/// how many textures of 128 KiB and more waited 100 ms and more, and their ms.
#[cfg(feature = "diagnostics")]
static SLOW: [[[AtomicU64; 2]; CAUSES.len()]; SHOWED.len()] = [const { [const { [const { AtomicU64::new(0) }; 2] }; CAUSES.len()] }; SHOWED.len()];

/// A texture is brought up to date after a wait.
#[cfg(feature = "diagnostics")]
pub(crate) fn slow(s: Slow) {
    let ms = crate::host::now_ms().saturating_sub(s.since);
    if s.since == 0 || ms < 100 || s.bytes < 128 << 10 {
        return;
    }
    let cause = match s.how {
        h if h & 4 != 0 => 4,
        h if h & 16 != 0 => 5,
        h if h & 2 != 0 && h & 8 != 0 => 3,
        h if h & 2 != 0 => 2,
        h if h & 1 != 0 => 1,
        _ => 0,
    };
    let at = &SLOW[s.shows.min(3)][cause];
    at[0].fetch_add(1, Relaxed);
    at[1].fetch_add(ms, Relaxed);
    static SAID: AtomicU64 = AtomicU64::new(0);
    if s.shows != 2 && SAID.fetch_add(1, Relaxed) < 600 {
        let away = if s.away == 0 { 0 } else { crate::host::now_ms().saturating_sub(s.away) };
        tracing::info!(
            slot = s.slot,
            address = format_args!("{:#x}", s.address),
            bytes = s.bytes,
            first_level = s.first,
            ms,
            showed = SHOWED[s.shows.min(3)],
            why = CAUSES[cause],
            how = s.how,
            away_ms = away,
            frames_since_written = s.frames,
            frames_since_due = s.late,
            mapped_before = s.mapped,
            "a texture brought up to date late"
        );
    }
}

/// For the line of every few seconds: [`SLOW`] since the last one.
#[cfg(feature = "diagnostics")]
pub(crate) fn slow_line() -> Option<String> {
    let mut parts = Vec::new();
    for (shows, name) in SHOWED.iter().enumerate() {
        for (cause, why) in CAUSES.iter().enumerate() {
            let [n, ms] = [0, 1].map(|i| SLOW[shows][cause][i].swap(0, Relaxed));
            if n > 0 {
                parts.push(format!("showed {name}, {why}: {n}, mean {} ms", ms / n));
            }
        }
    }
    (!parts.is_empty()).then(|| parts.join("; "))
}

/// The bucket bound under which `share` of `counts` lie.
fn under(counts: &[u64], share: f64) -> String {
    let all: u64 = counts.iter().sum();
    if all == 0 {
        return "-".into();
    }
    let want = (all as f64 * share).ceil() as u64;
    let mut seen = 0;
    for (i, &c) in counts.iter().enumerate() {
        seen += c;
        if seen >= want {
            return match BOUNDS[i] {
                u64::MAX => ">32 s".into(),
                b => format!("<{b} ms"),
            };
        }
    }
    "-".into()
}

/// The line: per kind, how many since the start, their mean, and under
/// which bound half, nine tenths and 99 in 100 of them were.
pub(crate) fn line() -> String {
    const NAMES: [&str; KINDS] = [
        "written to shown up to date, memory there",
        "the same after waiting for memory",
        "upload to a sharper level shown",
        "upload to a new texture shown",
        "first viewed in part to shown whole",
        "last look that found the memory away to the upload",
    ];
    let mut parts = Vec::new();
    for (k, name) in NAMES.iter().enumerate() {
        let counts: Vec<u64> = COUNTS[k].iter().map(|c| c.load(Relaxed)).collect();
        let n: u64 = counts.iter().sum();
        let mean = SUMS[k].load(Relaxed) as f64 / n.max(1) as f64;
        parts.push(format!(
            "{name}: {n}, mean {mean:.0} ms, half {}, 90% {}, 99% {}",
            under(&counts, 0.5),
            under(&counts, 0.9),
            under(&counts, 0.99)
        ));
    }
    parts.join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_by_bucket() {
        let counts = [0, 5, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
        assert_eq!(under(&counts, 0.5), "<33 ms");
        assert_eq!(under(&counts, 0.9), "<100 ms");
        assert_eq!(under(&counts, 0.99), ">32 s");
        assert_eq!(under(&[0; 14], 0.5), "-");
    }
}
