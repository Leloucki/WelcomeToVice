//! Puts the program's icon and its name in Windows' lists into the exe. The icon is the builder's own file,
//! `assets/icon.ico` (never in the repository: docs/asset-policy.md); without it the exe has none.

use std::path::PathBuf;

const NAME: &str = "Welcome to Vice";

/// A resource as a compiled resource file holds it.
fn resource(to: &mut Vec<u8>, kind: u16, name: u16, data: &[u8]) {
    to.extend((data.len() as u32).to_le_bytes());
    to.extend(32u32.to_le_bytes());
    let flags = if kind == 0 { 0 } else { 0x1010 };
    for v in [0xFFFF, kind, 0xFFFF, name, 0, 0, flags, 0, 0, 0, 0, 0] {
        to.extend(v.to_le_bytes());
    }
    to.extend(data);
    to.resize(to.len().next_multiple_of(4), 0);
}

/// The pictures of an icon file and the group that names them, from 1 on.
fn icon(to: &mut Vec<u8>, file: &[u8]) -> Option<()> {
    let word = |at: usize| Some(u16::from_le_bytes(file.get(at..at + 2)?.try_into().ok()?));
    let long = |at: usize| Some(u32::from_le_bytes(file.get(at..at + 4)?.try_into().ok()?) as usize);
    if word(0)? != 0 || word(2)? != 1 {
        return None;
    }
    let n = word(4)?;
    let mut group = file.get(..6)?.to_vec();
    for i in 0..n {
        let entry = 6 + 16 * usize::from(i);
        let (len, at) = (long(entry + 8)?, long(entry + 12)?);
        resource(to, 3, i + 1, file.get(at..at + len)?);
        group.extend(file.get(entry..entry + 12)?);
        group.extend((i + 1).to_le_bytes());
    }
    resource(to, 14, 1, &group);
    Some(())
}

/// A block of a version resource: its name, its value, the blocks in it.
fn block(name: &str, text: bool, value: &[u8], value_len: usize, inner: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0u8; 6];
    out.extend(name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    out.resize(out.len().next_multiple_of(4), 0);
    out.extend(value);
    for b in inner {
        out.resize(out.len().next_multiple_of(4), 0);
        out.extend(b);
    }
    let head = [out.len() as u16, value_len as u16, u16::from(text)];
    for (i, v) in head.iter().enumerate() {
        out[2 * i..2 * i + 2].copy_from_slice(&v.to_le_bytes());
    }
    out
}

fn version() -> Vec<u8> {
    let number = |v: &str| std::env::var(v).ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    let (major, minor, patch) = (number("CARGO_PKG_VERSION_MAJOR"), number("CARGO_PKG_VERSION_MINOR"), number("CARGO_PKG_VERSION_PATCH"));
    let (high, low) = (major << 16 | minor, patch << 16);
    let fixed: Vec<u8> =
        [0xFEEF_04BD, 0x0001_0000, high, low, high, low, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0].iter().flat_map(|v: &u32| v.to_le_bytes()).collect();
    let text = |name: &str, value: &str| {
        let wide: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        block(name, true, &wide, wide.len() / 2, &[])
    };
    let said = format!("{major}.{minor}.{patch}");
    let names = [
        text("FileDescription", NAME),
        text("ProductName", NAME),
        text("InternalName", "WelcomeToViceGame"),
        text("OriginalFilename", "WelcomeToViceGame.exe"),
        text("LegalCopyright", "GPL-3.0-or-later"),
        text("FileVersion", &said),
        text("ProductVersion", &said),
    ];
    let strings = block("StringFileInfo", true, &[], 0, &[block("041604b0", true, &[], 0, &names)]);
    let language = block("VarFileInfo", true, &[], 0, &[block("Translation", false, &[0x16, 0x04, 0xb0, 0x04], 4, &[])]);
    block("VS_VERSION_INFO", false, &fixed, fixed.len(), &[strings, language])
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let path = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets it")).join("../../assets/icon.ico");
    // (Watched only once it is there: a file that is missing would run this every time.)
    if path.is_file() {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    let mut file = Vec::new();
    // (An empty one says that the file is of 32-bit resources.)
    resource(&mut file, 0, 0, &[]);
    if let Ok(data) = std::fs::read(&path) {
        let mut with = file.clone();
        match icon(&mut with, &data) {
            Some(()) => file = with,
            None => println!("cargo:warning=assets/icon.ico is not an icon file"),
        }
    }
    resource(&mut file, 16, 1, &version());
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR")).join("program.res");
    std::fs::write(&out, file).expect("the resources are written");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}
