//! The numbers in a corner of the picture, in five levels (F3 goes through
//! them): nothing, the rate, the rate with the frame's time and the slowest
//! hundredth, those with what the card, the processor and the memories are
//! at, and all of it with the last frames' times drawn. Painted on the menu's
//! own thread; the presenter only counts frames and copies a picture.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::super::menu_ui::{Canvas, Face, Writer};
#[cfg(feature = "diagnostics")]
use super::super::sensors;
use super::items::{self, BACK, CORNER, LEVEL, ROWS, SIZE};
use super::{AMBER, DARK, MIST, SLATE, WHITE};

/// Without the readings: only what is counted here.
#[cfg(not(feature = "diagnostics"))]
mod sensors {
    #[derive(Default)]
    pub(super) struct Reading {
        pub(super) fps: Option<[f64; 3]>,
        pub(super) cpu: Option<f64>,
        pub(super) cpu_temp: Option<f64>,
        pub(super) gpu: Option<f64>,
        pub(super) gpu_temp: Option<f64>,
        pub(super) ram: Option<(u64, u64)>,
    }
    pub(super) fn frame(_: f64) {}
    pub(super) fn last() -> Reading {
        Reading::default()
    }
    pub(super) fn recent(_: usize) -> Vec<f32> {
        Vec::new()
    }
}

/// The levels.
pub(super) const MOST: usize = 4;

/// How often the numbers change, and the drawn times.
const NUMBERS: Duration = Duration::from_millis(500);
const GRAPH: Duration = Duration::from_millis(120);

/// A frame longer than this many times the middle one is a stutter.
const STUTTER: f32 = 1.6;

/// The presenter's count of frames, since when, and the last present.
struct Counted {
    since: Option<Instant>,
    frames: u32,
    last: Option<Instant>,
}

static COUNTED: Mutex<Counted> = Mutex::new(Counted { since: None, frames: 0, last: None });
/// The last rate (as bits): frames a second.
static RATE: AtomicU32 = AtomicU32::new(0);

/// A frame is presented.
pub(super) fn frame() {
    let now = Instant::now();
    let mut c = COUNTED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(last) = c.last.replace(now)
        && !super::panel_has_f3()
    {
        sensors::frame((now - last).as_secs_f64() * 1e3);
    }
    c.frames += 1;
    let since = *c.since.get_or_insert(now);
    let took = now - since;
    if took >= NUMBERS {
        RATE.store(((f64::from(c.frames) / took.as_secs_f64()) as f32).to_bits(), Relaxed);
        (c.since, c.frames) = (Some(now), 0);
    }
}

pub(super) fn level() -> usize {
    items::choice_now(LEVEL, 0, MOST)
}

/// The corner: whether it is the right one, and the lower one.
pub(super) fn corner() -> (bool, bool) {
    let c = items::choice_now(CORNER, 0, 3);
    (c & 1 != 0, c & 2 != 0)
}

/// Whether it is time to paint again, `last` painted.
pub(super) fn due(level: usize, last: Instant) -> bool {
    last.elapsed() >= if level == MOST { GRAPH } else { NUMBERS }
}

/// What is shown.
#[derive(Clone, Default)]
pub(super) struct Numbers {
    pub(super) fps: f32,
    /// With the frames the card makes between two of the title's.
    pub(super) shown: Option<f32>,
    pub(super) low: Option<f64>,
    pub(super) card: (Option<f64>, Option<f64>),
    pub(super) cpu: (Option<f64>, Option<f64>),
    pub(super) vram: Option<(u64, u64)>,
    pub(super) ram: Option<(u64, u64)>,
    pub(super) dlss: String,
    /// The last frames' times, the oldest first.
    pub(super) times: Vec<f32>,
}

/// What they are now.
pub(super) fn numbers(level: usize) -> Numbers {
    let fps = f32::from_bits(RATE.load(Relaxed));
    let (generating, made, _) = crate::streamline::frames_now();
    let mut n = Numbers { fps, shown: (generating && made > 0).then(|| fps * (made + 1) as f32), ..Numbers::default() };
    if level < 2 {
        return n;
    }
    let s = sensors::last();
    n.low = s.fps.map(|f| f[2]);
    if level < 3 {
        return n;
    }
    n.card = (s.gpu, s.gpu_temp);
    n.cpu = (s.cpu, s.cpu_temp);
    n.ram = s.ram;
    n.vram = super::super::host().and_then(|h| h.video_memory()).map(|[budget, used, ..]| (used, budget));
    n.dlss = match sizes() {
        Some((r, o)) if r != o => format!("{}x{} > {}x{}", r[0], r[1], o[0], o[1]),
        Some((r, _)) => format!("{}x{}", r[0], r[1]),
        None => "--".into(),
    };
    if level == MOST {
        n.times = sensors::recent(GRAPH_W as usize);
    }
    n
}

/// The sizes the picture goes from and to.
fn sizes() -> Option<([u32; 2], [u32; 2])> {
    #[cfg(feature = "diagnostics")]
    return crate::streamline::upscale_sizes();
    #[cfg(not(feature = "diagnostics"))]
    None
}

/// Widths and heights at 1080 lines and a size of 1.
const WIDE: f32 = 330.0;
const TOP_H: f32 = 62.0;
const LINE_H: f32 = 28.0;
const GRAPH_W: f32 = 296.0;
const GRAPH_H: f32 = 62.0;

/// The picture of `level` for a screen that high.
pub(super) fn paint(writer: &mut Writer, height: u32, level: usize, n: &Numbers) -> Canvas {
    let k = height as f32 / 1080.0 * items::number_now(SIZE, 1.0).clamp(0.5, 2.0);
    let back = items::number_now(BACK, 0.8).clamp(0.0, 1.0);
    let px = |v: f32| (v * k).round() as i32;
    let rows: Vec<usize> = if level >= 3 { (0..ROWS.len()).filter(|&i| items::switch_now(ROWS[i], true)).collect() } else { Vec::new() };
    let ms = if n.fps > 0.0 { format!("{:.1} ms", 1000.0 / n.fps).replace('.', ",") } else { "-- ms".into() };
    let rate = if n.fps > 0.0 { format!("{:.0}", n.fps) } else { "--".into() };
    let low = n.low.map(|l| format!("{l:.0}"));
    let made = n.shown.map(|s| format!("{s:.0}"));

    // The first line's parts: text, face, size, colour, and the gap behind.
    let mut parts: Vec<(&str, f32, [u8; 3], f32, f32)> = vec![(&rate, 40.0, WHITE, 6.0, 0.0), ("FPS", 19.0, MIST, 0.0, 7.0)];
    if let Some(made) = &made {
        parts.extend([("", 1.0, MIST, 14.0, 0.0), (made, 24.0, WHITE, 6.0, 4.0), ("NA TELA", 19.0, MIST, 0.0, 7.0)]);
    }
    if level >= 2 {
        parts.extend([("", 1.0, MIST, 18.0, 0.0), (&ms, 24.0, WHITE, 0.0, 4.0)]);
        if let Some(low) = &low {
            parts.extend([("", 1.0, MIST, 18.0, 0.0), ("1%", 19.0, MIST, 6.0, 7.0), (low, 24.0, AMBER, 0.0, 4.0)]);
        }
    }
    let mut used = 0;
    for (text, size, _, gap, _) in &parts {
        // (As wide as with any digits: the picture keeps its size.)
        let widest: String = text.chars().map(|c| if c.is_ascii_digit() { '8' } else { c }).collect();
        used += if text.is_empty() { 0 } else { writer.width(Face::Head, px(*size), &widest) } + px(*gap);
    }
    let body = if level == MOST { GRAPH_H + 16.0 } else { 0.0 } + LINE_H * rows.len() as f32 + if rows.is_empty() { 0.0 } else { 8.0 };
    let first_h = if level >= 3 { TOP_H } else { 48.0 };
    let cut = px(12.0);
    let w = (used + px(14.0) + cut + px(10.0)).max(if level >= 3 { px(WIDE) } else { 0 });
    let h = px(first_h + body);
    let mut c = Canvas::new(w as usize, h as usize);
    if back > 0.0 {
        c.slab((0, 0), (w, h), cut, SLATE, back);
    }
    let shade = back < 0.35;
    let mut write = |c: &mut Canvas, (x, y): (i32, i32), size: f32, colour: [u8; 3], text: &str| -> i32 {
        if shade {
            // (No ground to stand on: a soft dark edge, to read over a bright sky.)
            for (dx, dy) in [(0, 2), (1, 1), (-1, 1)] {
                writer.text(c, (x + dx, y + dy), Face::Head, px(size), [0, 0, 0], 0.5, text);
            }
        }
        writer.text(c, (x, y), Face::Head, px(size), colour, 1.0, text)
    };
    let mut x = px(14.0);
    let top = px(if level >= 3 { 6.0 } else { 0.0 });
    for (text, size, colour, gap, drop) in &parts {
        if !text.is_empty() {
            // (On one line: what is smaller stands lower.)
            let y = top + (px(48.0) - px(*size * 1.2)) / 2 + px(*drop) / 2;
            x += write(&mut c, (x, y), *size, *colour, text);
        }
        x += px(*gap);
    }
    let mut y = px(first_h);
    if level == MOST {
        graph(&mut c, (px(14.0), y), (px(GRAPH_W), px(GRAPH_H)), &n.times, k);
        let worst = n.times.iter().copied().fold(0.0f32, f32::max);
        if worst > 0.0 {
            let text = format!("pior {worst:.0} ms");
            let wide = (text.len() as f32 * 8.0) as i32;
            write(&mut c, (px(14.0) + px(GRAPH_W) - px(wide as f32), y + px(2.0)), 15.0, AMBER, &text);
        }
        y += px(GRAPH_H + 16.0);
    }
    let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
    let or = |v: Option<f64>, unit: &str| v.map_or_else(|| "--".to_string(), |v| format!("{v:.0}{unit}"));
    for row in rows {
        let mid = y + px(3.0);
        let name = ["PLACA", "PROCESSADOR", "VRAM", "RAM", "DLSS"][row];
        write(&mut c, (px(14.0), mid), 18.0, MIST, name);
        let at = px(122.0);
        match row {
            0 | 1 => {
                let (use_, temp) = if row == 0 { n.card } else { n.cpu };
                write(&mut c, (at, mid), 19.0, WHITE, &or(use_, "%"));
                if temp.is_some() {
                    write(&mut c, (at + px(56.0), mid), 19.0, MIST, &or(temp, "\u{B0}"));
                }
            }
            2 | 3 => {
                let of = if row == 2 { n.vram } else { n.ram };
                let (text, share) = match of {
                    Some((used, all)) if all > 0 => {
                        let all_gb = if row == 3 { gb(all).ceil() } else { gb(all) };
                        (format!("{:.1} de {all_gb:.0} GB", gb(used)).replace('.', ","), (used as f64 / all as f64) as f32)
                    }
                    _ => ("--".into(), 0.0),
                };
                let colour = if share >= 0.9 { AMBER } else { WHITE };
                let bar = (y + px(12.0), y + px(18.0));
                c.rect((at, bar.0), (at + px(72.0), bar.1), WHITE, 0.22);
                c.rect((at, bar.0), (at + (px(72.0) as f32 * share.clamp(0.0, 1.0)) as i32, bar.1), colour, 1.0);
                write(&mut c, (at + px(84.0), mid), 19.0, colour, &text);
            }
            _ => {
                write(&mut c, (at, mid), 18.0, MIST, &n.dlss);
            }
        }
        y += px(LINE_H);
    }
    c
}

/// The frames' times as a line, a column each, with a mark at 33 ms and one
/// where a frame was a stutter.
fn graph(c: &mut Canvas, (x, y): (i32, i32), (w, h): (i32, i32), times: &[f32], k: f32) {
    c.rect((x, y), (x + w, y + h), DARK, 0.9);
    const MOST_MS: f32 = 80.0;
    let at = |ms: f32| y as f32 + h as f32 * (1.0 - (ms / MOST_MS).clamp(0.0, 1.0));
    let mark = at(33.3) as i32;
    c.rect((x, mark), (x + w, mark + 1), WHITE, 0.2);
    if times.len() < 2 {
        return;
    }
    let mut sorted = times.to_vec();
    sorted.sort_by(f32::total_cmp);
    let middle = sorted[sorted.len() / 2];
    let of = |col: i32| times[((col as usize * times.len()) / w.max(1) as usize).min(times.len() - 1)];
    let thick = (1.6 * k).max(1.0);
    for col in 0..w {
        let ms = of(col);
        if ms > middle * STUTTER && ms > 25.0 {
            c.rect((x + col, y), (x + col + 1, y + h), AMBER, 0.55);
        }
        let (a, b) = (at(ms), at(of((col + 1).min(w - 1))));
        let (top, bottom) = (a.min(b) - thick / 2.0, a.max(b) + thick / 2.0);
        for row in (top.floor() as i32).max(y)..(bottom.ceil() as i32).min(y + h) {
            let covered = ((row as f32 + 1.0).min(bottom) - (row as f32).max(top)).clamp(0.0, 1.0);
            c.over(x + col, row, WHITE, covered);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(level: usize) -> Numbers {
        let times = if level == MOST { (0..296).map(|i| if i == 90 { 66.0 } else { 31.0 + (i % 5) as f32 }).collect() } else { Vec::new() };
        Numbers {
            fps: 32.0,
            shown: None,
            low: Some(25.2),
            card: (Some(74.0), Some(61.0)),
            cpu: (Some(46.0), None),
            vram: Some((10 << 30, 11 << 30)),
            ram: Some((14 << 30, 16 << 30)),
            dlss: "1280x720 > 1920x1080".into(),
            times,
        }
    }

    /// Each level is written, and says more than the one before it.
    #[test]
    fn levels_grow() {
        let Some(mut writer) = Writer::new() else { return };
        let mut last = 0;
        for level in 1..=MOST {
            let c = paint(&mut writer, 1080, level, &example(level));
            assert!(c.w * c.h > last, "{level}: {} x {}", c.w, c.h);
            assert!(c.w < 700 && c.h < 400, "{level}: {} x {}", c.w, c.h);
            last = c.w * c.h;
        }
        let none = paint(&mut writer, 1080, MOST, &Numbers::default());
        assert!(none.w > 0);
    }
}
