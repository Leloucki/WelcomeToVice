//! How the window looks: dark cards with round corners, pills and a picture of its own, after the
//! game's site; every paint makes the list of what can be clicked ([`Hit`]).
//!
//! Shapes are painted straight into the window's picture, smoothed at their edges; the text is GDI's,
//! written over them.

use std::cell::RefCell;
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

/// A color.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rgb(u8, u8, u8);

impl Rgb {
    const fn hex(v: u32) -> Rgb {
        Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }
    /// `t` of the way to `to`.
    fn mix(self, to: Rgb, t: f32) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        let f = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t + 0.5) as u8;
        Rgb(f(self.0, to.0), f(self.1, to.1), f(self.2, to.2))
    }
    const fn gdi(self) -> COLORREF {
        self.0 as u32 | (self.1 as u32) << 8 | (self.2 as u32) << 16
    }
}

const BACK: Rgb = Rgb::hex(0x0E0F1B);
const CARD: Rgb = Rgb::hex(0x1A1B2E);
/// A row under the mouse, and the chosen one.
const LIFT: Rgb = Rgb::hex(0x25273F);
const PICK: Rgb = Rgb::hex(0x30325A);
const LINE: Rgb = Rgb::hex(0x2A2B44);
/// A pill that cannot be used now.
const OFF: Rgb = Rgb::hex(0x23243A);
const TEXT: Rgb = Rgb::hex(0xFFFFFF);
const DIM: Rgb = Rgb::hex(0xC9C6DC);
const FAINT: Rgb = Rgb::hex(0x7A7893);
const TITLE: Rgb = Rgb::hex(0xFCEBA6);
const PINK: Rgb = Rgb::hex(0xFFB6CF);
const PEACH: Rgb = Rgb::hex(0xFFD3A8);
const LIME: Rgb = Rgb::hex(0xE3F59B);
/// Words on a light pill.
const INK: Rgb = Rgb::hex(0x1A1326);
const RED: Rgb = Rgb::hex(0xFF8F8F);
const GOOD: Rgb = LIME;
const WARN: Rgb = PEACH;
const BAD: Rgb = RED;
/// The notes on the card of the news.
const NOTE: Rgb = Rgb::hex(0xF6EAF4);

/// The card of the news, top to bottom.
const DUSK: [(f32, Rgb); 3] = [(0.0, Rgb::hex(0x3A2A6B)), (0.6, Rgb::hex(0x8A4A9A)), (1.0, Rgb::hex(0xD27AA6))];
/// The picture's sky, top to the sea.
const SKY: [(f32, Rgb); 4] =
    [(0.0, Rgb::hex(0x2B1A5C)), (0.45, Rgb::hex(0x8E4A9C)), (0.75, Rgb::hex(0xE77A93)), (1.0, Rgb::hex(0xFFC27A))];

/// The window's margin, the bar with the name and the pages, the room the bar at the foot takes.
const M: f32 = 28.0;
const TOP_H: f32 = 72.0;
const FOOT: f32 = 68.0;
const ROW: f32 = 40.0;
/// Under the list of settings: what the chosen one does, and its buttons.
const SETTINGS_FOOT: f32 = 100.0;

/// The palm's leaves and the city: outlines of our own, in the picture's units (1280 by 720).
const PALM: &str = "M190 420c-40-30-90-30-130-6 40-4 80 4 110 22-44 4-80 30-96 64 34-30 76-44 112-44-20 30-24 70-14 104 \
                    8-40 30-74 60-92 20 30 32 66 30 100 18-40 14-82-6-116 40 4 80 22 104 54-14-40-50-70-94-80 30-18 70-22 \
                    104-12-34-26-84-28-120-8z";
const CITY: [(&str, u32); 20] = [
    ("M560 470v-46h30v-22h26v30h40v-58h22v-18h16v18h22v76h34v-40h48v-30h18v30h30v-62h40v62h26v-24h34v24h60v-50h22v-26h14v26h24v50h40v-34h44v34h56v-20h46v40z", 0x6B3A7E),
    ("M760 330h140v140h-140z", 0xF2A7BE),
    ("M880 330h20v140h-20z", 0xC77E9C),
    ("M790 300h80v30h-80z", 0xF2A7BE),
    ("M822 262h16v38h-16z", 0xF2A7BE),
    ("M772 349h104v6h-104z", 0xFFE4D4),
    ("M772 373h104v6h-104z", 0xFFE4D4),
    ("M772 397h104v6h-104z", 0xFFE4D4),
    ("M772 421h104v6h-104z", 0xFFE4D4),
    ("M772 445h104v6h-104z", 0xFFE4D4),
    ("M960 360H1060V470H930V390c0-16.6 13.4-30 30-30z", 0x93D6CB),
    ("M944 381.5h110v5h-110z", 0xD9F2EC),
    ("M938 405.5h116v5h-116z", 0xD9F2EC),
    ("M934 429.5h120v5h-120z", 0xD9F2EC),
    ("M932 453.5h122v5h-122z", 0xD9F2EC),
    ("M1080 318h124v152h-124z", 0xF6DDBD),
    ("M1097 318h6v152h-6z", 0xE2B98F),
    ("M1121 318h6v152h-6z", 0xE2B98F),
    ("M1145 318h6v152h-6z", 0xE2B98F),
    ("M1169 318h6v152h-6z", 0xE2B98F),
];

/// The color `t` (0 to 1) of the way along `stops`.
fn ramp(stops: &[(f32, Rgb)], t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    for w in stops.windows(2) {
        if t <= w[1].0 {
            return w[0].1.mix(w[1].1, (t - w[0].0) / (w[1].0 - w[0].0).max(1e-6));
        }
    }
    stops[stops.len() - 1].1
}

/// From 0 before `a` to 1 after `b`, smoothly.
fn smooth(a: f32, b: f32, t: f32) -> f32 {
    let x = ((t - a) / (b - a)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The points around an outline written as SVG writes them (M, H, V, L absolute; m, h, v, l, c
/// relative; z), its curves cut into short lines.
fn outline(d: &str) -> Vec<(f32, f32)> {
    let mut groups: Vec<(char, Vec<f32>)> = Vec::new();
    let mut number = String::new();
    let flush = |number: &mut String, groups: &mut Vec<(char, Vec<f32>)>| {
        if let (Ok(n), Some(g)) = (number.parse::<f32>(), groups.last_mut()) {
            g.1.push(n);
        }
        number.clear();
    };
    for ch in d.chars() {
        if ch.is_ascii_alphabetic() {
            flush(&mut number, &mut groups);
            groups.push((ch, Vec::new()));
        } else if ch == '-' {
            flush(&mut number, &mut groups);
            number.push(ch);
        } else if ch.is_ascii_digit() || ch == '.' {
            number.push(ch);
        } else {
            flush(&mut number, &mut groups);
        }
    }
    flush(&mut number, &mut groups);
    let mut out = Vec::new();
    let mut at = (0.0f32, 0.0f32);
    for (cmd, n) in groups {
        match cmd {
            'M' | 'L' => {
                for p in n.chunks_exact(2) {
                    at = (p[0], p[1]);
                    out.push(at);
                }
            }
            'm' | 'l' => {
                for p in n.chunks_exact(2) {
                    at = (at.0 + p[0], at.1 + p[1]);
                    out.push(at);
                }
            }
            'H' | 'h' | 'V' | 'v' => {
                for v in n {
                    match cmd {
                        'H' => at.0 = v,
                        'h' => at.0 += v,
                        'V' => at.1 = v,
                        _ => at.1 += v,
                    }
                    out.push(at);
                }
            }
            'c' => {
                for p in n.chunks_exact(6) {
                    let (a, b, c, e) = (at, (at.0 + p[0], at.1 + p[1]), (at.0 + p[2], at.1 + p[3]), (at.0 + p[4], at.1 + p[5]));
                    for i in 1..=10 {
                        let t = i as f32 / 10.0;
                        let u = 1.0 - t;
                        let (k0, k1, k2, k3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                        out.push((k0 * a.0 + k1 * b.0 + k2 * c.0 + k3 * e.0, k0 * a.1 + k1 * b.1 + k2 * c.1 + k3 * e.1));
                    }
                    at = e;
                }
            }
            _ => {}
        }
    }
    out
}

/// The scene drawn last, kept: where it was, the window's size, its pixels.
type Kept = ((i32, i32, i32, i32), (i32, i32), Vec<u32>);
thread_local!(static SCENE: RefCell<Option<Kept>> = const { RefCell::new(None) });

#[derive(Clone)]
pub struct Hit {
    pub rect: RECT,
    pub act: Act,
    /// Where a text field over it begins.
    pub edit_from: i32,
}

#[derive(Clone, Copy)]
pub struct Fonts {
    pub hero: HFONT,
    pub title: HFONT,
    pub big: HFONT,
    pub head: HFONT,
    pub body: HFONT,
    pub strong: HFONT,
    pub label: HFONT,
    pub small: HFONT,
    pub kicker: HFONT,
    pub mono: HFONT,
    pub icon: HFONT,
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
        let tall = "Bahnschrift SemiBold Condensed";
        Fonts {
            hero: make(58.0, FW_SEMIBOLD, tall),
            title: make(42.0, FW_SEMIBOLD, tall),
            big: make(28.0, FW_SEMIBOLD, tall),
            head: make(20.0, FW_SEMIBOLD, tall),
            body: make(15.0, FW_NORMAL, "Segoe UI"),
            strong: make(15.0, FW_SEMIBOLD, "Segoe UI"),
            label: make(13.0, FW_SEMIBOLD, "Segoe UI"),
            small: make(13.0, FW_NORMAL, "Segoe UI"),
            kicker: make(12.0, FW_BOLD, "Segoe UI"),
            mono: make(13.0, FW_NORMAL, "Consolas"),
            icon: make(40.0, FW_NORMAL, "Segoe MDL2 Assets"),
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
    let color = BACK.gdi();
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

impl Box2 {
    fn inset(self, x: f32, y: f32) -> Box2 {
        Box2 { x: self.x + x, y: self.y + y, w: self.w - 2.0 * x, h: self.h - 2.0 * y }
    }
}

/// A box with round corners, in the picture's pixels.
#[derive(Clone, Copy)]
struct Shape {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    r: f32,
}

impl Shape {
    /// How much of the pixel whose middle is (`x`, `y`) is inside, 0 to 1.
    fn cover(&self, x: f32, y: f32) -> f32 {
        let (hw, hh) = (((self.x1 - self.x0) / 2.0).max(0.0), ((self.y1 - self.y0) / 2.0).max(0.0));
        let r = self.r.min(hw).min(hh).max(0.0);
        let qx = (x - (self.x0 + hw)).abs() - (hw - r);
        let qy = (y - (self.y0 + hh)).abs() - (hh - r);
        let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
        (0.5 - d).clamp(0.0, 1.0)
    }
    fn inset(self, by: f32) -> Shape {
        Shape { x0: self.x0 + by, y0: self.y0 + by, x1: self.x1 - by, y1: self.y1 - by, r: (self.r - by).max(0.0) }
    }
}

/// How a value's pill looks.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    On,
    Off,
    Plain,
}

/// What is at the right of a line of the PC's card.
enum Side {
    Button(String, Act, Option<Rgb>, bool),
    Tag(&'static str, Rgb),
    Nothing,
}

struct Pen<'a> {
    dc: HDC,
    /// The picture's pixels (blue, green, red, unused), rows from the top.
    bits: *mut u32,
    pw: i32,
    ph: i32,
    s: f32,
    fonts: Fonts,
    hover: &'a Option<Act>,
    focus: &'a Option<Act>,
    hits: Vec<Hit>,
    /// What rows may be clicked in and shapes painted in.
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
    fn fill(&self, b: Box2, color: Rgb) {
        // SAFETY: the brush is made and freed here.
        unsafe {
            let brush = CreateSolidBrush(color.gdi());
            FillRect(self.dc, &self.rect(b), brush);
            DeleteObject(brush);
        }
    }

    // ---- Shapes, painted into the pixels.

    /// Where pixels may be painted: the picture, within the clip.
    fn bounds(&self) -> (i32, i32, i32, i32) {
        let (mut x0, mut y0, mut x1, mut y1) = (0, 0, self.pw, self.ph);
        if let Some(c) = self.clip {
            x0 = x0.max(c.left);
            y0 = y0.max(c.top);
            x1 = x1.min(c.right);
            y1 = y1.min(c.bottom);
        }
        (x0, y0, x1, y1)
    }
    /// What GDI still has to write, written: pixels are touched next.
    fn flush(&self) {
        // SAFETY: a plain call.
        unsafe { GdiFlush() };
    }
    /// `c` at `a` (0 to 1) over the pixel (`x`, `y`), which is in [`Self::bounds`].
    fn blend(&self, x: i32, y: i32, c: Rgb, a: f32) {
        // SAFETY: callers keep (x, y) inside the picture.
        unsafe {
            let p = self.bits.add((y * self.pw + x) as usize);
            if a >= 0.998 {
                *p = u32::from(c.2) | u32::from(c.1) << 8 | u32::from(c.0) << 16;
                return;
            }
            let was = *p;
            let f = |old: u32, new: u8| (old as f32 + (f32::from(new) - old as f32) * a + 0.5) as u32;
            *p = f(was & 0xFF, c.2) | f(was >> 8 & 0xFF, c.1) << 8 | f(was >> 16 & 0xFF, c.0) << 16;
        }
    }
    fn shape(&self, b: Box2, r: f32) -> Shape {
        let q = self.rect(b);
        Shape { x0: q.left as f32, y0: q.top as f32, x1: q.right as f32, y1: q.bottom as f32, r: r * self.s }
    }
    /// `paint` (a color and how much of it, by where in the box: 0 to 1 across and down) over a box with round corners.
    fn paint_shape(&self, sh: Shape, paint: impl Fn(f32, f32) -> (Rgb, f32)) {
        self.flush();
        let (bx0, by0, bx1, by1) = self.bounds();
        let (w, h) = ((sh.x1 - sh.x0).max(1.0), (sh.y1 - sh.y0).max(1.0));
        for y in (sh.y0.floor() as i32).max(by0)..(sh.y1.ceil() as i32).min(by1) {
            let fy = y as f32 + 0.5;
            for x in (sh.x0.floor() as i32).max(bx0)..(sh.x1.ceil() as i32).min(bx1) {
                let fx = x as f32 + 0.5;
                let cover = sh.cover(fx, fy);
                if cover > 0.0 {
                    let (c, a) = paint((fx - sh.x0) / w, (fy - sh.y0) / h);
                    self.blend(x, y, c, a * cover);
                }
            }
        }
    }
    fn shade(&self, b: Box2, r: f32, paint: impl Fn(f32, f32) -> (Rgb, f32)) {
        self.paint_shape(self.shape(b, r), paint);
    }
    fn round(&self, b: Box2, r: f32, c: Rgb) {
        self.shade(b, r, |_, _| (c, 1.0));
    }
    /// Only the edge of a box with round corners, `width` wide.
    fn ring(&self, b: Box2, r: f32, width: f32, c: Rgb, alpha: f32) {
        let outer = self.shape(b, r);
        let inner = outer.inset(width * self.s);
        self.flush();
        let (bx0, by0, bx1, by1) = self.bounds();
        for y in (outer.y0.floor() as i32).max(by0)..(outer.y1.ceil() as i32).min(by1) {
            for x in (outer.x0.floor() as i32).max(bx0)..(outer.x1.ceil() as i32).min(bx1) {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let cover = outer.cover(fx, fy) - inner.cover(fx, fy);
                if cover > 0.0 {
                    self.blend(x, y, c, alpha * cover);
                }
            }
        }
    }
    /// `c` over what is outside a box's round corners: a card's corners against what is behind it.
    fn corners(&self, b: Box2, r: f32, c: Rgb) {
        let sh = self.shape(b, r);
        let rr = (sh.r + 1.0).ceil() as i32;
        self.flush();
        let (bx0, by0, bx1, by1) = self.bounds();
        let (x0, y0, x1, y1) = (sh.x0 as i32, sh.y0 as i32, sh.x1 as i32, sh.y1 as i32);
        for (cx, cy) in [(x0, y0), (x1 - rr, y0), (x0, y1 - rr), (x1 - rr, y1 - rr)] {
            for y in cy.max(by0)..(cy + rr).min(by1) {
                for x in cx.max(bx0)..(cx + rr).min(bx1) {
                    let out = 1.0 - sh.cover(x as f32 + 0.5, y as f32 + 0.5);
                    if out > 0.0 {
                        self.blend(x, y, c, out);
                    }
                }
            }
        }
    }
    /// A round dot, in pixels.
    fn disc(&self, (cx, cy): (f32, f32), r: f32, c: Rgb) {
        self.flush();
        let (bx0, by0, bx1, by1) = self.bounds();
        for y in ((cy - r).floor() as i32).max(by0)..((cy + r).ceil() as i32 + 1).min(by1) {
            for x in ((cx - r).floor() as i32).max(bx0)..((cx + r).ceil() as i32 + 1).min(bx1) {
                let d = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
                let cover = (r - d + 0.5).clamp(0.0, 1.0);
                if cover > 0.0 {
                    self.blend(x, y, c, cover);
                }
            }
        }
    }
    fn dot(&self, x: f32, y: f32, r: f32, c: Rgb) {
        self.disc((x * self.s, y * self.s), r * self.s, c);
    }
    /// The inside of an outline (points in pixels; where it winds around), smoothed.
    fn poly(&self, pts: &[(f32, f32)], c: Rgb, alpha: f32) {
        const SUB: usize = 4;
        if pts.len() < 3 {
            return;
        }
        self.flush();
        let (bx0, by0, bx1, by1) = self.bounds();
        let lo = |f: fn(&(f32, f32)) -> f32| pts.iter().map(f).fold(f32::MAX, f32::min);
        let hi = |f: fn(&(f32, f32)) -> f32| pts.iter().map(f).fold(f32::MIN, f32::max);
        let (x0, x1) = ((lo(|p| p.0).floor() as i32).max(bx0), (hi(|p| p.0).ceil() as i32).min(bx1));
        let (y0, y1) = ((lo(|p| p.1).floor() as i32).max(by0), (hi(|p| p.1).ceil() as i32).min(by1));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let width = (x1 - x0) as usize;
        let mut row = vec![0f32; width + 1];
        let mut cross: Vec<(f32, i32)> = Vec::new();
        let weight = 1.0 / SUB as f32;
        for y in y0..y1 {
            row.iter_mut().for_each(|v| *v = 0.0);
            for k in 0..SUB {
                let sy = y as f32 + (k as f32 + 0.5) / SUB as f32;
                cross.clear();
                for i in 0..pts.len() {
                    let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                    if (a.1 <= sy) != (b.1 <= sy) {
                        let t = (sy - a.1) / (b.1 - a.1);
                        cross.push((a.0 + (b.0 - a.0) * t, if b.1 > a.1 { 1 } else { -1 }));
                    }
                }
                cross.sort_by(|p, q| p.0.total_cmp(&q.0));
                let (mut wind, mut from) = (0, 0.0);
                for &(x, by) in &cross {
                    let before = wind;
                    wind += by;
                    if before == 0 && wind != 0 {
                        from = x;
                    } else if before != 0 && wind == 0 {
                        let (a, b) = ((from - x0 as f32).max(0.0), (x - x0 as f32).min(width as f32));
                        if a < b {
                            let (ia, ib) = (a.floor() as usize, b.floor() as usize);
                            if ia == ib {
                                row[ia] += (b - a) * weight;
                            } else {
                                row[ia] += (ia as f32 + 1.0 - a) * weight;
                                for v in &mut row[ia + 1..ib] {
                                    *v += weight;
                                }
                                row[ib] += (b - ib as f32) * weight;
                            }
                        }
                    }
                }
            }
            for (i, v) in row[..width].iter().enumerate() {
                if *v > 0.0 {
                    self.blend(x0 + i as i32, y, c, alpha * v.min(1.0));
                }
            }
        }
    }
    /// The clip, narrowed to `b` (what it was is given back).
    fn narrow(&mut self, b: Box2) -> Option<RECT> {
        let was = self.clip;
        let mut r = self.rect(b);
        if let Some(c) = was {
            r.left = r.left.max(c.left);
            r.top = r.top.max(c.top);
            r.right = r.right.min(c.right);
            r.bottom = r.bottom.min(c.bottom);
        }
        self.clip = Some(r);
        was
    }

    /// The picture of the big card: dusk over a city by the sea, with a palm; flat colors, ours.
    fn scene(&mut self, b: Box2) {
        let r = self.rect(b);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 {
            return;
        }
        let key = ((r.left, r.top, r.right, r.bottom), (self.pw, self.ph));
        let (x0, y0, x1, y1) = (r.left.max(0), r.top.max(0), r.right.min(self.pw), r.bottom.min(self.ph));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        self.flush();
        let row = (x1 - x0) as usize;
        let copied = SCENE.with(|s| {
            let s = s.borrow();
            let Some((at, size, px)) = s.as_ref() else { return false };
            if (*at, *size) != key {
                return false;
            }
            for y in y0..y1 {
                // SAFETY: rows of the picture, inside it; the kept rows are as long.
                unsafe {
                    let from = px.as_ptr().add((y - y0) as usize * row);
                    std::ptr::copy_nonoverlapping(from, self.bits.add((y * self.pw + x0) as usize), row);
                }
            }
            true
        });
        if copied {
            return;
        }
        let was = self.narrow(b);
        let k = (w as f32 / 1000.0).max(h as f32 / 513.0);
        let (ox, oy) = (r.left as f32 + w as f32 / 2.0 - 740.0 * k, r.top as f32 + h as f32 / 2.0 - 406.0 * k);
        let at = |(x, y): (f32, f32)| (ox + x * k, oy + y * k);
        // (Rows whose height in the picture's units is from `from` to `to`, each in its color.)
        let rows = |from: f32, to: f32| (y0..y1).map(move |py| (py, (py as f32 + 0.5 - oy) / k)).filter(move |&(_, y)| y >= from && y < to);
        for (py, y) in rows(f32::MIN, 470.0) {
            let c = ramp(&SKY, y / 470.0);
            (x0..x1).for_each(|px| self.blend(px, py, c, 1.0));
        }
        self.disc(at((700.0, 440.0)), 112.0 * k, Rgb::hex(0xFFD9A0));
        for (d, color) in CITY {
            let pts: Vec<(f32, f32)> = outline(d).into_iter().map(at).collect();
            self.poly(&pts, Rgb::hex(color), 1.0);
        }
        for (from, to, c) in [(470.0, 592.0, Rgb::hex(0x43226A)), (592.0, f32::MAX, Rgb::hex(0x1E1030))] {
            for (py, _) in rows(from, to) {
                (x0..x1).for_each(|px| self.blend(px, py, c, 1.0));
            }
        }
        for (x, y, len) in [(610.0, 486.0, 180.0), (630.0, 502.0, 140.0), (645.0, 518.0, 110.0), (660.0, 534.0, 80.0), (672.0, 551.0, 56.0), (682.0, 568.0, 36.0)] {
            let (a, e) = (at((x, y - 2.0)), at((x + len, y + 2.0)));
            self.paint_shape(Shape { x0: a.0, y0: a.1, x1: e.0, y1: e.1, r: 2.0 * k }, |_, _| (Rgb::hex(0xFFAFC4), 1.0));
        }
        // The palm: its trunk, a curve 16 wide, and its leaves.
        let dark = Rgb::hex(0x170823);
        let curve = [(420.0f32, 720.0f32), (428.0, 570.0), (438.0, 420.0), (470.0, 290.0)];
        let mut left = Vec::new();
        let mut right = Vec::new();
        for i in 0..=24 {
            let t = i as f32 / 24.0;
            let u = 1.0 - t;
            let point = (
                u * u * u * curve[0].0 + 3.0 * u * u * t * curve[1].0 + 3.0 * u * t * t * curve[2].0 + t * t * t * curve[3].0,
                u * u * u * curve[0].1 + 3.0 * u * u * t * curve[1].1 + 3.0 * u * t * t * curve[2].1 + t * t * t * curve[3].1,
            );
            let slope = (
                3.0 * u * u * (curve[1].0 - curve[0].0) + 6.0 * u * t * (curve[2].0 - curve[1].0) + 3.0 * t * t * (curve[3].0 - curve[2].0),
                3.0 * u * u * (curve[1].1 - curve[0].1) + 6.0 * u * t * (curve[2].1 - curve[1].1) + 3.0 * t * t * (curve[3].1 - curve[2].1),
            );
            let len = slope.0.hypot(slope.1).max(1e-3);
            let (nx, ny) = (-slope.1 / len * 8.0, slope.0 / len * 8.0);
            left.push(at((point.0 + nx, point.1 + ny)));
            right.push(at((point.0 - nx, point.1 - ny)));
        }
        left.extend(right.into_iter().rev());
        self.poly(&left, dark, 1.0);
        let leaves: Vec<(f32, f32)> = outline(PALM).into_iter().map(|(x, y)| at((x + 280.0, y - 130.0))).collect();
        self.poly(&leaves, dark, 1.0);
        // Darker below, where the words go.
        self.flush();
        for py in y0..y1 {
            let a = smooth(0.30, 0.95, (py - r.top) as f32 / h as f32) * 0.9;
            if a > 0.0 {
                for px in x0..x1 {
                    self.blend(px, py, BACK, a);
                }
            }
        }
        self.clip = was;
        let mut px = Vec::with_capacity(row * (y1 - y0) as usize);
        for y in y0..y1 {
            // SAFETY: a row of the picture, inside it.
            px.extend_from_slice(unsafe { std::slice::from_raw_parts(self.bits.add((y * self.pw + x0) as usize), row) });
        }
        SCENE.with(|s| *s.borrow_mut() = Some((key.0, key.1, px)));
    }

    /// A palm's leaves, faint, at the top right of a card.
    fn frond(&mut self, b: Box2) {
        let was = self.narrow(b);
        let (left, top) = (b.x + b.w - 220.0, b.y - 330.0);
        let s = self.s;
        let pts: Vec<(f32, f32)> = outline(PALM).into_iter().map(|(x, y)| ((left + x) * s, (top + y) * s)).collect();
        self.poly(&pts, TEXT, 0.13);
        self.clip = was;
    }

    // ---- Words.

    fn text_flags(&self, b: Box2, text: &str, font: HFONT, color: Rgb, flags: DRAW_TEXT_FORMAT) {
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
            SetTextColor(self.dc, color.gdi());
            DrawTextW(self.dc, t.as_mut_ptr(), len, &mut r, flags | DT_NOPREFIX);
        }
    }
    fn text(&self, b: Box2, text: &str, font: HFONT, color: Rgb) {
        self.text_flags(b, text, font, color, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
    }
    fn right(&self, b: Box2, text: &str, font: HFONT, color: Rgb) {
        self.text_flags(b, text, font, color, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_RIGHT);
    }
    fn center(&self, b: Box2, text: &str, font: HFONT, color: Rgb) {
        self.text_flags(b, text, font, color, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_CENTER);
    }
    fn wrap(&self, b: Box2, text: &str, font: HFONT, color: Rgb) {
        // (A line that would be cut is left out.)
        self.text_flags(b, text, font, color, DT_WORDBREAK | DT_END_ELLIPSIS | DT_EDITCONTROL);
    }
    /// The small line in capitals above a title, its letters set apart.
    fn kicker(&self, b: Box2, text: &str, color: Rgb) {
        // SAFETY: plain calls on the surface; the spacing is put back.
        unsafe { SetTextCharacterExtra(self.dc, (1.5 * self.s).round() as i32) };
        self.text(b, &text.to_uppercase(), self.fonts.kicker, color);
        // SAFETY: as above.
        unsafe { SetTextCharacterExtra(self.dc, 0) };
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
    fn lines_fit(&self, b: Box2, lines: &[String], font: HFONT, color: Rgb) {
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

    // ---- What can be used.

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
    fn pill_font(&self, h: f32) -> HFONT {
        if h < 36.0 { self.fonts.label } else { self.fonts.strong }
    }
    /// How wide a pill `h` tall must be for `name` (a filled one also has an arrow).
    fn pill_w(&self, name: &str, h: f32, filled: bool) -> f32 {
        let words = if filled { format!("{name}  \u{2192}") } else { name.to_owned() };
        self.width(&words, self.pill_font(h)) + h.max(30.0)
    }
    /// A pill that does something: filled with `fill` (and an arrow), or only outlined; lighter under the mouse.
    fn colored(&mut self, b: Box2, name: &str, act: Act, fill: Option<Rgb>, able: bool) {
        let lit = able && self.lit(&act);
        let font = self.pill_font(b.h);
        let r = b.h / 2.0;
        match fill {
            _ if !able => {
                self.round(b, r, OFF);
                self.center(b, name, font, FAINT);
            }
            Some(c) => {
                self.round(b, r, if lit { c.mix(TEXT, 0.45) } else { c });
                self.center(b, &format!("{name}  \u{2192}"), font, INK);
            }
            None if lit => {
                self.round(b, r, TEXT);
                self.center(b, name, font, INK);
            }
            None => {
                self.ring(b, r, 1.5, TEXT, 0.5);
                self.center(b, name, font, TEXT);
            }
        }
        if able {
            self.on(b, act);
        }
    }
    /// A button; a loud one is pink.
    fn button(&mut self, b: Box2, name: &str, act: Act, loud: bool, able: bool) {
        self.colored(b, name, act, loud.then_some(PINK), able);
    }
    /// A pill that only says something.
    fn tag(&self, b: Box2, text: &str, fill: Rgb) {
        self.round(b, b.h / 2.0, fill);
        self.center(b, text, self.fonts.label, INK);
    }

    /// A row whose value is one of some: its name at the left, the value in a pill between arrows.
    fn value_row(&mut self, b: Box2, title: &str, shown: &str, look: Look, act: Act, arrows: Option<(Act, Act)>, changed: bool) {
        let picked = self.focus.as_ref() == Some(&act);
        let over = self.hover.as_ref().is_some_and(|h| *h == act || arrows.as_ref().is_some_and(|(l, r)| h == l || h == r));
        let row = Box2 { y: b.y + 2.0, h: b.h - 4.0, ..b };
        if picked {
            self.round(row, row.h / 2.0, PICK);
        } else if over {
            self.round(row, row.h / 2.0, LIFT);
        }
        if changed {
            self.dot(b.x + 10.0, b.y + b.h / 2.0, 3.5, PEACH);
        }
        let half = (b.w * 0.56).floor();
        let font = if picked { self.fonts.strong } else { self.fonts.body };
        self.text(Box2 { x: b.x + 20.0, w: half - 26.0, ..b }, title, font, TEXT);
        let right = Box2 { x: b.x + half, w: b.w - half, ..b };
        let middle = Box2 { x: right.x + 34.0, w: right.w - 68.0, ..right };
        self.on(b, act);
        if let Some(h) = self.hits.last_mut() {
            h.edit_from = (middle.x * self.s) as i32;
        }
        let ph = (b.h - 14.0).clamp(20.0, 26.0);
        let pw = (self.width(shown, self.fonts.label) + 26.0).min(middle.w);
        let pill = Box2 { x: middle.x + ((middle.w - pw) / 2.0).max(0.0), y: b.y + (b.h - ph) / 2.0, w: pw, h: ph };
        match (picked, look) {
            (true, _) => self.tag(pill, shown, PINK),
            (_, Look::On) => self.tag(pill, shown, LIME),
            (_, Look::Off) => {
                self.ring(pill, ph / 2.0, 1.2, FAINT, 1.0);
                self.center(pill, shown, self.fonts.label, DIM);
            }
            (_, Look::Plain) => {
                self.ring(pill, ph / 2.0, 1.2, DIM, 0.7);
                self.center(pill, shown, self.fonts.label, TEXT);
            }
        }
        if let Some((less, more)) = arrows {
            for (x, mark, turn) in [(right.x, "\u{25C4}", less), (right.x + right.w - 34.0, "\u{25BA}", more)] {
                let arrow = Box2 { x, w: 34.0, ..right };
                let ink = if self.hover.as_ref() == Some(&turn) {
                    TEXT
                } else if picked {
                    DIM
                } else {
                    FAINT
                };
                self.center(arrow, mark, self.fonts.small, ink);
                self.on(arrow, turn);
            }
        }
    }
    /// One setting: its name, its value between arrows.
    fn setting(&mut self, a: &App, b: Box2, s: &Setting) {
        let (value, changed) = a.value(&s.name);
        let shown = match (value.as_str(), s.choices.len()) {
            ("0", 2) if s.choices == ["0", "1"] => "desligado".to_owned(),
            ("1", 2) if s.choices == ["0", "1"] => "ligado".to_owned(),
            ("", _) => "padrão".to_owned(),
            _ => value.clone(),
        };
        let look = if shown == "ligado" {
            Look::On
        } else if shown == "desligado" || value.is_empty() {
            Look::Off
        } else {
            Look::Plain
        };
        let arrows = (s.choices.len() > 1).then(|| (Act::Turn(s.name.clone(), -1), Act::Turn(s.name.clone(), 1)));
        self.value_row(b, &s.title, &shown, look, Act::Use(s.name.clone()), arrows, changed);
    }
    /// A line that says one thing.
    fn fact(&self, x: f32, y: f32, w: f32, name: &str, value: &str, color: Rgb) {
        self.text(Box2 { x, y, w: 120.0, h: 28.0 }, name, self.fonts.body, DIM);
        self.text(Box2 { x: x + 120.0, y, w: w - 120.0, h: 28.0 }, value, self.fonts.strong, color);
    }
    /// The words of a card with a picture, from its foot up: pills, a few lines, the title, the small line above it.
    fn over_picture(&mut self, b: Box2, (kick, kick_color): (&str, Rgb), title: &str, text: &str, pills: &[(&str, Act, Option<Rgb>, bool)]) {
        let pad = 28.0;
        let x = b.x + pad;
        let w = (b.w - 2.0 * pad).min(600.0);
        let ph = 46.0;
        let py = b.y + b.h - pad - ph;
        let mut px = x;
        for (name, act, fill, able) in pills {
            let pw = self.pill_w(name, ph, fill.is_some());
            self.colored(Box2 { x: px, y: py, w: pw, h: ph }, name, act.clone(), *fill, *able);
            px += pw + 10.0;
        }
        let th = self.height(w, text, self.fonts.body).min(5.0 * 21.0);
        let ty = py - 16.0 - th;
        self.wrap(Box2 { x, y: ty, w, h: th + 2.0 }, text, self.fonts.body, TEXT);
        let hy = ty - 70.0;
        self.text(Box2 { x, y: hy, w: b.w - 2.0 * pad, h: 72.0 }, title, self.fonts.hero, TITLE);
        self.kicker(Box2 { x, y: hy - 12.0, w, h: 18.0 }, kick, kick_color);
    }
    /// One card of a list: its name above, a line of help below (when there is room).
    fn list_card(&self, b: Box2, name: &str, help: &str, text_w: f32) {
        self.round(b, 14.0, CARD);
        if b.h >= 52.0 {
            self.text(Box2 { x: b.x + 20.0, y: b.y + 6.0, w: text_w, h: 26.0 }, &name.to_uppercase(), self.fonts.head, TITLE);
            self.text(Box2 { x: b.x + 20.0, y: b.y + b.h - 26.0, w: text_w, h: 20.0 }, help, self.fonts.small, DIM);
        } else {
            self.text(Box2 { x: b.x + 20.0, w: text_w, ..b }, &name.to_uppercase(), self.fonts.head, TITLE);
        }
    }
}

/// Cards one under another, as tall as fit between `least` and `most`: their height and the gap.
fn card_rows(b: Box2, n: usize, least: f32, most: f32) -> (f32, f32) {
    let gap = 8.0;
    (((b.h - gap * (n as f32 - 1.0)) / n as f32).clamp(least, most), gap)
}

fn size(a: &App) -> (f32, f32) {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: the window is this thread's.
    unsafe { GetClientRect(a.hwnd, &mut r) };
    (r.right as f32 / a.scale, r.bottom as f32 / a.scale)
}

/// Between the bar of the pages and the one at the foot.
fn content(a: &App) -> Box2 {
    let (w, h) = size(a);
    Box2 { x: M, y: TOP_H, w: w - 2.0 * M, h: h - FOOT - TOP_H }
}

/// A page's own part: under its title (the main page has none).
fn body(a: &App) -> Box2 {
    let c = content(a);
    if a.page == HOME { c } else { Box2 { y: c.y + 60.0, h: c.h - 60.0, ..c } }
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

/// How tall the part that scrolls is.
fn view(a: &App) -> f32 {
    let b = body(a);
    match a.page {
        SETTINGS => b.h - SETTINGS_FOOT - 20.0,
        LOG => b.h - 32.0,
        _ => b.h,
    }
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
        let mut all: Vec<Act> = Vec::new();
        for x in a.hits.iter().map(|h| h.act.clone()).filter(|x| !matches!(x, Act::Page(_) | Act::Turn(..))) {
            // (A choice drawn twice, as the profile and its arrows, is one stop.)
            if !all.contains(&x) {
                all.push(x);
            }
        }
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
    // SAFETY: the memory surface is made, used and freed here; its pixels are ours while it is.
    unsafe {
        GetClientRect(a.hwnd, &mut client);
        let (w, h) = (client.right.max(1), client.bottom.max(1));
        let dc = CreateCompatibleDC(to);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let mut bits = std::ptr::null_mut();
        let map = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if map.is_null() || bits.is_null() {
            DeleteDC(dc);
            return;
        }
        let old = SelectObject(dc, map);
        SetBkMode(dc, TRANSPARENT as i32);
        let font = SelectObject(dc, a.fonts.body);
        let (hover, focus) = (a.hover.clone(), a.focus.clone());
        let mut p = Pen { dc, bits: bits.cast(), pw: w, ph: h, s: a.scale, fonts: a.fonts, hover: &hover, focus: &focus, hits: Vec::new(), clip: None };
        all(a, &mut p);
        a.hits = p.hits;
        GdiFlush();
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
    top(a, p, w);
    let c = content(a);
    if a.page != HOME {
        p.text(Box2 { x: c.x, y: c.y - 4.0, w: c.w * 0.6, h: 56.0 }, &NAMES[a.page].to_uppercase(), p.fonts.title, TITLE);
    }
    let b = body(a);
    match a.page {
        HOME => home(a, p, c),
        1 => play(a, p, b),
        2 => install(a, p, b),
        3 => prepare(a, p, b),
        SETTINGS => settings(a, p, b),
        FOLDERS => folders(a, p, b),
        _ => log(a, p, b),
    }
    bar(a, p, w, h);
}

/// The bar at the top: the name, the pages in pills, and the pink button to play.
fn top(a: &App, p: &mut Pen, w: f32) {
    let brand = "WELCOME TO VICE";
    let bw = p.width(brand, p.fonts.big) + 4.0;
    let b = Box2 { x: M, y: 0.0, w: bw, h: TOP_H };
    p.text(b, brand, p.fonts.big, TITLE);
    p.on(b, Act::Page(HOME));
    let h = 34.0;
    let y = (TOP_H - h) / 2.0;
    let words: Vec<f32> = NAMES.iter().map(|n| p.width(n, p.fonts.strong)).collect();
    let room = w - M - (M + bw + 24.0);
    let need = |pad: f32| words.iter().sum::<f32>() + pad * 2.0 * PAGES as f32 + 4.0 * (PAGES as f32 - 1.0);
    let pad = if need(14.0) > room { 9.0 } else { 14.0 };
    let play_w = p.pill_w("Jogar", 38.0, true);
    let pill = a.ready.project && need(pad) + 20.0 + play_w <= room;
    let mut x = M + bw + 24.0;
    for (n, name) in NAMES.iter().enumerate() {
        let b = Box2 { x, y, w: words[n] + pad * 2.0, h };
        let here = a.page == n;
        if here {
            p.round(b, h / 2.0, TEXT);
        } else if p.lit(&Act::Page(n)) {
            p.round(b, h / 2.0, LIFT);
        }
        p.center(b, name, p.fonts.strong, if here { INK } else { DIM });
        p.on(b, Act::Page(n));
        x += b.w + 4.0;
    }
    if pill {
        let r = a.ready;
        let can = !a.shared.busy.load(SeqCst) && r.settings && r.configured && r.built;
        p.button(Box2 { x: w - M - play_w, y: (TOP_H - 38.0) / 2.0, w: play_w, h: 38.0 }, "Jogar", Act::Run(Step::Play), true, can);
    }
}

/// The last lines of what runs (or ran), as the log page shows them.
fn log_tail(a: &App, p: &mut Pen, b: Box2, title: &str) {
    let log = lock(&a.shared.log);
    let lines: Vec<&(Kind, String)> = log.iter().filter(|l| !l.1.is_empty()).collect();
    let fit = ((b.h - 26.0) / 18.0).floor().max(0.0) as usize;
    p.kicker(Box2 { h: 20.0, ..b }, title, PINK);
    if lines.is_empty() || fit == 0 {
        p.text(Box2 { y: b.y + 24.0, h: 20.0, ..b }, "Nada rodou ainda nesta vez.", p.fonts.small, DIM);
        return;
    }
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
        p.text(Box2 { x: b.x, y: b.y + 26.0 + n as f32 * 18.0, w: b.w, h: 18.0 }, &text, p.fonts.mono, color);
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
fn latest_word(a: &App, news: &crate::steps::News) -> (String, Rgb, bool) {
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

/// The main page: the big card to play, the news, this PC, and a card for each other page.
fn home(a: &App, p: &mut Pen, c: Box2) {
    let low = (c.h * 0.2).clamp(88.0, 112.0);
    let top_h = c.h - low - 16.0;
    let hero = Box2 { w: (c.w * 0.58).floor(), h: top_h, ..c };
    let x = hero.x + hero.w + 16.0;
    let w = c.x + c.w - x;
    if !a.ready.project {
        return installer(a, p, c, (hero, x, w, top_h, low));
    }
    p.scene(hero);
    p.corners(hero, 18.0, BACK);
    let r = a.ready;
    let free = !a.shared.busy.load(SeqCst);
    let can_play = free && r.settings && r.configured && r.built;
    let play = ("Jogar", Act::Run(Step::Play), Some(PINK), can_play);
    if !r.settings {
        let why = if a.kept.base.is_empty() {
            "Esta pasta é antiga e não tem os ajustes do projeto. Baixe o projeto de novo e ponha o launcher nela."
        } else {
            "O arquivo de ajustes escolhido em Pastas está vazio."
        };
        p.over_picture(hero, ("Atenção", PINK), "FALTAM OS AJUSTES", why, &[("Pastas", Act::Page(FOLDERS), Some(PINK), true)]);
    } else if !r.configured {
        let text = "Diga onde está a sua cópia do jogo, tirada do seu console.";
        p.over_picture(hero, ("Falta um passo", PEACH), "ONDE ESTÁ O JOGO?", text, &[("Escolher a pasta", Act::Pick(Place::Game), Some(PINK), free)]);
    } else if !r.built || !r.shaders {
        let text = "Compila o programa, traduz os shaders e prepara as pipelines. Leva alguns minutos na primeira vez.";
        let mut pills = vec![("Preparar tudo", Act::Run(Step::All), Some(PINK), free)];
        if r.built {
            pills.push(("Jogar assim mesmo", Act::Run(Step::Play), None, can_play));
        }
        p.over_picture(hero, ("Quase lá", PEACH), "PREPARAR TUDO", text, &pills);
    } else if !r.known {
        let text = "A primeira partida é lenta e anota as pipelines. Jogue alguns minutos e feche.";
        p.over_picture(hero, ("Primeira partida", LIME), "HORA DE JOGAR", text, &[play]);
    } else {
        let text = if r.warm {
            "Programa compilado, shaders e pipelines prontos. O jogo abre com os seus ajustes."
        } else {
            "Programa e shaders prontos. As pipelines novas se preparam sozinhas depois de jogar."
        };
        p.over_picture(hero, ("Tudo pronto", TEXT), "HORA DE JOGAR", text, &[play]);
    }
    let pc_h = (top_h * 0.42).clamp(140.0, 166.0);
    news_card(a, p, Box2 { x, y: c.y, w, h: top_h - pc_h - 16.0 }, false);
    pc_card(a, p, Box2 { x, y: c.y + top_h - pc_h, w, h: pc_h });
    page_cards(a, p, Box2 { x: c.x, y: c.y + top_h + 16.0, w: c.w, h: low });
}

/// The card of the versions: the newest with its notes, the others in a line each, and what can be done.
fn news_card(a: &App, p: &mut Pen, b: Box2, installing: bool) {
    let free = !a.shared.busy.load(SeqCst);
    let news = lock(&a.shared.news).clone();
    p.shade(b, 18.0, |u, v| (ramp(&DUSK, v * 0.85 + u * 0.15), 1.0));
    p.frond(b);
    p.corners(b, 18.0, BACK);
    let (x, w) = (b.x + 22.0, b.w - 44.0);
    p.kicker(Box2 { x, y: b.y + 16.0, w, h: 20.0 }, "Novidades", LIME);
    if !installing {
        let here = if a.git {
            "clone do git".to_owned()
        } else if a.version.is_empty() {
            "não diz".to_owned()
        } else {
            a.version.clone()
        };
        p.right(Box2 { x, y: b.y + 15.0, w, h: 22.0 }, &format!("Esta pasta: {here}"), p.fonts.small, TEXT);
    }
    let ph = 34.0;
    let py = b.y + b.h - 18.0 - ph;
    let mut px = x;
    let (word, _, can) = latest_word(a, &news);
    if !installing {
        let newest = match &news.releases {
            Some(Ok(all)) => update::latest(all).map(|r| r.tag.clone()).unwrap_or_default(),
            _ => String::new(),
        };
        let (name, act, fill, able) = if can {
            (format!("Atualizar para {newest}"), Act::Run(Step::Update), Some(PEACH), free)
        } else {
            ((if news.looking { "Procurando" } else { "Procurar" }).to_owned(), Act::Look, None, !news.looking)
        };
        let pw = p.pill_w(&name, ph, fill.is_some());
        p.colored(Box2 { x: px, y: py, w: pw, h: ph }, &name, act, fill, able);
        px += pw + 8.0;
    }
    let pw = p.pill_w("Todas", ph, false);
    p.colored(Box2 { x: px, y: py, w: pw, h: ph }, "Todas", Act::Web(format!("https://github.com/{}/releases", update::REPO)), None, true);
    px += pw + 12.0;
    if !installing && !can {
        p.text(Box2 { x: px, y: py, w: x + w - px, h: ph }, &word, p.fonts.small, TEXT);
    }
    let mut y = b.y + 44.0;
    let bottom = py - 10.0;
    match &news.releases {
        Some(Ok(all)) if !all.is_empty() => {
            for (n, r) in all.iter().enumerate() {
                if n == 0 {
                    if y + 34.0 > bottom {
                        break;
                    }
                    let tw = p.width(&r.tag.to_uppercase(), p.fonts.big) + 4.0;
                    p.text(Box2 { x, y, w: tw.min(w), h: 34.0 }, &r.tag.to_uppercase(), p.fonts.big, TITLE);
                    if r.tag == a.version {
                        let iw = p.width("instalada", p.fonts.label) + 22.0;
                        p.tag(Box2 { x: x + tw + 10.0, y: y + 6.0, w: iw, h: 22.0 }, "instalada", LIME);
                    }
                    p.right(Box2 { x, y, w, h: 34.0 }, &r.date, p.fonts.small, TEXT);
                    y += 36.0;
                    if r.name != r.tag && y + 22.0 <= bottom {
                        p.text(Box2 { x, y, w, h: 22.0 }, &r.name, p.fonts.strong, TEXT);
                        y += 22.0;
                    }
                    let notes = plain_notes(&r.body, 3);
                    let h = (bottom - y).min(54.0);
                    if !notes.is_empty() && h >= 17.0 {
                        p.lines_fit(Box2 { x, y, w, h }, &notes, p.fonts.small, NOTE);
                        y += p.height(w, &notes.join("\r\n"), p.fonts.small).min(h) + 8.0;
                    }
                } else {
                    if y + 20.0 > bottom {
                        break;
                    }
                    let line = if r.name == r.tag { format!("{}  ·  {}", r.tag, r.date) } else { format!("{}  ·  {}  ·  {}", r.tag, r.date, r.name) };
                    p.text(Box2 { x, y, w, h: 20.0 }, &line, p.fonts.small, NOTE);
                    y += 20.0;
                }
            }
        }
        Some(Ok(_)) => p.text(Box2 { x, y, w, h: 22.0 }, "Nenhuma versão publicada ainda.", p.fonts.small, TEXT),
        Some(Err(_)) => p.text(Box2 { x, y, w, h: 22.0 }, "Sem resposta do GitHub agora.", p.fonts.small, TEXT),
        None => p.text(Box2 { x, y, w, h: 22.0 }, "Procurando...", p.fonts.small, TEXT),
    }
    if let Some(last) = a.history.last().filter(|_| !installing && bottom - y >= 40.0) {
        p.kicker(Box2 { x, y: y + 4.0, w, h: 18.0 }, "Feito aqui", PEACH);
        p.text(Box2 { x, y: y + 22.0, w, h: 18.0 }, last, p.fonts.small, NOTE);
    }
}

/// The card of this PC: the card's driver, the tools, the DLSS.
fn pc_card(a: &App, p: &mut Pen, b: Box2) {
    let free = !a.shared.busy.load(SeqCst);
    let news = lock(&a.shared.news).clone();
    p.round(b, 18.0, CARD);
    let (x, w) = (b.x + 22.0, b.w - 44.0);
    p.kicker(Box2 { x, y: b.y + 12.0, w, h: 20.0 }, "Este PC", PINK);
    let have = if a.card.nvidia { update::nvidia_version(&a.card.driver).unwrap_or_else(|| a.card.driver.clone()) } else { a.card.driver.clone() };
    let site = |url: &str| Side::Button("Site".into(), Act::Web(url.into()), None, true);
    let driver = if !a.card.nvidia {
        let url = if a.card.name.contains("Intel") { "https://www.intel.com/content/www/us/en/download-center/home.html" } else { "https://www.amd.com/support" };
        (format!("{}, {have}", a.card.name), DIM, site(url))
    } else {
        match &news.driver {
            None => (format!("{have} · procurando o mais novo"), DIM, Side::Nothing),
            Some(Ok(d)) if update::newer_driver(&d.version, &have) => {
                (format!("{have} · o {} saiu em {}", d.version, d.date), WARN, Side::Button(format!("{} novo", d.version), Act::Web(d.page.clone()), Some(PEACH), true))
            }
            Some(Ok(_)) => (have.clone(), DIM, Side::Tag("em dia", LIME)),
            Some(Err(_)) => (format!("{have} · não consegui ver o mais novo"), DIM, site("https://www.nvidia.com/drivers")),
        }
    };
    let tools = *lock(&a.shared.tools);
    let rust = match (&news.rust, tools.map(|t| t.0)) {
        (_, Some(false)) => ("falta o Rust".to_owned(), WARN),
        (Some((ch, Some(true))), _) => (format!("Rust {ch}"), DIM),
        (Some((ch, _)), _) => (format!("Rust {ch} baixa ao compilar"), WARN),
        (None, _) => ("Rust".to_owned(), DIM),
    };
    let msvc = match (tools.map(|t| t.1), &news.msvc) {
        (Some(false), _) => ("faltam as MSVC".to_owned(), WARN),
        (_, Some(v)) => (format!("Build Tools {v}"), DIM),
        _ => ("Build Tools".to_owned(), DIM),
    };
    let short = rust.1 == WARN || msvc.1 == WARN;
    let tools = (format!("{} · {}", rust.0, msvc.0), if short { WARN } else { DIM }, Side::Button("Atualizar".into(), Act::Run(Step::Tools), short.then_some(PEACH), free));
    let dlss = match (a.card.nvidia, &a.ctx.sdk) {
        (false, _) => ("só para placas NVIDIA RTX".to_owned(), DIM, Side::Nothing),
        (_, Some(_)) => (format!("Streamline 2.14.16 · DLSS {}", if a.dlss.is_empty() { "?" } else { &a.dlss }), DIM, Side::Tag("instalado", LIME)),
        _ => ("não instalado".to_owned(), WARN, Side::Button("Instalar".into(), Act::Run(Step::Install(Part::Dlss)), Some(PINK), free)),
    };
    let top = b.y + 38.0;
    let rh = ((b.h - 38.0 - 8.0) / 3.0).min(46.0);
    for (n, (name, (detail, color, side))) in [("Driver da placa", driver), ("Ferramentas", tools), ("DLSS", dlss)].into_iter().enumerate() {
        let y = top + n as f32 * rh;
        if n > 0 {
            p.fill(Box2 { x, y, w, h: 1.0 }, LINE);
        }
        let nw = p.width(name, p.fonts.strong) + 4.0;
        p.text(Box2 { x, y, w: nw, h: rh }, name, p.fonts.strong, TEXT);
        let ph = 28.0;
        let py = y + (rh - ph) / 2.0;
        let pw = match &side {
            Side::Button(label, act, fill, able) => {
                let pw = p.pill_w(label, ph, fill.is_some());
                p.colored(Box2 { x: x + w - pw, y: py, w: pw, h: ph }, label, act.clone(), *fill, *able);
                pw
            }
            Side::Tag(label, fill) => {
                let pw = p.width(label, p.fonts.label) + 24.0;
                p.tag(Box2 { x: x + w - pw, y: py, w: pw, h: ph }, label, *fill);
                pw
            }
            Side::Nothing => 0.0,
        };
        let dx = x + nw + 8.0;
        p.text(Box2 { x: dx, y, w: (x + w - pw - 10.0 - dx).max(0.0), h: rh }, &detail, p.fonts.small, color);
    }
}

/// A card for each of the other pages, in its own colors, saying how that part stands.
fn page_cards(a: &App, p: &mut Pen, b: Box2) {
    let r = a.ready;
    let prepared = if !r.built || !r.shaders {
        ("A fazer", PEACH)
    } else if r.known && !r.warm {
        ("Pipelines a preparar", PEACH)
    } else {
        ("Pronto", LIME)
    };
    let set = if a.over.is_empty() { (format!("{} ajustes", a.base.len()), TEXT) } else { (format!("{} mudados", a.over.len()), PEACH) };
    let tools = *lock(&a.shared.tools);
    let installed = if tools.is_some_and(|t| !t.0 || !t.1) {
        ("Faltam ferramentas", PEACH)
    } else if a.card.nvidia && a.ctx.sdk.is_none() {
        ("Falta o DLSS", PINK)
    } else if pc::memory().1 < COMMIT {
        ("Paginação pequena", PEACH)
    } else {
        ("Tudo instalado", LIME)
    };
    let folders = if r.configured { ("Jogo, cache, saves", TEXT) } else { ("Escolha o jogo", PEACH) };
    let logged = match lock(&a.shared.log).iter().rev().find(|l| !l.1.is_empty()).map(|l| l.0) {
        Some(Kind::Bad) => ("Com erro", RED),
        Some(Kind::Warn) => ("Com aviso", PEACH),
        Some(_) => ("Tudo certo", LIME),
        None => ("Nada ainda", TEXT),
    };
    let cards: [(usize, &str, &str, (String, Rgb), [u32; 2]); 5] = [
        (3, "PREPARAR", "\u{E90F}", (prepared.0.to_owned(), prepared.1), [0x1F5E7A, 0x2D8FA0]),
        (SETTINGS, "AJUSTES", "\u{E713}", set, [0x6B2D6F, 0xC2507E]),
        (2, "INSTALAR", "\u{E896}", (installed.0.to_owned(), installed.1), [0xA8442E, 0xD8783E]),
        (FOLDERS, "PASTAS", "\u{E8B7}", (folders.0.to_owned(), folders.1), [0x2E3B78, 0x5A63B8]),
        (LOG, "REGISTRO", "\u{E8FD}", (logged.0.to_owned(), logged.1), [0x24453A, 0x3E7D62]),
    ];
    let gap = 12.0;
    let cw = (b.w - gap * 4.0) / 5.0;
    for (i, (page, name, icon, (kick, kick_color), [c0, c1])) in cards.into_iter().enumerate() {
        let cb = Box2 { x: b.x + i as f32 * (cw + gap), w: cw, ..b };
        let (c0, c1) = (Rgb::hex(c0), Rgb::hex(c1));
        p.shade(cb, 16.0, |u, v| (c0.mix(c1, 0.3 * u + 0.7 * v).mix(BACK, smooth(0.35, 1.0, v) * 0.5), 1.0));
        if p.lit(&Act::Page(page)) {
            p.ring(cb, 16.0, 2.0, TEXT, 0.9);
        }
        p.right(Box2 { x: cb.x, y: cb.y + 8.0, w: cb.w - 14.0, h: 52.0 }, icon, p.fonts.icon, c0.mix(c1, 0.25).mix(TEXT, 0.32));
        p.text(Box2 { x: cb.x + 16.0, y: cb.y + cb.h - 14.0 - 36.0, w: cb.w - 32.0, h: 36.0 }, name, p.fonts.big, TITLE);
        p.kicker(Box2 { x: cb.x + 16.0, y: cb.y + cb.h - 14.0 - 36.0 - 18.0, w: cb.w - 32.0, h: 18.0 }, &kick, kick_color);
        p.on(cb, Act::Page(page));
    }
}

/// The main page out of any project: the big card to install, where to, the newest version, what runs.
fn installer(a: &App, p: &mut Pen, c: Box2, (hero, x, w, top_h, low): (Box2, f32, f32, f32, f32)) {
    let free = !a.shared.busy.load(SeqCst);
    let news = lock(&a.shared.news).clone();
    let ready = matches!(&news.releases, Some(Ok(all)) if update::latest(all).is_some());
    let to = a.install_to();
    let why = update::cannot_install(&to);
    p.scene(hero);
    p.corners(hero, 18.0, BACK);
    let text = "O instalador baixa do GitHub só o código do projeto (nada do jogo), põe este launcher junto, cria atalhos e \
                aparece em Aplicativos do Windows, de onde se desinstala. A cópia do jogo continua sendo a sua.";
    let mut pills = vec![("Instalar", Act::Run(Step::Setup), Some(PINK), free && ready && why.is_none()), ("Já tenho a pasta", Act::Pick(Place::Root), None, free)];
    if !ready && !news.looking {
        pills.push(("Procurar", Act::Look, None, true));
    }
    p.over_picture(hero, ("Instalar neste PC", LIME), "WELCOME TO VICE", text, &pills);

    // Where to.
    let fh = 150.0_f32.min(top_h * 0.45);
    let fb = Box2 { x, y: c.y, w, h: fh };
    p.round(fb, 18.0, CARD);
    let (ix, iw) = (fb.x + 22.0, fb.w - 44.0);
    p.kicker(Box2 { x: ix, y: fb.y + 12.0, w: iw, h: 20.0 }, "Onde instalar", PINK);
    let path_flags = DT_SINGLELINE | DT_VCENTER | DT_PATH_ELLIPSIS;
    p.text_flags(Box2 { x: ix, y: fb.y + 38.0, w: iw, h: 26.0 }, &to.display().to_string(), p.fonts.strong, TEXT, path_flags);
    let (room, color) = match (&why, pc::free_gb(&to)) {
        (Some(w), _) => (w.clone(), WARN),
        (None, Some(f)) if f < 15.0 => (format!("Só {f:.0} GB livres nesse disco: o programa compilado ocupa uns 10 GB."), WARN),
        (None, Some(f)) => (format!("{f:.0} GB livres nesse disco (o programa compilado ocupa uns 10 GB)."), DIM),
        (None, None) => (String::new(), DIM),
    };
    p.text(Box2 { x: ix, y: fb.y + 64.0, w: iw, h: 20.0 }, &room, p.fonts.small, color);
    p.colored(Box2 { x: ix, y: fb.y + fb.h - 16.0 - 32.0, w: 110.0, h: 32.0 }, "Escolher", Act::Pick(Place::Install), None, free);

    news_card(a, p, Box2 { x, y: c.y + fh + 16.0, w, h: top_h - fh - 16.0 }, true);
    let lb = Box2 { x: c.x, y: c.y + top_h + 16.0, w: c.w, h: low };
    p.round(lb, 18.0, CARD);
    log_tail(a, p, lb.inset(22.0, 12.0), "Agora");
}

fn pipelines_word(a: &App) -> (&'static str, Rgb) {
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
    let left_w = (b.w * 0.42).floor();
    let card_h = b.h - 76.0;
    let lb = Box2 { w: left_w, h: card_h, ..b };
    p.round(lb, 18.0, CARD);
    let (x, w) = (lb.x + 22.0, lb.w - 44.0);
    p.kicker(Box2 { x, y: lb.y + 14.0, w, h: 20.0 }, "Estado", PINK);
    let mut y = lb.y + 44.0;
    let step = ((card_h - 60.0) / 7.0).min(30.0);
    let dlss = a.ctx.all.get("VICTORY_DLSS").is_some_and(|v| v == "1");
    for (name, (value, color)) in [
        ("Pastas", word(r.configured, "configuradas", "a configurar")),
        ("Programa", word(r.built, "compilado", "a compilar")),
        ("Shaders", word(r.shaders, "prontos", "a preparar")),
        ("Pipelines", pipelines_word(a)),
        ("DLSS", (if dlss { "ligado" } else if a.ctx.sdk.is_none() { "não instalado" } else { "desligado" }, TEXT)),
        ("Placa", (a.card.name.as_str(), TEXT)),
        ("Driver", (a.card.driver.as_str(), TEXT)),
    ] {
        p.fact(x, y, w, name, value, color);
        y += step;
    }

    let rb = Box2 { x: b.x + left_w + 16.0, w: b.w - left_w - 16.0, ..lb };
    p.round(rb, 18.0, CARD);
    p.kicker(Box2 { x: rb.x + 22.0, y: rb.y + 14.0, w: rb.w - 44.0, h: 20.0 }, "Mais usados", PINK);
    let (x, w) = (rb.x + 10.0, rb.w - 20.0);
    let names = ["VICTORY_BVH_BUILDER", "VICTORY_DLSS", "VICTORY_FRAMEGEN", "VICTORY_TC_SET", "VICTORY_TEXTURE_DROP", "VICTORY_FRAME_INTERVAL_MS"];
    let rh = ((card_h - 50.0) / 7.0).min(ROW);
    let mut y = rb.y + 42.0;
    let console = if a.kept.console == "series-x" { "Series X" } else { "Series S" };
    p.value_row(Box2 { x, y, w, h: rh }, "Perfil", console, Look::Plain, Act::Console, Some((Act::Console, Act::Console)), false);
    y += rh;
    for name in names {
        if let Some(s) = a.base.iter().find(|s| s.name == name) {
            p.setting(a, Box2 { x, y, w, h: rh }, s);
            y += rh;
        }
    }

    let by = b.y + b.h - 56.0;
    let can_play = free && r.settings && r.configured && r.built;
    let pw = p.pill_w("Jogar", 52.0, true) + 30.0;
    p.button(Box2 { x: b.x, y: by, w: pw, h: 52.0 }, "Jogar", Act::Run(Step::Play), true, can_play);
    let aw = p.pill_w("Preparar tudo", 52.0, false);
    p.button(Box2 { x: b.x + pw + 12.0, y: by, w: aw, h: 52.0 }, "Preparar tudo", Act::Run(Step::All), false, free && r.project && r.settings);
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
    let nx = b.x + pw + aw + 36.0;
    p.wrap(Box2 { x: nx, y: by + 6.0, w: b.x + b.w - nx, h: 44.0 }, note, p.fonts.small, WARN);
}

/// A step: its name, what it does, how it stands, whether it can be done now.
type Offer = (&'static str, &'static str, Step, (&'static str, Rgb), bool);

fn prepare(a: &App, p: &mut Pen, b: Box2) {
    let free = !a.shared.busy.load(SeqCst) && a.ready.project;
    let r = a.ready;
    let ok = |done: bool| if done { ("pronto", GOOD) } else { ("a fazer", WARN) };
    let steps: [Offer; 7] = [
        ("Tudo, na ordem", "Verifica, compila, traduz os shaders que faltam e prepara as pipelines.", Step::All, ("", DIM), true),
        ("Verificar o PC", "Rust, ferramentas MSVC, Visual C++, DLSS, memória e disco. Oferece o que falta.", Step::Check, ("", DIM), true),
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
    let (rh, gap) = card_rows(b, 8, 40.0, 60.0);
    let mut y = b.y;
    let bw = 120.0;
    for (n, (name, help, step, (word, color), able)) in steps.into_iter().enumerate() {
        let rb = Box2 { y, h: rh, ..b };
        p.list_card(rb, name, help, rb.w - 380.0);
        p.right(Box2 { x: rb.x + rb.w - 360.0, w: 200.0, ..rb }, word, p.fonts.label, color);
        p.button(Box2 { x: rb.x + rb.w - 16.0 - bw, y: rb.y + (rh - 34.0) / 2.0, w: bw, h: 34.0 }, "Fazer", Act::Run(step), n == 0, free && able);
        y += rh + gap;
    }
    let on = a.ctx.auto_warm;
    let rb = Box2 { y, h: rh, ..b };
    p.list_card(rb, "Depois de jogar", "Prepara sozinho as pipelines novas quando o jogo fecha. Dá para parar; continua da próxima vez.", rb.w - 380.0);
    p.right(Box2 { x: rb.x + rb.w - 360.0, w: 200.0, ..rb }, if on { "ligado" } else { "desligado" }, p.fonts.label, if on { GOOD } else { DIM });
    p.button(Box2 { x: rb.x + rb.w - 16.0 - bw, y: rb.y + (rh - 34.0) / 2.0, w: bw, h: 34.0 }, "Mudar", Act::AutoWarm, false, true);
}

/// A thing that can be installed: its name, what it is, how it stands, what its button says and does, whether now.
type Thing = (&'static str, String, (&'static str, Rgb), &'static str, Act, bool);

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
    let (rh, gap) = card_rows(Box2 { h: b.h - 50.0, ..b }, 5, 44.0, 64.0);
    let mut y = b.y;
    let bw = 140.0;
    for (name, help, (word, color), button, act, able) in things {
        let rb = Box2 { y, h: rh, ..b };
        p.list_card(rb, name, &help, rb.w - 400.0);
        p.right(Box2 { x: rb.x + rb.w - 380.0, y: rb.y + 4.0, w: 200.0, h: 28.0 }, word, p.fonts.label, color);
        let loud = able && matches!(act, Act::Run(_));
        p.button(Box2 { x: rb.x + rb.w - 16.0 - bw, y: rb.y + (rh - 34.0) / 2.0, w: bw, h: 34.0 }, button, act, loud, able);
        y += rh + gap;
    }
    p.wrap(
        Box2 { x: b.x + 4.0, y: y + 8.0, w: b.w, h: 40.0 },
        "Nada é instalado sem você confirmar. Nada do jogo é baixado: a cópia é a sua.",
        p.fonts.small,
        FAINT,
    );
}

fn settings(a: &App, p: &mut Pen, b: Box2) {
    let shown = view(a);
    let all = rows(a);
    let card = Box2 { h: b.h - SETTINGS_FOOT, ..b };
    p.round(card, 18.0, CARD);
    let inner = card.inset(10.0, 10.0);
    let rect = p.rect(Box2 { h: shown, ..inner });
    p.clip = Some(rect);
    // SAFETY: the region is copied by the surface, then freed.
    unsafe {
        let region = CreateRectRgn(rect.left, rect.top, rect.right, rect.bottom);
        SelectClipRgn(p.dc, region);
        DeleteObject(region);
    }
    let mut y = inner.y - a.scroll[SETTINGS].min(most_scroll(a));
    let w = inner.w - 16.0;
    for (n, row) in all.iter().enumerate() {
        if y > inner.y - ROW && y < inner.y + shown {
            match row {
                Some(s) => p.setting(a, Box2 { x: inner.x, y, w, h: ROW }, s),
                None => {
                    let name = all.get(n + 1).and_then(|s| s.as_ref()).map(|s| s.group.clone()).unwrap_or_default();
                    p.kicker(Box2 { x: inner.x + 20.0, y: y + 12.0, w, h: ROW - 12.0 }, &name, PINK);
                }
            }
        }
        y += ROW;
    }
    // SAFETY: no clip again.
    unsafe { SelectClipRgn(p.dc, std::ptr::null_mut()) };
    p.clip = None;
    if all.is_empty() {
        p.text(Box2 { h: 30.0, ..inner.inset(20.0, 0.0) }, &format!("Nenhum ajuste em {}.", a.base_file().display()), p.fonts.body, WARN);
    }
    let whole = all.len() as f32 * ROW + 10.0;
    if whole > shown {
        let x = inner.x + inner.w - 5.0;
        p.round(Box2 { x, y: inner.y, w: 4.0, h: shown }, 2.0, LINE);
        let part = (shown / whole * shown).max(24.0);
        let at = a.scroll[SETTINGS] / most_scroll(a).max(1.0) * (shown - part);
        p.round(Box2 { x, y: inner.y + at, w: 4.0, h: part }, 2.0, DIM);
    }
    // What the one under the mouse (or chosen) does.
    let y = card.y + card.h + 10.0;
    let name = match (p.hover, p.focus) {
        (Some(Act::Use(n) | Act::Turn(n, _)), _) | (_, Some(Act::Use(n))) => Some(n.clone()),
        _ => None,
    };
    let right = 340.0;
    if let Some(s) = name.and_then(|n| all.iter().flatten().find(|s| s.name == n)) {
        let default = if s.value.is_empty() { "vazio" } else { &s.value };
        p.text(Box2 { x: b.x + 4.0, y: y + 4.0, w: b.w - right, h: 22.0 }, &format!("{}   padrão: {default}", s.name), p.fonts.mono, DIM);
        p.wrap(Box2 { x: b.x + 4.0, y: y + 28.0, w: b.w - right, h: 56.0 }, &s.help, p.fonts.small, TEXT);
    } else {
        p.wrap(
            Box2 { x: b.x + 4.0, y: y + 6.0, w: b.w - right, h: 70.0 },
            "Setas ou W/S escolhem, A/D mudam, F2 escreve o valor, Delete ou o botão direito volta ao padrão. Vale na próxima vez que abrir o jogo.",
            p.fonts.small,
            DIM,
        );
    }
    let bx = b.x + b.w - right + 10.0;
    p.button(Box2 { x: bx, y: y + 14.0, w: 150.0, h: 38.0 }, "Acrescentar", Act::Add, false, true);
    if let Some(h) = p.hits.last_mut() {
        // (The field is wider than the button.)
        h.edit_from -= (250.0 * p.s) as i32;
    }
    p.button(Box2 { x: bx + 160.0, y: y + 14.0, w: 170.0, h: 38.0 }, "Tudo ao padrão", Act::ResetAll, false, !a.over.is_empty());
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
    let (rh, gap) = card_rows(b, 7, 44.0, 62.0);
    let mut y = b.y;
    for (name, help, place, clear) in lines {
        let rb = Box2 { y, h: rh, ..b };
        p.round(rb, 14.0, CARD);
        let path = a.place(place);
        let shown = if path.as_os_str().is_empty() { "a escolher".to_owned() } else { path.display().to_string() };
        let missing = path.as_os_str().is_empty() && place != Place::Streamline;
        p.text(Box2 { x: rb.x + 20.0, w: 120.0, ..rb }, &name.to_uppercase(), p.fonts.head, TITLE);
        let exe = place == Place::Game && !a.ctx.game.as_os_str().is_empty();
        let x = rb.x + rb.w - 16.0 - 120.0;
        let bh = 34.0;
        let by = rb.y + (rh - bh) / 2.0;
        p.button(Box2 { x, y: by, w: 120.0, h: bh }, "Escolher", Act::Pick(place), missing, free);
        let mut end = x - 10.0;
        if clear {
            let label = if place == Place::Streamline { "Tirar" } else { "Padrão" };
            end -= 100.0;
            p.button(Box2 { x: end, y: by, w: 100.0, h: bh }, label, Act::Clear(place), false, free);
            end -= 10.0;
        } else if exe {
            let name = a.ctx.exe.file_name().map_or("Executável".into(), |n| n.to_string_lossy().into_owned());
            let wide = p.pill_w(&name, bh, false).clamp(110.0, 260.0);
            end -= wide;
            p.button(Box2 { x: end, y: by, w: wide, h: bh }, &name, Act::Exe, false, free);
            end -= 10.0;
        }
        let tx = rb.x + 150.0;
        let tw = (end - tx).max(0.0);
        let path_flags = DT_SINGLELINE | DT_VCENTER | DT_PATH_ELLIPSIS;
        if rh >= 52.0 {
            p.text_flags(Box2 { x: tx, y: rb.y + 6.0, w: tw, h: 26.0 }, &shown, p.fonts.body, if missing { WARN } else { TEXT }, path_flags);
            p.text(Box2 { x: tx, y: rb.y + rh - 26.0, w: tw, h: 20.0 }, help, p.fonts.small, DIM);
        } else {
            p.text_flags(Box2 { x: tx, w: tw, ..rb }, &shown, p.fonts.body, if missing { WARN } else { TEXT }, path_flags);
        }
        y += rh + gap;
    }
}

fn log(a: &App, p: &mut Pen, b: Box2) {
    let line = 19.0;
    let shown = view(a);
    p.round(b, 18.0, CARD);
    let inner = b.inset(20.0, 16.0);
    let log = lock(&a.shared.log);
    if log.is_empty() {
        p.text(Box2 { h: 30.0, ..inner }, "Nada rodou ainda nesta vez.", p.fonts.body, DIM);
    }
    // (Scrolled from its end: new lines come in below.)
    let fit = (shown / line).floor() as usize;
    let back = (a.scroll[LOG] / line) as usize;
    let end = log.len().saturating_sub(back.min(log.len().saturating_sub(fit)));
    let from = end.saturating_sub(fit);
    for (n, (kind, text)) in log[from..end].iter().enumerate() {
        let (font, color) = match kind {
            Kind::Plain => (p.fonts.mono, TEXT),
            Kind::Head => (p.fonts.head, TITLE),
            Kind::Good => (p.fonts.mono, GOOD),
            Kind::Warn => (p.fonts.mono, WARN),
            Kind::Bad => (p.fonts.mono, BAD),
            Kind::Dim => (p.fonts.mono, FAINT),
        };
        let text = if *kind == Kind::Head { text.to_uppercase() } else { text.replace('\t', "    ") };
        p.text(Box2 { x: inner.x, y: inner.y + n as f32 * line, w: inner.w, h: line }, &text, font, color);
    }
    drop(log);
    let c = content(a);
    let bw = 170.0;
    p.button(Box2 { x: c.x + c.w - bw, y: c.y + 6.0, w: bw, h: 38.0 }, "Pasta dos logs", Act::Logs, false, true);
    if let Some(last) = a.history.last() {
        let x = c.x + c.w * 0.3;
        p.right(Box2 { x, y: c.y + 6.0, w: c.x + c.w - bw - 16.0 - x, h: 38.0 }, &format!("Feito aqui: {last}"), p.fonts.small, DIM);
    }
}

/// The bar at the foot, a long pill: what runs and how far, or the last thing said.
fn bar(a: &App, p: &mut Pen, w: f32, h: f32) {
    let b = Box2 { x: M - 12.0, y: h - FOOT + 12.0, w: w - 2.0 * (M - 12.0), h: 44.0 };
    p.round(b, 22.0, CARD);
    let inner = Box2 { x: b.x + 22.0, w: b.w - 44.0, ..b };
    let task = lock(&a.shared.task).clone();
    let Some((name, since, stoppable)) = task else {
        let last = lock(&a.shared.log).iter().rev().find(|l| !l.1.is_empty()).cloned();
        let (text, color) = match last {
            Some((Kind::Bad, t)) => (t, BAD),
            Some((Kind::Warn, t)) => (t, WARN),
            Some((_, t)) => (t, DIM),
            None => ("Pronto.".into(), DIM),
        };
        p.text(inner, text.trim(), p.fonts.body, color);
        return;
    };
    let head = format!("{}  {}", name.to_uppercase(), took(since));
    let hw = p.width(&head, p.fonts.head).min(280.0);
    p.text(Box2 { w: hw + 4.0, ..inner }, &head, p.fonts.head, TITLE);
    let mut x = inner.x + hw + 20.0;
    let end = inner.x + inner.w - if stoppable { 110.0 } else { 0.0 };
    let progress = *lock(&a.shared.progress);
    if let Some((done, all)) = progress {
        let lw = 240.0_f32.min((end - x) * 0.5).max(0.0);
        let track = Box2 { x, y: b.y + 19.0, w: lw, h: 6.0 };
        p.round(track, 3.0, LINE);
        p.round(Box2 { w: (lw * (done as f32 / all.max(1) as f32).min(1.0)).max(6.0), ..track }, 3.0, PINK);
        x += lw + 16.0;
    }
    let last = lock(&a.shared.log).iter().rev().find(|l| !l.1.is_empty()).map(|l| l.1.clone()).unwrap_or_default();
    // (So many are bytes of a download, not pipelines.)
    let text = match progress {
        Some((done, all)) if all > 1 << 24 => format!("{} de {} MB", done >> 20, all >> 20),
        _ => last,
    };
    p.text(Box2 { x, w: (end - x - 10.0).max(0.0), ..b }, text.trim(), p.fonts.small, DIM);
    if stoppable {
        p.button(Box2 { x: b.x + b.w - 8.0 - 96.0, y: b.y + 6.0, w: 96.0, h: 32.0 }, "Parar", Act::Stop, false, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outlines_are_read_as_svg_writes_them() {
        let square = outline("M10 20h5v5h-5z");
        assert_eq!(square, vec![(10.0, 20.0), (15.0, 20.0), (15.0, 25.0), (10.0, 25.0)]);
        let palm = outline(PALM);
        // (A start and twelve curves of ten pieces.)
        assert_eq!(palm.len(), 1 + 12 * 10);
        assert!(palm.iter().all(|p| p.0 > -100.0 && p.0 < 400.0 && p.1 > 150.0 && p.1 < 650.0), "{palm:?}");
        assert_eq!(outline("M960 360H1060V470H930V390c0-16.6 13.4-30 30-30z").last(), Some(&(960.0, 360.0)));
        for (d, _) in CITY {
            assert!(outline(d).len() >= 4, "{d}");
        }
    }

    #[test]
    fn a_box_with_round_corners_covers_its_inside_only() {
        let sh = Shape { x0: 0.0, y0: 0.0, x1: 40.0, y1: 20.0, r: 10.0 };
        assert_eq!(sh.cover(20.5, 10.5), 1.0);
        assert_eq!(sh.cover(0.5, 0.5), 0.0);
        assert_eq!(sh.cover(39.0, 10.0), 1.0);
        assert_eq!(sh.cover(45.0, 10.0), 0.0);
        let edge = sh.cover(2.0, 4.0);
        assert!(edge > 0.0 && edge < 1.0, "{edge}");
        assert_eq!(sh.inset(2.0).cover(1.0, 10.0), 0.0);
    }

    #[test]
    fn colors_mix_and_ramp() {
        assert_eq!(Rgb::hex(0x000000).mix(Rgb::hex(0xFFFFFF), 0.5), Rgb(128, 128, 128));
        assert_eq!(ramp(&DUSK, 0.0), DUSK[0].1);
        assert_eq!(ramp(&DUSK, 1.0), DUSK[2].1);
        assert_eq!(Rgb::hex(0x102030).gdi(), 0x302010);
        assert!(smooth(0.3, 0.9, 0.1) == 0.0 && smooth(0.3, 0.9, 0.95) == 1.0);
    }
}
