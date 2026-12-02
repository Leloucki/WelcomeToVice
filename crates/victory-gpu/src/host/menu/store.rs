//! What the menu keeps: `VICTORY_MENU_FILE`, a batch file of `set NAME=value`
//! lines the launcher calls after its own settings. A change is written a
//! moment after it is made, over the line of that name; every other line
//! stays as it was. Beside it: the profiles, copies of it by number
//! (`perfil1.cmd` ..).

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long after the last change the file is written.
const AFTER: Duration = Duration::from_millis(700);
/// How long it is said that it was.
const SAID: Duration = Duration::from_secs(3);

struct Kept {
    changed: Vec<(String, String)>,
    since: Option<Instant>,
    said: Option<(Instant, bool)>,
    /// A profile was put in the file's place: the next start has it.
    profile: bool,
}

static KEPT: Mutex<Kept> = Mutex::new(Kept { changed: Vec::new(), since: None, said: None, profile: false });

fn kept() -> std::sync::MutexGuard<'static, Kept> {
    KEPT.lock().unwrap_or_else(|e| e.into_inner())
}

fn file() -> Option<PathBuf> {
    std::env::var_os("VICTORY_MENU_FILE").filter(|f| !f.is_empty()).map(PathBuf::from)
}

/// `name` is `value` from the next start on.
pub(super) fn put(name: &str, value: impl Into<String>) {
    let mut k = kept();
    let value = value.into();
    match k.changed.iter_mut().find(|(n, _)| n == name) {
        Some(old) => old.1 = value,
        None => k.changed.push((name.to_string(), value)),
    }
    k.since = Some(Instant::now());
}

/// Writes what changed once nothing did for a moment; whether what is said
/// about it changed.
pub(super) fn tick() -> bool {
    let due = kept().since.is_some_and(|at| at.elapsed() >= AFTER);
    if due {
        flush();
        return true;
    }
    let mut k = kept();
    let old = k.said.is_some_and(|(at, _)| at.elapsed() >= SAID);
    if old {
        k.said = None;
    }
    old
}

/// Writes what changed now.
pub(super) fn flush() -> bool {
    let mut k = kept();
    k.since = None;
    if k.changed.is_empty() {
        return true;
    }
    let Some(file) = file() else {
        k.said = Some((Instant::now(), false));
        return false;
    };
    let before = std::fs::read_to_string(&file).unwrap_or_default();
    let done = std::fs::write(&file, rewritten(&before, &k.changed));
    match &done {
        Ok(()) => {
            tracing::info!(file = %file.display(), changed = k.changed.len(), "the settings menu: saved");
            k.changed.clear();
        }
        Err(e) => tracing::warn!(error = %e, "the settings menu: not saved"),
    }
    k.said = Some((Instant::now(), done.is_ok()));
    done.is_ok()
}

/// What is said of the last writing for a while: whether it went well.
pub(super) fn said() -> Option<bool> {
    kept().said.filter(|(at, _)| at.elapsed() < SAID).map(|(_, well)| well)
}

/// The name and value of a `set NAME=value` line (quoted or not).
fn set_line(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    let rest = line.get(..4).filter(|w| w.eq_ignore_ascii_case("set ")).map(|_| line[4..].trim())?;
    let rest = rest.strip_prefix('"').map_or(rest, |r| r.trim_end_matches('"'));
    let (name, value) = rest.split_once('=')?;
    Some((name.trim(), value.trim()))
}

/// `before` with the lines of `ours` in place of those of the same names.
fn rewritten(before: &str, ours: &[(String, String)]) -> String {
    const SAVED: &str = "rem Salvo pelo menu do Welcome to Vice; aplicado depois do config.cmd";
    let mut lines: Vec<String> = before
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter(|l| set_line(l).is_none_or(|(n, _)| !ours.iter().any(|(o, _)| o == n)))
        .map(|l| if l.starts_with("rem Salvo pelo menu do ") { SAVED.into() } else { l.to_string() })
        .collect();
    if lines.is_empty() {
        lines.push(SAVED.into());
    }
    lines.extend(ours.iter().map(|(n, v)| format!("set {n}={v}")));
    lines.join("\r\n") + "\r\n"
}

/// What the file sets, for a start of our own: an empty value is none.
pub(super) fn environment() -> Vec<(String, String)> {
    let text = file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    text.lines()
        .filter_map(set_line)
        .filter(|(n, _)| n.starts_with("VICTORY_") && *n != "VICTORY_MENU_FILE")
        .map(|(n, v)| (n.to_string(), v.to_string()))
        .collect()
}

fn profile(i: usize) -> Option<PathBuf> {
    file().map(|f| f.with_file_name(format!("perfil{}.cmd", i + 1)))
}

pub(super) fn filled(i: usize) -> bool {
    profile(i).is_some_and(|f| f.is_file())
}

/// Keeps the settings as they are as profile `i`; what to say about it.
pub(super) fn keep(i: usize) -> String {
    let (Some(from), Some(to)) = (file(), profile(i)) else {
        return "Sem arquivo do menu (VICTORY_MENU_FILE).".into();
    };
    flush();
    match std::fs::copy(&from, &to) {
        Ok(_) => "Perfil guardado.".into(),
        Err(_) if !from.is_file() => "Ainda não há mudanças para guardar.".into(),
        Err(_) => "Não consegui guardar o perfil.".into(),
    }
}

/// Has the next start take profile `i`; what to say about it.
pub(super) fn take(i: usize) -> String {
    let (Some(to), Some(from)) = (file(), profile(i)) else {
        return "Sem arquivo do menu (VICTORY_MENU_FILE).".into();
    };
    let mut k = kept();
    (k.changed, k.since) = (Vec::new(), None);
    match std::fs::copy(&from, &to) {
        Ok(_) => {
            k.profile = true;
            "Perfil escolhido. Vale ao reabrir o jogo.".into()
        }
        Err(_) => "Não consegui usar o perfil.".into(),
    }
}

/// Whether a profile waits for the next start.
pub(super) fn profile_waits() -> bool {
    kept().profile
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A change goes over its own line; others stay, in their order.
    #[test]
    fn a_change_goes_over_its_line() {
        let ours = |list: &[(&str, &str)]| list.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect::<Vec<_>>();
        let before = "rem Mudado no launcher\r\nset VICTORY_A=1\r\nset \"VICTORY_AB=2\"\r\nSET VICTORY_C=\r\n\r\n";
        let after = rewritten(before, &ours(&[("VICTORY_A", "3"), ("VICTORY_D", "x,y")]));
        assert_eq!(after, "rem Mudado no launcher\r\nset \"VICTORY_AB=2\"\r\nSET VICTORY_C=\r\nset VICTORY_A=3\r\nset VICTORY_D=x,y\r\n");
        let first = rewritten("", &ours(&[("VICTORY_A", "1")]));
        assert!(first.starts_with("rem Salvo") && first.ends_with("set VICTORY_A=1\r\n"), "{first}");
        assert_eq!(set_line("set \"VICTORY_AB=2\""), Some(("VICTORY_AB", "2")));
        assert_eq!(set_line("SET VICTORY_C="), Some(("VICTORY_C", "")));
        assert_eq!(set_line("rem set VICTORY_C=1"), None);
        assert_eq!(set_line("se"), None);
    }
}
