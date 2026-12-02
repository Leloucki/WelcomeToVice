//! The `VICTORY_*` settings: a batch file of `set NAME=value` lines (`scripts/ajustes.cmd`, or one of the player's
//! own), and a second one of what the player changed, here or in the title's F1 menu (which writes the same file).

use std::collections::BTreeMap;
use std::path::Path;

/// Where files are is `victory.toml`'s to say, never the settings'.
pub const PATHS: [&str; 5] =
    ["VICTORY_CONFIG", "VICTORY_GAME_DIR", "VICTORY_CACHE_DIR", "VICTORY_DATA_DIR", "VICTORY_MENU_FILE"];
/// Only for NVIDIA cards.
const NVIDIA: [&str; 3] = ["VICTORY_VIEW_BYTES", "VICTORY_DYNAMIC_SLOTS", "VICTORY_LDS_REGIONS"];
/// Nothing without the Streamline SDK.
const STREAMLINE: [&str; 6] = [
    "VICTORY_STREAMLINE",
    "VICTORY_DLSS",
    "VICTORY_DLSS_PRESET",
    "VICTORY_DLSS_NO_COPIES",
    "VICTORY_FRAMEGEN",
    "VICTORY_FRAMEGEN_X",
];
/// What translations are keyed by beside the names in `shader_cache.rs`.
const KEYED: [&str; 7] = [
    "VICTORY_SHADER_OPT",
    "VICTORY_GROUP_SYNC",
    "VICTORY_RDNA_FLOAT",
    "VICTORY_BVH_BUILDER",
    "VICTORY_RT_CORES",
    "VICTORY_VIEW_BYTES",
    "VICTORY_DYNAMIC_SLOTS",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub name: String,
    pub title: String,
    pub group: String,
    pub help: String,
    pub choices: Vec<String>,
    pub value: String,
}

/// `set NAME=value` or `set "NAME=value"`.
fn set_line(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    let rest = line.get(..4).filter(|w| w.eq_ignore_ascii_case("set ")).map(|_| line[4..].trim())?;
    let rest = rest.strip_prefix('"').map_or(rest, |r| r.trim_end_matches('"'));
    let (name, value) = rest.split_once('=')?;
    let name = name.trim();
    (name.starts_with("VICTORY_")
        && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        && !PATHS.contains(&name))
    .then(|| (name.to_owned(), value.trim().to_owned()))
}

fn rem_line(line: &str) -> Option<&str> {
    let line = line.trim();
    line.get(..4).filter(|w| w.eq_ignore_ascii_case("rem ")).map(|_| line[4..].trim())
}

/// The settings of a batch file in its order, with what the `rem` line above each says.
pub fn parse(text: &str) -> Vec<Setting> {
    let mut found: Vec<Setting> = Vec::new();
    let mut group = "Ajustes".to_owned();
    let mut note = String::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        if let Some(rem) = rem_line(line) {
            if let Some(name) = rem.strip_prefix("==").and_then(|r| r.strip_suffix("==")) {
                group = name.trim().to_owned();
                note.clear();
            } else if set_line(rem).is_none() {
                note = rem.to_owned();
            }
            continue;
        }
        if let Some((name, value)) = set_line(line) {
            let mut parts = note.splitn(3, '~').map(str::trim);
            let (title, choices, help) = match (parts.next(), parts.next(), parts.next()) {
                (Some(t), Some(c), Some(h)) => (
                    t.to_owned(),
                    if c.is_empty() { Vec::new() } else { c.split(';').map(|s| s.trim().to_owned()).collect() },
                    if h == "-" { String::new() } else { h.to_owned() },
                ),
                _ => (plain_title(&name), Vec::new(), note.clone()),
            };
            let choices = if choices.is_empty() && (value == "0" || value == "1") && !note.contains('~') {
                vec!["0".to_owned(), "1".to_owned()]
            } else {
                choices
            };
            found.retain(|s| s.name != name);
            found.push(Setting { name, title, group: group.clone(), help, choices, value });
        }
        note.clear();
    }
    found
}

/// `VICTORY_SEND_ASIDE` as `Send aside`.
pub fn plain_title(name: &str) -> String {
    let words = name.trim_start_matches("VICTORY_").replace('_', " ").to_lowercase();
    let mut letters = words.chars();
    letters.next().map(|f| f.to_uppercase().collect::<String>() + letters.as_str()).unwrap_or_default()
}

/// What a file of changes sets.
pub fn changes(text: &str) -> BTreeMap<String, String> {
    text.trim_start_matches('\u{feff}').lines().filter_map(set_line).collect()
}

pub fn read(path: &Path) -> String {
    // (Without the mark Notepad may put in front: the first line would not be read.)
    let text = std::fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text)
}

/// `text` with `name` set to `value`, or with no line of it; every other line as it was.
pub fn changed(text: &str, name: &str, value: Option<&str>) -> String {
    let mut lines: Vec<String> = text
        .lines()
        .filter(|l| set_line(l).is_none_or(|(n, _)| n != name))
        .map(str::to_owned)
        .collect();
    if lines.is_empty() {
        lines.push("rem Mudado no launcher ou no menu F1; vale mais que os ajustes do projeto".to_owned());
    }
    if let Some(value) = value {
        lines.push(format!("set {name}={value}"));
    }
    lines.join("\r\n") + "\r\n"
}

/// What a step is given: the settings, the player's changes over them, without what this PC has no use for.
/// (An empty value is no value, as `set NAME=` in a batch file.)
pub fn effective(
    base: &[Setting],
    over: &BTreeMap<String, String>,
    nvidia: bool,
    streamline: Option<&Path>,
) -> BTreeMap<String, String> {
    let mut all: BTreeMap<String, String> = base.iter().map(|s| (s.name.clone(), s.value.clone())).collect();
    all.extend(over.iter().map(|(n, v)| (n.clone(), v.clone())));
    if !nvidia {
        NVIDIA.iter().for_each(|n| drop(all.remove(*n)));
    }
    let asked = all.get("VICTORY_STREAMLINE").is_some_and(|v| v == "1");
    all.remove("VICTORY_STREAMLINE_DIR");
    match streamline {
        Some(dir) if nvidia && asked => {
            all.insert("VICTORY_STREAMLINE_DIR".into(), dir.display().to_string());
        }
        _ => STREAMLINE.iter().for_each(|n| drop(all.remove(*n))),
    }
    all.retain(|_, v| !v.is_empty());
    all
}

/// The settings translated shaders depend on, as one line.
pub fn shader_key(root: &Path, all: &BTreeMap<String, String>) -> String {
    let source = read(&root.join(r"crates\victory-gpu\src\shader_cache.rs"));
    let mut names: Vec<&str> = source.split('"').filter(|s| s.starts_with("VICTORY_")).collect();
    let names: Vec<String> =
        names.drain(..).map(|s| s.split(['=', ':', ' ']).next().unwrap_or(s).to_owned()).chain(KEYED.map(str::to_owned)).collect();
    let lib = read(&root.join(r"crates\victory-shader\src\lib.rs"));
    let version: String = lib
        .split_once("TRANSLATOR_VERSION: u32 = ")
        .map(|(_, r)| r.chars().take_while(char::is_ascii_digit).collect())
        .unwrap_or_default();
    let mut key = format!("v{version}");
    for (n, v) in all.iter().filter(|(n, _)| names.contains(n)) {
        key += &format!("|{}={v}", &n["VICTORY_".len()..]);
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "@echo off\r\nrem == Imagem ==\r\nrem Ray tracing ~ 0;1 ~ Raios.\r\nset VICTORY_BVH_BUILDER=0\r\n\
        rem Modelo ~ ;J;K ~ -\r\nset VICTORY_DLSS_PRESET=\r\nrem livre: 14 ms ~ sem forma\r\nset \"VICTORY_CACHE_DIR=C:\\x\"\r\n\
        rem set VICTORY_SEND_CHANGED=1\r\nrem nota\r\nset VICTORY_THIN=1\r\nset VICTORY_STREAMLINE=1\r\nset VICTORY_DLSS=1\r\n";

    #[test]
    fn reads_settings_and_their_notes() {
        let all = parse(TEXT);
        let names: Vec<&str> = all.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["VICTORY_BVH_BUILDER", "VICTORY_DLSS_PRESET", "VICTORY_THIN", "VICTORY_STREAMLINE", "VICTORY_DLSS"]);
        assert_eq!((all[0].title.as_str(), all[0].group.as_str(), all[0].help.as_str()), ("Ray tracing", "Imagem", "Raios."));
        assert_eq!(all[0].choices, ["0", "1"]);
        assert_eq!((all[1].choices.as_slice(), all[1].help.as_str()), (["".to_owned(), "J".into(), "K".into()].as_slice(), ""));
        assert_eq!((all[2].title.as_str(), all[2].help.as_str()), ("Thin", "nota"));
    }

    #[test]
    fn a_change_keeps_the_other_lines() {
        let a = changed("rem x\r\nset VICTORY_A=1\r\nset VICTORY_AB=2\r\n", "VICTORY_A", Some("3"));
        assert_eq!(a, "rem x\r\nset VICTORY_AB=2\r\nset VICTORY_A=3\r\n");
        assert_eq!(changed(&a, "VICTORY_A", None), "rem x\r\nset VICTORY_AB=2\r\n");
        assert_eq!(changes(&a).len(), 2);
    }

    #[test]
    fn what_this_pc_cannot_use_is_left_out() {
        let base = parse(TEXT);
        let over = changes("set VICTORY_BVH_BUILDER=1\r\nset VICTORY_LDS_REGIONS=1\r\n");
        let without = effective(&base, &over, false, None);
        assert_eq!(without.keys().collect::<Vec<_>>(), ["VICTORY_BVH_BUILDER", "VICTORY_THIN"]);
        assert_eq!(without["VICTORY_BVH_BUILDER"], "1");
        let with = effective(&base, &over, true, Some(Path::new("S")));
        assert!(with.contains_key("VICTORY_LDS_REGIONS") && with["VICTORY_STREAMLINE_DIR"] == "S" && with["VICTORY_DLSS"] == "1");
    }
}
