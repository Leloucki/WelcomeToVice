//! How the window looks: flat, text first; every paint makes the list of what can be clicked ([`Hit`]).

use std::sync::atomic::Ordering::SeqCst;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::settings::{Setting, plain_title};
use crate::steps::{COMMIT, Kind, Part, Step, lock, took};
use crate::{Act, App, Place, pc, update};

pub const PAGES: usize = 7;
pub const HOME: usize = 0;
pub const SETTINGS: usize = 4;
pub const FOLDERS: usize = 5;
pub const LOG: usize = 6;
const NAMES: [&str; PAGES] = ["Início", "Jogar", "Instalar", "Preparar", "Ajustes", "Pastas", "Registro"];

const fn rgb(r: u32, g: u32, b: u32) -> COLORREF {
    r | g << 8 | b << 16
}
const BACK: COLORREF = rgb(0x1f, 0x20, 0x2b);
const SIDE: COLORREF = rgb(0x19, 0x1a, 0x23);
const PANEL: COLORREF = rgb(0x28, 0x2a, 0x37);
const OVER: COLORREF = rgb(0x33, 0x36, 0x45);
const TEXT: COLORREF = rgb(0xf2, 0xef, 0xe9);
const DIM: COLORREF = rgb(0x9a, 0x9c, 0xab);
const FAINT: COLORREF = rgb(0x5f, 0x62, 0x73);
const GOOD: COLORREF = rgb(0x96, 0xc2, 0x97);
const WARN: COLORREF = rgb(0xdd, 0xb7, 0x62);
const BAD: COLORREF = rgb(0xde, 0x73, 0x66);

const SIDE_W: f32 = 210.0;
const BAR_H: f32 = 54.0;
const TOP: f32 = 96.0;
const ROW: f32 = 40.0;

#[derive(Clone)]
pub struct Hit {
    pub rect: RECT,
    pub act: Act,
    /// Where a text field over it begins.
    pub edit_from: i32,
}

#[derive(Clone, Copy)]
pub struct Fonts {
    pub title: HFONT,
    pub big: HFONT,
    pub head: HFONT,
    pub body: HFONT,
    pub small: HFONT,
    pub mono: HFONT,
}

impl Fonts {
    pub fn new(scale: f32) -> Fonts {
        let make = |size: f32, weight: u32, face: &str| {
            // SAFETY: the face's name ends in zero.
            unsafe {
                CreateFontW(
                    -(size * scale) as i32,
                    0,
                    0,
                    0,
                    weight as i32,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    OUT_DEFAULT_PRECIS as u32,
                    CLIP_DEFAULT_PRECIS as u32,
                    CLEARTYPE_QUALITY as u32,
                    0,
                    pc::wide(face).as_ptr(),
                )
            }
        };
        Fonts {
            title: make(38.0, FW_SEMIBOLD, "Bahnschrift SemiBold Condensed"),
            big: make(27.0, FW_SEMIBOLD, "Bahnschrift SemiBold Condensed"),
            head: make(19.0, FW_SEMIBOLD, "Bahnschrift SemiBold Condensed"),
            body: make(15.0, FW_NORMAL, "Segoe UI"),
            small: make(13.0, FW_NORMAL, "Segoe UI"),
            mono: make(13.0, FW_NORMAL, "Consolas"),
        }
    }
}

/// The title bar in the window's dark.
pub fn dark_title(hwnd: HWND) {
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(hwnd: HWND, what: u32, value: *const core::ffi::c_void, size: u32) -> i32;
    }
    let on = 1i32;
    let color = BACK;
    // SAFETY: both values are four bytes; a Windows without the attribute refuses it.
    unsafe {
        DwmSetWindowAttribute(hwnd, 20, (&raw const on).cast(), 4);
        DwmSetWindowAttribute(hwnd, 35, (&raw const color).cast(), 4);
    }
}

#[derive(Clone, Copy)]
struct Box2 {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

struct Pen<'a> {
    dc: HDC,
    s: f32,
    fonts: Fonts,
    hover: &'a Option<Act>,
    focus: &'a Option<Act>,
    hits: Vec<Hit>,
    /// What rows may be clicked in.
    clip: Option<RECT>,
}

impl Pen<'_> {
    fn rect(&self, b: Box2) -> RECT {
        RECT {
            left: (b.x * self.s).round() as i32,
            top: (b.y * self.s).round() as i32,
            right: ((b.x + b.w) * self.s).round() as i32,
            bottom: ((b.y + b.h) * self.s).round() as i32,
        }
    }
    fn fill(&self, b: Box2, color: COLORREF) {
        // SAFETY: the brush is made and freed here.
        unsafe {
            let brush = CreateSolidBrush(color);
            FillRect(self.dc, &self.rect(b), brush);
            DeleteObject(brush);
        }
    }
    /// A box whose right side is cut at a slant.
    fn slant(&self, b: Box2, color: COLORREF) {
        let r = self.rect(b);
        let cut = (r.bottom - r.top) / 3;
        let points = [
            POINT { x: r.left, y: r.top },
            POINT { x: r.right, y: r.top },
            POINT { x: r.right - cut, y: r.bottom },
            POINT { x: r.left, y: r.bottom },
        ];
        // SAFETY: what is selected is put back and freed.
        unsafe {
            let brush = CreateSolidBrush(color);
            let old = SelectObject(self.dc, brush);
            let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
            Polygon(self.dc, points.as_ptr(), 4);
            SelectObject(self.dc, pen);
            SelectObject(self.dc, old);
            DeleteObject(brush);
        }
    }
    fn text_flags(&self, b: Box2, text: &str, font: HFONT, color: COLORREF, flags: DRAW_TEXT_FORMAT) {
        let mut r = self.rect(b);
        let mut t: Vec<u16> = text.encode_utf16().collect();
        // (No text: an empty vector has no address to give, and Windows reads there all the same.)
        if t.is_empty() || r.left >= r.right || r.top >= r.bottom {
            return;
        }
        let len = t.len() as i32;
        t.extend([0; 8]);
        // SAFETY: the text's length is given, with room after it; the font lives as long as the window.
        unsafe {
            SelectObject(self.dc, font);
            SetTextColor(self.dc, color);
            DrawTextW(self.dc, t.as_mut_ptr(), len, &mut r, flags | DT_NOPREFIX);
        }
    }
    fn text(&self, b: Box2, text: &str, font: HFONT, color: COLORREF) {
        self.text_flags(b, text, font, color, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
    }
    fn right(&self, b: Box2, text: &str, font: HFONT, color: COLORREF) {
        self.text_flags(b, text, font, color, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_RIGHT);
    }
    fn center(&self, b: Box2, text: &str, font: HFONT, color: COLORREF) {
        self.text_flags(b, text, font, color, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_CENTER);
    }
    fn wrap(&self, b: Box2, text: &str, font: HFONT, color: COLORREF) {
        // (A line that would be cut is left out.)
        self.text_flags(b, text, font, color, DT_WORDBREAK | DT_END_ELLIPSIS | DT_EDITCONTROL);
    }
    /// How tall `text` comes out wrapped at `w`.
    fn height(&self, w: f32, text: &str, font: HFONT) -> f32 {
        let mut t: Vec<u16> = text.encode_utf16().collect();
        let mut r = self.rect(Box2 { x: 0.0, y: 0.0, w, h: 1.0 });
        if t.is_empty() || r.right <= 0 {
            return 0.0;
        }
        let len = t.len() as i32;
        t.extend([0; 8]);
        // SAFETY: the text's length is given, with room after it; only the rectangle is written.
        unsafe {
            SelectObject(self.dc, font);
            DrawTextW(self.dc, t.as_mut_ptr(), len, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX);
        }
        (r.bottom - r.top) as f32 / self.s
    }
    /// Lines one under another, as many as fit, and only the last one shown cut short.
    /// (Windows would squeeze everything that does not fit into the last line.)
    fn lines_fit(&self, b: Box2, lines: &[String], font: HFONT, color: COLORREF) {
        let one = self.height(b.w, "X", font);
        let mut shown = String::new();
        for line in lines {
            if !shown.is_empty() && self.height(b.w, &shown, font) + one > b.h + 0.5 {
                break;
            }
            shown = if shown.is_empty() { line.clone() } else { format!("{shown}\r\n{line}") };
            if self.height(b.w, &shown, font) > b.h + 0.5 {
                break;
            }
        }
        self.wrap(b, &shown, font, color);
    }
    fn width(&self, text: &str, font: HFONT) -> f32 {
        let t: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE { cx: 0, cy: 0 };
        // SAFETY: the text's length is given.
        unsafe {
            SelectObject(self.dc, font);
            GetTextExtentPoint32W(self.dc, t.as_ptr(), t.len() as i32, &mut size);
        }
        size.cx as f32 / self.s
    }
    fn on(&mut self, b: Box2, act: Act) {
        let mut rect = self.rect(b);
        if let Some(c) = self.clip {
            rect.top = rect.top.max(c.top);
            rect.bottom = rect.bottom.min(c.bottom);
            if rect.top >= rect.bottom {
                return;
            }
        }
        self.hits.push(Hit { rect, act, edit_from: rect.left });
    }
    fn lit(&self, act: &Act) -> bool {
        self.hover.as_ref() == Some(act) || self.focus.as_ref() == Some(act)
    }
    /// A button; a quiet one is only lit under the mouse.
    fn button(&mut self, b: Box2, name: &str, act: Act, loud: bool, able: bool) {
        let lit = able && self.lit(&act);
        let (back, ink) = match (able, loud, lit) {
            (false, _, _) => (PANEL, FAINT),
            (_, true, false) | (_, false, true) => (TEXT, BACK),
            (_, true, true) => (rgb(255, 255, 255), BACK),
            (_, false, false) => (PANEL, TEXT),
        };
        if loud { self.slant(b, back) } else { self.fill(b, back) }
        let font = if loud { self.fonts.big } else { self.fonts.head };
        self.center(b, &name.to_uppercase(), font, ink);
        if able {
            self.on(b, act);
        }
    }

    /// One setting: its name, its value between arrows.
    fn setting(&mut self, a: &App, b: Box2, s: &Setting) {
        let act = Act::Use(s.name.clone());
        let (value, changed) = a.value(&s.name);
        let picked = self.focus.as_ref() == Some(&act);
        let over = matches!(self.hover, Some(Act::Use(n) | Act::Turn(n, _)) if *n == s.name);
        let (back, ink, soft) = if picked {
            (Some(TEXT), BACK, FAINT)
        } else if over {
            (Some(OVER), TEXT, DIM)
        } else {
            (None, TEXT, DIM)
        };
        if let Some(back) = back {
            self.fill(Box2 { h: b.h - 2.0, ..b }, back);
        }
        if changed {
            self.fill(Box2 { w: 4.0, h: b.h - 2.0, ..b }, WARN);
        }
        let half = (b.w * 0.56).floor();
        self.text(Box2 { x: b.x + 14.0, w: half - 20.0, ..b }, &s.title, self.fonts.body, ink);
        let shown = match (value.as_str(), s.choices.len()) {
            ("0", 2) if s.choices == ["0", "1"] => "desligado".to_owned(),
            ("1", 2) if s.choices == ["0", "1"] => "ligado".to_owned(),
            ("", _) => "padrão".to_owned(),
            _ => value.clone(),
        };
        let right = Box2 { x: b.x + half, w: b.w - half, ..b };
        let middle = Box2 { x: right.x + 34.0, w: right.w - 68.0, ..right };
        self.on(b, act);
        if let Some(h) = self.hits.last_mut() {
            h.edit_from = (middle.x * self.s) as i32;
        }
        let dim = !picked && (shown == "desligado" || value.is_empty());
        self.center(middle, &shown, self.fonts.body, if dim { soft } else { ink });
        if s.choices.len() > 1 {
            for (x, mark, by) in [(right.x, "\u{25C4}", -1), (right.x + right.w - 34.0, "\u{25BA}", 1)] {
                let arrow = Box2 { x, w: 34.0, ..right };
                let turn = Act::Turn(s.name.clone(), by);
                let ink = if self.hover.as_ref() == Some(&turn) { ink } else { soft };
                self.center(arrow, mark, self.fonts.small, ink);
                self.on(arrow, turn);
            }
        }
    }
    /// A line that says one thing.
    fn fact(&self, x: f32, y: f32, w: f32, name: &str, value: &str, color: COLORREF) {
        self.text(Box2 { x, y, w: 120.0, h: 28.0 }, name, self.fonts.body, DIM);
        self.text(Box2 { x: x + 120.0, y, w: w - 120.0, h: 28.0 }, value, self.fonts.body, color);
    }
}

fn size(a: &App) -> (f32, f32) {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: the window is this thread's.
    unsafe { GetClientRect(a.hwnd, &mut r) };
    (r.right as f32 / a.scale, r.bottom as f32 / a.scale)
}

/// The settings page: groups and settings, with those the player set that the file does not know.
fn rows(a: &App) -> Vec<Option<Setting>> {
    let mut all = a.base.clone();
    for (n, v) in &a.over {
        if !all.iter().any(|s| s.name == *n) {
            all.push(Setting {
                name: n.clone(),
                title: format!("{} ({n})", plain_title(n)),
                group: "Acrescentados por você".into(),
                help: String::new(),
                choices: if v == "0" || v == "1" { vec!["0".into(), "1".into()] } else { Vec::new() },
                value: String::new(),
            });
        }
    }
    let mut out = Vec::new();
    let mut group = String::new();
    for s in all {
        if s.group != group {
            group.clone_from(&s.group);
            // (A group's heading: a row of its own, named by the setting after it.)
            out.push(None);
        }
        out.push(Some(s));
    }
    out
}

fn view(a: &App) -> f32 {
    let (_, h) = size(a);
    h - BAR_H - TOP - if a.page == SETTINGS { 92.0 } else { 10.0 }
}

pub fn most_scroll(a: &App) -> f32 {
    match a.page {
        SETTINGS => (rows(a).len() as f32 * ROW + 10.0 - view(a)).max(0.0),
        LOG => (lock(&a.shared.log).len() as f32 * 19.0 - view(a)).max(0.0),
        _ => 0.0,
    }
}

pub fn hit(a: &App, x: i32, y: i32) -> Option<&Hit> {
    a.hits.iter().rev().find(|h| x >= h.rect.left && x < h.rect.right && y >= h.rect.top && y < h.rect.bottom)
}

/// The keyboard's way through what can be used on a page.
pub fn move_focus(a: &mut App, by: i32) {
    // (What is said below is of the one chosen, not of where the mouse was left.)
    a.hover = None;
    if a.page == SETTINGS {
        let all = rows(a);
        let names: Vec<(usize, &Setting)> = all.iter().enumerate().filter_map(|(n, s)| Some((n, s.as_ref()?))).collect();
        if names.is_empty() {
            return;
        }
        let now = names.iter().position(|(_, s)| a.focus == Some(Act::Use(s.name.clone())));
        let next = now.map_or(0, |n| (n as i32 + by).rem_euclid(names.len() as i32) as usize);
        let y = names[next].0 as f32 * ROW;
        a.focus = Some(Act::Use(names[next].1.name.clone()));
        let (view, most) = (view(a), most_scroll(a));
        let s = &mut a.scroll[SETTINGS];
        *s = s.clamp((y + ROW * 2.0 - view).max(0.0), (y - ROW).max(0.0).max((y + ROW * 2.0 - view).max(0.0))).clamp(0.0, most);
    } else {
        let all: Vec<Act> =
            a.hits.iter().map(|h| h.act.clone()).filter(|x| !matches!(x, Act::Page(_) | Act::Turn(..))).collect();
        if all.is_empty() {
            return;
        }
        let now = all.iter().position(|x| Some(x) == a.focus.as_ref());
        a.focus = Some(all[now.map_or(0, |n| (n as i32 + by).rem_euclid(all.len() as i32) as usize)].clone());
    }
    a.redraw();
}

pub fn paint(a: &mut App, to: HDC) {
    let mut client = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: the memory surface is made, used and freed here.
    unsafe {
        GetClientRect(a.hwnd, &mut client);
        let dc = CreateCompatibleDC(to);
        let map = CreateCompatibleBitmap(to, client.right.max(1), client.bottom.max(1));
        let old = SelectObject(dc, map);
        SetBkMode(dc, TRANSPARENT as i32);
        let font = SelectObject(dc, a.fonts.body);
        let (hover, focus) = (a.hover.clone(), a.focus.clone());
        let mut p = Pen { dc, s: a.scale, fonts: a.fonts, hover: &hover, focus: &focus, hits: Vec::new(), clip: None };
        all(a, &mut p);
        a.hits = p.hits;
        BitBlt(to, 0, 0, client.right, client.bottom, dc, 0, 0, SRCCOPY);
        SelectObject(dc, font);
        SelectObject(dc, old);
        DeleteObject(map);
        DeleteDC(dc);
    }
}

fn all(a: &App, p: &mut Pen) {
    let (w, h) = size(a);
    p.fill(Box2 { x: 0.0, y: 0.0, w, h }, BACK);
    p.fill(Box2 { x: 0.0, y: 0.0, w: SIDE_W, h: h - BAR_H }, SIDE);
    p.text(Box2 { x: 24.0, y: 20.0, w: SIDE_W - 30.0, h: 34.0 }, "WELCOME TO VICE", p.fonts.big, TEXT);
    for (n, name) in NAMES.iter().enumerate() {
        let b = Box2 { x: 0.0, y: 84.0 + n as f32 * 46.0, w: SIDE_W - 16.0, h: 42.0 };
        let here = a.page == n;
        if here {
            p.slant(b, TEXT);
        } else if p.lit(&Act::Page(n)) {
            p.slant(b, OVER);
        }
        p.text(Box2 { x: 24.0, w: b.w - 40.0, ..b }, &name.to_uppercase(), p.fonts.head, if here { BACK } else { TEXT });
        p.on(b, Act::Page(n));
    }
    p.wrap(
        Box2 { x: 24.0, y: h - BAR_H - 74.0, w: SIDE_W - 44.0, h: 64.0 },
        "Sem arquivos do jogo. Use a sua própria cópia, tirada do seu console.",
        p.fonts.small,
        FAINT,
    );
    let x = SIDE_W + 36.0;
    let area = Box2 { x, y: TOP, w: w - x - 36.0, h: h - BAR_H - TOP };
    p.text(Box2 { x, y: 26.0, w: area.w, h: 48.0 }, &NAMES[a.page].to_uppercase(), p.fonts.title, TEXT);
    match a.page {
        HOME => home(a, p, area),
        1 => play(a, p, area),
        2 => install(a, p, area),
        3 => prepare(a, p, area),
        SETTINGS => settings(a, p, area),
        FOLDERS => folders(a, p, area),
        _ => log(a, p, area),
    }
    bar(a, p, w, h);
}

/// One thing of the PC on the main page: its name, how it stands, maybe a button.
fn entry(p: &mut Pen, (x, y, w): (f32, f32, f32), name: &str, (value, color): (&str, COLORREF), button: Option<(&str, Act, bool)>) {
    let text_w = if button.is_some() { w - 120.0 } else { w };
    p.text(Box2 { x, y, w: text_w, h: 22.0 }, &name.to_uppercase(), p.fonts.head, TEXT);
    p.text(Box2 { x, y: y + 22.0, w: text_w, h: 22.0 }, value, p.fonts.small, color);
    if let Some((label, act, able)) = button {
        p.button(Box2 { x: x + w - 110.0, y: y + 5.0, w: 110.0, h: 34.0 }, label, act, false, able);
    }
}

/// The last lines of what runs (or ran), as the log page shows them.
fn log_tail(a: &App, p: &mut Pen, b: Box2, title: &str) {
    let log = lock(&a.shared.log);
    let lines: Vec<&(Kind, String)> = log.iter().filter(|l| !l.1.is_empty()).collect();
    let fit = ((b.h - 30.0) / 18.0).floor().max(0.0) as usize;
    if lines.is_empty() || fit == 0 {
        return;
    }
    p.text(Box2 { h: 26.0, ..b }, title, p.fonts.head, DIM);
    for (n, (kind, text)) in lines[lines.len().saturating_sub(fit)..].iter().enumerate() {
        let color = match kind {
            Kind::Good => GOOD,
            Kind::Warn => WARN,
            Kind::Bad => BAD,
            Kind::Dim => FAINT,
            Kind::Head => DIM,
            Kind::Plain => TEXT,
        };
        let text = if *kind == Kind::Head { text.to_uppercase() } else { text.replace('\t', "    ") };
        p.text(Box2 { x: b.x, y: b.y + 30.0 + n as f32 * 18.0, w: b.w, h: 18.0 }, &text, p.fonts.mono, color);
    }
}

/// What a version says of itself, in a few plain lines.
fn plain_notes(body: &str, most: usize) -> Vec<String> {
    body.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#') && !l.starts_with("![") && !l.starts_with('<') && !l.contains("SHA-256"))
        .map(|l| l.trim_start_matches(['*', '-', '>', ' ']).replace("**", "").replace('`', ""))
        .filter(|l| !l.is_empty())
        .take(most)
        .collect()
}

/// The newest version on GitHub against the one here: what to say, its color, whether to offer it.
fn latest_word(a: &App, news: &crate::steps::News) -> (String, COLORREF, bool) {
    match &news.releases {
        None => ("procurando...".into(), DIM, false),
        Some(Err(e)) => (format!("sem resposta ({e})"), WARN, false),
        Some(Ok(all)) => match update::latest(all) {
            None => ("nenhuma versão publicada ainda".into(), DIM, false),
            Some(r) if a.git => (format!("{} (atualize esta pasta pelo git)", r.tag), DIM, false),
            Some(r) if !a.version.is_empty() && !update::newer(&r.tag, &a.version) => (format!("{}: em dia", r.tag), GOOD, false),
            Some(r) => (format!("{} de {}: nova", r.tag, r.date), WARN, true),
        },
    }
}

fn home(a: &App, p: &mut Pen, b: Box2) {
    if !a.ready.project {
        return installer(a, p, b);
    }
    let free = !a.shared.busy.load(SeqCst);
    let news = lock(&a.shared.news).clone();
    let half = (b.w * 0.5).floor();
    let lw = half - 24.0;
    p.text(Box2 { x: b.x, y: b.y, w: lw, h: 26.0 }, "VERSÃO", p.fonts.head, DIM);
    let mut y = b.y + 32.0;
    let here = if a.git {
        "clone do git".to_owned()
    } else if a.version.is_empty() {
        "não diz (baixada à mão)".to_owned()
    } else {
        a.version.clone()
    };
    p.fact(b.x, y, lw, "Esta pasta", &here, TEXT);
    let (text, color, can) = latest_word(a, &news);
    p.fact(b.x, y + 28.0, lw, "No GitHub", &text, color);
    y += 66.0;
    p.button(Box2 { x: b.x, y, w: 170.0, h: 40.0 }, "Atualizar", Act::Run(Step::Update), can, free && can);
    let look = if news.looking { "Procurando" } else { "Procurar" };
    p.button(Box2 { x: b.x + 180.0, y, w: 150.0, h: 40.0 }, look, Act::Look, false, !news.looking);
    y += 62.0;

    p.text(Box2 { x: b.x, y, w: lw, h: 26.0 }, "ESTE PC", p.fonts.head, DIM);
    y += 32.0;
    let have = if a.card.nvidia { update::nvidia_version(&a.card.driver).unwrap_or_else(|| a.card.driver.clone()) } else { a.card.driver.clone() };
    let site = |url: &str| Some(("Site", Act::Web(url.into()), true));
    let (value, color, button) = if !a.card.nvidia {
        (format!("{}, {have}", a.card.name), TEXT, site(if a.card.name.contains("Intel") { "https://www.intel.com/content/www/us/en/download-center/home.html" } else { "https://www.amd.com/support" }))
    } else {
        match &news.driver {
            None => (format!("{have}: procurando o mais novo na NVIDIA..."), DIM, None),
            Some(Ok(d)) if update::newer_driver(&d.version, &have) => {
                (format!("{have}; novo: {} de {}", d.version, d.date), WARN, Some(("Baixar", Act::Web(d.page.clone()), true)))
            }
            Some(Ok(d)) => (format!("{have}: em dia (o mais novo é {})", d.version), GOOD, None),
            Some(Err(e)) => (format!("{have}: não consegui ver ({e})"), DIM, site("https://www.nvidia.com/drivers")),
        }
    };
    entry(p, (b.x, y, lw), "Driver da placa", (&value, color), button);
    y += 52.0;
    let tools = *lock(&a.shared.tools);
    let rust = match (&news.rust, tools.map(|t| t.0)) {
        (_, Some(false)) => ("falta o Rust".to_owned(), WARN),
        (Some((ch, Some(true))), _) => (format!("Rust {ch}"), GOOD),
        (Some((ch, _)), _) => (format!("Rust {ch} baixa ao compilar"), WARN),
        (None, _) => ("Rust".to_owned(), DIM),
    };
    let msvc = match (tools.map(|t| t.1), &news.msvc) {
        (Some(false), _) => ("faltam as MSVC".to_owned(), WARN),
        (_, Some(v)) => (format!("Build Tools {v}"), GOOD),
        _ => ("Build Tools".to_owned(), DIM),
    };
    let color = if rust.1 == WARN || msvc.1 == WARN { WARN } else { rust.1 };
    entry(p, (b.x, y, lw), "Ferramentas", (&format!("{} · {}", rust.0, msvc.0), color), Some(("Atualizar", Act::Run(Step::Tools), free)));
    y += 52.0;
    let (value, color, button) = match (a.card.nvidia, &a.ctx.sdk) {
        (false, _) => ("só para placas NVIDIA RTX".to_owned(), DIM, None),
        (_, Some(_)) => (format!("Streamline 2.14.16, o do projeto · DLSS {}", if a.dlss.is_empty() { "?" } else { &a.dlss }), GOOD, None),
        _ => ("não instalado".to_owned(), WARN, Some(("Instalar", Act::Run(Step::Install(Part::Dlss)), free))),
    };
    entry(p, (b.x, y, lw), "DLSS", (&value, color), button);
    y += 62.0;
    log_tail(a, p, Box2 { x: b.x, y, w: lw, h: b.y + b.h - y }, "AGORA");

    // What is new, and what was done here.
    let x = b.x + half + 6.0;
    let w = b.w - half - 6.0;
    p.text(Box2 { x, y: b.y, w, h: 26.0 }, "NOVIDADES", p.fonts.head, DIM);
    p.button(Box2 { x: x + w - 150.0, y: b.y - 4.0, w: 150.0, h: 30.0 }, "Todas", Act::Web(format!("https://github.com/{}/releases", update::REPO)), false, true);
    let mut y = b.y + 36.0;
    let bottom = b.y + b.h - 96.0;
    match &news.releases {
        Some(Ok(all)) if !all.is_empty() => {
            for r in all {
                if y + 70.0 > bottom {
                    break;
                }
                p.text(Box2 { x, y, w: w - 90.0, h: 24.0 }, &format!("{}  ·  {}", r.tag, r.date), p.fonts.head, TEXT);
                if r.tag == a.version {
                    p.right(Box2 { x, y, w, h: 24.0 }, "instalada", p.fonts.small, GOOD);
                }
                y += 24.0;
                if r.name != r.tag {
                    p.text(Box2 { x, y, w, h: 20.0 }, &r.name, p.fonts.body, TEXT);
                    y += 21.0;
                }
                let notes = plain_notes(&r.body, 4);
                if !notes.is_empty() {
                    let h = (bottom - y).min(58.0);
                    p.lines_fit(Box2 { x, y, w, h }, &notes, p.fonts.small, DIM);
                    y += h;
                }
                y += 12.0;
            }
        }
        Some(Ok(_)) => p.text(Box2 { x, y, w, h: 22.0 }, "Nenhuma versão publicada ainda.", p.fonts.small, DIM),
        Some(Err(_)) => p.text(Box2 { x, y, w, h: 22.0 }, "Sem resposta do GitHub agora.", p.fonts.small, DIM),
        None => p.text(Box2 { x, y, w, h: 22.0 }, "Procurando...", p.fonts.small, DIM),
    }
    let y = bottom + 10.0;
    p.fill(Box2 { x, y, w, h: 1.0 }, PANEL);
    p.text(Box2 { x, y: y + 6.0, w, h: 24.0 }, "FEITO AQUI", p.fonts.head, DIM);
    if a.history.is_empty() {
        p.text(Box2 { x, y: y + 32.0, w, h: 18.0 }, "Nenhuma instalação ou atualização ainda.", p.fonts.small, FAINT);
    }
    for (n, line) in a.history.iter().rev().take(3).enumerate() {
        p.text(Box2 { x, y: y + 32.0 + n as f32 * 18.0, w, h: 18.0 }, line, p.fonts.small, DIM);
    }
}

/// The main page out of any project: where to install, and the button.
fn installer(a: &App, p: &mut Pen, b: Box2) {
    let free = !a.shared.busy.load(SeqCst);
    let news = lock(&a.shared.news).clone();
    p.text(Box2 { h: 26.0, ..b }, "INSTALAR NESTE PC", p.fonts.head, DIM);
    p.wrap(
        Box2 { y: b.y + 32.0, h: 66.0, ..b },
        "O WelcomeToVice ainda não está neste PC. O instalador baixa do GitHub só o código do projeto (nada do jogo), \
         põe este launcher junto, cria atalhos na Área de Trabalho e no Menu Iniciar e aparece em Aplicativos do Windows, \
         de onde se desinstala. A cópia do jogo continua sendo a sua.",
        p.fonts.body,
        TEXT,
    );
    let mut y = b.y + 112.0;
    let to = a.install_to();
    p.text(Box2 { x: b.x, y, w: 130.0, h: 40.0 }, "PASTA", p.fonts.head, TEXT);
    let path_flags = DT_SINGLELINE | DT_VCENTER | DT_PATH_ELLIPSIS;
    p.text_flags(Box2 { x: b.x + 130.0, y, w: b.w - 290.0, h: 40.0 }, &to.display().to_string(), p.fonts.body, TEXT, path_flags);
    p.button(Box2 { x: b.x + b.w - 130.0, y: y + 2.0, w: 130.0, h: 36.0 }, "Escolher", Act::Pick(Place::Install), false, free);
    y += 40.0;
    let (room, color) = match pc::free_gb(&to) {
        Some(f) if f < 15.0 => (format!("Só {f:.0} GB livres nesse disco: o programa compilado ocupa uns 10 GB."), WARN),
        Some(f) => (format!("{f:.0} GB livres nesse disco (o programa compilado ocupa uns 10 GB)."), DIM),
        None => (String::new(), DIM),
    };
    let why = update::cannot_install(&to);
    let (room, color) = match &why {
        Some(w) => (w.clone(), WARN),
        None => (room, color),
    };
    p.text(Box2 { x: b.x + 130.0, y, w: b.w - 130.0, h: 22.0 }, &room, p.fonts.small, color);
    y += 40.0;
    let (text, color, ready) = match &news.releases {
        None => ("procurando a mais nova...".to_owned(), DIM, false),
        Some(Err(e)) => (format!("sem resposta do GitHub ({e})"), BAD, false),
        Some(Ok(all)) => match update::latest(all) {
            Some(r) => (format!("{} de {}", r.tag, r.date), GOOD, true),
            None => ("nenhuma publicada ainda".to_owned(), WARN, false),
        },
    };
    p.fact(b.x, y, b.w, "Versão", &text, color);
    y += 46.0;
    p.button(Box2 { x: b.x, y, w: 230.0, h: 60.0 }, "Instalar", Act::Run(Step::Setup), true, free && ready && why.is_none());
    p.button(Box2 { x: b.x + 250.0, y, w: 230.0, h: 60.0 }, "Já tenho a pasta", Act::Pick(Place::Root), false, free);
    if !ready && !news.looking {
        p.button(Box2 { x: b.x + 500.0, y, w: 150.0, h: 60.0 }, "Procurar", Act::Look, false, true);
    }
    y += 84.0;
    log_tail(a, p, Box2 { x: b.x, y, w: b.w, h: b.y + b.h - y }, "AGORA");
}

fn pipelines_word(a: &App) -> (&'static str, COLORREF) {
    match (a.ready.known, a.ready.warm) {
        (false, _) => ("depois da primeira partida", DIM),
        (_, true) => ("prontas", GOOD),
        _ => ("a preparar", WARN),
    }
}

fn play(a: &App, p: &mut Pen, b: Box2) {
    let free = !a.shared.busy.load(SeqCst);
    let r = a.ready;
    let word = |ok: bool, yes: &'static str, no: &'static str| if ok { (yes, GOOD) } else { (no, WARN) };
    let left = (b.w * 0.46).floor();
    p.text(Box2 { h: 26.0, ..b }, "ESTADO", p.fonts.head, DIM);
    let mut y = b.y + 34.0;
    for (name, (value, color)) in [
        ("Pastas", word(r.configured, "configuradas", "a configurar")),
        ("Programa", word(r.built, "compilado", "a compilar")),
        ("Shaders", word(r.shaders, "prontos", "a preparar")),
        ("Pipelines", pipelines_word(a)),
    ] {
        p.fact(b.x, y, left, name, value, color);
        y += 30.0;
    }
    let dlss = a.ctx.all.get("VICTORY_DLSS").is_some_and(|v| v == "1");
    p.fact(b.x, y, left, "DLSS", if dlss { "ligado" } else if a.ctx.sdk.is_none() { "não instalado" } else { "desligado" }, TEXT);
    p.fact(b.x, y + 30.0, left, "Placa", &a.card.name, TEXT);
    p.fact(b.x, y + 60.0, left, "Driver", &a.card.driver, TEXT);

    let x = b.x + left + 30.0;
    let w = b.w - left - 30.0;
    p.text(Box2 { x, y: b.y, w, h: 26.0 }, "MAIS USADOS", p.fonts.head, DIM);
    let mut y = b.y + 34.0;
    let console = Setting {
        name: String::new(),
        title: "Perfil".into(),
        group: String::new(),
        help: String::new(),
        choices: Vec::new(),
        value: String::new(),
    };
    let row = Box2 { x, y, w, h: ROW };
    let picked = p.focus.as_ref() == Some(&Act::Console);
    if picked || p.hover.as_ref() == Some(&Act::Console) {
        p.fill(Box2 { h: ROW - 2.0, ..row }, if picked { TEXT } else { OVER });
    }
    let ink = if picked { BACK } else { TEXT };
    let half = (w * 0.56).floor();
    p.text(Box2 { x: x + 14.0, w: half - 20.0, ..row }, &console.title, p.fonts.body, ink);
    let name = if a.kept.console == "series-x" { "Series X" } else { "Series S" };
    p.center(Box2 { x: x + half + 34.0, w: w - half - 68.0, ..row }, name, p.fonts.body, ink);
    for (at, mark) in [(x + half, "\u{25C4}"), (x + w - 34.0, "\u{25BA}")] {
        p.center(Box2 { x: at, w: 34.0, ..row }, mark, p.fonts.small, if picked { FAINT } else { DIM });
    }
    p.on(row, Act::Console);
    y += ROW;
    for name in [
        "VICTORY_BVH_BUILDER",
        "VICTORY_DLSS",
        "VICTORY_FRAMEGEN",
        "VICTORY_TC_SET",
        "VICTORY_TEXTURE_DROP",
        "VICTORY_FRAME_INTERVAL_MS",
    ] {
        if let Some(s) = a.base.iter().find(|s| s.name == name) {
            p.setting(a, Box2 { x, y, w, h: ROW }, s);
            y += ROW;
        }
    }
    let by = b.y + b.h - 92.0;
    let can_play = free && r.settings && r.configured && r.built;
    p.button(Box2 { x: b.x, y: by, w: 230.0, h: 60.0 }, "Jogar", Act::Run(Step::Play), true, can_play);
    p.button(Box2 { x: b.x + 250.0, y: by, w: 190.0, h: 60.0 }, "Preparar tudo", Act::Run(Step::All), false, free && r.project && r.settings);
    let note = if !r.project {
        "Não achei a pasta do projeto: escolha em Pastas."
    } else if !r.settings {
        if a.kept.base.is_empty() {
            "Faltam os ajustes do projeto: esta pasta é antiga. Baixe o projeto de novo e ponha o launcher nela."
        } else {
            "O arquivo de ajustes escolhido em Pastas está vazio."
        }
    } else if !r.configured {
        "Comece por Pastas: diga onde está a sua cópia do jogo."
    } else if !r.built || !r.shaders {
        "Falta preparar: use Preparar tudo."
    } else if !r.known {
        "A primeira partida é lenta e anota as pipelines. Jogue alguns minutos e feche."
    } else {
        ""
    };
    p.wrap(Box2 { x: b.x + 460.0, y: by + 10.0, w: b.w - 460.0, h: 50.0 }, note, p.fonts.small, WARN);
}

/// A step: its name, what it does, how it stands, whether it can be done now.
type Offer = (&'static str, &'static str, Step, (&'static str, COLORREF), bool);

fn prepare(a: &App, p: &mut Pen, b: Box2) {
    let free = !a.shared.busy.load(SeqCst) && a.ready.project;
    let r = a.ready;
    let ok = |done: bool| if done { ("pronto", GOOD) } else { ("a fazer", WARN) };
    let steps: [Offer; 7] = [
        ("Tudo, na ordem", "Verifica, compila, traduz os shaders que faltam e prepara as pipelines.", Step::All, ("", DIM), true),
        ("Verificar o PC", "Rust, ferramentas MSVC, DLSS, memória e disco. Oferece o que falta.", Step::Check, ("", DIM), true),
        ("Compilar o programa", "Alguns minutos na primeira vez; depois só o que mudou.", Step::Build, ok(r.built), true),
        ("Preparar os shaders", "Uns 10 minutos. De novo quando o tradutor ou certos ajustes mudam.", Step::Shaders, ok(r.shaders), r.built),
        (
            "Pipelines usadas",
            "As das suas partidas. De novo a cada driver e após lugares novos.",
            Step::Pipelines("--used"),
            pipelines_word(a),
            r.built,
        ),
        ("Pipelines parecidas", "Outros estados dos mesmos shaders: menos engasgos em lugares novos.", Step::Pipelines("--near"), ("", DIM), r.known),
        ("Todas as pipelines", "Tudo o que o jogo já criou. Leva horas; dá para parar e continuar.", Step::Pipelines(""), ("", DIM), r.known),
    ];
    let mut y = b.y;
    for (name, help, step, (word, color), able) in steps {
        p.fill(Box2 { x: b.x, y: y + 62.0, w: b.w, h: 1.0 }, PANEL);
        p.text(Box2 { x: b.x, y: y + 4.0, w: b.w - 280.0, h: 28.0 }, &name.to_uppercase(), p.fonts.head, TEXT);
        p.text(Box2 { x: b.x, y: y + 32.0, w: b.w - 340.0, h: 22.0 }, help, p.fonts.small, DIM);
        p.right(Box2 { x: b.x + b.w - 350.0, y: y + 6.0, w: 200.0, h: 46.0 }, word, p.fonts.small, color);
        p.button(Box2 { x: b.x + b.w - 130.0, y: y + 11.0, w: 130.0, h: 38.0 }, "Fazer", Act::Run(step), false, free && able);
        y += 66.0;
    }
    let on = a.ctx.auto_warm;
    p.text(Box2 { x: b.x, y: y + 4.0, w: b.w - 280.0, h: 28.0 }, "DEPOIS DE JOGAR", p.fonts.head, TEXT);
    p.text(
        Box2 { x: b.x, y: y + 32.0, w: b.w - 340.0, h: 22.0 },
        "Prepara sozinho as pipelines novas quando o jogo fecha. Dá para parar; continua da próxima vez.",
        p.fonts.small,
        DIM,
    );
    p.right(Box2 { x: b.x + b.w - 350.0, y: y + 6.0, w: 200.0, h: 46.0 }, if on { "ligado" } else { "desligado" }, p.fonts.small, if on { GOOD } else { DIM });
    p.button(Box2 { x: b.x + b.w - 130.0, y: y + 11.0, w: 130.0, h: 38.0 }, "Mudar", Act::AutoWarm, false, true);
}

/// A thing that can be installed: its name, what it is, how it stands, what its button says and does, whether now.
type Thing = (&'static str, String, (&'static str, COLORREF), &'static str, Act, bool);

fn install(a: &App, p: &mut Pen, b: Box2) {
    let free = !a.shared.busy.load(SeqCst);
    let tools = *lock(&a.shared.tools);
    let word = |there: Option<bool>| match there {
        Some(true) => ("instalado", GOOD),
        Some(false) => ("falta", WARN),
        None => ("", DIM),
    };
    let (rust, msvc) = (tools.map(|t| t.0), tools.map(|t| t.1));
    let (ram, commit) = pc::memory();
    let dlss = match (a.card.nvidia, a.ctx.sdk.is_some()) {
        (false, _) => ("só para placas NVIDIA", DIM),
        (_, true) => ("instalado", GOOD),
        _ => ("não instalado", WARN),
    };
    let site = if a.card.nvidia { "https://www.nvidia.com/drivers" } else { "https://www.amd.com/support" };
    let have = if a.card.nvidia { update::nvidia_version(&a.card.driver).unwrap_or_else(|| a.card.driver.clone()) } else { a.card.driver.clone() };
    let newest = match &lock(&a.shared.news).driver {
        Some(Ok(d)) if update::newer_driver(&d.version, &have) => Some(d.clone()),
        _ => None,
    };
    let (driver_word, driver_button, driver_act) = match &newest {
        Some(d) => (("há um novo", WARN), "Baixar", Act::Web(d.page.clone())),
        None => (("", DIM), "Abrir o site", Act::Web(site.into())),
    };
    let driver_help = match &newest {
        Some(d) => format!("{}, driver {have}; o {} saiu em {}. Depois de trocar, prepare as pipelines.", a.card.name, d.version, d.date),
        None => format!("{}, driver {have}. Depois de trocar, prepare as pipelines.", a.card.name),
    };
    let part = |part: Part| Act::Run(Step::Install(part));
    let things: [Thing; 5] = [
        ("Rust", "Compila o programa. Pelo winget.".into(), word(rust), "Instalar", part(Part::Rust), free && rust == Some(false)),
        (
            "Ferramentas MSVC",
            "O compilador C++ da Microsoft, alguns GB. Pelo winget.".into(),
            word(msvc),
            "Instalar",
            part(Part::Msvc),
            free && msvc == Some(false),
        ),
        (
            "DLSS",
            "NVIDIA Streamline 2.14.16, 263 MB, do GitHub da própria NVIDIA.".into(),
            dlss,
            "Instalar",
            part(Part::Dlss),
            free && a.card.nvidia && a.ctx.sdk.is_none(),
        ),
        ("Driver da placa", driver_help, driver_word, driver_button, driver_act, true),
        (
            "Arquivo de paginação",
            format!("{ram:.0} GB de RAM, {commit:.0} GB com ele; o bom é {COMMIT:.0} ou mais. Avançado > Memória virtual."),
            if commit < COMMIT { ("pequeno", WARN) } else { ("bom", GOOD) },
            "Abrir",
            Act::Open("SystemPropertiesPerformance.exe"),
            true,
        ),
    ];
    let mut y = b.y;
    for (name, help, (word, color), button, act, able) in things {
        p.fill(Box2 { x: b.x, y: y + 62.0, w: b.w, h: 1.0 }, PANEL);
        p.text(Box2 { x: b.x, y: y + 4.0, w: b.w - 350.0, h: 28.0 }, &name.to_uppercase(), p.fonts.head, TEXT);
        p.text(Box2 { x: b.x, y: y + 32.0, w: b.w - 160.0, h: 22.0 }, &help, p.fonts.small, DIM);
        p.right(Box2 { x: b.x + b.w - 350.0, y: y + 4.0, w: 190.0, h: 28.0 }, word, p.fonts.small, color);
        p.button(Box2 { x: b.x + b.w - 140.0, y: y + 11.0, w: 140.0, h: 38.0 }, button, act, false, able);
        y += 66.0;
    }
    p.wrap(
        Box2 { x: b.x, y: y + 14.0, w: b.w, h: 44.0 },
        "Nada é instalado sem você confirmar. Nada do jogo é baixado: a cópia é a sua.",
        p.fonts.small,
        FAINT,
    );
}

fn settings(a: &App, p: &mut Pen, b: Box2) {
    let shown = view(a);
    let all = rows(a);
    let clip = Box2 { h: shown, ..b };
    let rect = p.rect(clip);
    p.clip = Some(rect);
    // SAFETY: the region is copied by the surface, then freed.
    unsafe {
        let region = CreateRectRgn(rect.left, rect.top, rect.right, rect.bottom);
        SelectClipRgn(p.dc, region);
        DeleteObject(region);
    }
    let mut y = b.y - a.scroll[SETTINGS].min(most_scroll(a));
    let w = b.w - 18.0;
    for (n, row) in all.iter().enumerate() {
        if y > b.y - ROW && y < b.y + shown {
            match row {
                Some(s) => p.setting(a, Box2 { x: b.x, y, w, h: ROW }, s),
                None => {
                    let name = all.get(n + 1).and_then(|s| s.as_ref()).map(|s| s.group.to_uppercase()).unwrap_or_default();
                    p.text(Box2 { x: b.x, y: y + 6.0, w, h: ROW - 6.0 }, &name, p.fonts.head, DIM);
                }
            }
        }
        y += ROW;
    }
    // SAFETY: no clip again.
    unsafe { SelectClipRgn(p.dc, std::ptr::null_mut()) };
    p.clip = None;
    if all.is_empty() {
        p.text(Box2 { h: 30.0, ..b }, &format!("Nenhum ajuste em {}.", a.base_file().display()), p.fonts.body, WARN);
    }
    let whole = all.len() as f32 * ROW + 10.0;
    if whole > shown {
        let x = b.x + b.w - 6.0;
        p.fill(Box2 { x, y: b.y, w: 6.0, h: shown }, PANEL);
        let part = (shown / whole * shown).max(24.0);
        let at = a.scroll[SETTINGS] / most_scroll(a).max(1.0) * (shown - part);
        p.fill(Box2 { x, y: b.y + at, w: 6.0, h: part }, FAINT);
    }
    // What the one under the mouse (or chosen) does.
    let y = b.y + shown + 8.0;
    p.fill(Box2 { x: b.x, y, w: b.w, h: 1.0 }, PANEL);
    let name = match (p.hover, p.focus) {
        (Some(Act::Use(n) | Act::Turn(n, _)), _) | (_, Some(Act::Use(n))) => Some(n.clone()),
        _ => None,
    };
    let right = 330.0;
    if let Some(s) = name.and_then(|n| all.iter().flatten().find(|s| s.name == n)) {
        let default = if s.value.is_empty() { "vazio" } else { &s.value };
        p.text(Box2 { x: b.x, y: y + 8.0, w: b.w - right, h: 22.0 }, &format!("{}   padrão: {default}", s.name), p.fonts.mono, DIM);
        p.wrap(Box2 { x: b.x, y: y + 32.0, w: b.w - right, h: 46.0 }, &s.help, p.fonts.small, TEXT);
    } else {
        p.wrap(
            Box2 { x: b.x, y: y + 10.0, w: b.w - right, h: 66.0 },
            "Setas ou W/S escolhem, A/D mudam, F2 escreve o valor, Delete ou o botão direito volta ao padrão. Vale na próxima vez que abrir o jogo.",
            p.fonts.small,
            DIM,
        );
    }
    let bx = b.x + b.w - right + 10.0;
    p.button(Box2 { x: bx, y: y + 16.0, w: 150.0, h: 40.0 }, "Acrescentar", Act::Add, false, true);
    if let Some(h) = p.hits.last_mut() {
        // (The field is wider than the button.)
        h.edit_from -= (250.0 * p.s) as i32;
    }
    p.button(Box2 { x: bx + 160.0, y: y + 16.0, w: 160.0, h: 40.0 }, "Tudo ao padrão", Act::ResetAll, false, !a.over.is_empty());
}

fn folders(a: &App, p: &mut Pen, b: Box2) {
    let free = !a.shared.busy.load(SeqCst);
    let lines: [(&str, &str, Place, bool); 7] = [
        ("Projeto", "A pasta deste programa, com o código.", Place::Root, false),
        ("Jogo", "A SUA cópia, tirada do seu console.", Place::Game, false),
        ("Cache", "Shaders e pipelines. Disco rápido, 30 GB ou mais.", Place::Cache, false),
        ("Saves", "Saves, configurações do jogo e crashes.log.", Place::Data, false),
        ("Streamline", "Para o DLSS: a pasta bin\\x64 do SDK. A página Instalar preenche.", Place::Streamline, !a.kept.streamline.is_empty()),
        ("Ajustes", "O arquivo de ajustes: o do projeto, ou um config.cmd seu.", Place::Base, !a.kept.base.is_empty()),
        ("Mudanças", "O que você muda aqui e o que o menu F1 do jogo salva.", Place::Changes, !a.kept.changes.is_empty()),
    ];
    let mut y = b.y;
    for (name, help, place, clear) in lines {
        let path = a.place(place);
        let shown = if path.as_os_str().is_empty() { "a escolher".to_owned() } else { path.display().to_string() };
        let missing = path.as_os_str().is_empty() && place != Place::Streamline;
        p.fill(Box2 { x: b.x, y: y + 60.0, w: b.w, h: 1.0 }, PANEL);
        p.text(Box2 { x: b.x, y: y + 4.0, w: 130.0, h: 52.0 }, &name.to_uppercase(), p.fonts.head, TEXT);
        let exe = place == Place::Game && !a.ctx.game.as_os_str().is_empty();
        let w = b.w - 130.0 - if exe { 400.0 } else if clear { 270.0 } else { 150.0 };
        let path_flags = DT_SINGLELINE | DT_VCENTER | DT_PATH_ELLIPSIS;
        p.text_flags(Box2 { x: b.x + 130.0, y: y + 6.0, w, h: 26.0 }, &shown, p.fonts.body, if missing { WARN } else { TEXT }, path_flags);
        p.text(Box2 { x: b.x + 130.0, y: y + 31.0, w, h: 22.0 }, help, p.fonts.small, DIM);
        let x = b.x + b.w - 130.0;
        p.button(Box2 { x, y: y + 11.0, w: 130.0, h: 38.0 }, "Escolher", Act::Pick(place), false, free);
        if clear {
            p.button(Box2 { x: x - 120.0, y: y + 11.0, w: 110.0, h: 38.0 }, if place == Place::Streamline { "Tirar" } else { "Padrão" }, Act::Clear(place), false, free);
        } else if exe {
            let name = a.ctx.exe.file_name().map_or("Executável".into(), |n| n.to_string_lossy().into_owned());
            let wide = (p.width(&name.to_uppercase(), p.fonts.head) + 24.0).clamp(110.0, 240.0);
            p.button(Box2 { x: x - wide - 10.0, y: y + 11.0, w: wide, h: 38.0 }, &name, Act::Exe, false, free);
        }
        y += 64.0;
    }
}

fn log(a: &App, p: &mut Pen, b: Box2) {
    let line = 19.0;
    let shown = view(a);
    let log = lock(&a.shared.log);
    if log.is_empty() {
        p.text(Box2 { h: 30.0, ..b }, "Nada rodou ainda nesta vez.", p.fonts.body, DIM);
    }
    // (Scrolled from its end: new lines come in below.)
    let fit = (shown / line).floor() as usize;
    let back = (a.scroll[LOG] / line) as usize;
    let end = log.len().saturating_sub(back.min(log.len().saturating_sub(fit)));
    let from = end.saturating_sub(fit);
    for (n, (kind, text)) in log[from..end].iter().enumerate() {
        let (font, color) = match kind {
            Kind::Plain => (p.fonts.mono, TEXT),
            Kind::Head => (p.fonts.head, TEXT),
            Kind::Good => (p.fonts.mono, GOOD),
            Kind::Warn => (p.fonts.mono, WARN),
            Kind::Bad => (p.fonts.mono, BAD),
            Kind::Dim => (p.fonts.mono, FAINT),
        };
        let text = if *kind == Kind::Head { text.to_uppercase() } else { text.replace('\t', "    ") };
        p.text(Box2 { x: b.x, y: b.y + n as f32 * line, w: b.w, h: line }, &text, font, color);
    }
    drop(log);
    p.button(Box2 { x: b.x + b.w - 170.0, y: 32.0, w: 170.0, h: 38.0 }, "Pasta dos logs", Act::Logs, false, true);
}

fn bar(a: &App, p: &mut Pen, w: f32, h: f32) {
    let y = h - BAR_H;
    p.fill(Box2 { x: 0.0, y, w, h: BAR_H }, PANEL);
    let task = lock(&a.shared.task).clone();
    let Some((name, since, stoppable)) = task else {
        let last = lock(&a.shared.log).iter().rev().find(|l| !l.1.is_empty()).cloned();
        let (text, color) = match last {
            Some((Kind::Bad, t)) => (t, BAD),
            Some((Kind::Warn, t)) => (t, WARN),
            Some((_, t)) => (t, DIM),
            None => ("Pronto.".into(), DIM),
        };
        p.text(Box2 { x: 24.0, y, w: w - 48.0, h: BAR_H }, &text, p.fonts.body, color);
        return;
    };
    p.text(Box2 { x: 24.0, y, w: 260.0, h: BAR_H }, &format!("{}  {}", name.to_uppercase(), took(since)), p.fonts.head, TEXT);
    let progress = *lock(&a.shared.progress);
    let mut b = Box2 { x: 290.0, y, w: w - 290.0 - 150.0, h: BAR_H };
    if let Some((done, all)) = progress {
        let line = Box2 { x: b.x, y: y + 24.0, w: 260.0_f32.min(b.w * 0.5), h: 6.0 };
        p.fill(line, OVER);
        p.fill(Box2 { w: line.w * (done as f32 / all as f32).min(1.0), ..line }, TEXT);
        b.x += line.w + 16.0;
        b.w -= line.w + 16.0;
    }
    let last = lock(&a.shared.log).iter().rev().find(|l| !l.1.is_empty()).map(|l| l.1.clone()).unwrap_or_default();
    // (So many are bytes of a download, not pipelines.)
    let text = match progress {
        Some((done, all)) if all > 1 << 24 => format!("{} de {} MB", done >> 20, all >> 20),
        _ => last,
    };
    p.text(b, text.trim(), p.fonts.small, DIM);
    if stoppable {
        p.button(Box2 { x: w - 134.0, y: y + 9.0, w: 110.0, h: 36.0 }, "Parar", Act::Stop, false, true);
    }
}
