//! Diagnostics (`VICTORY_CARD_CENSUS=1`): the card's memory the layer's own
//! objects hold now, by the place that made them. Each object carries a
//! small object of ours in its private data, which the runtime releases when
//! the object goes: the bytes are counted down then, so what is listed is
//! what is alive. Set against what the system counts for the process, the
//! difference is the driver's (programs, command memory, the runtime's and
//! other libraries' objects).

use core::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

/// Objects and bytes alive, by label.
static ALIVE: Mutex<Vec<(String, i64, i64)>> = Mutex::new(Vec::new());

/// Whether objects are counted.
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_CARD_CENSUS").is_some_and(|v| v == "1"))
}

#[repr(C)]
struct Note {
    methods: &'static [*const (); 3],
    references: AtomicU32,
    label: usize,
    bytes: u64,
}

struct Methods([*const (); 3]);
// SAFETY: function addresses only.
unsafe impl Sync for Methods {}

static NOTE: Methods = Methods([query as *const (), add_ref as *const (), release as *const ()]);

unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    // SAFETY: COM's arguments.
    unsafe {
        if out.is_null() {
            return HRESULT(0x8000_4003_u32 as i32);
        }
        if iid.as_ref().is_some_and(|iid| *iid == IUnknown::IID) {
            add_ref(this);
            *out = this;
            return HRESULT(0);
        }
        *out = std::ptr::null_mut();
    }
    HRESULT(0x8000_4002_u32 as i32)
}

unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
    // SAFETY: one of ours, alive while a reference to it is.
    unsafe { (*this.cast::<Note>()).references.fetch_add(1, Ordering::Relaxed) + 1 }
}

unsafe extern "system" fn release(this: *mut c_void) -> u32 {
    // SAFETY: as above; the last reference frees the box it was made as.
    unsafe {
        let left = (*this.cast::<Note>()).references.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            let gone = Box::from_raw(this.cast::<Note>());
            let mut alive = ALIVE.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(e) = alive.get_mut(gone.label) {
                e.1 -= 1;
                e.2 -= gone.bytes as i64;
            }
        }
        left
    }
}

/// Counts `object`, which holds `bytes` of the card's memory, under `label`
/// until it goes.
pub(crate) fn note(object: &ID3D12Object, label: impl FnOnce() -> String, bytes: u64) {
    if !on() {
        return;
    }
    const KEY: GUID = GUID::from_u128(0x2b1f0a57_7d0e_4f0c_8a51_6f5a0f4c1d90);
    let label = label();
    let at = {
        let mut alive = ALIVE.lock().unwrap_or_else(|e| e.into_inner());
        let at = alive.iter().position(|e| e.0 == label).unwrap_or_else(|| {
            alive.push((label, 0, 0));
            alive.len() - 1
        });
        alive[at].1 += 1;
        alive[at].2 += bytes as i64;
        at
    };
    let made = Box::into_raw(Box::new(Note { methods: &NOTE.0, references: AtomicU32::new(1), label: at, bytes }));
    // SAFETY: a COM object of ours with one reference, which this takes and
    // drops at the end; the object takes its own.
    unsafe {
        let ours = IUnknown::from_raw(made.cast());
        let _ = object.SetPrivateDataInterface(&KEY, &ours);
    }
}

/// [`note`] of a committed resource: the bytes the host says it takes.
pub(crate) fn resource(device: &ID3D12Device, made: &ID3D12Resource, label: impl FnOnce() -> String) {
    if !on() {
        return;
    }
    // SAFETY: plain queries of a live resource.
    let bytes = unsafe { device.GetResourceAllocationInfo(0, &[made.GetDesc()]).SizeInBytes };
    note(made, label, if bytes == u64::MAX { 0 } else { bytes });
}

/// Pipelines used for the first time since the trace last looked.
static FIRSTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A pipeline is used for the first time ([`trace`]).
pub(crate) fn first_use(name: &str) {
    if tracing() {
        FIRSTS.lock().unwrap_or_else(|e| e.into_inner()).push(name.to_owned());
    }
}

/// Whether [`trace`] runs.
pub(crate) fn tracing() -> bool {
    TRACING.load(Ordering::Relaxed)
}

static TRACING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `VICTORY_VRAM_TRACE=1` (with the census): every 20 ms what the system counts
/// as ours on the card less what the census holds; each time that is 24 MB
/// more or less, a line, with the pipelines used for the first time since the
/// one before.
pub(crate) fn trace() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if !on() || !std::env::var_os("VICTORY_VRAM_TRACE").is_some_and(|v| v == "1") {
            return;
        }
        TRACING.store(true, Ordering::Relaxed);
        let _ = std::thread::Builder::new().name("victory-vram-trace".into()).spawn(|| {
            let mut last = 0i64;
            let mut all = 0usize;
            loop {
                std::thread::sleep(std::time::Duration::from_millis(20));
                let Some([_, used, ..]) = crate::host::host().and_then(|h| h.video_memory()) else { continue };
                let held: i64 = ALIVE.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|e| e.2).sum();
                let without = used as i64 - held;
                if (without - last).abs() < 24 << 20 {
                    continue;
                }
                let firsts = std::mem::take(&mut *FIRSTS.lock().unwrap_or_else(|e| e.into_inner()));
                all += firsts.len();
                let names: Vec<&str> = firsts.iter().rev().take(40).map(String::as_str).collect();
                tracing::info!(
                    "card trace: {} MB without an owner ({:+} MB), {} MB in use; {} pipelines used so far, {} of them since the last line; the last: {}",
                    without >> 20,
                    (without - last) >> 20,
                    used >> 20,
                    all,
                    firsts.len(),
                    names.join(" ")
                );
                last = without;
            }
        });
    });
}

/// What the system counts as ours on the card less what the census holds.
fn without_owner() -> Option<i64> {
    let [_, used, ..] = crate::host::host().and_then(|h| h.video_memory())?;
    let held: i64 = ALIVE.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|e| e.2).sum();
    Some(used as i64 - held)
}

/// Whether compute pipelines are probed ([`probe`]).
pub(crate) fn probes() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| on() && std::env::var_os("VICTORY_SCRATCH_PROBE").is_some_and(|v| v == "1"))
}

/// What [`probe`] sends its lists with.
struct Machine {
    queue: ID3D12CommandQueue,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    fence: ID3D12Fence,
    value: u64,
    zero: ID3D12Resource,
}

// SAFETY: free-threaded D3D12 objects, used under the lock.
unsafe impl Send for Machine {}

fn machine(device: &ID3D12Device) -> windows::core::Result<Machine> {
    // SAFETY: plain creations.
    unsafe {
        let queue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })?;
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
        let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None::<&ID3D12PipelineState>)?;
        list.Close()?;
        let fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: 256,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut zero: Option<ID3D12Resource> = None;
        device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_PREDICATION, None, &mut zero)?;
        let zero = zero.ok_or_else(windows::core::Error::empty)?;
        Ok(Machine { queue, allocator, list, fence, value: 0, zero })
    }
}

/// `VICTORY_SCRATCH_PROBE=1` (with the census): what the driver takes of the
/// card's memory for the local variables and spilled registers of compute
/// pipeline `name`, beyond what it has for those before it: a list with one
/// dispatch, which the card skips, goes to a queue of its own.
pub(crate) fn probe(name: &str, pso: &ID3D12PipelineState, root: &ID3D12RootSignature) {
    static MACHINE: Mutex<Option<Machine>> = Mutex::new(None);
    static DONE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let Some(host) = crate::host::host() else { return };
    let mut kept = MACHINE.lock().unwrap_or_else(|e| e.into_inner());
    if kept.is_none() {
        *kept = machine(&host.device).ok();
    }
    let Some(m) = kept.as_mut() else { return };
    let Some(before) = without_owner() else { return };
    // SAFETY: live objects; the dispatch is skipped (the predicate's buffer
    // is zeros), so nothing it would read need be set.
    let sent = unsafe {
        (|| -> windows::core::Result<()> {
            m.allocator.Reset()?;
            m.list.Reset(&m.allocator, None::<&ID3D12PipelineState>)?;
            m.list.SetComputeRootSignature(root);
            m.list.SetPipelineState(pso);
            m.list.SetPredication(&m.zero, 0, D3D12_PREDICATION_OP_EQUAL_ZERO);
            m.list.Dispatch(1, 1, 1);
            m.list.Close()?;
            m.queue.ExecuteCommandLists(&[Some(m.list.cast()?)]);
            m.value += 1;
            m.queue.Signal(&m.fence, m.value)?;
            m.fence.SetEventOnCompletion(m.value, windows::Win32::Foundation::HANDLE::default())?;
            Ok(())
        })()
    };
    let n = DONE.fetch_add(1, Ordering::Relaxed) + 1;
    let after = without_owner().unwrap_or(before);
    if sent.is_err() || after - before >= 4 << 20 || n.is_power_of_two() {
        tracing::info!("card probe {n}: {name}: {:+} MB without an owner, {} MB now; {sent:?}", (after - before) >> 20, after >> 20);
    }
}

/// What is alive, the most bytes first.
pub(crate) fn line() -> Option<String> {
    if !on() {
        return None;
    }
    let alive = ALIVE.lock().unwrap_or_else(|e| e.into_inner());
    let mut all: Vec<_> = alive.iter().filter(|e| e.1 != 0).collect();
    all.sort_by_key(|e| std::cmp::Reverse(e.2));
    let total: i64 = all.iter().map(|e| e.2).sum();
    let parts: Vec<String> = all.iter().take(24).map(|(label, n, bytes)| format!("{label} {n}x {} MB", bytes >> 20)).collect();
    Some(format!(
        "card census: {} MB in {} objects alive: {}",
        total >> 20,
        all.iter().map(|e| e.1).sum::<i64>(),
        parts.join("; ")
    ))
}
