//! WelcomeToVice's launcher: one window that builds VIctory, translates the shaders, makes the pipelines, changes the
//! settings and plays. It downloads nothing of the title: the player points at their own copy. What it can install
//! (Rust, the compiler, NVIDIA's SDK) comes from whoever makes it, once the player said yes.
//!
//! `--raiz <folder>` names the project's folder; else it is the one the program lies in.
#![windows_subsystem = "windows"]

mod pc;
mod settings;
mod steps;
mod ui;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Com::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Controls::{EM_SETSEL, WM_MOUSELEAVE};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use settings::Setting;
use steps::{Ctx, Done, Kind, Part, Shared, Step, WM_NEWS, Worker, lock};

/// Posted when the edit field lost the focus.
const WM_EDITED: u32 = WM_APP + 2;
static DONE: Mutex<Option<Done>> = Mutex::new(None);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    Root,
    Game,
    Cache,
    Data,
    Streamline,
    Base,
    Changes,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    Page(usize),
    Run(Step),
    Stop,
    Console,
    /// A setting: its next choice, or its value typed.
    Use(String),
    Turn(String, i32),
    Reset(String),
    Pick(Place),
    Clear(Place),
    Exe,
    Add,
    ResetAll,
    Logs,
    /// A page, or a program of Windows.
    Open(&'static str),
}

/// What the launcher remembers (`launcher.ini`).
#[derive(Clone, Default)]
pub struct Kept {
    root: String,
    exe: String,
    console: String,
    streamline: String,
    base: String,
    changes: String,
    warmed: String,
    shaders: Vec<String>,
}

impl Kept {
    fn read(file: &Path) -> Kept {
        let mut k = Kept { console: "series-s".into(), ..Kept::default() };
        for line in settings::read(file).lines() {
            let Some((name, value)) = line.split_once('=') else { continue };
            let value = value.trim().to_owned();
            match name.trim() {
                "root" => k.root = value,
                "exe" => k.exe = value,
                "console" if value == "series-x" => k.console = value,
                "streamline" => k.streamline = value,
                "base" => k.base = value,
                "changes" => k.changes = value,
                "warmed" => k.warmed = value,
                "shaders" => k.shaders.push(value),
                _ => {}
            }
        }
        k
    }
    fn write(&self, file: &Path) {
        let mut text = String::new();
        for (n, v) in [
            ("root", &self.root),
            ("exe", &self.exe),
            ("console", &self.console),
            ("streamline", &self.streamline),
            ("base", &self.base),
            ("changes", &self.changes),
            ("warmed", &self.warmed),
        ] {
            text += &format!("{n}={v}\r\n");
        }
        for s in self.shaders.iter().rev().take(8).rev() {
            text += &format!("shaders={s}\r\n");
        }
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, text);
    }
}

pub enum Editing {
    Setting(String),
    Add,
}

pub struct App {
    pub hwnd: HWND,
    pub scale: f32,
    pub state_dir: PathBuf,
    pub root: PathBuf,
    pub kept: Kept,
    pub card: pc::Card,
    pub base: Vec<Setting>,
    pub over: BTreeMap<String, String>,
    pub ctx: Ctx,
    pub ready: Ready,
    pub page: usize,
    pub scroll: [f32; ui::PAGES],
    pub hits: Vec<ui::Hit>,
    pub focus: Option<Act>,
    pub hover: Option<Act>,
    pub edit: Option<(HWND, Editing)>,
    pub shared: Arc<Shared>,
    pub fonts: ui::Fonts,
}

/// What is prepared, looked at now and then.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Ready {
    pub project: bool,
    pub configured: bool,
    pub built: bool,
    pub shaders: bool,
    pub known: bool,
    pub warm: bool,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

fn app<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

impl App {
    fn toml(&self, name: &str) -> String {
        let text = settings::read(&self.root.join("victory.toml"));
        for line in text.lines() {
            let Some((n, v)) = line.split_once('=') else { continue };
            if n.trim() != name {
                continue;
            }
            let v = v.trim();
            if let Some(v) = v.strip_prefix('\'').and_then(|v| v.split('\'').next()) {
                return v.to_owned();
            }
            if let Some(v) = v.strip_prefix('"').and_then(|v| v.split('"').next()) {
                return v.replace("\\\\", "\\");
            }
        }
        String::new()
    }

    pub fn base_file(&self) -> PathBuf {
        if self.kept.base.is_empty() { self.root.join(r"scripts\ajustes.cmd") } else { PathBuf::from(&self.kept.base) }
    }
    pub fn changes_file(&self) -> PathBuf {
        if self.kept.changes.is_empty() { self.state_dir.join("mudancas.cmd") } else { PathBuf::from(&self.kept.changes) }
    }
    pub fn place(&self, place: Place) -> PathBuf {
        match place {
            Place::Root => self.root.clone(),
            Place::Game => self.ctx.game.clone(),
            Place::Cache => self.ctx.cache.clone(),
            Place::Data => self.ctx.data.clone(),
            Place::Streamline => PathBuf::from(&self.kept.streamline),
            Place::Base => self.base_file(),
            Place::Changes => self.changes_file(),
        }
    }

    /// Reads everything again: the files may have been changed by the title's own menu or by hand.
    pub fn refresh(&mut self) {
        let before = (self.ready, self.over.clone(), self.base.len(), self.ctx.sdk.clone());
        self.base = settings::parse(&settings::read(&self.base_file()));
        self.over = settings::changes(&settings::read(&self.changes_file()));
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join("victory");
        let or = |v: String, d: PathBuf| if v.is_empty() { d } else { PathBuf::from(v) };
        let game = or(self.toml("game_dir"), PathBuf::new());
        let mut exe = PathBuf::from(&self.kept.exe);
        if !game.as_os_str().is_empty() && !(exe.is_file() && steps::inside(&exe, &game)) {
            let all = steps::find_exes(&game);
            exe = if all.len() == 1 { all[0].clone() } else { PathBuf::new() };
        }
        let sdk = Some(PathBuf::from(&self.kept.streamline)).filter(|p| p.join("sl.interposer.dll").is_file());
        self.ctx = Ctx {
            root: self.root.clone(),
            state_dir: self.state_dir.clone(),
            card: self.card.clone(),
            game,
            cache: or(self.toml("cache_dir"), local.join("cache")),
            data: or(self.toml("data_dir"), local.join("data")),
            exe,
            console: self.kept.console.clone(),
            changes: self.changes_file(),
            base: self.base.clone(),
            over: self.over.clone(),
            sdk,
            all: BTreeMap::new(),
            shaders_done: self.kept.shaders.clone(),
            warmed: self.kept.warmed.clone(),
        };
        self.ctx.settle();
        self.ready = Ready {
            project: self.root.join(".victory-root").is_file(),
            configured: self.ctx.configured(),
            built: self.ctx.victory().is_file(),
            shaders: self.ctx.shaders_ready(),
            known: self.ctx.known(),
            warm: self.ctx.warm_ready(),
        };
        if before != (self.ready, self.over.clone(), self.base.len(), self.ctx.sdk.clone()) {
            self.redraw();
        }
    }
    fn keep(&self) {
        self.kept.write(&self.state_dir.join("launcher.ini"));
    }
    pub fn redraw(&self) {
        // SAFETY: the window is this thread's.
        unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
    }

    /// The value a setting has now, and whether the player changed it.
    pub fn value(&self, name: &str) -> (String, bool) {
        let base = self.base.iter().find(|s| s.name == name).map(|s| s.value.clone());
        match self.over.get(name) {
            Some(v) => (v.clone(), base.as_ref() != Some(v)),
            None => (base.unwrap_or_default(), false),
        }
    }
    fn put(&mut self, name: &str, value: &str) {
        let base = self.base.iter().find(|s| s.name == name).map(|s| s.value.clone());
        self.write_change(name, if base.as_deref() == Some(value) { None } else { Some(value) });
    }
    fn write_change(&mut self, name: &str, value: Option<&str>) {
        let file = self.changes_file();
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let text = settings::changed(&settings::read(&file), name, value);
        if let Err(e) = std::fs::write(&file, text) {
            self.shared.say(Kind::Bad, format!("Não consegui gravar {}: {e}", file.display()));
        }
        self.refresh();
        self.redraw();
    }
    fn turn(&mut self, name: &str, by: i32) {
        let Some(s) = self.base.iter().find(|s| s.name == name) else { return };
        if s.choices.is_empty() {
            return;
        }
        let now = self.value(name).0;
        let at = s.choices.iter().position(|c| *c == now).unwrap_or(0) as i32;
        let next = s.choices[(at + by).rem_euclid(s.choices.len() as i32) as usize].clone();
        self.put(name, &next);
    }
    fn write_toml(&self, game: &Path, cache: &Path, data: &Path) -> std::io::Result<()> {
        let file = self.root.join("victory.toml");
        if file.is_file() {
            std::fs::create_dir_all(&self.state_dir)?;
            std::fs::copy(&file, self.state_dir.join("victory.toml.antes"))?;
        }
        // (Titles for tests named by hand stay.)
        let titles = settings::read(&file)
            .lines()
            .find(|l| l.trim().starts_with("test_titles") && l.contains(']'))
            .unwrap_or("test_titles = []")
            .to_owned();
        let mut text = "# Written by the launcher (victory.example.toml says what each one is).\r\n[paths]\r\n".to_owned();
        for (n, p) in [("game_dir", game), ("cache_dir", cache), ("data_dir", data)] {
            if !p.as_os_str().is_empty() {
                text += &format!("{n} = '{}'\r\n", p.display());
            }
        }
        std::fs::write(file, text + &titles + "\r\n")
    }
}

fn tell(text: &str) {
    let owner = app(|a| a.hwnd).unwrap_or_default();
    // SAFETY: both texts end in zero.
    unsafe { MessageBoxW(owner, pc::wide(text).as_ptr(), pc::wide("WelcomeToVice").as_ptr(), MB_OK | MB_ICONINFORMATION) };
}

fn ask(text: &str) -> bool {
    app(|a| a.shared.clone()).is_some_and(|s| s.ask(text))
}

/// The folder picker.
fn pick_folder(title: &str) -> Option<PathBuf> {
    let owner = app(|a| a.hwnd).unwrap_or_default();
    let title = pc::wide(title);
    let mut name = [0u16; MAX_PATH as usize];
    // SAFETY: the buffers live through both calls; the list that comes back is freed.
    unsafe {
        let mut info: BROWSEINFOW = std::mem::zeroed();
        info.hwndOwner = owner;
        info.lpszTitle = title.as_ptr();
        info.pszDisplayName = name.as_mut_ptr();
        info.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_EDITBOX;
        let list = SHBrowseForFolderW(&info);
        if list.is_null() {
            return None;
        }
        let got = SHGetPathFromIDListW(list, name.as_mut_ptr());
        CoTaskMemFree(list.cast());
        let end = name.iter().position(|c| *c == 0).unwrap_or(0);
        (got != 0 && end > 0).then(|| PathBuf::from(String::from_utf16_lossy(&name[..end])))
    }
}

/// The file picker; `new` takes a name that is not there yet.
fn pick_file(title: &str, filter: &str, dir: &Path, new: bool) -> Option<PathBuf> {
    let owner = app(|a| a.hwnd).unwrap_or_default();
    let (title, filter, dir) = (pc::wide(title), pc::wide(filter), pc::wide_path(dir));
    let mut name = [0u16; 1024];
    // SAFETY: the buffers live through the call.
    unsafe {
        let mut info: OPENFILENAMEW = std::mem::zeroed();
        info.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        info.hwndOwner = owner;
        info.lpstrTitle = title.as_ptr();
        info.lpstrFilter = filter.as_ptr();
        info.lpstrInitialDir = dir.as_ptr();
        info.lpstrFile = name.as_mut_ptr();
        info.nMaxFile = name.len() as u32;
        info.Flags = OFN_NOCHANGEDIR | OFN_HIDEREADONLY | if new { OFN_PATHMUSTEXIST } else { OFN_FILEMUSTEXIST };
        if GetOpenFileNameW(&mut info) == 0 {
            return None;
        }
    }
    let end = name.iter().position(|c| *c == 0).unwrap_or(0);
    Some(PathBuf::from(String::from_utf16_lossy(&name[..end])))
}

const SETS: &str = "Arquivo de ajustes (*.cmd)\0*.cmd\0Todos\0*.*\0";

fn pick(place: Place) {
    let Some((root, now)) = app(|a| (a.root.clone(), a.place(place))) else { return };
    let dir = now.parent().map(Path::to_path_buf).unwrap_or_default();
    let got = match place {
        Place::Base => pick_file("Arquivo de ajustes", SETS, &dir, false),
        Place::Changes => pick_file("Arquivo das suas mudanças (o do menu F1)", SETS, &dir, true),
        Place::Root => pick_folder("Pasta do projeto (a que tem o arquivo .victory-root)"),
        Place::Game => pick_folder("Pasta da SUA cópia do jogo"),
        Place::Cache => pick_folder("Pasta do cache (disco rápido, 30 GB ou mais)"),
        Place::Data => pick_folder("Pasta dos saves"),
        Place::Streamline => pick_folder("Pasta bin\\x64 do SDK do NVIDIA Streamline"),
    };
    let Some(got) = got else { return };
    match place {
        Place::Root if !got.join(".victory-root").is_file() => return tell("Essa não é a pasta do projeto (falta o arquivo .victory-root)."),
        Place::Streamline if !got.join("sl.interposer.dll").is_file() => {
            return tell("Essa pasta não tem o sl.interposer.dll. É a pasta bin\\x64 do SDK.");
        }
        Place::Game | Place::Cache | Place::Data if steps::inside(&got, &root) => {
            return tell("Essa pasta tem de ficar FORA da pasta do projeto.");
        }
        Place::Game | Place::Cache | Place::Data if got.to_string_lossy().contains('\'') => {
            return tell("Uma pasta com apóstrofo no nome não serve. Escolha outra.");
        }
        Place::Game if steps::find_exes(&got).is_empty() => return tell("Não há nenhum executável nessa pasta."),
        _ => {}
    }
    let failed = app(|a| {
        let text = got.display().to_string();
        let mut written = Ok(());
        match place {
            Place::Root => {
                a.kept.root = text;
                a.root.clone_from(&got);
            }
            Place::Streamline => a.kept.streamline = text,
            Place::Base => a.kept.base = text,
            Place::Changes => a.kept.changes = text,
            Place::Game | Place::Cache | Place::Data => {
                let mut to = [PathBuf::from(a.toml("game_dir")), PathBuf::from(a.toml("cache_dir")), PathBuf::from(a.toml("data_dir"))];
                to[match place {
                    Place::Game => 0,
                    Place::Cache => 1,
                    _ => 2,
                }] = got.clone();
                written = a.write_toml(&to[0], &to[1], &to[2]);
                if place == Place::Game {
                    a.kept.exe.clear();
                }
            }
        }
        a.keep();
        a.refresh();
        a.redraw();
        written.err()
    });
    if let Some(Some(e)) = failed {
        tell(&format!("Não consegui gravar o victory.toml: {e}"));
    }
    if place == Place::Game && app(|a| a.ctx.exe.as_os_str().is_empty()) == Some(true) {
        pick_exe();
    }
}

fn pick_exe() {
    let Some(game) = app(|a| a.ctx.game.clone()) else { return };
    if game.as_os_str().is_empty() {
        return tell("Escolha antes a pasta do jogo.");
    }
    if let Some(exe) = pick_file("O executável do jogo", "Executável (*.exe)\0*.exe\0", &game, false) {
        if !steps::inside(&exe, &game) {
            return tell("O executável tem de estar na pasta do jogo.");
        }
        app(|a| {
            a.kept.exe = exe.display().to_string();
            a.keep();
            a.refresh();
            a.redraw();
        });
    }
}

fn start(step: Step) {
    let Some(shared) = app(|a| a.shared.clone()) else { return };
    if app(|a| a.ready.project) != Some(true) && !matches!(step, Step::Install(_)) {
        return tell("Não achei a pasta do projeto. Escolha em Pastas.");
    }
    if shared.busy.swap(true, SeqCst) {
        return;
    }
    if step == Step::Pipelines("") && !ask("Preparar todas as pipelines que o jogo já criou pode levar horas.\n\nContinuar?") {
        shared.busy.store(false, SeqCst);
        return;
    }
    shared.stopped.store(false, SeqCst);
    *lock(&shared.task) = Some((step.name().into(), Instant::now(), true));
    let ctx = app(|a| {
        a.refresh();
        if step != Step::Play {
            a.page = ui::LOG;
            a.scroll[ui::LOG] = 0.0;
        }
        a.redraw();
        a.ctx.clone()
    });
    let Some(ctx) = ctx else { return };
    std::thread::spawn(move || {
        let mut w = Worker { ctx, shared: shared.clone(), done: Done::default() };
        w.step(step);
        if matches!(step, Step::All | Step::Check | Step::Install(Part::Rust | Part::Msvc)) {
            shared.look();
        }
        *lock(&DONE) = Some(w.done);
        *lock(&shared.task) = None;
        shared.busy.store(false, SeqCst);
        shared.say(Kind::Dim, "");
    });
}

/// As if double-clicked.
fn open(what: &Path) {
    let (verb, what) = (pc::wide("open"), pc::wide_path(what));
    // SAFETY: both texts end in zero.
    unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), what.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
}

fn act(what: Act) {
    match what {
        Act::Page(n) => {
            end_edit(true);
            app(|a| {
                a.page = n;
                a.focus = None;
                a.redraw();
            });
        }
        Act::Run(step) => start(step),
        Act::Stop => {
            if ask("Parar o que está rodando?") {
                app(|a| a.shared.stop());
            }
        }
        Act::Console => {
            app(|a| {
                a.kept.console = if a.kept.console == "series-x" { "series-s".into() } else { "series-x".into() };
                a.keep();
                a.refresh();
                a.redraw();
            });
        }
        Act::Use(name) => {
            let choices = app(|a| a.base.iter().find(|s| s.name == name).map_or(0, |s| s.choices.len())).unwrap_or(0);
            if choices > 1 {
                app(|a| a.turn(&name, 1));
            } else {
                begin_edit(Editing::Setting(name));
            }
        }
        Act::Turn(name, by) => drop(app(|a| a.turn(&name, by))),
        Act::Reset(name) => drop(app(|a| a.write_change(&name, None))),
        Act::Pick(place) => pick(place),
        Act::Clear(place) => drop(app(|a| {
            match place {
                Place::Streamline => a.kept.streamline.clear(),
                Place::Base => a.kept.base.clear(),
                Place::Changes => a.kept.changes.clear(),
                _ => {}
            }
            a.keep();
            a.refresh();
            a.redraw();
        })),
        Act::Exe => pick_exe(),
        Act::Add => begin_edit(Editing::Add),
        Act::ResetAll => {
            let Some(file) = app(|a| a.changes_file()) else { return };
            if ask(&format!("Voltar todos os ajustes ao padrão?\n\nAs suas mudanças ficam guardadas em {}.antes", file.display())) {
                let mut kept = file.clone().into_os_string();
                kept.push(".antes");
                if file.is_file() && std::fs::rename(&file, kept).is_err() {
                    tell("Não consegui guardar o arquivo das mudanças.");
                }
                app(|a| {
                    a.refresh();
                    a.redraw();
                });
            }
        }
        Act::Logs => {
            let Some(dir) = app(|a| a.state_dir.join("logs")) else { return };
            let _ = std::fs::create_dir_all(&dir);
            open(&dir);
        }
        Act::Open(what) => open(Path::new(what)),
    }
}

/// A text field over the setting's value (or over the line that adds one).
fn begin_edit(what: Editing) {
    end_edit(true);
    let placed = app(|a| {
        let want = match &what {
            Editing::Setting(n) => Act::Use(n.clone()),
            Editing::Add => Act::Add,
        };
        let hit = a.hits.iter().find(|h| h.act == want)?;
        let text = match &what {
            Editing::Setting(n) => a.value(n).0,
            Editing::Add => "VICTORY_".into(),
        };
        Some((a.hwnd, hit.rect, hit.edit_from, text, a.fonts.body, a.scale))
    });
    let Some(Some((hwnd, r, from, text, font, scale))) = placed else { return };
    let pad = (5.0 * scale) as i32;
    // SAFETY: a child of this thread's window, made and used on this thread.
    unsafe {
        let edit = CreateWindowExW(
            0,
            pc::wide("EDIT").as_ptr(),
            pc::wide(&text).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_BORDER | ES_AUTOHSCROLL as u32,
            from,
            r.top + pad,
            r.right - from - pad,
            r.bottom - r.top - 2 * pad,
            hwnd,
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null(),
        );
        if edit.is_null() {
            return;
        }
        SendMessageW(edit, WM_SETFONT, font as usize, 1);
        let start = if matches!(what, Editing::Add) { text.len() } else { 0 };
        SendMessageW(edit, EM_SETSEL, start, -1);
        app(|a| a.edit = Some((edit, what)));
        SetFocus(edit);
    }
}

fn end_edit(take: bool) {
    let Some(Some((edit, what))) = app(|a| a.edit.take()) else { return };
    let mut text = [0u16; 512];
    // SAFETY: `edit` is the field made in `begin_edit`.
    let n = unsafe {
        let n = GetWindowTextW(edit, text.as_mut_ptr(), text.len() as i32);
        DestroyWindow(edit);
        n
    };
    let text = String::from_utf16_lossy(&text[..n as usize]).trim().to_owned();
    let Some(hwnd) = app(|a| a.hwnd) else { return };
    // SAFETY: the window is this thread's.
    unsafe { SetFocus(hwnd) };
    if take {
        match what {
            Editing::Setting(name) => drop(app(|a| a.put(&name, &text))),
            Editing::Add => {
                if let Some((name, value)) = text.split_once('=') {
                    let (name, value) = (name.trim().to_uppercase(), value.trim());
                    let well = name.len() > 8 && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
                    if well && name.starts_with("VICTORY_") && !settings::PATHS.contains(&name.as_str()) {
                        app(|a| a.put(&name, value));
                    } else {
                        tell("O nome tem de ser VICTORY_ALGUMA_COISA (as pastas são em Pastas).");
                    }
                } else if text.len() > 8 {
                    tell("Escreva assim: VICTORY_NOME=valor");
                }
            }
        }
    }
    app(|a| a.redraw());
}

fn scroll(by: f32) {
    app(|a| {
        let page = a.page;
        // (The log is scrolled from its end.)
        let by = if page == ui::LOG { -by } else { by };
        let most = ui::most_scroll(a);
        a.scroll[page] = (a.scroll[page] + by).clamp(0.0, most);
        a.redraw();
    });
}

fn key(vk: u16) {
    let now = app(|a| (a.focus.clone(), a.page)).unwrap_or((None, 0));
    match vk {
        VK_UP | VK_DOWN | 0x57 | 0x53 => {
            app(|a| ui::move_focus(a, if vk == VK_UP || vk == 0x57 { -1 } else { 1 }));
        }
        VK_LEFT | VK_RIGHT | 0x41 | 0x44 => {
            if let Some(Act::Use(name)) = now.0 {
                act(Act::Turn(name, if vk == VK_LEFT || vk == 0x41 { -1 } else { 1 }));
            } else if now.0 == Some(Act::Console) {
                act(Act::Console);
            }
        }
        VK_RETURN | VK_SPACE | 0x45 => {
            if let Some(a) = now.0 {
                act(a);
            }
        }
        VK_F2 => {
            if let Some(Act::Use(name)) = now.0 {
                begin_edit(Editing::Setting(name));
            }
        }
        VK_DELETE | VK_BACK => {
            if let Some(Act::Use(name)) = now.0 {
                act(Act::Reset(name));
            }
        }
        VK_TAB => act(Act::Page((now.1 + 1) % ui::PAGES)),
        VK_PRIOR => scroll(-300.0),
        VK_NEXT => scroll(300.0),
        0x31..=0x36 => act(Act::Page(usize::from(vk - 0x31))),
        _ => {}
    }
}

unsafe extern "system" fn window(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = || ((l & 0xFFFF) as i16 as i32, ((l >> 16) & 0xFFFF) as i16 as i32);
    match msg {
        WM_PAINT => {
            // SAFETY: between BeginPaint and EndPaint of this window.
            unsafe {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                app(|a| ui::paint(a, dc));
                EndPaint(hwnd, &ps);
            }
            0
        }
        WM_PRINTCLIENT => {
            app(|a| ui::paint(a, w as HDC));
            0
        }
        WM_ERASEBKGND => 1,
        WM_SIZE => {
            end_edit(true);
            app(|a| a.redraw());
            0
        }
        WM_GETMINMAXINFO => {
            let scale = app(|a| a.scale).unwrap_or(1.0);
            // SAFETY: `l` is this message's structure.
            unsafe {
                let info = l as *mut MINMAXINFO;
                (*info).ptMinTrackSize = POINT { x: (900.0 * scale) as i32, y: (620.0 * scale) as i32 };
            }
            0
        }
        WM_DPICHANGED => {
            app(|a| {
                a.scale = (w & 0xFFFF) as f32 / 96.0;
                a.fonts = ui::Fonts::new(a.scale);
            });
            // SAFETY: `l` is this message's rectangle.
            unsafe {
                let r = &*(l as *const RECT);
                SetWindowPos(hwnd, std::ptr::null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = at();
            app(|a| {
                let now = ui::hit(a, x, y).map(|h| h.act.clone());
                if now != a.hover {
                    a.hover = now;
                    a.redraw();
                }
            });
            // SAFETY: a plain structure for this window.
            unsafe {
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                TrackMouseEvent(&mut t);
            }
            0
        }
        WM_MOUSELEAVE => {
            app(|a| {
                if a.hover.take().is_some() {
                    a.redraw();
                }
            });
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = at();
            end_edit(true);
            let what = app(|a| {
                let what = ui::hit(a, x, y).map(|h| h.act.clone());
                if matches!(what, Some(Act::Use(_) | Act::Console)) {
                    a.focus.clone_from(&what);
                }
                what
            });
            if let Some(Some(what)) = what {
                act(what);
            }
            0
        }
        WM_RBUTTONUP => {
            let (x, y) = at();
            if let Some(Some(Act::Use(name) | Act::Turn(name, _))) = app(|a| ui::hit(a, x, y).map(|h| h.act.clone())) {
                act(Act::Reset(name));
            }
            0
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = at();
            if let Some(Some(what)) = app(|a| ui::hit(a, x, y).map(|h| h.act.clone())) {
                act(what);
            }
            0
        }
        WM_MOUSEWHEEL => {
            end_edit(true);
            scroll(-(((w >> 16) & 0xFFFF) as i16 as f32) / 120.0 * 90.0);
            0
        }
        WM_KEYDOWN => {
            key(w as u16);
            0
        }
        WM_COMMAND if (w >> 16) as u32 == EN_KILLFOCUS => {
            // SAFETY: a message to this thread's own window.
            unsafe { PostMessageW(hwnd, WM_EDITED, 0, l) };
            0
        }
        WM_EDITED => {
            if app(|a| a.edit.as_ref().is_some_and(|e| e.0 as isize == l)) == Some(true) {
                end_edit(true);
            }
            0
        }
        WM_NEWS => {
            if let Some(done) = lock(&DONE).take() {
                app(|a| {
                    if let Some(dir) = done.sdk {
                        a.kept.streamline = dir.display().to_string();
                    }
                    if let Some(k) = done.shaders {
                        a.kept.shaders.retain(|s| *s != k);
                        a.kept.shaders.push(k);
                    }
                    if let Some(k) = done.warmed {
                        a.kept.warmed = k;
                    }
                    a.keep();
                    a.refresh();
                });
            }
            app(|a| a.redraw());
            0
        }
        WM_TIMER => {
            app(|a| {
                if a.shared.busy.load(SeqCst) {
                    a.redraw();
                } else if a.edit.is_none() {
                    a.refresh();
                }
            });
            0
        }
        WM_CLOSE => {
            let stoppable = app(|a| lock(&a.shared.task).as_ref().is_some_and(|t| t.2)).unwrap_or(false);
            if stoppable && !ask("Ainda está preparando.\n\nParar e sair?") {
                return 0;
            }
            if stoppable {
                app(|a| a.shared.stop());
            }
            // SAFETY: the window is this thread's.
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            // SAFETY: ends this thread's loop.
            unsafe { PostQuitMessage(0) };
            0
        }
        // SAFETY: the rest as Windows does it.
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

/// The folder with `.victory-root`, from `from` upwards.
fn find_root(from: &Path) -> Option<PathBuf> {
    from.ancestors().find(|p| p.join(".victory-root").is_file()).map(Path::to_path_buf)
}

fn main() {
    let state_dir = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join("WelcomeToVice");
    let kept = Kept::read(&state_dir.join("launcher.ini"));
    let mut args = std::env::args_os().skip(1);
    let mut root = None;
    let mut quiet = false;
    while let Some(a) = args.next() {
        if a == "--raiz" {
            root = args.next().map(PathBuf::from);
        } else if a == "--sem-foco" {
            quiet = true;
        }
    }
    let root = root
        .or_else(|| std::env::current_exe().ok().and_then(|e| find_root(&e)))
        .or_else(|| Some(PathBuf::from(&kept.root)).filter(|p| p.join(".victory-root").is_file()))
        .or_else(|| std::env::current_dir().ok().and_then(|d| find_root(&d)))
        .unwrap_or_default();
    // SAFETY: the window, its class and its messages are all this thread's.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let class = pc::wide("WelcomeToVice");
        let instance = GetModuleHandleW(std::ptr::null());
        let mut c: WNDCLASSW = std::mem::zeroed();
        c.lpfnWndProc = Some(window);
        c.hInstance = instance;
        c.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
        // (Its number in `build.rs`.)
        c.hIcon = LoadIconW(instance, std::ptr::without_provenance(1));
        c.lpszClassName = class.as_ptr();
        c.style = CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS;
        RegisterClassW(&c);
        let scale = GetDpiForSystem() as f32 / 96.0;
        let (w, h) = ((1080.0 * scale) as i32, (720.0 * scale) as i32);
        let x = (GetSystemMetrics(SM_CXSCREEN) - w).max(0) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - h).max(0) / 2;
        let title = pc::wide("WelcomeToVice");
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            x,
            y,
            w,
            h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        let shared = Arc::new(Shared::default());
        shared.window.store(hwnd as isize, SeqCst);
        let mut a = App {
            hwnd,
            scale,
            state_dir,
            root,
            kept,
            card: pc::card(),
            base: Vec::new(),
            over: BTreeMap::new(),
            ctx: Ctx::default(),
            ready: Ready::default(),
            page: 0,
            scroll: [0.0; ui::PAGES],
            hits: Vec::new(),
            focus: None,
            hover: None,
            edit: None,
            shared,
            fonts: ui::Fonts::new(scale),
        };
        a.refresh();
        let shared = a.shared.clone();
        std::thread::spawn(move || shared.look());
        if !a.ready.configured {
            a.page = ui::FOLDERS;
        }
        APP.with(|slot| *slot.borrow_mut() = Some(a));
        ui::dark_title(hwnd);
        ShowWindow(hwnd, if quiet { SW_SHOWNOACTIVATE } else { SW_SHOWNORMAL });
        SetTimer(hwnd, 1, 1000, None);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
            let editing = app(|a| a.edit.as_ref().is_some_and(|e| e.0 == m.hwnd)) == Some(true);
            if editing && m.message == WM_KEYDOWN && (m.wParam as u16 == VK_RETURN || m.wParam as u16 == VK_ESCAPE) {
                end_edit(m.wParam as u16 == VK_RETURN);
                continue;
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}
