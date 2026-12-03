//! What this PC is and has: the card, memory, tools, running programs.

use std::ffi::OsString;
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Cryptography::*;
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::SystemInformation::*;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

/// `WTV_TESTE_FORA_DA_TELA=1`, for tests made while the player plays: the window opens out of the screen and
/// without the focus, no box asks or tells anything (a question is a no, but the one of uninstalling), and only a
/// launcher that is this very program is opened again. Those it opens inherit it.
pub fn testing() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("WTV_TESTE_FORA_DA_TELA").is_some_and(|v| v == "1"))
}

/// This program's SHA-256 as it was when it started: once an update renamed it, Windows still gives the old path,
/// where the new one is.
pub fn own_sha() -> Option<String> {
    static SUM: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    SUM.get_or_init(|| std::env::current_exe().ok().and_then(|me| sha256(&me).ok())).clone()
}

/// UTC as written by GitHub (`2026-12-02T03:10:00Z`), as the day it was here.
pub fn local_day(iso: &str) -> Option<String> {
    use windows_sys::Win32::System::Time::SystemTimeToTzSpecificLocalTime;
    let n = |from: usize, to: usize| iso.get(from..to)?.parse::<u16>().ok();
    // SAFETY: a plain structure.
    let mut utc: SYSTEMTIME = unsafe { std::mem::zeroed() };
    (utc.wYear, utc.wMonth, utc.wDay) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    (utc.wHour, utc.wMinute) = (n(11, 13).unwrap_or(12), n(14, 16).unwrap_or(0));
    // SAFETY: both are SYSTEMTIMEs; no zone given is this PC's.
    let mut here: SYSTEMTIME = unsafe { std::mem::zeroed() };
    let t = if unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut here) } != 0 { here } else { utc };
    Some(format!("{:02}/{:02}/{:04}", t.wDay, t.wMonth, t.wYear))
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub name: String,
    pub driver: String,
    pub nvidia: bool,
}

/// A string of a key under HKEY_LOCAL_MACHINE.
fn reg(key: &str, name: &str) -> Option<String> {
    let mut data = [0u16; 512];
    let mut size = std::mem::size_of_val(&data) as u32;
    // SAFETY: both names end in zero, and `size` is what `data` holds.
    let got = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            data.as_mut_ptr().cast(),
            &mut size,
        )
    };
    (got == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&data[..(size as usize / 2).saturating_sub(1)]))
}

/// The display driver's card: an NVIDIA one before any other, a PCI one before none.
pub fn card() -> Card {
    let mut best = Card::default();
    let mut rank = 0;
    for n in 0..16 {
        let key = format!(r"SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{n:04}");
        let Some(id) = reg(&key, "MatchingDeviceId") else { continue };
        let id = id.to_lowercase();
        let now = if id.contains("ven_10de") { 3 } else if id.contains("ven_1002") { 2 } else { u32::from(id.starts_with("pci")) };
        if now > rank {
            rank = now;
            best = Card {
                name: reg(&key, "DriverDesc").unwrap_or_default(),
                driver: reg(&key, "DriverVersion").unwrap_or_default(),
                nvidia: now == 3,
            };
        }
    }
    best
}

/// RAM, and RAM with the paging file, in GB.
pub fn memory() -> (f64, f64) {
    // SAFETY: a plain structure; its length is set as the call asks.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: `m` is a MEMORYSTATUSEX of that length.
    unsafe { GlobalMemoryStatusEx(&mut m) };
    let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
    // (Some of the RAM is the hardware's own: 16 GB are there as 15 and a bit.)
    (gb(m.ullTotalPhys).ceil(), gb(m.ullTotalPageFile))
}

/// GB free where `path` is (or will be).
pub fn free_gb(path: &Path) -> Option<f64> {
    let there = path.ancestors().find(|p| p.is_dir())?;
    let mut free = 0u64;
    // SAFETY: the path ends in zero; the other two results are not asked for.
    let got = unsafe {
        GetDiskFreeSpaceExW(wide_path(there).as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut())
    };
    (got != 0).then_some(free as f64 / (1u64 << 30) as f64)
}

/// Which of `names` (lower case, with `.exe`) run now.
pub fn running(names: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    // SAFETY: the snapshot is closed below; `e` has its size set.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return found;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut e);
        while more != 0 {
            let end = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(0);
            let name = String::from_utf16_lossy(&e.szExeFile[..end]).to_lowercase();
            if names.contains(&name.as_str()) && !found.contains(&name) {
                found.push(name);
            }
            more = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    found
}

/// The search path with rustup's folder in front (it is not in it until the next sign-in after an installation).
pub fn search_path() -> OsString {
    let old = std::env::var_os("PATH").unwrap_or_default();
    let Some(home) = std::env::var_os("USERPROFILE") else { return old };
    let cargo = PathBuf::from(home).join(r".cargo\bin");
    let mut all: Vec<PathBuf> = std::env::split_paths(&old).collect();
    if cargo.is_dir() && !all.contains(&cargo) {
        all.push(cargo);
    }
    std::env::join_paths(all).unwrap_or(old)
}

/// A program on the search path.
pub fn which(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&search_path())
        .flat_map(|d| ["exe", "cmd"].map(|x| d.join(name).with_extension(x)))
        .find(|p| p.is_file())
}

/// Whether the MSVC x64 tools are installed.
pub fn msvc() -> bool {
    let Some(base) = std::env::var_os("ProgramFiles(x86)") else { return false };
    let vswhere = PathBuf::from(base).join(r"Microsoft Visual Studio\Installer\vswhere.exe");
    Command::new(vswhere)
        .args(["-latest", "-products", "*", "-requires", "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-property", "installationPath"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .is_ok_and(|o| o.stdout.iter().any(|b| !b.is_ascii_whitespace()))
}

/// A program of Windows itself (curl and tar come with it), never one of the same name elsewhere.
pub fn system(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32").join(name)
}

pub fn file_size(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |m| m.len())
}

/// A file's SHA-256, in hex.
pub fn sha256(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut part = vec![0u8; 1 << 20];
    let mut sum = [0u8; 32];
    let bad = || std::io::Error::other("BCrypt");
    // SAFETY: the hash object is made, fed from `part` and destroyed here; `sum` is as long as a SHA-256.
    unsafe {
        let mut hash: BCRYPT_HASH_HANDLE = std::ptr::null_mut();
        if BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut hash, std::ptr::null_mut(), 0, std::ptr::null(), 0, 0) != 0 {
            return Err(bad());
        }
        let got = loop {
            match file.read(&mut part) {
                Ok(0) => break Ok(()),
                Ok(n) if BCryptHashData(hash, part.as_ptr(), n as u32, 0) == 0 => {}
                Ok(_) => break Err(bad()),
                Err(e) => break Err(e),
            }
        };
        let ended = BCryptFinishHash(hash, sum.as_mut_ptr(), 32, 0);
        BCryptDestroyHash(hash);
        got?;
        if ended != 0 {
            return Err(bad());
        }
    }
    Ok(sum.iter().map(|b| format!("{b:02x}")).collect())
}

fn local_time() -> SYSTEMTIME {
    // SAFETY: a plain structure the call fills.
    unsafe {
        let mut t: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    }
}

/// `20261130_2345`.
pub fn stamp() -> String {
    let t = local_time();
    format!("{:04}{:02}{:02}_{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
}

/// `30/11/2026 23:45`.
pub fn now_text() -> String {
    let t = local_time();
    format!("{:02}/{:02}/{:04} {:02}:{:02}", t.wDay, t.wMonth, t.wYear, t.wHour, t.wMinute)
}

/// Windows' build (22000 and up: Windows 11).
pub fn windows_build() -> u32 {
    reg(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").and_then(|b| b.trim().parse().ok()).unwrap_or(0)
}

/// A program's or library's version, as its properties show it.
pub fn file_version(path: &Path) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW};
    let name = wide_path(path);
    // SAFETY: the block is as long as Windows said; what it points into lies in it.
    unsafe {
        let size = GetFileVersionInfoSizeW(name.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        let mut block = vec![0u8; size as usize];
        if GetFileVersionInfoW(name.as_ptr(), 0, size, block.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let mut info: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut len = 0u32;
        if VerQueryValueW(block.as_ptr().cast(), wide("\\").as_ptr(), &mut info, &mut len) == 0 || info.is_null() {
            return None;
        }
        let f = &*(info as *const VS_FIXEDFILEINFO);
        Some(format!("{}.{}.{}.{}", f.dwFileVersionMS >> 16, f.dwFileVersionMS & 0xFFFF, f.dwFileVersionLS >> 16, f.dwFileVersionLS & 0xFFFF))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_sha256_is_the_known_one() {
        let file = std::env::temp_dir().join(format!("wtv-sha-{}", std::process::id()));
        std::fs::write(&file, "abc").unwrap();
        let got = super::sha256(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(got, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
