//! The process's heap: the system's, or mimalloc with `VICTORY_MIMALLOC=1`.
//!
//! In the world the submitting thread spent 7-8 % of its time in the
//! system's heap (`RtlReAllocateHeap` 3.5-4.3 %, `RtlAllocateHeap` and frees
//! ~3.4 %; runs SF1, RT1, AL1), spread over dozens of places that allocate;
//! sizing the hottest vectors up front changed nothing (run AL1).
//!
//! Which heap is chosen once, at the first allocation, from the process's
//! environment read without allocating, and never changes: every block is
//! freed by the heap that made it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

/// 0: not chosen yet; 1: the system's; 2: mimalloc.
static CHOSEN: AtomicU8 = AtomicU8::new(0);

/// Whether mimalloc is the heap.
#[inline]
fn mimalloc() -> bool {
    match CHOSEN.load(Relaxed) {
        1 => false,
        2 => true,
        _ => choose(),
    }
}

#[cold]
fn choose() -> bool {
    use windows_sys::Win32::System::Environment::GetEnvironmentVariableW;
    // "VICTORY_MIMALLOC", NUL-terminated, without allocating.
    const NAME: [u16; 17] = {
        let text = b"VICTORY_MIMALLOC\0";
        let mut out = [0u16; 17];
        let mut i = 0;
        while i < text.len() {
            out[i] = text[i] as u16;
            i += 1;
        }
        out
    };
    let mut value = [0u16; 4];
    // SAFETY: a NUL-terminated name and a buffer of the length given.
    let n = unsafe { GetEnvironmentVariableW(NAME.as_ptr(), value.as_mut_ptr(), value.len() as u32) };
    let yes = n == 1 && value[0] == u16::from(b'1');
    // (Two threads that race here read the same environment.)
    let chosen = if yes { 2 } else { 1 };
    match CHOSEN.compare_exchange(0, chosen, Relaxed, Relaxed) {
        Ok(_) => yes,
        Err(was) => was == 2,
    }
}

/// For the frame line: which heap the process runs on.
#[allow(dead_code)]
pub(crate) fn name() -> &'static str {
    if mimalloc() { "mimalloc (VICTORY_MIMALLOC=1)" } else { "the system's" }
}

/// [`GlobalAlloc::alloc`] on the chosen heap.
///
/// # Safety
/// As [`GlobalAlloc::alloc`].
#[inline]
pub(crate) unsafe fn alloc(layout: Layout) -> *mut u8 {
    // SAFETY: the caller's contract, passed on.
    unsafe { if mimalloc() { mimalloc::MiMalloc.alloc(layout) } else { System.alloc(layout) } }
}

/// [`GlobalAlloc::alloc_zeroed`] on the chosen heap.
///
/// # Safety
/// As [`GlobalAlloc::alloc_zeroed`].
#[inline]
pub(crate) unsafe fn alloc_zeroed(layout: Layout) -> *mut u8 {
    // SAFETY: the caller's contract, passed on.
    unsafe { if mimalloc() { mimalloc::MiMalloc.alloc_zeroed(layout) } else { System.alloc_zeroed(layout) } }
}

/// [`GlobalAlloc::dealloc`] on the chosen heap.
///
/// # Safety
/// As [`GlobalAlloc::dealloc`]; `at` was made by this heap.
#[inline]
pub(crate) unsafe fn dealloc(at: *mut u8, layout: Layout) {
    // SAFETY: the caller's contract, passed on.
    unsafe { if mimalloc() { mimalloc::MiMalloc.dealloc(at, layout) } else { System.dealloc(at, layout) } }
}

/// [`GlobalAlloc::realloc`] on the chosen heap.
///
/// # Safety
/// As [`GlobalAlloc::realloc`]; `at` was made by this heap.
#[inline]
pub(crate) unsafe fn realloc(at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
    // SAFETY: the caller's contract, passed on.
    unsafe { if mimalloc() { mimalloc::MiMalloc.realloc(at, layout, size) } else { System.realloc(at, layout, size) } }
}

/// The chosen heap as the global allocator, in builds without the counting
/// one of diagnostics builds (`crate::copystat`), which goes to it too.
#[cfg(not(feature = "diagnostics"))]
struct Switch;

// SAFETY: every call goes to one heap, chosen once.
#[cfg(not(feature = "diagnostics"))]
unsafe impl GlobalAlloc for Switch {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract, passed on.
        unsafe { alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract, passed on.
        unsafe { alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract, passed on.
        unsafe { dealloc(at, layout) }
    }

    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: the caller's contract, passed on.
        unsafe { realloc(at, layout, size) }
    }
}

#[cfg(not(feature = "diagnostics"))]
#[global_allocator]
static HEAP: Switch = Switch;

#[cfg(test)]
mod tests {
    /// Blocks made, grown and freed on the chosen heap keep their bytes.
    #[test]
    fn the_chosen_heap_keeps_what_is_written() {
        let mut v: Vec<u64> = Vec::new();
        for i in 0..100_000u64 {
            v.push(i * 3);
        }
        v.shrink_to_fit();
        assert!(v.iter().enumerate().all(|(i, &x)| x == i as u64 * 3));
        let boxed = vec![7u8; 1 << 20].into_boxed_slice();
        assert!(boxed.iter().all(|&b| b == 7));
        assert!(!super::name().is_empty());
    }
}
