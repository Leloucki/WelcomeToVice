//! Settings the in-game menu changes while the title runs: values by the name
//! of the environment variable they stand for (a switch is 1 or 0). Nothing is
//! set until the menu sets it, and asking costs one load until then.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

const MOST: usize = 64;

/// How many are set.
static COUNT: AtomicUsize = AtomicUsize::new(0);
static NAMES: [OnceLock<&'static str>; MOST] = [const { OnceLock::new() }; MOST];
static VALUES: [AtomicU32; MOST] = [const { AtomicU32::new(0) }; MOST];

fn place(name: &str) -> Option<usize> {
    let n = COUNT.load(Ordering::Acquire);
    (0..n.min(MOST)).find(|&i| NAMES[i].get().is_some_and(|k| *k == name))
}

/// The value the menu set for `name`, if it set one.
pub(crate) fn number(name: &str) -> Option<f32> {
    if COUNT.load(Ordering::Relaxed) == 0 {
        return None;
    }
    place(name).map(|i| f32::from_bits(VALUES[i].load(Ordering::Relaxed)))
}

/// [`number`] as a switch.
pub(crate) fn switch(name: &str) -> Option<bool> {
    number(name).map(|v| v != 0.0)
}

/// Sets `name` to `value` (a switch: 1 or 0). Called by the menu's thread only.
pub(crate) fn set(name: &'static str, value: f32) {
    if let Some(i) = place(name) {
        VALUES[i].store(value.to_bits(), Ordering::Relaxed);
        return;
    }
    let n = COUNT.load(Ordering::Acquire);
    if n >= MOST || NAMES[n].set(name).is_err() {
        return;
    }
    VALUES[n].store(value.to_bits(), Ordering::Relaxed);
    COUNT.store(n + 1, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::{number, set, switch};

    #[test]
    fn what_was_set_is_read_back() {
        assert_eq!(number("VICTORY_LIVE_TEST_A"), None);
        set("VICTORY_LIVE_TEST_A", 0.15);
        set("VICTORY_LIVE_TEST_B", 1.0);
        assert_eq!(number("VICTORY_LIVE_TEST_A"), Some(0.15));
        assert_eq!(switch("VICTORY_LIVE_TEST_B"), Some(true));
        set("VICTORY_LIVE_TEST_B", 0.0);
        assert_eq!(switch("VICTORY_LIVE_TEST_B"), Some(false));
        assert_eq!(number("VICTORY_LIVE_TEST_C"), None);
    }
}
