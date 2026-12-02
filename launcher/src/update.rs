//! Installing and updating: the project's versions on GitHub (only its code: nothing of the title is there),
//! which version a folder has, NVIDIA's newest driver, the tools; and what Windows is told of the installation.
//!
//! A folder installed or updated here keeps in [`MARK`] its version and the files that came with it. An update
//! changes only those: what is not in the list (the player's `victory.toml`, `target`, anything put there by hand)
//! is never touched, and what it changes or takes away of the old is first copied aside.

use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::core::GUID;

use crate::{json, pc};

pub const REPO: &str = "oliedevofc/WelcomeToVice";
/// The version of a folder, and its files.
pub const MARK: &str = ".wtv-versao";
/// The launcher in an installed folder.
pub const EXE: &str = "WelcomeToVice.exe";
/// What a version's launcher may be called among its files.
const ASSETS: [&str; 2] = ["WelcomeToVice-Instalador.exe", "WelcomeToVice.exe"];
pub const DEFAULT_DIR: &str = r"C:\WelcomeToVice";
const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\WelcomeToVice";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Asset {
    pub url: String,
    pub size: u64,
    /// As GitHub gives it ("sha256:…"), without the prefix; empty if not given.
    pub sha256: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Release {
    pub tag: String,
    pub name: String,
    pub date: String,
    pub body: String,
    pub page: String,
    pub launcher: Option<Asset>,
}

/// What a folder has.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Installed {
    pub tag: String,
    pub files: Vec<String>,
}

/// NVIDIA's newest driver for a card.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Driver {
    pub version: String,
    pub date: String,
    pub page: String,
}

/// A page, by Windows' own curl; no name, address or anything of the player's goes with it.
pub fn fetch(url: &str) -> Result<String, String> {
    let out = Command::new(pc::system("curl.exe"))
        .args(["-fsSL", "--proto", "=https", "--max-time", "40", "-H", "User-Agent: WelcomeToVice-launcher"])
        .args(["-H", "Accept: application/vnd.github+json", url])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("o curl não abriu: {e}"))?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr).trim().replace("curl: ", "");
        return Err(if why.is_empty() { "sem resposta".into() } else { why });
    }
    String::from_utf8(out.stdout).map_err(|_| "a resposta não é texto".into())
}

/// The versions, from the project's public feed (GitHub's API allows 60 questions an hour to an address, which
/// many players share: the feed has no such limit).
pub fn releases() -> Result<Vec<Release>, String> {
    let text = fetch(&format!("https://github.com/{REPO}/releases.atom"))?;
    let all = parse_feed(&text);
    if all.is_empty() && !text.contains("<feed") {
        return Err("o GitHub respondeu algo que não entendi".into());
    }
    Ok(all)
}

/// `release` with what the API says of its launcher, when it answers (the size, and the SHA-256 GitHub took).
pub fn with_asset(release: Release) -> Release {
    let Ok(text) = fetch(&format!("https://api.github.com/repos/{REPO}/releases/tags/{}", release.tag)) else { return release };
    let Some(from_api) = json::parse(&text).and_then(|v| release_of(&v)) else { return release };
    match from_api.launcher {
        Some(a) if a.sha256.len() == 64 => Release { launcher: Some(a), ..release },
        _ => release,
    }
}

/// The versions in the feed: each entry's tag, title, day and notes (its HTML as plain lines). The launcher's
/// SHA-256 is read from the notes, where each version writes it.
pub fn parse_feed(xml: &str) -> Vec<Release> {
    xml.split("<entry>")
        .skip(1)
        .filter_map(|e| {
            let tag = between(e, "<id>", "</id>")?.rsplit('/').next()?.to_owned();
            if !safe_tag(&tag) {
                return None;
            }
            let notes = between(e, "<content type=\"html\">", "</content>").map(|h| html_text(&unescape(h))).unwrap_or_default();
            let name = unescape(between(e, "<title>", "</title>").unwrap_or(""));
            let launcher = sha_in(&notes).map(|sum| {
                let file = if notes.contains(ASSETS[0]) { ASSETS[0] } else { ASSETS[1] };
                Asset { url: format!("https://github.com/{REPO}/releases/download/{tag}/{file}"), size: 0, sha256: sum }
            });
            Some(Release {
                name: if name.is_empty() { tag.clone() } else { name },
                date: date(between(e, "<updated>", "</updated>").unwrap_or("")),
                body: notes,
                page: format!("https://github.com/{REPO}/releases/tag/{tag}"),
                launcher,
                tag,
            })
        })
        .collect()
}

/// The first 64 hex digits after "SHA-256" in `text`.
fn sha_in(text: &str) -> Option<String> {
    let at = text.find("SHA-256")?;
    text[at..]
        .split(|c: char| !c.is_ascii_hexdigit())
        .find(|w| w.len() == 64)
        .map(str::to_lowercase)
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&")
}

/// HTML as plain lines: headings marked with `#`, items with `-`.
fn html_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(open) = rest.find('<') {
        out += &rest[..open];
        let Some(close) = rest[open..].find('>') else { break };
        let tag = rest[open + 1..open + close].trim_start_matches('/').to_lowercase();
        let name = tag.split_whitespace().next().unwrap_or("");
        let closing = rest[open + 1..].starts_with('/');
        match (name, closing) {
            ("h1" | "h2" | "h3" | "h4", false) => out += "\n# ",
            ("li", false) => out += "\n- ",
            ("p" | "br" | "ul" | "ol" | "h1" | "h2" | "h3" | "h4" | "li" | "pre", _) => out += "\n",
            _ => {}
        }
        rest = &rest[open + close + 1..];
    }
    out += rest;
    let out = unescape(&out);
    out.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// A tag that can go into an address and a file's name as it is.
fn safe_tag(tag: &str) -> bool {
    !tag.is_empty() && tag.len() < 64 && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// The versions as the API lists them.
#[cfg(test)]
pub fn parse_releases(text: &str) -> Option<Vec<Release>> {
    let all = json::parse(text)?;
    if !matches!(all, json::Value::List(_)) {
        return None;
    }
    Some(all.list().iter().filter_map(release_of).collect())
}

/// A version as the API gives it.
fn release_of(r: &json::Value) -> Option<Release> {
    if r.get("draft").yes() || r.get("prerelease").yes() {
        return None;
    }
    let tag = r.get("tag_name").text();
    if !safe_tag(&tag) {
        return None;
    }
    let assets = r.get("assets").list();
    let launcher = ASSETS.iter().find_map(|name| {
        let a = assets.iter().find(|a| a.get("name").text().eq_ignore_ascii_case(name))?;
        let url = a.get("browser_download_url").text();
        let sum = a.get("digest").text();
        url.starts_with(&format!("https://github.com/{REPO}/releases/download/")).then(|| Asset {
            url,
            size: a.get("size").num() as u64,
            sha256: sum.strip_prefix("sha256:").unwrap_or("").to_lowercase(),
        })
    });
    let name = r.get("name").text();
    Some(Release {
        name: if name.is_empty() { tag.clone() } else { name },
        date: date(&r.get("published_at").text()),
        body: r.get("body").text(),
        page: r.get("html_url").text(),
        launcher,
        tag,
    })
}

/// `2026-12-02T03:10:00Z` as `02/12/2026`, the day it was here.
fn date(iso: &str) -> String {
    pc::local_day(iso).unwrap_or_default()
}

/// The numbers of a tag: `launcher-v0.3.0` is 0.3.0.
pub fn version(tag: &str) -> Vec<u32> {
    let from = tag.find(|c: char| c.is_ascii_digit()).unwrap_or(tag.len());
    tag[from..].split('.').map_while(|p| {
        let digits: String = p.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok()
    })
    .collect()
}

pub fn newer(tag: &str, than: &str) -> bool {
    version(tag) > version(than)
}

pub fn latest(all: &[Release]) -> Option<&Release> {
    all.iter().reduce(|best, r| if newer(&r.tag, &best.tag) { r } else { best })
}

/// The code of a version, as GitHub packs it.
pub fn source_url(tag: &str) -> String {
    format!("https://codeload.github.com/{REPO}/zip/refs/tags/{tag}")
}

/// A path inside a folder, never out of it.
fn safe_rel(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.contains(':')
        && !rel.starts_with(['/', '\\'])
        && rel.split(['/', '\\']).all(|p| !p.is_empty() && p != "." && p != "..")
}

pub fn installed(root: &Path) -> Option<Installed> {
    let text = std::fs::read_to_string(root.join(MARK)).ok()?;
    let mut i = Installed::default();
    for line in text.lines() {
        if let Some(t) = line.strip_prefix("versao=") {
            i.tag = t.trim().to_owned();
        } else if let Some(f) = line.strip_prefix("arquivo=")
            && safe_rel(f)
        {
            i.files.push(f.to_owned());
        }
    }
    (!i.tag.is_empty()).then_some(i)
}

pub fn write_installed(root: &Path, tag: &str, files: &[String]) -> std::io::Result<()> {
    let mut text = format!(
        "# Escrito pelo launcher: a versão desta pasta e os arquivos que vieram com ela.\r\n\
         # As atualizações trocam só estes; o resto (victory.toml, target, o que for seu) fica.\r\nversao={tag}\r\n"
    );
    for f in files {
        text += &format!("arquivo={f}\r\n");
    }
    std::fs::write(root.join(MARK), text)
}

/// The files under `dir`, as `a/b.rs`.
pub fn list_files(dir: &Path) -> Vec<String> {
    fn walk(dir: &Path, rel: &str, out: &mut Vec<String>) {
        let Ok(all) = std::fs::read_dir(dir) else { return };
        for e in all.flatten() {
            let Ok(kind) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            let here = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            if kind.is_dir() {
                walk(&e.path(), &here, out);
            } else if kind.is_file() {
                out.push(here);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, "", &mut out);
    out.sort();
    out
}

fn at(root: &Path, rel: &str) -> PathBuf {
    root.join(rel.replace('/', "\\"))
}

fn same(a: &Path, b: &Path) -> bool {
    pc::file_size(a) == pc::file_size(b) && std::fs::read(a).ok().is_some_and(|x| std::fs::read(b).ok().is_some_and(|y| x == y))
}

/// A copy of `rel` of `root` into `keep`.
fn keep_aside(root: &Path, rel: &str, keep: &Path) -> std::io::Result<()> {
    let to = at(keep, rel);
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::copy(at(root, rel), to).map(drop)
}

/// Empty folders from `rel`'s upwards, not `root` itself.
fn prune(root: &Path, rel: &str) {
    let mut dir = at(root, rel);
    while dir.pop() && dir.starts_with(root) && dir != root {
        if std::fs::remove_dir(&dir).is_err() {
            break;
        }
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Applied {
    pub changed: usize,
    pub removed: usize,
    pub kept: usize,
}

/// The version in `new` into `root`: its files in, those of `old` it no longer has out (without `old`, none
/// go), what is changed or taken away copied first into `keep`. Then `root` says it has `tag`.
pub fn apply(new: &Path, root: &Path, old: Option<&[String]>, keep: &Path, tag: &str) -> std::io::Result<Applied> {
    let files = list_files(new);
    if files.iter().any(|f| f == MARK) {
        return Err(std::io::Error::other("a versão baixada tem um arquivo de versão"));
    }
    let mut done = Applied::default();
    for f in &files {
        let (from, to) = (at(new, f), at(root, f));
        if to.is_file() {
            if same(&from, &to) {
                continue;
            }
            keep_aside(root, f, keep)?;
            done.kept += 1;
        }
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::copy(&from, &to)?;
        done.changed += 1;
    }
    let now: HashSet<&str> = files.iter().map(String::as_str).collect();
    for f in old.unwrap_or_default().iter().filter(|f| safe_rel(f) && !now.contains(f.as_str())) {
        let to = at(root, f);
        if to.is_file() {
            keep_aside(root, f, keep)?;
            done.kept += 1;
            std::fs::remove_file(&to)?;
            done.removed += 1;
            prune(root, f);
        }
    }
    write_installed(root, tag, &files)?;
    Ok(done)
}

/// Why `to` cannot take a new installation, if it cannot.
pub fn cannot_install(to: &Path) -> Option<String> {
    let text = to.to_string_lossy();
    if !to.is_absolute() || text.len() < 4 {
        return Some("Escolha uma pasta (por exemplo C:\\WelcomeToVice).".into());
    }
    if text.contains('\'') {
        return Some("Uma pasta com apóstrofo no nome não serve. Escolha outra.".into());
    }
    if to.join(".victory-root").is_file() {
        return Some(format!("{} já tem o projeto: use \"Já tenho a pasta\".", to.display()));
    }
    if std::fs::read_dir(to).is_ok_and(|mut d| d.next().is_some()) {
        return Some(format!("{} não está vazia. Escolha uma pasta nova ou vazia.", to.display()));
    }
    None
}

/// `new` becomes `to` (a folder that is not there or is empty).
pub fn put_tree(new: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let _ = std::fs::remove_dir(to);
    if std::fs::rename(new, to).is_ok() {
        return Ok(());
    }
    // (Another disk: copied.)
    for f in list_files(new) {
        let target = at(to, &f);
        if let Some(dir) = target.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::copy(at(new, &f), target)?;
    }
    let _ = std::fs::remove_dir_all(new);
    Ok(())
}

/// A line of what was installed and updated, kept.
pub fn note(state: &Path, text: &str) {
    use std::io::Write;
    let _ = std::fs::create_dir_all(state);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(state.join("atualizacoes.log")) {
        let _ = write!(f, "{}  {text}\r\n", pc::now_text());
    }
}

pub fn history(state: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(state.join("atualizacoes.log")).unwrap_or_default();
    text.lines().filter(|l| !l.trim().is_empty()).map(str::to_owned).collect()
}

// --- The card's driver.

/// NVIDIA's number of a driver Windows calls `32.0.16.2124`: 621.24.
pub fn nvidia_version(windows: &str) -> Option<String> {
    let parts: Vec<&str> = windows.trim().split('.').collect();
    if parts.len() != 4 || !parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let digits = format!("{}{:0>4}", parts[2], parts[3]);
    let last = digits.get(digits.len().checked_sub(5)?..)?;
    Some(format!("{}.{}", &last[..3], &last[3..]))
}

fn driver_number(v: &str) -> (u32, u32) {
    let (a, b) = v.split_once('.').unwrap_or((v, "0"));
    (a.trim().parse().unwrap_or(0), b.trim().parse().unwrap_or(0))
}

pub fn newer_driver(new: &str, have: &str) -> bool {
    driver_number(new) > driver_number(have)
}

fn plain_card(name: &str) -> String {
    let lower = name.replace("&amp;", "&").to_lowercase();
    let lower = lower.trim();
    let lower = lower.strip_prefix("nvidia ").unwrap_or(lower);
    lower.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn between<'a>(text: &'a str, from: &str, to: &str) -> Option<&'a str> {
    let rest = &text[text.find(from)? + from.len()..];
    Some(rest[..rest.find(to)?].trim())
}

/// The series and the product NVIDIA lists `card` under, from its list of products.
pub fn nvidia_ids(xml: &str, card: &str) -> Option<(String, String)> {
    let want = plain_card(card);
    xml.split("<LookupValue ").skip(1).find_map(|part| {
        let parent = between(part, "ParentID=\"", "\"")?;
        let name = between(part, "<Name>", "</Name>")?;
        let value = between(part, "<Value>", "</Value>")?;
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        (plain_card(name) == want && digits(parent) && digits(value)).then(|| (parent.to_owned(), value.to_owned()))
    })
}

fn unpercent(text: &str) -> String {
    let b = text.as_bytes();
    let hex = |c: u8| (c as char).to_digit(16);
    let mut out = Vec::with_capacity(b.len());
    let mut n = 0;
    while n < b.len() {
        if b[n] == b'%'
            && n + 2 < b.len()
            && let (Some(hi), Some(lo)) = (hex(b[n + 1]), hex(b[n + 2]))
        {
            out.push((hi * 16 + lo) as u8);
            n += 3;
            continue;
        }
        out.push(b[n]);
        n += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `Tue Dec 01, 2026` as `01/12/2026`.
fn nvidia_date(text: &str) -> String {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let words: Vec<&str> = text.split([' ', ',']).filter(|w| !w.is_empty()).collect();
    let month = words.iter().find_map(|w| MONTHS.iter().position(|m| w.to_lowercase().starts_with(m)));
    let numbers: Vec<&str> = words.iter().copied().filter(|w| w.bytes().all(|b| b.is_ascii_digit())).collect();
    match (month, numbers.as_slice()) {
        (Some(m), [day, year]) => format!("{:0>2}/{:02}/{year}", day, m + 1),
        _ => text.to_owned(),
    }
}

pub fn parse_driver(text: &str) -> Option<Driver> {
    let v = json::parse(text)?;
    let info = v.get("IDS").at(0).get("downloadInfo");
    let version = info.get("Version").text();
    if version.is_empty() || !version.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    let page = unpercent(&info.get("DetailsURL").text());
    let page = if page.starts_with("https://www.nvidia.com/") { page } else { "https://www.nvidia.com/drivers".to_owned() };
    Some(Driver { version, date: nvidia_date(&unpercent(&info.get("ReleaseDateTime").text())), page })
}

/// The newest Game Ready driver (WHQL) NVIDIA has for `card`, asked of NVIDIA's own site. Only numbers of
/// NVIDIA's list go: the card's name is looked up here.
pub fn nvidia_latest(card: &str) -> Result<Driver, String> {
    let xml = fetch("https://www.nvidia.com/Download/API/lookupValueSearch.aspx?TypeID=3")?;
    let (psid, pfid) = nvidia_ids(&xml, card).ok_or_else(|| format!("a NVIDIA não lista \"{card}\""))?;
    let os = if pc::windows_build() >= 22000 { 135 } else { 57 };
    let url = format!(
        "https://gfwsl.geforce.com/services_toolkit/services/com/nvidia/services/AjaxDriverService.php?\
         func=DriverManualLookup&psid={psid}&pfid={pfid}&osID={os}&languageCode=1033&isWHQL=1&dch=1&upCRD=0&sort1=0&numberOfResults=1"
    );
    parse_driver(&fetch(&url)?).ok_or_else(|| "a NVIDIA respondeu algo que não entendi".into())
}

// --- The tools.

/// The Rust the project asks for (`rust-toolchain.toml`).
pub fn toolchain(root: &Path) -> Option<String> {
    let text = std::fs::read_to_string(root.join("rust-toolchain.toml")).ok()?;
    let line = text.lines().find(|l| l.trim_start().starts_with("channel"))?;
    let v = line.split_once('=')?.1.trim().trim_matches('"').to_owned();
    (!v.is_empty() && v.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))).then_some(v)
}

/// Whether rustup has `channel` (none: no rustup).
pub fn has_toolchain(channel: &str) -> Option<bool> {
    let rustup = pc::which("rustup")?;
    let out = Command::new(rustup).args(["toolchain", "list"]).creation_flags(CREATE_NO_WINDOW).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).lines().any(|l| l.trim_start().starts_with(channel)))
}

/// The Build Tools' version, as their installer shows it.
pub fn msvc_version() -> Option<String> {
    let base = std::env::var_os("ProgramFiles(x86)")?;
    let vswhere = PathBuf::from(base).join(r"Microsoft Visual Studio\Installer\vswhere.exe");
    let out = Command::new(vswhere)
        .args(["-latest", "-products", "*", "-requires", "Microsoft.VisualStudio.Component.VC.Tools.x86.x64"])
        .args(["-property", "catalog_productDisplayVersion"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let v = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (!v.is_empty()).then_some(v)
}

// --- What Windows is told.

fn known(id: &GUID) -> Option<PathBuf> {
    let mut path: windows_sys::core::PWSTR = std::ptr::null_mut();
    // SAFETY: the text Windows gives is read up to its zero, then freed.
    unsafe {
        let got = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut path);
        if got != 0 || path.is_null() {
            return None;
        }
        let len = (0..).take_while(|&n| *path.add(n) != 0).count();
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(path, len));
        CoTaskMemFree(path.cast());
        Some(PathBuf::from(text))
    }
}

fn shortcut_places() -> Vec<PathBuf> {
    [known(&FOLDERID_Desktop), known(&FOLDERID_Programs)].into_iter().flatten().map(|d| d.join("WelcomeToVice.lnk")).collect()
}

/// Shortcuts on the desktop and in the Start menu (by Windows' own PowerShell; the paths go as variables).
pub fn shortcuts(exe: &Path) -> Result<(), String> {
    let places = shortcut_places();
    if places.is_empty() {
        return Err("não achei a Área de Trabalho".into());
    }
    let script = "$w = New-Object -ComObject WScript.Shell; foreach ($p in $env:WTV_ATALHOS.Split('|')) { \
                  $s = $w.CreateShortcut($p); $s.TargetPath = $env:WTV_ALVO; $s.WorkingDirectory = $env:WTV_PASTA; \
                  $s.IconLocation = $env:WTV_ALVO + ',0'; $s.Description = 'WelcomeToVice'; $s.Save() }";
    let all: Vec<String> = places.iter().map(|p| p.display().to_string()).collect();
    let status = Command::new(pc::system(r"WindowsPowerShell\v1.0\powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("WTV_ATALHOS", all.join("|"))
        .env("WTV_ALVO", exe)
        .env("WTV_PASTA", exe.parent().unwrap_or(exe))
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err(format!("o PowerShell terminou com {status}")) }
}

pub fn remove_shortcuts() {
    for p in shortcut_places() {
        let _ = std::fs::remove_file(p);
    }
}

/// "Aplicativos instalados" of Windows lists it, for this user only (no administrator).
pub fn register(root: &Path, tag: &str) {
    let exe = root.join(EXE);
    let size_kb = (list_files(root).len() as u32).saturating_mul(16);
    let texts = [
        ("DisplayName", "WelcomeToVice".to_owned()),
        ("DisplayVersion", tag.trim_start_matches(|c: char| !c.is_ascii_digit()).to_owned()),
        ("Publisher", "WelcomeToVice (projeto da comunidade)".to_owned()),
        ("InstallLocation", root.display().to_string()),
        ("DisplayIcon", exe.display().to_string()),
        ("UninstallString", format!("\"{}\" --desinstalar", exe.display())),
        ("URLInfoAbout", format!("https://github.com/{REPO}")),
    ];
    // SAFETY: the key is made, written and closed here; every text ends in zero and its length in bytes is given.
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        let made = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            pc::wide(UNINSTALL).as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            std::ptr::null(),
            &mut key,
            std::ptr::null_mut(),
        );
        if made != ERROR_SUCCESS {
            return;
        }
        for (name, value) in texts {
            let v = pc::wide(&value);
            RegSetValueExW(key, pc::wide(name).as_ptr(), 0, REG_SZ, v.as_ptr().cast(), (v.len() * 2) as u32);
        }
        for (name, value) in [("NoModify", 1u32), ("NoRepair", 1), ("EstimatedSize", size_kb)] {
            RegSetValueExW(key, pc::wide(name).as_ptr(), 0, REG_DWORD, (&raw const value).cast(), 4);
        }
        RegCloseKey(key);
    }
}

pub fn unregister() {
    // SAFETY: the name ends in zero.
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, pc::wide(UNINSTALL).as_ptr()) };
}

/// Takes away what the launcher installed in `root`: the files of its version, the program built (`target`), the
/// launcher. Whatever else is there stays, and with it the folder. Whether the folder went. (The shortcuts and
/// Windows' entry are the caller's: [`remove_shortcuts`], [`unregister`].)
pub fn uninstall(root: &Path) -> Result<bool, String> {
    let Some(have) = installed(root) else { return Err(format!("{} não foi instalada pelo launcher.", root.display())) };
    if root.join(".git").exists() {
        return Err("É uma pasta do git: apague à mão.".into());
    }
    // (The launcher that asked may still be closing.)
    let exe = root.join(EXE);
    for _ in 0..60 {
        match std::fs::remove_file(&exe) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => std::thread::sleep(std::time::Duration::from_millis(500)),
            _ => break,
        }
    }
    for f in &have.files {
        if std::fs::remove_file(at(root, f)).is_ok() {
            prune(root, f);
        }
    }
    let _ = std::fs::remove_dir_all(root.join("target"));
    for name in [MARK, "WelcomeToVice.exe.velho", "WelcomeToVice.exe.novo"] {
        let _ = std::fs::remove_file(root.join(name));
    }
    // Empty folders, deepest first.
    let mut dirs = Vec::new();
    fn all_dirs(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                all_dirs(&e.path(), out);
                out.push(e.path());
            }
        }
    }
    all_dirs(root, &mut dirs);
    for d in dirs {
        let _ = std::fs::remove_dir(d);
    }
    Ok(std::fs::remove_dir(root).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_versions() {
        let text = r#"[
          {"tag_name":"v0.4.0","name":"Instalador","draft":false,"prerelease":false,"published_at":"2026-12-02T12:00:00Z",
           "html_url":"https://github.com/oliedevofc/WelcomeToVice/releases/tag/v0.4.0","body":"Novo",
           "assets":[{"name":"WelcomeToVice-Instalador.exe","size":1000,"digest":"sha256:ABCD",
             "browser_download_url":"https://github.com/oliedevofc/WelcomeToVice/releases/download/v0.4.0/WelcomeToVice-Instalador.exe"}]},
          {"tag_name":"launcher-v0.3.0","name":"","draft":false,"prerelease":false,"published_at":"2026-12-01T22:50:00Z","assets":[]},
          {"tag_name":"v9.0.0","draft":true,"assets":[]},
          {"tag_name":"v0.5.0 \"x","draft":false,"assets":[]}
        ]"#;
        let all = parse_releases(text).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].date, "02/12/2026");
        assert_eq!(all[0].launcher.as_ref().unwrap().sha256, "abcd");
        assert_eq!(all[1].name, "launcher-v0.3.0");
        assert_eq!(all[1].launcher, None);
        assert_eq!(latest(&all).unwrap().tag, "v0.4.0");
        assert_eq!(version("launcher-v0.3.0"), [0, 3, 0]);
        assert_eq!(version("v1.10.2-rc1"), [1, 10, 2]);
        assert!(newer("v0.10.0", "v0.9.9"));
        assert!(!newer("v0.4.0", "v0.4.0"));
    }

    #[test]
    fn reads_the_feed() {
        let xml = r#"<feed><entry>
    <id>tag:github.com,2008:Repository/1478021646/v0.4.0</id>
    <updated>2026-12-02T12:00:00Z</updated>
    <title>Instalador 0.4.0</title>
    <content type="html">&lt;p&gt;Novo &amp;amp; bom.&lt;/p&gt;
&lt;h2&gt;Novidades&lt;/h2&gt;
&lt;ul&gt;
&lt;li&gt;&lt;strong&gt;Instala&lt;/strong&gt; sozinho.&lt;/li&gt;
&lt;/ul&gt;
&lt;p&gt;Launcher: &lt;code&gt;WelcomeToVice-Instalador.exe&lt;/code&gt;, SHA-256 &lt;code&gt;ABCDEF0123456789abcdef0123456789ABCDEF0123456789abcdef0123456789&lt;/code&gt;&lt;/p&gt;</content>
  </entry><entry>
    <id>tag:github.com,2008:Repository/1478021646/launcher-v0.3.0</id>
    <updated>2026-12-02T01:58:17Z</updated>
    <title>Launcher 0.3.0</title>
    <content type="html">&lt;p&gt;Velho&lt;/p&gt;</content>
  </entry></feed>"#;
        let all = parse_feed(xml);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].tag, "v0.4.0");
        assert_eq!(all[0].name, "Instalador 0.4.0");
        assert_eq!(all[0].date, "02/12/2026");
        assert!(all[0].body.starts_with("Novo & bom.\n# Novidades\n- Instala sozinho."), "{}", all[0].body);
        let a = all[0].launcher.as_ref().unwrap();
        assert_eq!(a.sha256, "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789");
        assert_eq!(a.url, "https://github.com/oliedevofc/WelcomeToVice/releases/download/v0.4.0/WelcomeToVice-Instalador.exe");
        assert_eq!(all[1].launcher, None);
        assert_eq!(latest(&all).unwrap().tag, "v0.4.0");
    }

    #[test]
    fn finds_the_card_and_its_driver() {
        let xml = "<LookupValueSearch><LookupValues><LookupValue ParentID=\"1\"><Name>GeForce 8800 GT</Name><Value>258</Value></LookupValue>\n\
                   <LookupValue ParentID=\"131\">\n<Name>NVIDIA GeForce RTX 5070 Ti</Name>\n<Value>1068</Value>\n</LookupValue>\n\
                   <LookupValue ParentID=\"131\">\n<Name>NVIDIA GeForce RTX 5070</Name>\n<Value>1070</Value>\n</LookupValue>";
        assert_eq!(nvidia_ids(xml, "NVIDIA GeForce RTX 5070"), Some(("131".into(), "1070".into())));
        assert_eq!(nvidia_ids(xml, "NVIDIA  GeForce 8800 GT"), Some(("1".into(), "258".into())));
        assert_eq!(nvidia_ids(xml, "NVIDIA GeForce RTX 4090"), None);
        let answer = r#"{"Success":"1","IDS":[{"downloadInfo":{"Version":"621.47","ReleaseDateTime":"Tue Dec 01, 2026",
            "DetailsURL":"https%3A%2F%2Fwww.nvidia.com%2Fen-us%2Fdrivers%2Fdetails%2F288950%2F"}}]}"#;
        let d = parse_driver(answer).unwrap();
        assert_eq!((d.version.as_str(), d.date.as_str()), ("621.47", "01/12/2026"));
        assert_eq!(d.page, "https://www.nvidia.com/en-us/drivers/details/288950/");
        assert_eq!(nvidia_version("32.0.16.2124").as_deref(), Some("621.24"));
        assert_eq!(nvidia_version("32.0.15.8180").as_deref(), Some("581.80"));
        assert_eq!(nvidia_version("32.0.15"), None);
        assert!(newer_driver("621.47", "621.24"));
        assert!(!newer_driver("581.80", "621.24"));
    }

    #[test]
    fn an_update_changes_only_its_own_files() {
        let base = std::env::temp_dir().join(format!("wtv-upd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, new, keep) = (base.join("root"), base.join("new"), base.join("keep"));
        let write = |p: PathBuf, t: &str| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        };
        write(root.join("a.txt"), "old a");
        write(root.join("same.txt"), "same");
        write(root.join(r"gone\x.rs"), "gone");
        write(root.join("victory.toml"), "mine");
        write(new.join("a.txt"), "new a");
        write(new.join("same.txt"), "same");
        write(new.join(r"crates\b.rs"), "b");
        let old = vec!["a.txt".to_owned(), "same.txt".to_owned(), "gone/x.rs".to_owned(), "../fora.txt".to_owned()];
        let done = apply(&new, &root, Some(&old), &keep, "v0.4.0").unwrap();
        assert_eq!(done, Applied { changed: 2, removed: 1, kept: 2 });
        assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "new a");
        assert_eq!(std::fs::read_to_string(keep.join("a.txt")).unwrap(), "old a");
        assert_eq!(std::fs::read_to_string(keep.join(r"gone\x.rs")).unwrap(), "gone");
        assert!(!root.join("gone").exists());
        assert_eq!(std::fs::read_to_string(root.join("victory.toml")).unwrap(), "mine");
        let have = installed(&root).unwrap();
        assert_eq!(have.tag, "v0.4.0");
        assert_eq!(have.files, ["a.txt", "crates/b.rs", "same.txt"]);
        // Taking it away leaves what was the player's.
        std::fs::write(root.join(EXE), "x").unwrap();
        std::fs::create_dir_all(root.join(r"target\diag")).unwrap();
        assert_eq!(uninstall(&root), Ok(false));
        assert_eq!(list_files(&root), ["victory.toml"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn paths_stay_inside() {
        assert!(safe_rel("crates/a/b.rs"));
        for bad in ["", "../x", "a/../../x", "C:/x", "/x", "\\x", "a//b"] {
            assert!(!safe_rel(bad), "{bad}");
        }
        assert!(cannot_install(Path::new("pasta")).is_some());
        assert!(cannot_install(Path::new(r"C:\it's")).is_some());
    }
}
