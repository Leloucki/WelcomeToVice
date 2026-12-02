//! What the numbers on the picture (`menu/hud.rs`; for tests `panel.rs`) show
//! of the PC, read on a thread of its own twice a second, never on the submitting thread, which
//! only stores each frame's time and copies the last reading.
//!
//! - The frames of the last minute: their mean, median and 1% low (1000 over
//!   the 99th percentile of the frames' times, as the test kit counts it).
//! - The PC's processor use (`GetSystemTimes`) and memory
//!   (`GlobalMemoryStatusEx`).
//! - The card's use and temperature, by NVML (`nvml.dll`, which the NVIDIA
//!   driver puts in System32; nothing is installed for it).
//! - The processor's temperature, from MSI Afterburner's shared memory
//!   (`MAHMSharedMemory`) while Afterburner runs with its processor
//!   monitoring on; `None` otherwise (Windows has no plain way to ask).

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// The last reading.
#[derive(Clone, Copy, Default)]
pub(super) struct Reading {
    /// Frames a second over the last minute: mean, median, 1% low.
    pub(super) fps: Option<[f64; 3]>,
    /// The PC's processor in use, percent, and its temperature, degrees C.
    pub(super) cpu: Option<f64>,
    pub(super) cpu_temp: Option<f64>,
    /// The card's.
    pub(super) gpu: Option<f64>,
    pub(super) gpu_temp: Option<f64>,
    /// The PC's memory in use and in all, bytes.
    pub(super) ram: Option<(u64, u64)>,
}

static LAST: Mutex<Reading> = Mutex::new(Reading { fps: None, cpu: None, cpu_temp: None, gpu: None, gpu_temp: None, ram: None });

/// The frames' times (ms, as bits), the last `TIMES` of them.
const TIMES: usize = 8192;
static FRAMES: [AtomicU32; TIMES] = [const { AtomicU32::new(0) }; TIMES];
static COUNT: AtomicU64 = AtomicU64::new(0);

/// A frame took `ms`.
pub(super) fn frame(ms: f64) {
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    FRAMES[(n % TIMES as u64) as usize].store((ms as f32).to_bits(), Ordering::Relaxed);
}

/// The last `most` frames' times, the oldest first.
pub(super) fn recent(most: usize) -> Vec<f32> {
    let n = COUNT.load(Ordering::Relaxed);
    let from = n.saturating_sub(most.min(TIMES) as u64);
    (from..n).map(|i| f32::from_bits(FRAMES[(i % TIMES as u64) as usize].load(Ordering::Relaxed))).collect()
}

/// The last reading; the thread starts with the first call.
pub(super) fn last() -> Reading {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let _ = std::thread::Builder::new().name("victory-sensors".into()).spawn(run);
    });
    *LAST.lock().unwrap_or_else(|e| e.into_inner())
}

fn run() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    // SAFETY: our own thread.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    let nvml = Nvml::load();
    let mut times = None;
    loop {
        let cpu = cpu_busy(&mut times);
        let (gpu, gpu_temp) = nvml.as_ref().map_or((None, None), Nvml::read);
        let reading = Reading { fps: frames(), cpu, cpu_temp: afterburner_cpu_temp(), gpu, gpu_temp, ram: ram() };
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = reading;
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Mean, median and 1% low of the last minute's frames.
fn frames() -> Option<[f64; 3]> {
    let n = COUNT.load(Ordering::Relaxed);
    let mut ms: Vec<f32> = Vec::new();
    let mut sum = 0.0f64;
    for i in (n.saturating_sub(TIMES as u64)..n).rev() {
        let t = f32::from_bits(FRAMES[(i % TIMES as u64) as usize].load(Ordering::Relaxed));
        if !(t > 0.0) {
            continue;
        }
        ms.push(t);
        sum += f64::from(t);
        if sum >= 60_000.0 {
            break;
        }
    }
    if ms.len() < 20 {
        return None;
    }
    let mean = ms.len() as f64 * 1e3 / sum;
    ms.sort_by(f32::total_cmp);
    let median = 1e3 / f64::from(ms[ms.len() / 2]);
    let low = 1e3 / f64::from(ms[(ms.len() * 99 / 100).min(ms.len() - 1)]);
    Some([mean, median, low])
}

/// The PC's processor in use since the last call, percent.
fn cpu_busy(last: &mut Option<(u64, u64)>) -> Option<f64> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: room for the three answers.
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
        return None;
    }
    let t = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    // (Kernel time includes the idle time.)
    let (idle, all) = (t(idle), t(kernel) + t(user));
    let before = last.replace((idle, all))?;
    let (idle, all) = (idle.checked_sub(before.0)?, all.checked_sub(before.1)?);
    (all > 0).then(|| 100.0 * (all.saturating_sub(idle)) as f64 / all as f64)
}

/// The PC's memory in use and in all, bytes.
fn ram() -> Option<(u64, u64)> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: a sized structure.
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return None;
    }
    Some((m.ullTotalPhys.saturating_sub(m.ullAvailPhys), m.ullTotalPhys))
}

/// NVML's calls we use, and the first card.
struct Nvml {
    utilization: unsafe extern "C" fn(usize, *mut [u32; 2]) -> u32,
    temperature: unsafe extern "C" fn(usize, u32, *mut u32) -> u32,
    device: usize,
}

impl Nvml {
    fn load() -> Option<Nvml> {
        use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
        let name: Vec<u16> = "nvml.dll".encode_utf16().chain([0]).collect();
        // SAFETY: a NUL-terminated name; System32 only.
        let module = unsafe { LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if module.is_null() {
            tracing::info!("panel: no nvml.dll in System32, the card's use and temperature are not shown");
            return None;
        }
        // SAFETY: a loaded module and NUL-terminated names.
        let find = |f: &[u8]| unsafe { GetProcAddress(module, f.as_ptr()) }.map(|f| f as usize);
        let (init, handle, utilization, temperature) = (
            find(b"nvmlInit_v2\0")?,
            find(b"nvmlDeviceGetHandleByIndex_v2\0")?,
            find(b"nvmlDeviceGetUtilizationRates\0")?,
            find(b"nvmlDeviceGetTemperature\0")?,
        );
        // SAFETY: NVML's documented signatures (results 0 for success).
        unsafe {
            let init: unsafe extern "C" fn() -> u32 = std::mem::transmute(init);
            let handle: unsafe extern "C" fn(u32, *mut usize) -> u32 = std::mem::transmute(handle);
            let started = init();
            let mut device = 0usize;
            let found = if started == 0 { handle(0, &mut device) } else { started };
            if found != 0 || device == 0 {
                tracing::info!("panel: NVML did not start ({found}), the card's use and temperature are not shown");
                return None;
            }
            Some(Nvml { utilization: std::mem::transmute(utilization), temperature: std::mem::transmute(temperature), device })
        }
    }

    /// The card's use (percent) and temperature (degrees C).
    fn read(&self) -> (Option<f64>, Option<f64>) {
        let (mut rates, mut temp) = ([0u32; 2], 0u32);
        // SAFETY: a device NVML gave, and room for the answers.
        let used = unsafe { (self.utilization)(self.device, &mut rates) } == 0;
        // (0: the card's own sensor.)
        // SAFETY: as above.
        let hot = unsafe { (self.temperature)(self.device, 0, &mut temp) } == 0;
        (used.then_some(f64::from(rates[0])), hot.then_some(f64::from(temp)))
    }
}

/// The processor's temperature from MSI Afterburner's shared memory, if it
/// runs and shows one ("CPU temperature", or the hottest core's).
fn afterburner_cpu_temp() -> Option<f64> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Memory::{
        FILE_MAP_READ, MEMORY_BASIC_INFORMATION, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, VirtualQuery,
    };
    let name: Vec<u16> = "MAHMSharedMemory".encode_utf16().chain([0]).collect();
    // SAFETY: a NUL-terminated name.
    let mapping = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr()) };
    if mapping.is_null() {
        return None;
    }
    // SAFETY: a mapping we opened, read only, all of it.
    let view = unsafe { MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0) };
    let found = (|| {
        let base = view.Value as *const u8;
        if base.is_null() {
            return None;
        }
        let mut info = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: a mapped view; room for the answer.
        if unsafe { VirtualQuery(base.cast(), &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 {
            return None;
        }
        // SAFETY: everything read lies in the view (checked against its size).
        let bytes = unsafe { std::slice::from_raw_parts(base, info.RegionSize) };
        cpu_temp_in(bytes)
    })();
    // SAFETY: the view and the handle are ours.
    unsafe {
        if !view.Value.is_null() {
            UnmapViewOfFile(view);
        }
        CloseHandle(mapping);
    }
    found
}

/// In the bytes of Afterburner's shared memory (its header: signature
/// "MAHM", version, header size, entries, entry size; an entry: five texts
/// of 260 bytes, the source's name first, then its value as a float).
fn cpu_temp_in(bytes: &[u8]) -> Option<f64> {
    const SIGNATURE: u32 = 0x4D41_484D;
    const TEXT: usize = 260;
    let word = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    if word(0)? != SIGNATURE {
        return None;
    }
    let (header, entries, size) = (word(8)? as usize, word(12)? as usize, word(16)? as usize);
    if size < 5 * TEXT + 4 || entries > 4096 {
        return None;
    }
    let mut all = None;
    let mut hottest: Option<f64> = None;
    for i in 0..entries {
        let entry = bytes.get(header + i * size..header + (i + 1) * size)?;
        let name = &entry[..TEXT];
        let name = std::str::from_utf8(&name[..name.iter().position(|&b| b == 0).unwrap_or(TEXT)]).unwrap_or("");
        let value = f64::from(f32::from_le_bytes(entry[5 * TEXT..5 * TEXT + 4].try_into().ok()?));
        if !(0.0..150.0).contains(&value) {
            continue;
        }
        if name == "CPU temperature" {
            all = Some(value);
        } else if name.starts_with("CPU") && name.ends_with("temperature") {
            hottest = Some(hottest.map_or(value, |h| h.max(value)));
        }
    }
    all.or(hottest)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Afterburner's layout: the whole processor's temperature, else the
    /// hottest core's; other sources and empty values are passed over.
    #[test]
    fn afterburner_temperatures() {
        let entry = |name: &str, value: f32| {
            let mut e = vec![0u8; 5 * 260 + 16];
            e[..name.len()].copy_from_slice(name.as_bytes());
            e[1300..1304].copy_from_slice(&value.to_le_bytes());
            e
        };
        let memory = |entries: &[Vec<u8>]| {
            let mut m = Vec::new();
            for w in [0x4D41_484D_u32, 0x0002_0000, 32, entries.len() as u32, entries[0].len() as u32, 0, 0, 0] {
                m.extend(w.to_le_bytes());
            }
            for e in entries {
                m.extend(e);
            }
            m
        };
        let cores = [entry("GPU temperature", 60.0), entry("CPU1 temperature", 51.0), entry("CPU2 temperature", 55.0)];
        assert_eq!(cpu_temp_in(&memory(&cores)), Some(55.0));
        let whole = [entry("CPU2 temperature", 55.0), entry("CPU temperature", 49.0), entry("CPU usage", 30.0)];
        assert_eq!(cpu_temp_in(&memory(&whole)), Some(49.0));
        let none = [entry("CPU temperature", f32::MAX)];
        assert_eq!(cpu_temp_in(&memory(&none)), None);
        let mut dead = memory(&whole);
        dead[0] = 0xAD;
        assert_eq!(cpu_temp_in(&dead), None);
        // Cut short: what is not there is not read.
        assert_eq!(cpu_temp_in(&memory(&whole)[..100]), None);
    }

    #[test]
    fn frames_of_the_last_minute() {
        for _ in 0..1000 {
            frame(50.0);
        }
        for _ in 0..10 {
            frame(200.0);
        }
        let [mean, median, low] = frames().unwrap();
        assert!((median - 20.0).abs() < 0.01, "{median}");
        assert!(mean < 20.0 && mean > 18.0, "{mean}");
        assert!((low - 5.0).abs() < 0.01 || (low - 20.0).abs() < 0.01, "{low}");
    }
}
