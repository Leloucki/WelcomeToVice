//! D3D12.X on host D3D12.
//!
//! D3D12.X records commands from code inlined into the title, which writes
//! packets into the command list while its put pointer is below a limit and
//! calls the list's method otherwise. Our lists keep the limits at zero, so
//! every command arrives here as a call, to be run on host D3D12. The
//! title's GPU addresses are CPU addresses (console memory is unified).
//!
//! [`device`] is the device object titles create, [`dxgi`] its adapter side,
//! [`resource`] heaps and resources, [`fence`] fences, [`queue`] command
//! queues, [`list`] command allocators and lists, [`descriptor`]
//! descriptor heaps, [`root`] root signatures, [`query`] query heaps,
//! [`signature`] command signatures, [`pipeline`] pipeline states,
//! [`frame`] frame pacing, [`object`] what all console graphics objects
//! share, [`console`] which console model the title sees. Planned:
//! `present` (swap chain).

#[cfg(windows)]
mod ambient;
#[cfg(windows)]
mod voxlight;
pub(crate) mod live;
#[cfg(windows)]
mod lightprobe;
#[cfg(windows)]
mod texlate;
#[cfg(windows)]
mod texstore;
#[cfg(all(windows, feature = "diagnostics"))]
mod capture;
#[cfg(windows)]
mod compose;
pub mod console;
#[cfg(all(windows, feature = "diagnostics"))]
mod copystat;
#[cfg(all(windows, feature = "diagnostics"))]
mod cullwatch;
#[cfg(windows)]
mod heap;
#[cfg(all(windows, feature = "diagnostics"))]
mod faultbook;
#[cfg(windows)]
mod cores;
pub mod descriptor;
pub mod device;
#[cfg(windows)]
mod draw;
pub mod dxgi;
pub mod fence;
#[cfg(windows)]
pub mod fence_wait;
pub mod frame;
#[cfg(all(windows, feature = "diagnostics"))]
mod book;
#[cfg(windows)]
mod host;
#[cfg(windows)]
mod indirect;
#[cfg(windows)]
mod inplace;
#[cfg(windows)]
mod port;
#[cfg(windows)]
mod presentlog;
#[cfg(windows)]
mod streamline;
/// The title's upscaler calls, for DLSS Frame Generation (`streamline`).
#[cfg(windows)]
pub use streamline::{UpscaleInputs, dlss_replaces_fsr, upscale_dispatch, upscale_seen};

/// The settings menu (F1) is shown: the title gets no keyboard meanwhile.
#[cfg(windows)]
pub fn menu_open() -> bool {
    host::menu::open()
}

/// The pad `slot`'s raw buttons and left stick (as XInput has them), for the
/// settings menu; whether the title's pad must look idle.
#[cfg(windows)]
pub fn menu_pad(slot: usize, buttons: u16, x: i16, y: i16) -> bool {
    host::menu::pad_and_stick(slot, buttons, x, y)
}

/// The mouse's wheel was turned over the title's window; whether the settings
/// menu took it.
#[cfg(windows)]
pub fn menu_wheel(by: i32) -> bool {
    host::menu::wheel(by)
}

/// What the next start's environment is to be, if the settings menu asked for
/// the title to be closed and started again (none: it did not).
#[cfg(windows)]
pub fn menu_reopening() -> Option<Vec<(String, String)>> {
    host::menu::reopening()
}

/// The settings menu has the player take a step (its jumps): the title is
/// given forward on the pad and on the keyboard.
#[cfg(windows)]
pub fn menu_step() -> bool {
    host::menu::step()
}

/// Whether `switch` is on now, if it is one of those `VICTORY_AB` changes.
#[cfg(all(windows, feature = "diagnostics"))]
pub fn ab_on(switch: &str) -> Option<bool> {
    ab::bit(switch).map(ab::on)
}

/// The title was given `count` physical pages of 64 KiB (its streaming pool's
/// size may be set then).
#[cfg(windows)]
pub fn title_pages_made(count: usize) {
    host::streaming::pages_made(count);
}

/// The title's world has been on the screen (many draws a frame for a
/// while): scripted keys of a test may stop there.
#[cfg(windows)]
pub fn in_world() -> bool {
    host::menu::in_world()
}
/// Whether `VICTORY_AB` switches `name` on and off while the title runs, and
/// whether it is on now (diagnostics builds).
#[cfg(windows)]
pub fn ab_names(name: &str) -> bool {
    #[cfg(feature = "diagnostics")]
    return ab::bit(name).is_some();
    #[cfg(not(feature = "diagnostics"))]
    {
        let _ = name;
        false
    }
}

/// `Some(on)` if `VICTORY_AB` names `name`.
#[cfg(windows)]
pub fn ab_pick(name: &str) -> Option<bool> {
    #[cfg(feature = "diagnostics")]
    return ab::pick(name);
    #[cfg(not(feature = "diagnostics"))]
    {
        let _ = name;
        None
    }
}

#[cfg(windows)]
mod port_cbv;
#[cfg(windows)]
pub mod port_descriptors;
#[cfg(windows)]
mod port_journal;
#[cfg(windows)]
mod land;
pub mod list;
pub mod object;
pub mod pipeline;
#[cfg(windows)]
mod picked;
#[cfg(windows)]
mod pool;
#[cfg(all(windows, feature = "diagnostics"))]
mod popwatch;
#[cfg(windows)]
mod primitive;
pub mod query;
pub mod queue;
#[cfg(all(windows, feature = "diagnostics"))]
pub mod replay;
#[cfg(windows)]
mod residency;
pub mod resource;
pub mod root;
#[cfg(windows)]
mod safecopy;
#[cfg(windows)]
mod sampler;
#[cfg(windows)]
pub mod shader_cache;
#[cfg(windows)]
mod memory;
#[cfg(windows)]
mod cardhash;
#[cfg(windows)]
mod rt;
#[cfg(windows)]
mod shadow;
#[cfg(windows)]
mod tiles;
pub mod signature;
mod switch;
#[cfg(all(windows, feature = "diagnostics"))]
mod ab;
#[cfg(windows)]
mod tdr;
#[cfg(windows)]
mod texram;
#[cfg(windows)]
mod texture;
pub mod timeline;
#[cfg(windows)]
pub mod titlewrite;
#[cfg(windows)]
mod upload;
#[cfg(windows)]
mod watch;
#[cfg(all(windows, feature = "diagnostics"))]
mod vram;
#[cfg(all(windows, feature = "diagnostics"))]
mod dose;
#[cfg(windows)]
mod texback;

#[cfg(windows)]
pub use host::on_failure;

/// Whether `switch` is on now, if it is one of those `VICTORY_AB` turns on and
/// off while the title runs (`ab`).
#[cfg(all(windows, feature = "diagnostics"))]
pub fn switched(switch: &str) -> Option<bool> {
    ab::pick(switch)
}

/// What the frame is at (`copystat::phase`), for the sampling profiler.
#[cfg(all(windows, feature = "diagnostics"))]
pub fn frame_phase() -> u32 {
    copystat::phase()
}

/// Frames the title has begun (its frame waits that ended), for logs.
pub fn frames_begun() -> u64 {
    frame::current()
}
#[cfg(windows)]
pub use inplace::{title_memory_freeing, title_memory_section, title_memory_section_gone, title_memory_view, title_memory_window};
#[cfg(windows)]
pub use shadow::title_memory_write_combined;
#[cfg(windows)]
pub use watch::{
    Later, Remapping, kernel_writing, use_later, title_memory_allocated, title_memory_low_watched, title_memory_freed, title_memory_given_up, title_memory_reading, title_memory_remapped,
    title_memory_remapping, title_memory_remapping_now, title_memory_splitting, title_memory_touch, title_memory_unmapping, title_memory_written,
    writing as kernel_will_write,
};
