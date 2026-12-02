//! The settings menu: F1 while one of our windows has the focus (and
//! `VICTORY_MENU` is not `0`), or a pad's LB, RB and d-pad down together. A
//! panel at the left of the picture with a page for each subject: Q and E go
//! from page to page, W and S (or the arrows) pick a row, A and D change it,
//! Enter or Space uses it, Delete puts it back, Esc or F1 closes; the mouse
//! does the same. While it is shown the title gets neither keyboard nor pad.
//! Most of what it holds (`menu/items.rs`) changes at once (`crate::live`);
//! what does not says so, and R (twice) closes the title and starts it again.
//! What changes is kept by itself (`menu/store.rs`). F3 goes through the
//! levels of the numbers on the picture (`menu/hud.rs`).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::core::BOOL;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_F1, VK_F3, VK_LBUTTON, VK_LEFT, VK_RBUTTON, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClientRect, GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, SC_CLOSE, WM_SYSCOMMAND,
};

use super::{Host, HostList, menu_ui, travel};

#[path = "menu/grade.rs"]
mod grade;
#[path = "menu/hud.rs"]
mod hud;
#[path = "menu/items.rs"]
mod items;
#[path = "menu/passes.rs"]
mod passes;
#[path = "menu/store.rs"]
mod store;

use items::{Item, Kind, PAGES};

/// Seven rows of five dots, the leftmost the highest bit (letters, digits
/// and some signs; lower case is drawn as upper case).
#[rustfmt::skip]
#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
pub(super) const fn glyph(c: u8) -> [u8; 7] {
    match c {
        b'0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        b'1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        b'3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        b'4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        b'5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        b'6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        b'7' => [0b11111, 0b00001, 0b00010, 0b00010, 0b00100, 0b00100, 0b00100],
        b'8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        b'9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        b'A' => [0b00100, 0b01010, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001],
        b'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        b'C' => [0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111],
        b'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        b'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        b'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        b'G' => [0b01111, 0b10000, 0b10000, 0b10011, 0b10001, 0b10001, 0b01111],
        b'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100],
        b'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        b'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        b'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        b'N' => [0b10001, 0b11001, 0b11001, 0b10101, 0b10011, 0b10011, 0b10001],
        b'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        b'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        b'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        b'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        b'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        b'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        b'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        b'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        b'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        b'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        b'.' => [0, 0, 0, 0, 0, 0b01100, 0b01100],
        b',' => [0, 0, 0, 0, 0b01100, 0b00100, 0b01000],
        b':' => [0, 0b01100, 0b01100, 0, 0b01100, 0b01100, 0],
        b'/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        b'-' => [0, 0, 0, 0b11111, 0, 0, 0],
        b'_' => [0, 0, 0, 0, 0, 0, 0b11111],
        b'=' => [0, 0, 0b11111, 0, 0b11111, 0, 0],
        b'>' => [0b10000, 0b01000, 0b00100, 0b00010, 0b00100, 0b01000, 0b10000],
        b'<' => [0b00001, 0b00010, 0b00100, 0b01000, 0b00100, 0b00010, 0b00001],
        b'(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        b')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        b'%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        b'*' => [0, 0b10101, 0b01110, 0b11111, 0b01110, 0b10101, 0],
        b' ' => [0; 7],
        _ => [0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111],
    }
}

/// `VICTORY_MENU=0`: no menu.
fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_MENU").is_none_or(|v| v != "0"))
}

/// The menu is shown (the title then gets no keyboard).
static OPEN: AtomicBool = AtomicBool::new(false);

/// The title's world has been on the screen: 60 presents in a row of 300
/// draws or more (as the test kit's `captura.ps1` tells it from the frame
/// lines). For keys of a test that stop there (`VICTORY_KEYS_UNTIL_WORLD`).
static WORLD: AtomicBool = AtomicBool::new(false);

pub(crate) fn in_world() -> bool {
    WORLD.load(Relaxed)
}

/// A present: whether the world is on the screen by now ([`WORLD`]).
fn note_world() {
    use std::sync::atomic::AtomicU32;
    static LAST: AtomicU64 = AtomicU64::new(0);
    static RUN: AtomicU32 = AtomicU32::new(0);
    if in_world() {
        #[cfg(feature = "diagnostics")]
        travel::scripted();
        return;
    }
    let drawn = crate::draw::drawn();
    let many = drawn.saturating_sub(LAST.swap(drawn, Relaxed)) >= 300;
    let run = if many {
        RUN.fetch_add(1, Relaxed) + 1
    } else {
        RUN.store(0, Relaxed);
        0
    };
    if run >= 60 {
        WORLD.store(true, Relaxed);
        tracing::info!("the world is on the screen (60 presents of 300 draws or more)");
    }
}

pub(crate) fn open() -> bool {
    OPEN.load(Relaxed)
}

/// Whether the player is to take a step (`travel`'s).
pub(crate) fn step() -> bool {
    travel::step()
}

/// What the menu says about the pass a shader belongs to
/// (`pipeline::skipped_shader`).
pub(crate) fn skips(hash: &str) -> Option<bool> {
    items::skips(hash)
}

/// The user asked for the title to be closed and started again.
static REOPEN: AtomicBool = AtomicBool::new(false);

/// What the next start's environment is to be, if the user asked for one now
/// (`victory_hle`'s window procedure, as the window is closed).
pub(crate) fn reopening() -> Option<Vec<(String, String)>> {
    REOPEN.load(Relaxed).then(store::environment)
}

/// Whether one of our windows has the focus.
fn focused() -> bool {
    let mut process = 0;
    // SAFETY: plain queries; room for the answer.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == std::process::id()
}

/// Where the menu is: the page, and the row chosen on each.
struct State {
    page: usize,
    rows: [usize; PAGES.len()],
    note: String,
    /// Whether the last press came from a pad: its buttons are shown.
    pad: bool,
    /// Something is to be painted again.
    changed: bool,
    /// A second press of the same kind does it: to start again, to put
    /// everything back.
    sure: Option<(Press, Instant)>,
    /// What can be clicked, as last painted: boxes in the panel's pixels.
    hits: Vec<([i32; 4], Click)>,
}

static STATE: Mutex<State> =
    Mutex::new(State { page: 0, rows: [0; PAGES.len()], note: String::new(), pad: false, changed: true, sure: None, hits: Vec::new() });

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Says `note` under the rows (from another thread).
pub(super) fn say(note: &str) {
    let mut s = state();
    s.note = note.into();
    s.changed = true;
}

/// A press: what it asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Press {
    Toggle,
    Level,
    Up,
    Down,
    Left,
    Right,
    Use,
    Close,
    Before,
    After,
    Default,
    Reopen,
}

/// What a click is on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Click {
    Page(usize),
    Row(usize),
    Less(usize),
    More(usize),
    Reopen,
}

/// How long a second press counts as one.
const SURE: Duration = Duration::from_secs(4);

/// The rows of a page that can be chosen.
fn rows(page: usize) -> Vec<usize> {
    (0..PAGES[page].items.len()).filter(|&i| items::can_choose(&PAGES[page].items[i])).collect()
}

impl State {
    /// The row chosen, put on one that can be.
    fn row(&mut self) -> Option<usize> {
        let all = rows(self.page);
        let now = self.rows[self.page];
        let row = if all.contains(&now) { now } else { *all.iter().rfind(|&&r| r < now).or(all.first())? };
        self.rows[self.page] = row;
        Some(row)
    }

    fn step(&mut self, down: bool) {
        let all = rows(self.page);
        let Some(now) = self.row() else { return };
        let i = all.iter().position(|&r| r == now).unwrap_or(0);
        let n = all.len();
        self.rows[self.page] = all[if down { (i + 1) % n } else { (i + n - 1) % n }];
    }

    fn go(&mut self, page: usize) {
        self.page = page;
        self.note.clear();
        self.sure = None;
    }

    /// Whether `what` was pressed a moment ago too; else it is remembered.
    fn sure(&mut self, what: Press) -> bool {
        let was = self.sure.take().is_some_and(|(p, at)| p == what && at.elapsed() < SURE);
        if !was {
            self.sure = Some((what, Instant::now()));
        }
        was
    }
}

fn press(what: Press, pad: bool) {
    match what {
        Press::Toggle => {
            let was = OPEN.fetch_xor(true, Relaxed);
            let mut s = state();
            s.note.clear();
            (s.changed, s.pad, s.sure) = (true, pad, None);
            drop(s);
            pictures().panel = None;
            if was {
                store::flush();
            }
            tracing::info!(open = !was, "the settings menu");
            return;
        }
        Press::Level => {
            let it = level_row();
            items::change(it, true);
            state().changed = true;
            return;
        }
        _ if !open() => return,
        _ => {}
    }
    let mut s = state();
    (s.changed, s.pad) = (true, pad);
    let n = PAGES.len();
    match what {
        Press::Up | Press::Down => {
            s.step(what == Press::Down);
            s.note.clear();
        }
        Press::Before | Press::After => {
            let to = (s.page + if what == Press::After { 1 } else { n - 1 }) % n;
            s.go(to);
        }
        Press::Close => {
            drop(s);
            OPEN.store(false, Relaxed);
            store::flush();
            return;
        }
        Press::Reopen => {
            if items::waiting() == 0 {
                s.note = "Não há mudança esperando para reabrir.".into();
            } else if s.sure(Press::Reopen) {
                s.note = "Reabrindo...".into();
                drop(s);
                reopen();
                return;
            } else {
                s.note = "De novo para reabrir. O que o jogo não salvou se perde.".into();
            }
        }
        Press::Use | Press::Right | Press::Left | Press::Default => {
            let Some(row) = s.row() else { return };
            let it = &PAGES[s.page].items[row];
            if matches!(it.kind, Kind::ResetAll) {
                if what == Press::Use {
                    if s.sure(Press::Use) {
                        items::reset_all();
                        s.note = "Tudo no padrão.".into();
                    } else {
                        s.note = "De novo para voltar tudo ao padrão.".into();
                    }
                }
                return;
            }
            s.note.clear();
            if what == Press::Default {
                items::reset(it);
                s.row();
            } else if let Some(note) = items::used(it, what) {
                s.note = note;
            } else {
                items::change(it, what != Press::Left);
            }
        }
        Press::Toggle | Press::Level => {}
    }
}

/// The overlay's level.
fn level_row() -> &'static Item {
    static PLACE: OnceLock<&'static Item> = OnceLock::new();
    PLACE.get_or_init(|| {
        let of = |it: &&&Item| matches!(it.kind, Kind::Sel { var, .. } if var == items::LEVEL);
        PAGES.iter().flat_map(|p| p.items).collect::<Vec<_>>().iter().find(of).copied().expect("the row of the overlay's level")
    })
}

/// Closes the title as its window's button does, to be started again.
fn reopen() {
    store::flush();
    OPEN.store(false, Relaxed);
    REOPEN.store(true, Relaxed);
    tracing::info!("the settings menu: the title is closed and started again");
    // SAFETY: a message to one of our windows.
    unsafe {
        let window = if focused() { GetForegroundWindow() } else { shown_window() };
        if !window.is_null() {
            PostMessageW(window, WM_SYSCOMMAND, SC_CLOSE as usize, 0);
        }
    }
}

/// The first window of ours that is shown (a pad's press may come without
/// the focus).
fn shown_window() -> HWND {
    unsafe extern "system" fn look(window: HWND, found: LPARAM) -> BOOL {
        let mut process = 0;
        // SAFETY: plain queries; `found` is the caller's.
        unsafe {
            GetWindowThreadProcessId(window, &mut process);
            if process != std::process::id() || IsWindowVisible(window) == 0 {
                return 1;
            }
            *(found as *mut HWND) = window;
        }
        0
    }
    let mut found: HWND = std::ptr::null_mut();
    // SAFETY: called back within the call, with room for the answer.
    unsafe { EnumWindows(Some(look), (&raw mut found) as LPARAM) };
    found
}

/// Keys the menu reads, and what they ask for.
const KEYS: [(u16, Press); 18] = [
    (VK_F1, Press::Toggle),
    (VK_F3, Press::Level),
    (b'W' as u16, Press::Up),
    (b'S' as u16, Press::Down),
    (b'A' as u16, Press::Left),
    (b'D' as u16, Press::Right),
    (b'Q' as u16, Press::Before),
    (b'E' as u16, Press::After),
    (b'R' as u16, Press::Reopen),
    (VK_UP, Press::Up),
    (VK_DOWN, Press::Down),
    (VK_LEFT, Press::Left),
    (VK_RIGHT, Press::Right),
    (VK_RETURN, Press::Use),
    (VK_SPACE, Press::Use),
    (VK_ESCAPE, Press::Close),
    (VK_DELETE, Press::Default),
    (VK_BACK, Press::Default),
];

/// A key held gives its press again: after this long, and then every so long.
const AGAIN: (Duration, Duration) = (Duration::from_millis(380), Duration::from_millis(95));

/// Whether a press held gives itself again.
fn again(p: Press) -> bool {
    matches!(p, Press::Up | Press::Down | Press::Left | Press::Right)
}

/// `VICTORY_PANEL` takes F3 for the panel of tests.
fn panel_has_f3() -> bool {
    #[cfg(feature = "diagnostics")]
    return super::panel::asked();
    #[cfg(not(feature = "diagnostics"))]
    false
}

/// Starts the menu's two threads, from the first present on. One reads the
/// keys and the mouse every 10 ms (a frame of the title lasts 60 ms, and a
/// short press would be missed) and writes what changed; the other paints.
fn start() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        grade::refresh();
        let _ = std::thread::Builder::new().name("victory-menu-keys".into()).spawn(listen);
        let _ = std::thread::Builder::new().name("victory-menu-paint".into()).spawn(painting);
    });
}

fn listen() {
    let mut since = [None::<Instant>; KEYS.len()];
    let mut gone = [false; KEYS.len()];
    let mut mouse = Mouse::default();
    #[cfg(feature = "diagnostics")]
    let mut script_mouse = Mouse::default();
    loop {
        std::thread::sleep(Duration::from_millis(10));
        let mine = focused();
        for (i, &(key, what)) in KEYS.iter().enumerate() {
            // SAFETY: a plain query.
            let now = mine && unsafe { GetAsyncKeyState(i32::from(key)) } < 0;
            if !now {
                (since[i], gone[i]) = (None, false);
                continue;
            }
            match since[i] {
                None => {
                    since[i] = Some(Instant::now());
                    if what != Press::Level || !panel_has_f3() {
                        press(what, false);
                    }
                }
                Some(at) if again(what) && open() => {
                    let wait = if gone[i] { AGAIN.1 } else { AGAIN.0 };
                    if at.elapsed() >= wait {
                        since[i] = Some(Instant::now());
                        gone[i] = true;
                        press(what, false);
                    }
                }
                Some(_) => {}
            }
        }
        if mine && open() {
            mouse.look();
        } else {
            mouse = Mouse::default();
        }
        #[cfg(feature = "diagnostics")]
        scripted(&mut script_mouse);
        if store::tick() {
            state().changed = true;
        }
    }
}

/// What an entry of a script does: a press, the pointer put at a place of the
/// picture (at 1080 lines) or a button of it pressed there (the left, the
/// right), its wheel turned (up, down), a pad's buttons pressed and let go.
#[cfg(any(feature = "diagnostics", test))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Press(Press),
    Point(i32, i32),
    Click(usize),
    Wheel(bool),
    Pad(u16),
}

/// Diagnostics: `VICTORY_MENU_KEYS=<s>:<key>[,<s>:<key>..]`: the menu is given
/// each key (`f1`, `f3`, `w`, `s`, `a`, `d`, `q`, `e`, `r`, `enter`, `del`,
/// `esc`) that many seconds after the world came on the screen, for a run
/// without hands and without the focus. The mouse (`600x300`, `click`,
/// `rclick`, `wheelup`, `wheeldown`) and a pad (`pad-a`, `pad-lb`,
/// `pad-down`.., `pad-menu`: the three that open the menu) too.
#[cfg(feature = "diagnostics")]
fn scripted(mouse: &mut Mouse) {
    static ASKED: OnceLock<Vec<(f32, Step)>> = OnceLock::new();
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    static SINCE: OnceLock<Instant> = OnceLock::new();
    let asked = ASKED.get_or_init(|| std::env::var("VICTORY_MENU_KEYS").map_or_else(|_| Vec::new(), |t| script(&t)));
    let Some(&(at, what)) = asked.get(NEXT.load(Relaxed)) else { return };
    if !in_world() || SINCE.get_or_init(Instant::now).elapsed().as_secs_f32() < at {
        return;
    }
    NEXT.fetch_add(1, Relaxed);
    match what {
        Step::Press(what) => press(what, false),
        Step::Point(x, y) => {
            let k = screen().1 as f32 / 1080.0;
            mouse.act((((x as f32 - PANEL_X) * k) as i32, ((y as f32 - PANEL_Y) * k) as i32), [false; 2]);
        }
        Step::Click(button) => {
            if let Some(at) = mouse.at {
                mouse.act(at, std::array::from_fn(|i| i == button));
                mouse.act(at, [false; 2]);
            }
        }
        Step::Wheel(up) => {
            wheel(if up { WHEEL } else { -WHEEL });
        }
        Step::Pad(buttons) => {
            // (The last of the pads: a real one is the first.)
            pad(PADS - 1, buttons);
            pad(PADS - 1, 0);
        }
    }
    let s = state();
    let chosen = PAGES[s.page].items[s.rows[s.page]].label;
    tracing::info!(?what, open = open(), page = PAGES[s.page].title, chosen, pad = s.pad, "a key of the run's script (VICTORY_MENU_KEYS)");
}

#[cfg(any(feature = "diagnostics", test))]
fn script(text: &str) -> Vec<(f32, Step)> {
    let one = |t: &str| {
        let (at, key) = t.split_once(':')?;
        let what = match key.trim().to_ascii_lowercase().as_str() {
            "f1" => Step::Press(Press::Toggle),
            "f3" => Step::Press(Press::Level),
            "w" => Step::Press(Press::Up),
            "s" => Step::Press(Press::Down),
            "a" => Step::Press(Press::Left),
            "d" => Step::Press(Press::Right),
            "q" => Step::Press(Press::Before),
            "e" => Step::Press(Press::After),
            "r" => Step::Press(Press::Reopen),
            "enter" => Step::Press(Press::Use),
            "del" => Step::Press(Press::Default),
            "esc" => Step::Press(Press::Close),
            "click" => Step::Click(0),
            "rclick" => Step::Click(1),
            "wheelup" => Step::Wheel(true),
            "wheeldown" => Step::Wheel(false),
            "pad-menu" => Step::Pad(PAD_MENU),
            k if k.starts_with("pad-") => Step::Pad(PAD_TABLE.iter().find(|(name, ..)| *name == &k[4..])?.1),
            k => {
                let (x, y) = k.split_once('x')?;
                Step::Point(x.parse().ok()?, y.parse().ok()?)
            }
        };
        Some((at.trim().parse::<f32>().ok().filter(|s| *s >= 0.0)?, what))
    };
    text.split(',').filter_map(one).collect()
}

/// The mouse: where it was and whether its buttons were down.
#[derive(Default)]
struct Mouse {
    at: Option<(i32, i32)>,
    down: [bool; 2],
}

impl Mouse {
    /// Where the pointer is in the panel's pixels.
    fn place() -> Option<(i32, i32)> {
        let mut p = POINT { x: 0, y: 0 };
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let mut origin = windows::Win32::Foundation::POINT::default();
        // SAFETY: plain queries of the window in front; room for the answers.
        unsafe {
            let window = GetForegroundWindow();
            if GetCursorPos(&mut p) == 0 || GetClientRect(window, &mut r) == 0 {
                return None;
            }
            if !ClientToScreen(windows::Win32::Foundation::HWND(window), &mut origin).as_bool() {
                return None;
            }
        }
        let (w, h) = screen();
        if r.right <= 0 || r.bottom <= 0 || w == 0 {
            return None;
        }
        // (The window shows the picture stretched to its size.)
        let x = (p.x - origin.x) as f32 * w as f32 / r.right as f32;
        let y = (p.y - origin.y) as f32 * h as f32 / r.bottom as f32;
        let k = h as f32 / 1080.0;
        Some((x as i32 - (PANEL_X * k) as i32, y as i32 - (PANEL_Y * k) as i32))
    }

    fn look(&mut self) {
        let Some(at) = Self::place() else { return };
        // SAFETY: plain queries.
        let down = [VK_LBUTTON, VK_RBUTTON].map(|b| unsafe { GetAsyncKeyState(i32::from(b)) } < 0);
        self.act(at, down);
    }

    /// The pointer is at `at` (the panel's pixels), its buttons are `down`.
    fn act(&mut self, at: (i32, i32), down: [bool; 2]) {
        let seen = self.at.is_some();
        let moved = self.at.is_some_and(|was| was != at);
        self.at = Some(at);
        // (Buttons held as the menu is shown, or as a press brings our window
        // to the front, are no click on it.)
        let clicked: [bool; 2] = std::array::from_fn(|i| seen && down[i] && !self.down[i]);
        self.down = down;
        if !moved && !clicked[0] && !clicked[1] {
            return;
        }
        let mut s = state();
        let inside = |b: &[i32; 4]| at.0 >= b[0] && at.1 >= b[1] && at.0 < b[2] && at.1 < b[3];
        let Some(on) = s.hits.iter().rev().find(|(b, _)| inside(b)).map(|(_, c)| *c) else { return };
        if let Click::Row(r) | Click::Less(r) | Click::More(r) = on {
            let page = s.page;
            if s.rows[page] != r {
                s.rows[page] = r;
                s.note.clear();
                (s.changed, s.pad) = (true, false);
            }
        }
        if clicked[0] && let Click::Page(p) = on {
            s.go(p);
            s.changed = true;
        }
        drop(s);
        let what = match on {
            Click::Row(r) if clicked[0] => Some(if row_turns(r) { Press::Right } else { Press::Use }),
            Click::Less(_) if clicked[0] => Some(Press::Left),
            Click::More(_) if clicked[0] => Some(Press::Right),
            Click::Reopen if clicked[0] => Some(Press::Reopen),
            Click::Row(_) | Click::Less(_) | Click::More(_) if clicked[1] => Some(Press::Default),
            _ => None,
        };
        if let Some(what) = what {
            press(what, false);
        }
    }
}

/// A notch of the wheel (`WHEEL_DELTA`).
const WHEEL: i32 = 120;

/// The wheel was turned by `by` over our window (`victory_hle`'s window
/// procedure): a row up or down for each notch. Whether it was the menu's.
pub(crate) fn wheel(by: i32) -> bool {
    static TURNED: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
    if !open() {
        TURNED.store(0, Relaxed);
        return false;
    }
    let all = TURNED.load(Relaxed) + by;
    TURNED.store(all % WHEEL, Relaxed);
    for _ in 0..(all / WHEEL).abs().min(8) {
        press(if all > 0 { Press::Up } else { Press::Down }, false);
    }
    true
}

/// Whether the row `r` of the page shown goes from value to value.
fn row_turns(r: usize) -> bool {
    let page = state().page;
    PAGES[page].items.get(r).is_some_and(items::turns)
}

/// How many pads there may be.
const PADS: usize = 4;
const LB: u16 = 0x100;
const RB: u16 = 0x200;
/// What opens and closes the menu: LB, RB and the d-pad down together.
const PAD_MENU: u16 = LB | RB | 2;
/// A pad's buttons (XInput's bits), and what they ask for.
const PAD_TABLE: [(&str, u16, Press); 10] = [
    ("up", 1, Press::Up),
    ("down", 2, Press::Down),
    ("left", 4, Press::Left),
    ("right", 8, Press::Right),
    ("a", 0x1000, Press::Use),
    ("b", 0x2000, Press::Close),
    ("x", 0x4000, Press::Default),
    ("y", 0x8000, Press::Reopen),
    ("lb", LB, Press::Before),
    ("rb", RB, Press::After),
];

/// The d-pad's buttons the left stick stands for while the menu is shown: the
/// one it is pushed to most, past half the way (`x` and `y` as XInput has
/// them).
fn stick(x: i16, y: i16) -> u16 {
    let (x, y) = (i32::from(x), i32::from(y));
    if x.abs().max(y.abs()) < 16384 {
        0
    } else if y.abs() >= x.abs() {
        if y > 0 { 1 } else { 2 }
    } else if x < 0 {
        4
    } else {
        8
    }
}

/// The pad `slot`'s raw buttons and left stick, as [`pad`].
pub(crate) fn pad_and_stick(slot: usize, buttons: u16, x: i16, y: i16) -> bool {
    pad(slot, if open() { buttons | stick(x, y) } else { buttons })
}

/// The pad `slot`'s raw buttons (XInput's bits), from the thread that reads
/// the pads; whether the title's pad must look idle: while the menu is shown,
/// the buttons that open it are held, or the buttons that closed it still are.
pub(crate) fn pad(slot: usize, buttons: u16) -> bool {
    struct Was {
        buttons: u16,
        since: Option<Instant>,
        repeated: bool,
        chord: bool,
        blocked: bool,
    }
    // (Each has its own: of two that are read by turns the one at rest would
    // end and begin the other's presses.)
    static WAS: [Mutex<Was>; PADS] =
        [const { Mutex::new(Was { buttons: 0, since: None, repeated: false, chord: false, blocked: false }) }; PADS];
    if !on() || slot >= PADS {
        return false;
    }
    let mut was = WAS[slot].lock().unwrap_or_else(|e| e.into_inner());
    let chord = buttons & PAD_MENU == PAD_MENU;
    let opened = open();
    if chord && !was.chord {
        press(Press::Toggle, true);
        was.blocked = true;
    }
    was.chord = chord;
    let new = buttons & !was.buttons;
    // (Both held is the way to the chord: not a page on and back.)
    let both = buttons & (LB | RB) == LB | RB;
    if opened && !chord {
        for (_, bit, what) in PAD_TABLE {
            if new & bit != 0 && !(both && bit & (LB | RB) != 0) {
                press(what, true);
                (was.since, was.repeated) = (Some(Instant::now()), false);
            }
        }
        if let Some((_, bit, what)) = PAD_TABLE.iter().copied().find(|(_, bit, what)| buttons & bit != 0 && again(*what)) {
            let wait = if was.repeated { AGAIN.1 } else { AGAIN.0 };
            if was.buttons & bit != 0 && was.since.is_some_and(|at| at.elapsed() >= wait) {
                press(what, true);
                (was.since, was.repeated) = (Some(Instant::now()), true);
            }
        }
        was.blocked = true;
    }
    was.buttons = buttons;
    if buttons == 0 && !open() {
        was.blocked = false;
    }
    open() || was.blocked || chord
}

// ---- how it looks ----

const SLATE: [u8; 3] = [31, 32, 43];
const WHITE: [u8; 3] = [255, 255, 255];
const DARK: [u8; 3] = [24, 25, 34];
const MIST: [u8; 3] = [178, 180, 196];
const SOFT: [u8; 3] = [214, 216, 226];
const FAINT: [u8; 3] = [120, 123, 140];
const AMBER: [u8; 3] = [221, 183, 98];
const GREEN: [u8; 3] = [150, 194, 151];

/// The panel's width and its place at 1080 lines.
const PANEL_W: f32 = 664.0;
const PANEL_X: f32 = 44.0;
const PANEL_Y: f32 = 60.0;
const PAD: f32 = 34.0;
const HEAD_H: f32 = 128.0;
const ROW_H: f32 = 44.0;
const SECTION_H: f32 = 40.0;
/// The most the rows take before they scroll.
const ROWS_H: f32 = 620.0;
const LEAN: f32 = 20.0;

fn tall(it: &Item) -> f32 {
    if matches!(it.kind, Kind::Head) { SECTION_H } else { ROW_H }
}

/// The rows of a page that are on it now, and those of them that fit with
/// `chosen` among them: the first and one past the last.
fn window(list: &[usize], page: usize, chosen: usize) -> (usize, usize) {
    let items = PAGES[page].items;
    let at = list.iter().position(|&r| r == chosen).unwrap_or(0);
    let end = |from: usize| {
        let mut used = 0.0;
        let mut to = from;
        while to < list.len() && used + tall(&items[list[to]]) <= ROWS_H {
            used += tall(&items[list[to]]);
            to += 1;
        }
        to
    };
    // (With a row more than the chosen one in sight.)
    let want = (at + 1).min(list.len() - 1);
    let mut first = 0;
    while end(first) <= want {
        first += 1;
    }
    (first, end(first))
}

/// The menu's picture for a screen that high, and what can be clicked on it.
fn paint(writer: &mut menu_ui::Writer, height: u32) -> (menu_ui::Canvas, Vec<([i32; 4], Click)>) {
    use menu_ui::Face;
    let k = height as f32 / 1080.0;
    let px = |v: f32| (v * k).round() as i32;
    let (page, chosen, note, pad) = {
        let mut s = state();
        (s.page, s.row().unwrap_or(0), s.note.clone(), s.pad)
    };
    let items_of = PAGES[page].items;
    let list: Vec<usize> = (0..items_of.len()).filter(|&i| items::visible(&items_of[i])).collect();
    let (first, end) = window(&list, page, chosen);
    let body: f32 = list[first..end].iter().map(|&r| tall(&items_of[r])).sum();
    let waits = items::waiting();
    let foot = if waits > 0 { 234.0 } else { 184.0 };
    let (w, h) = (px(PANEL_W), px(HEAD_H + body + foot));
    let mut c = menu_ui::Canvas::new(w as usize, h as usize);
    let mut hits = Vec::new();
    c.slanted((0, w), (LEAN * k, 0.0), (h as f32, h as f32 - LEAN * k), SLATE, 0.99);
    let side = px(PAD);

    // The name.
    let wide = writer.text(&mut c, (side, px(24.0)), Face::Head, px(33.0), WHITE, 1.0, "WELCOME TO ");
    writer.text(&mut c, (side + wide, px(24.0)), Face::Head, px(33.0), AMBER, 1.0, "VICE");

    // The pages.
    let mid = px(88.0);
    let caps = if pad { ["LB", "RB"] } else { ["Q", "E"] };
    let mut x = side + cap(&mut c, writer, (side, mid), k, caps[0]) + px(12.0);
    for (i, p) in PAGES.iter().enumerate() {
        let name = p.title.to_uppercase();
        let size = px(23.0);
        let wide = writer.width(Face::Head, size, &name);
        let b = [x - px(7.0), mid - px(18.0), x + wide + px(13.0), mid + px(18.0)];
        if i == page {
            c.slab((b[0], b[1]), (b[2], b[3]), px(7.0), WHITE, 1.0);
        }
        writer.text(&mut c, (x, mid - px(14.0)), Face::Head, size, if i == page { DARK } else { MIST }, 1.0, &name);
        hits.push((b, Click::Page(i)));
        x += wide + px(19.0);
    }
    let last = cap_width(writer, k, caps[1]);
    cap(&mut c, writer, (w - side - last, mid), k, caps[1]);

    // The rows.
    let mut y = px(HEAD_H);
    for &r in &list[first..end] {
        let it = &items_of[r];
        let row_h = px(tall(it));
        if matches!(it.kind, Kind::Head) {
            writer.text(&mut c, (side, y + px(10.0)), Face::Head, px(20.0), MIST, 1.0, &it.label.to_uppercase());
            c.rect((side, y + row_h - 1), (w - side, y + row_h), WHITE, 0.24);
            y += row_h;
            continue;
        }
        let sel = r == chosen;
        if sel {
            c.chosen((px(12.0), y), (w - px(12.0), y + row_h));
        } else {
            c.rect((side, y + row_h - 1), (w - side, y + row_h), WHITE, 0.09);
        }
        let changed = items::altered(it);
        if changed {
            c.rect((px(12.0), y), (px(17.0), y + row_h - 1), AMBER, 1.0);
        }
        let ink = if sel { DARK } else { WHITE };
        let text_y = y + (row_h - px(32.0)) / 2;
        let mut left = side;
        if it.icon != '\0' {
            writer.text(&mut c, (left, y + (row_h - px(23.0)) / 2), Face::Icon, px(22.0), ink, 1.0, &it.icon.to_string());
            left += px(38.0);
        }
        left += writer.text(&mut c, (left, text_y), Face::Body, px(24.0), ink, 1.0, &items::label(it));
        if it.later {
            let shade = if sel { [110, 112, 125] } else { FAINT };
            writer.text(&mut c, (left + px(11.0), y + (row_h - px(15.0)) / 2), Face::Icon, px(14.0), shade, 1.0, "\u{E72C}");
        }
        let value = items::value(it);
        let colour = if sel { WHITE } else if changed { AMBER } else { MIST };
        let mut right = w - side;
        hits.push(([px(12.0), y, w - px(12.0), y + row_h], Click::Row(r)));
        let arrows = sel && items::turns(it);
        let arrow_y = y + (row_h - px(14.0)) / 2;
        if arrows {
            writer.right(&mut c, (right, arrow_y), Face::Icon, px(13.0), WHITE, 1.0, "\u{E76C}");
            hits.push(([right - px(24.0), y, w - px(12.0), y + row_h], Click::More(r)));
            right -= px(22.0);
        }
        writer.right(&mut c, (right, text_y + px(1.0)), Face::Body, px(22.0), colour, 1.0, &value);
        right -= writer.width(Face::Body, px(22.0), &value);
        if arrows {
            right -= px(9.0);
            writer.right(&mut c, (right, arrow_y), Face::Icon, px(13.0), WHITE, 1.0, "\u{E76B}");
            hits.push(([right - px(20.0), y, right + px(6.0), y + row_h], Click::Less(r)));
        }
        if let Some(t) = items::along(it) {
            let (bx, by) = (w - side - px(252.0), y + row_h / 2 - px(3.0));
            c.rect((bx, by), (bx + px(112.0), by + px(6.0)), WHITE, 0.26);
            c.rect((bx, by), (bx + (px(112.0) as f32 * t) as i32, by + px(6.0)), WHITE, 1.0);
        }
        let cost = items::cost(it);
        if !cost.is_empty() {
            let colour = match (cost.starts_with('-'), sel) {
                (true, false) => GREEN,
                (true, true) => [206, 235, 207],
                (false, false) => AMBER,
                (false, true) => [250, 222, 160],
            };
            writer.right(&mut c, (w - side - px(150.0), y + (row_h - px(24.0)) / 2), Face::Head, px(19.0), colour, 1.0, cost);
        }
        y += row_h;
    }
    if end - first < list.len() {
        // Where the list is.
        let all: f32 = list.iter().map(|&r| tall(&items_of[r])).sum();
        let above: f32 = list[..first].iter().map(|&r| tall(&items_of[r])).sum();
        let (top, len) = (px(HEAD_H), px(body));
        let part = |v: f32| (len as f32 * v / all) as i32;
        c.rect((w - px(10.0), top), (w - px(6.0), top + len), WHITE, 0.10);
        c.rect((w - px(10.0), top + part(above)), (w - px(6.0), top + part(above + body)), WHITE, 0.55);
    }

    // The foot: what the row is for, what waits, and the buttons.
    let it = &items_of[chosen.min(items_of.len() - 1)];
    let fy = px(HEAD_H + body + 16.0);
    let width = w - 2 * side;
    if note.is_empty() {
        let used = writer.paragraph(&mut c, (side, fy), width, Face::Body, px(20.0), px(26.0), SOFT, it.help);
        let second = if it.measured.is_empty() { "" } else { it.measured };
        if !second.is_empty() {
            writer.text(&mut c, (side, fy + used), Face::Body, px(20.0), GREEN, 1.0, second);
        } else if it.later {
            writer.text(&mut c, (side, fy + used), Face::Body, px(20.0), MIST, 1.0, "Vale ao reabrir o jogo.");
        }
    } else {
        writer.paragraph(&mut c, (side, fy), width, Face::Body, px(20.0), px(26.0), AMBER, &note);
    }
    if waits > 0 {
        let by = h - px(126.0);
        c.rect((0, by), (w, by + px(48.0)), DARK, 1.0);
        c.rect((0, by), (px(5.0), by + px(48.0)), AMBER, 1.0);
        let text = if waits == 1 { "1 mudança vale ao reabrir o jogo".to_string() } else { format!("{waits} mudanças valem ao reabrir o jogo") };
        writer.text(&mut c, (side, by + px(10.0)), Face::Body, px(20.0), AMBER, 1.0, &text);
        let name = if pad { "Y" } else { "R" };
        let wide = cap_width(writer, k, name);
        cap(&mut c, writer, (w - side - wide, by + px(24.0)), k, name);
        writer.right(&mut c, (w - side - wide - px(10.0), by + px(11.0)), Face::Head, px(21.0), WHITE, 1.0, "REABRIR AGORA");
        hits.push(([w / 2 + px(60.0), by, w, by + px(48.0)], Click::Reopen));
    }
    let (said, shade) = match store::said() {
        Some(true) => ("salvo", GREEN),
        Some(false) => ("não salvou", AMBER),
        None => ("", MIST),
    };
    let ky = h - px(46.0);
    if !said.is_empty() {
        writer.right(&mut c, (w - side, ky - px(13.0)), Face::Body, px(19.0), shade, 1.0, said);
    }
    let keys: [(&str, &[&str]); 4] = if pad {
        [("ESCOLHER", &["D-PAD"]), ("USAR", &["A"]), ("PADRÃO", &["X"]), ("FECHAR", &["B"])]
    } else {
        [("ESCOLHER", &["W", "S"]), ("MUDAR", &["A", "D"]), ("PADRÃO", &["DEL"]), ("FECHAR", &["F1"])]
    };
    let mut x = side;
    for (what, caps) in keys {
        x += writer.text(&mut c, (x, ky - px(13.0)), Face::Head, px(21.0), WHITE, 1.0, what) + px(7.0);
        for name in caps {
            x += cap(&mut c, writer, (x, ky), k, name) + px(3.0);
        }
        x += px(13.0);
    }
    (c, hits)
}

/// How wide a key's cap is.
fn cap_width(writer: &mut menu_ui::Writer, k: f32, name: &str) -> i32 {
    let px = |v: f32| (v * k).round() as i32;
    (writer.width(menu_ui::Face::Head, px(17.0), name) + px(12.0)).max(px(24.0))
}

/// A key's cap: its name on white, its left end at `x`, its middle at `mid`.
fn cap(c: &mut menu_ui::Canvas, writer: &mut menu_ui::Writer, (x, mid): (i32, i32), k: f32, name: &str) -> i32 {
    let px = |v: f32| (v * k).round() as i32;
    let wide = cap_width(writer, k, name);
    disc(c, (x, mid - px(12.0)), (wide, px(24.0)), WHITE);
    let inner = writer.width(menu_ui::Face::Head, px(17.0), name);
    writer.text(c, (x + (wide - inner) / 2, mid - px(10.0)), menu_ui::Face::Head, px(17.0), DARK, 1.0, name);
    wide
}

/// A filled pill, smoothed.
fn disc(c: &mut menu_ui::Canvas, (x, y): (i32, i32), (w, h): (i32, i32), colour: [u8; 3]) {
    let r = h as f32 / 2.0;
    for py in 0..h {
        for px in 0..w {
            let cx = (px as f32 + 0.5).clamp(r, (w as f32 - r).max(r));
            let dx = px as f32 + 0.5 - cx;
            let dy = py as f32 + 0.5 - r;
            let cover = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            c.over(x + px, y + py, colour, cover);
        }
    }
}

// ---- the painting thread and the presenter ----

/// The picture's size, as last presented: width and height.
static SCREEN: AtomicU64 = AtomicU64::new(0);

fn screen() -> (u32, u32) {
    let s = SCREEN.load(Relaxed);
    ((s >> 32) as u32, s as u32)
}

/// The pictures painted last, until the presenter takes them.
#[derive(Default)]
struct Pictures {
    panel: Option<menu_ui::Canvas>,
    hud: Option<menu_ui::Canvas>,
}

fn pictures() -> std::sync::MutexGuard<'static, Pictures> {
    static PICTURES: Mutex<Pictures> = Mutex::new(Pictures { panel: None, hud: None });
    PICTURES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Paints what is shown as it changes. (Not on the presenter's thread, which
/// the title's frames wait for: a page takes some milliseconds.)
fn painting() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    // SAFETY: our own thread.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    let Some(mut writer) = menu_ui::Writer::new() else {
        tracing::warn!("the settings menu cannot be written");
        return;
    };
    let mut was_open = false;
    let mut panel_of = (0, 0);
    let mut hud_of = (0, (0, 0));
    let mut hud_at = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(8));
        let size = screen();
        if size.1 == 0 {
            continue;
        }
        let opened = open();
        if opened {
            let changed = std::mem::take(&mut state().changed);
            // (Distances on the page of places change by themselves.)
            let moving = state().page == PLACES && hud_at.elapsed() >= Duration::from_secs(1);
            if changed || !was_open || panel_of != size || moving {
                let (canvas, hits) = paint(&mut writer, size.1);
                state().hits = hits;
                pictures().panel = Some(canvas);
                panel_of = size;
            }
        }
        was_open = opened;
        let level = hud::level();
        if level == 0 {
            hud_of.0 = 0;
        } else if hud_of != (level, size) || hud::due(level, hud_at) || opened && state().page == OVERLAY {
            if hud_of == (level, size) && !hud::due(level, hud_at) && hud_at.elapsed() < Duration::from_millis(120) {
                continue;
            }
            let canvas = hud::paint(&mut writer, size.1, level, &hud::numbers(level));
            pictures().hud = Some(canvas);
            (hud_of, hud_at) = ((level, size), Instant::now());
        }
    }
}

/// The pages that are painted again by themselves.
const PLACES: usize = 4;
const OVERLAY: usize = 5;

/// The frames held to the rate asked for.
struct Pace {
    next: Option<Instant>,
}

impl Pace {
    fn wait(&mut self) {
        let fps = items::LIMITS[items::limit()];
        if fps <= 0.0 {
            self.next = None;
            return;
        }
        let step = Duration::from_secs_f32(1.0 / fps);
        let now = Instant::now();
        let Some(next) = self.next.filter(|n| now < *n + step) else {
            // (Late by more than a frame: from here on.)
            self.next = Some(now + step);
            return;
        };
        if let Some(left) = next.checked_duration_since(now)
            && left > Duration::from_micros(700)
        {
            std::thread::sleep(left - Duration::from_micros(600));
        }
        while Instant::now() < next {
            std::hint::spin_loop();
        }
        self.next = Some(next + step);
    }
}

/// The menu of a presenter.
pub(super) struct Menu {
    panel: Option<menu_ui::Overlay>,
    hud: Option<menu_ui::Overlay>,
    grade: grade::Grade,
    pace: Pace,
    failed: bool,
}

impl Menu {
    pub(super) fn new() -> Menu {
        Menu { panel: None, hud: None, grade: grade::Grade::new(), pace: Pace { next: None }, failed: false }
    }

    /// Records the picture's colours, the menu and the numbers onto `back` (a
    /// buffer of the swap chain of that size and format, in the state to be
    /// copied into); counts the title's presents for its frame rate.
    pub(super) fn draw(&mut self, host: &Host, list: &HostList, back: &ID3D12Resource, (width, height): (u32, u32), format: DXGI_FORMAT) {
        note_world();
        if !on() {
            return;
        }
        SCREEN.store(u64::from(width) << 32 | u64::from(height), Relaxed);
        start();
        self.pace.wait();
        hud::frame();
        // Not the title's: the frame recorder leaves it out.
        #[cfg(feature = "diagnostics")]
        let _ours = crate::replay::record::unrecorded();
        self.grade.record(host, &list.list, back, (width, height), format);
        let opened = open();
        let level = hud::level();
        if self.failed || (!opened && level == 0) {
            return;
        }
        let Pictures { panel, hud } = std::mem::take(&mut *pictures());
        for (of, canvas) in [(&mut self.panel, panel), (&mut self.hud, hud)] {
            let Some(canvas) = canvas else { continue };
            if of.as_ref().is_none_or(|o| o.format() != format) {
                match menu_ui::Overlay::new(host, format) {
                    Ok(o) => *of = Some(o),
                    Err(e) => {
                        tracing::warn!(error = %e, "the settings menu cannot be drawn");
                        self.failed = true;
                        return;
                    }
                }
            }
            if let Some(o) = of {
                o.set(host, &canvas);
            }
        }
        let k = height as f32 / 1080.0;
        if level != 0
            && let Some(o) = &mut self.hud
            && let Some((w, h)) = o.size()
        {
            // (The title's money is at the top right, its map at the bottom
            // left, its buttons at the bottom right.)
            let (rim_x, rim_y) = ((32.0 * k) as u32, (20.0 * k) as u32);
            let (right, below) = hud::corner();
            // (Beside the panel while that is shown.)
            let left = if opened { ((PANEL_X + PANEL_W + 24.0) * k) as u32 } else { rim_x };
            let x = if right { width.saturating_sub(w + rim_x) } else { left };
            let y = if below { height.saturating_sub(h + rim_y) } else { rim_y };
            o.record(host, &list.list, back, (x, y));
        }
        if opened && let Some(o) = &mut self.panel {
            let at = ((PANEL_X * k) as u32, (PANEL_Y * k) as u32);
            if at.0 < width && at.1 < height {
                o.record(host, &list.list, back, at);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests that move the menu's one state, one at a time.
    static ONE: Mutex<()> = Mutex::new(());

    /// Every row of every page can be painted at common heights, the panel
    /// fits the screen, and the chosen row is among those shown.
    #[test]
    fn the_pages_can_be_painted() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mut writer) = menu_ui::Writer::new() else { return };
        for page in 0..PAGES.len() {
            for row in rows(page) {
                {
                    let mut s = state();
                    s.page = page;
                    s.rows[page] = row;
                }
                let (c, hits) = paint(&mut writer, 1080);
                assert!(c.w == PANEL_W as usize && c.h as f32 + PANEL_Y <= 1080.0, "{page} {row}: {}", c.h);
                assert!(hits.iter().any(|(_, h)| *h == Click::Row(row)), "{page} {row}");
                assert!(hits.iter().all(|(b, _)| b[0] >= 0 && b[2] <= c.w as i32 + 8 && b[1] >= 0 && b[3] <= c.h as i32), "{page} {row}");
            }
        }
        for height in [720, 1440, 2160] {
            let (c, _) = paint(&mut writer, height);
            assert!(c.h > 0);
        }
        state().page = 0;
    }

    /// Headings cannot be chosen, and the rows go round.
    #[test]
    fn rows_go_round() {
        let mut s = State { page: 0, rows: [0; PAGES.len()], note: String::new(), pad: false, changed: false, sure: None, hits: Vec::new() };
        let all = rows(0);
        assert_eq!(s.row(), Some(all[0]));
        s.step(false);
        assert_eq!(s.row(), all.last().copied());
        s.step(true);
        assert_eq!(s.row(), Some(all[0]));
        for _ in 0..all.len() {
            s.step(true);
            assert!(items::can_choose(&PAGES[0].items[s.rows[0]]));
        }
        assert_eq!(s.row(), Some(all[0]));
        assert!(!s.sure(Press::Use));
        assert!(!s.sure(Press::Reopen));
        assert!(s.sure(Press::Reopen));
        assert!(!s.sure(Press::Reopen));
    }

    #[test]
    fn a_script_of_keys_is_read() {
        let press = Step::Press;
        assert_eq!(script("3:f1, 4.5:E,x:w,-1:s,6:what,7:del"), [(3.0, press(Press::Toggle)), (4.5, press(Press::After)), (7.0, press(Press::Default))]);
        assert!(script("").is_empty());
        assert_eq!(script("1:600x300,2:click,3:rclick,4:wheeldown"), [(1.0, Step::Point(600, 300)), (2.0, Step::Click(0)), (3.0, Step::Click(1)), (4.0, Step::Wheel(false))]);
        assert_eq!(script("1:pad-menu,2:pad-a,3:pad-lb,4:pad-what"), [(1.0, Step::Pad(0x302)), (2.0, Step::Pad(0x1000)), (3.0, Step::Pad(0x100))]);
    }

    /// The mouse picks rows and pages and turns values where they are painted,
    /// the wheel goes from row to row, and a button held from before is no
    /// click; a pad does what its buttons say, one of two not for the other.
    #[test]
    fn mouse_and_pad_do_what_the_keys_do() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mut writer) = menu_ui::Writer::new() else { return };
        OPEN.store(false, Relaxed);
        // (The chord, held, opens it once; the pad of the title is idle until it is let go.)
        assert!(pad(0, PAD_MENU) && pad(0, PAD_MENU) && open());
        assert!(pad(1, 0) && pad(0, 0));
        let page = |p: usize| {
            let mut s = state();
            s.page = p;
            s.rows[p] = rows(p)[0];
        };
        page(5);
        let first = state().rows[5];
        pad(0, 2);
        // (The other pad is at rest: no second press as the first is read again.)
        pad(1, 0);
        pad(0, 2);
        pad(0, 0);
        assert_eq!(state().rows[5], rows(5)[1]);
        assert_eq!(pad_and_stick(0, 0, 0, 30000), pad(1, 0));
        pad_and_stick(0, 0, 100, -100);
        assert_eq!(state().rows[5], first);
        pad(0, RB);
        pad(0, 0);
        assert_eq!(state().page, 6);
        pad(0, LB);
        pad(0, 0);
        let where_ = || {
            let s = state();
            (s.page, s.rows[5], s.pad)
        };
        assert_eq!(where_(), (5, first, true));
        assert_eq!([stick(0, 16000), stick(0, 20000), stick(5, -20000), stick(-20000, 5), stick(20000, 19999)], [0, 1, 2, 4, 8]);

        let (_, hits) = paint(&mut writer, 1080);
        let middle = |want: Click| {
            let (b, _) = hits.iter().rev().find(|(_, c)| *c == want).expect("a place to click");
            ((b[0] + b[2]) / 2, (b[1] + b[3]) / 2)
        };
        let (row, other) = (rows(5)[2], rows(5)[1]);
        state().hits = hits.clone();
        let mut m = Mouse::default();
        m.act(middle(Click::Row(row)), [true, false]);
        m.act(middle(Click::Row(row)), [true, false]);
        assert_eq!(state().rows[5], first);
        m.act(middle(Click::Row(other)), [true, false]);
        assert_eq!(where_(), (5, other, false));
        let it = &PAGES[5].items[other];
        items::reset(it);
        let was = items::value(it);
        m.act(middle(Click::Row(other)), [false, false]);
        m.act(middle(Click::Row(other)), [true, false]);
        assert_ne!(items::value(it), was);
        m.act(middle(Click::Row(other)), [false, true]);
        assert_eq!(items::value(it), was);
        assert!(wheel(-WHEEL / 2) && wheel(-WHEEL / 2));
        assert_eq!(state().rows[5], row);
        wheel(WHEEL);
        assert_eq!(state().rows[5], other);
        m.act(middle(Click::Page(6)), [false, false]);
        m.act(middle(Click::Page(6)), [true, false]);
        assert_eq!(state().page, 6);
        assert!(pad(0, 0x2000) && !open() && pad(0, 0x2000));
        assert!(!pad(0, 0) && !wheel(WHEEL));
        state().page = 0;
    }

    #[test]
    fn pages_that_change_are_where_they_are_said_to_be() {
        assert_eq!((PAGES[PLACES].title, PAGES[OVERLAY].title), ("Teleporte", "Overlay"));
        assert!(matches!(level_row().kind, Kind::Sel { .. }));
        assert_eq!(items::LIMITS[0], 0.0);
    }
}
