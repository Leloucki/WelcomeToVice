//! The hashes kept on the card of copies in the card's memory (`shadow.rs`,
//! `Card::before`): parts of a few buffers instead of a buffer each with
//! `VICTORY_SMALL_POOLS=1` (off by default). A buffer takes 64 KiB at least,
//! the hashes of most copies a few hundred bytes: 3,250 copies held 203 MB of
//! the card's memory for them.
//!
//! The passes that read and write them name them by address alone.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use crate::host::Host;

/// A buffer of parts.
const BLOCK: u64 = 1 << 20;
/// Frames after which a part that was given back is another's.
const LATER: u64 = 30;

/// Whether small buffers of the card's are parts of bigger ones, or shared.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_SMALL_POOLS").is_some_and(|v| v == "1"))
}

struct Pool {
    /// Each with its free runs (at, bytes), by place.
    blocks: Vec<(ID3D12Resource, Vec<(u64, u64)>)>,
    /// Given back: the frame, the block, the place.
    back: VecDeque<(u64, usize, u64, u64)>,
}

// SAFETY: free-threaded D3D12 objects.
unsafe impl Send for Pool {}

static POOL: Mutex<Pool> = Mutex::new(Pool { blocks: Vec::new(), back: VecDeque::new() });

/// The hashes of one copy.
pub(crate) struct Part {
    buffer: ID3D12Resource,
    /// The block it is a part of; none: a buffer of its own.
    block: Option<usize>,
    at: u64,
    len: u64,
}

// SAFETY: a free-threaded D3D12 object and numbers.
unsafe impl Send for Part {}
// SAFETY: as above.
unsafe impl Sync for Part {}

impl Part {
    /// Where they lie on the card.
    pub(crate) fn gpu(&self) -> u64 {
        // SAFETY: a live buffer.
        let start = unsafe { self.buffer.GetGPUVirtualAddress() };
        start + self.at
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        if let Some(block) = self.block {
            let mut pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
            pool.back.push_back((crate::frame::current(), block, self.at, self.len));
        }
    }
}

/// Room for `bytes` of hashes.
pub(crate) fn part(host: &Host, bytes: u64) -> Option<Arc<Part>> {
    if !on() || bytes > BLOCK / 4 {
        let buffer = host.uav_buffer(bytes)?;
        crate::host::name(&buffer, || "title buffer on the card, hashes of its pieces".into());
        return Some(Arc::new(Part { buffer, block: None, at: 0, len: bytes }));
    }
    let len = bytes.next_multiple_of(256);
    let mut pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
    let pool = &mut *pool;
    let frame = crate::frame::current();
    while let Some(&(when, block, at, len)) = pool.back.front()
        && when + LATER < frame
    {
        pool.back.pop_front();
        free(&mut pool.blocks[block].1, at, len);
    }
    for (n, (buffer, runs)) in pool.blocks.iter_mut().enumerate() {
        if let Some(at) = take(runs, len) {
            return Some(Arc::new(Part { buffer: buffer.clone(), block: Some(n), at, len }));
        }
    }
    let buffer = host.uav_buffer(BLOCK)?;
    crate::host::name(&buffer, || "hashes of pieces of title buffers on the card".into());
    let mut runs = vec![(0, BLOCK)];
    let at = take(&mut runs, len)?;
    pool.blocks.push((buffer.clone(), runs));
    Some(Arc::new(Part { buffer, block: Some(pool.blocks.len() - 1), at, len }))
}

fn take(runs: &mut Vec<(u64, u64)>, len: u64) -> Option<u64> {
    let i = runs.iter().position(|r| r.1 >= len)?;
    let (at, all) = runs[i];
    if all == len {
        runs.remove(i);
    } else {
        runs[i] = (at + len, all - len);
    }
    Some(at)
}

fn free(runs: &mut Vec<(u64, u64)>, at: u64, len: u64) {
    let i = runs.partition_point(|r| r.0 < at);
    runs.insert(i, (at, len));
    // Joined with the runs beside it.
    if i + 1 < runs.len() && runs[i].0 + runs[i].1 == runs[i + 1].0 {
        runs[i].1 += runs[i + 1].1;
        runs.remove(i + 1);
    }
    if i > 0 && runs[i - 1].0 + runs[i - 1].1 == runs[i].0 {
        runs[i - 1].1 += runs[i].1;
        runs.remove(i);
    }
}

#[cfg(test)]
mod tests {
    use super::{free, take};

    #[test]
    fn parts_are_taken_and_joined_again() {
        let mut runs = vec![(0, 1024)];
        let (a, b, c) = (take(&mut runs, 256), take(&mut runs, 512), take(&mut runs, 256));
        assert_eq!((a, b, c), (Some(0), Some(256), Some(768)));
        assert_eq!(take(&mut runs, 256), None);
        free(&mut runs, 256, 512);
        free(&mut runs, 0, 256);
        assert_eq!(runs, [(0, 768)]);
        free(&mut runs, 768, 256);
        assert_eq!(runs, [(0, 1024)]);
    }
}
