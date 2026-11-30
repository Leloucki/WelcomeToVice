//! The title's streaming pool: the memory for what it streams in, textures
//! and geometry, as it reckons it itself. One size, by the console (3,977 MB
//! on a Series S, 6,236 on a Series X: its table at `+0x2479690`), from which
//! it makes the pool (`+0x1e6c110`, 64 KiB pages it maps as it needs them),
//! and which every allocation is held against (`+0x14c640`): past it, what is
//! not needed goes. Found by reading the executable on 29/11; as for the
//! jumps (`travel`), only of the one that is known.

use super::travel::{read, title, write_word};

/// Where the executable keeps the pool's size, what of it is in use, the most
/// that was, and whether an allocation did not fit.
const SIZE: usize = 0x09c3_e060;
const USED: usize = 0x098d_26d8;
#[cfg(feature = "diagnostics")]
const MOST: usize = 0x075d_db98;
#[cfg(feature = "diagnostics")]
const FULL: usize = 0x098d_26d0;
/// The pool's pages.
const PAGE: u64 = 1 << 16;
/// The least that may be asked for. The kinds of things with a share of their
/// own have 1,446 MB of it on a Series S (the table after the size).
const LEAST_MB: u64 = 2048;

/// `VICTORY_STREAM_POOL_MB=<n>` (nothing unset): the title's streaming pool is
/// that large and no more. The PC holds the pool in its own memory beside what
/// is on the card, and what of it is never touched costs nothing.
fn asked() -> Option<u64> {
    static ASKED: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| megabytes(std::env::var("VICTORY_STREAM_POOL_MB").ok().as_deref()))
}

fn megabytes(v: Option<&str>) -> Option<u64> {
    v?.trim().parse().ok().filter(|mb| (LEAST_MB..=16_384).contains(mb))
}

/// The pool's new size, if what was made (`made` bytes) is the pool (its size
/// is `size`) and it is to be smaller.
fn smaller(size: u64, made: u64, mb: u64) -> Option<u64> {
    let to = mb << 20;
    (size == made && size >= 3 << 30 && to < size && to.is_multiple_of(PAGE)).then_some(to)
}

fn word(at: usize) -> Option<u64> {
    read::<8>(at).map(u64::from_le_bytes)
}

/// The title was given `count` pages of 64 KiB: for the pool, its size is set
/// now, with nothing of it in use yet.
pub(crate) fn pages_made(count: usize) {
    let Some(mb) = asked() else { return };
    let Some(base) = title() else { return };
    let Some(size) = word(base + SIZE) else { return };
    let Some(to) = smaller(size, count as u64 * PAGE, mb) else { return };
    if word(base + USED) != Some(0) {
        tracing::warn!("the title's streaming pool is in use already: left as it is (VICTORY_STREAM_POOL_MB)");
        return;
    }
    let set = write_word(base + SIZE, to) && word(base + SIZE) == Some(to);
    tracing::info!(was_mb = size >> 20, now_mb = to >> 20, set, "the title's streaming pool made smaller (VICTORY_STREAM_POOL_MB)");
}

/// For the log: how full the pool is.
#[cfg(feature = "diagnostics")]
pub(crate) fn line() -> Option<String> {
    let base = title()?;
    let (size, used, most) = (word(base + SIZE)?, word(base + USED)?, word(base + MOST)?);
    if size == 0 {
        return None;
    }
    let full = read::<1>(base + FULL)?[0] != 0;
    Some(format!(
        "the title's streaming pool: {} of {} MB in use ({}%), {} MB at most; {}",
        used >> 20,
        size >> 20,
        used * 100 / size,
        most >> 20,
        if full { "an allocation did not fit" } else { "all allocations fit" }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The size is whole megabytes from a floor up; the pool alone is made
    /// smaller, and never larger.
    #[test]
    fn only_the_pool_is_made_smaller() {
        assert_eq!(megabytes(None), None);
        assert_eq!(megabytes(Some("3000")), Some(3000));
        for none in ["", "x", "0", "2047", "99999", "-1"] {
            assert_eq!(megabytes(Some(none)), None, "{none}");
        }
        let (s, x) = (0xF890_0000u64, 0x1_85C0_0000u64);
        assert_eq!(s >> 20, 3977);
        assert_eq!(smaller(s, s, 3000), Some(3000 << 20));
        assert_eq!(smaller(x, x, 3000), Some(3000 << 20));
        // Larger than it is, or another allocation than the pool's.
        assert_eq!(smaller(s, s, 3977), None);
        assert_eq!(smaller(s, s, 5000), None);
        assert_eq!(smaller(s, 0xDC0_0000, 3000), None);
        assert_eq!(smaller(0, 0, 3000), None);
        assert_eq!(smaller(0xDC0_0000, 0xDC0_0000, 2048), None);
    }
}
