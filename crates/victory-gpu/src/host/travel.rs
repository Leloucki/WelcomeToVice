//! The settings menu's jumps: the player's body put at a place. The story
//! only: nothing of it goes to a server. Where the title keeps the body was
//! found by running it (runs HM1 to HM3 of 29/11) and is checked before every
//! write: the executable, the classes of the objects on the way, and that
//! they agree on where the body is. A title these do not fit has no jumps.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory};
use windows_sys::Win32::System::ProcessStatus::K32EnumProcessModules;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

pub(super) type Place = [f32; 3];

/// The executable the offsets are of (1.0.2.1): its header's time stamp and
/// the image's size.
const STAMP: u32 = 0x6af7_83d4;
const IMAGE: u32 = 0x0b06_d000;
/// Where the executable keeps a pointer to what holds the player's body.
const HOLDER: usize = 0x09e4_ea70;
const BODY: usize = 0x188;
/// The tables of functions of the body's class and of its solid's.
const BODY_CLASS: usize = 0x0653_5930;
const SOLID_CLASS: usize = 0x062f_7170;
/// In the body: its node, its solid, its place in a cell.
const NODE: usize = 0x38;
const SOLID: usize = 0x48;
const IN_CELL: usize = 0x80;
/// In the solid: what it belongs to (laid out as the body is), its place.
const OWNER: usize = 0x38;
const SOLID_IN_CELL: usize = 0x70;
/// In the node: its place in the world.
const IN_WORLD: usize = 0x70;
/// A cell's side. A place in a cell is x, y and z from its middle (z the
/// world's) and the cell's two numbers, 16 bits each.
const CELL: f32 = 32.0;

/// Where the executable keeps the place under the cursor of the title's map:
/// x, y and the ground's height there. It stays as it was once the map is
/// closed (runs MP2 to MP7 of 1/12).
const MAP_CURSOR: usize = 0x074e_1780;
/// How far over the map's ground the player is let down: its height is the
/// map's own, and the player's was 1.2 to 3 m over it in eight places (runs
/// MP9 to MP15).
const OVER_GROUND: f32 = 4.0;
/// How far a player let down there may fall: to the map's ground, a little
/// less; or into the sea, where the map has no ground (under 0.5).
const FALL_MAP: f32 = 3.5;
const FALL_SEA: f32 = 8.0;
/// How far one put at a place known from standing there may.
const FALL: f32 = 6.0;

/// How long a place is written for: a frame of the title's in between puts
/// back what it read before.
const WRITE_FOR: Duration = Duration::from_millis(70);
/// A place this far away is written for so long: the ground there is loaded
/// meanwhile.
const FAR: f32 = 400.0;
const WRITE_FAR: Duration = Duration::from_millis(2500);
/// One that falls is held for so long: it is at rest by then, and not hurt.
const WRITE_HOLD: Duration = Duration::from_millis(900);

/// What can be gone to from the start.
pub(super) const KNOWN: [(&str, Place); 17] = [
    ("Casa do Jason", [-2352.71, -5522.37, 7.1]),
    ("Rua da casa", [-2309.59, -5546.76, 3.4]),
    ("Rodovia", [-2002.48, -5457.76, 5.8]),
    ("Ponte levadiça", [-1532.35, -4486.43, 9.2]),
    ("Perto da Armas Chuck's", [-2095.52, -5523.27, 5.75]),
    ("Posto 247 e Marbles", [-2014.64, -5343.08, 6.28]),
    ("Mercadinho Leonida", [-2798.66, -6291.14, 3.95]),
    ("Oficina Coastal", [-3089.15, -6604.13, 3.45]),
    ("Salão Barnacle Beauties", [-3204.99, -6678.86, 3.15]),
    ("Tatuagem Inked Mermaid", [-2116.12, -5479.61, 5.25]),
    ("Kahuna", [-2173.49, -5763.25, 4.98]),
    ("Billie's", [-2387.2, -5856.15, 3.95]),
    ("Casa do Chinelo", [-2425.13, -5885.87, 3.24]),
    ("The Wonder Whale", [-2937.62, -6403.19, 4.35]),
    ("Leroy's", [-3170.41, -6654.28, 6.55]),
    ("Bar The Rusty Anchor", [-2246.37, -5271.1, 4.08]),
    ("Parque de Trailers Sunrise", [-3479.25, -4490.31, 2.74]),
];

/// Places of the user's own.
pub(super) const SLOTS: usize = 10;

pub(super) fn read<const N: usize>(at: usize) -> Option<[u8; N]> {
    if at < 0x1_0000 || at >> 47 != 0 {
        return None;
    }
    let mut out = [0u8; N];
    let mut got = 0;
    // SAFETY: room for N bytes; an address nothing is at makes the call fail.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at as *const _, out.as_mut_ptr().cast(), N, &mut got) };
    (ok != 0 && got == N).then_some(out)
}

fn pointer(at: usize) -> Option<usize> {
    read::<8>(at).map(|b| u64::from_le_bytes(b) as usize)
}

fn write(at: usize, bytes: &[u8; 16]) -> bool {
    let mut got = 0;
    // SAFETY: sixteen bytes to read from; the caller checked what is there,
    // and an address that cannot be written makes the call fail.
    let ok = unsafe { WriteProcessMemory(GetCurrentProcess(), at as *const _, bytes.as_ptr().cast(), 16, &mut got) };
    ok != 0 && got == 16
}

/// A word of the title's own data.
pub(super) fn write_word(at: usize, value: u64) -> bool {
    let bytes = value.to_le_bytes();
    let mut got = 0;
    // SAFETY: as in `write`.
    let ok = unsafe { WriteProcessMemory(GetCurrentProcess(), at as *const _, bytes.as_ptr().cast(), 8, &mut got) };
    ok != 0 && got == 8
}

/// The title's executable in this process, if it is the one known.
pub(super) fn title() -> Option<usize> {
    static BASE: AtomicUsize = AtomicUsize::new(0);
    match BASE.load(Relaxed) {
        0 => {}
        base => return Some(base),
    }
    let mut modules = [std::ptr::null_mut(); 512];
    let mut bytes = 0u32;
    // SAFETY: room for as many handles as said.
    let ok = unsafe { K32EnumProcessModules(GetCurrentProcess(), modules.as_mut_ptr(), size_of_val(&modules) as u32, &mut bytes) };
    if ok == 0 {
        return None;
    }
    let count = (bytes as usize / size_of::<usize>()).min(modules.len());
    let base = modules[..count].iter().map(|&m| m as usize).find(|&base| is_title(base))?;
    BASE.store(base, Relaxed);
    Some(base)
}

fn is_title(base: usize) -> bool {
    let word = |at: usize| read::<4>(at).map(u32::from_le_bytes);
    let Some(header) = word(base + 0x3c).filter(|h| *h < 0x1000) else { return false };
    let header = base + header as usize;
    word(header + 8) == Some(STAMP) && word(header + 24 + 56) == Some(IMAGE)
}

struct Player {
    body: usize,
    owner: usize,
    solid: usize,
    node: usize,
    at: Place,
}

fn cell(v: f32) -> i16 {
    (v / CELL).round() as i16
}

/// A place in a cell as it lies in memory.
fn in_cell(to: Place) -> [u8; 16] {
    let (cx, cy) = (cell(to[0]), cell(to[1]));
    laid([to[0] - CELL * f32::from(cx), to[1] - CELL * f32::from(cy), to[2]], (cx, cy))
}

/// A place in the world as a node has it: with its cell's numbers too.
fn in_world(to: Place) -> [u8; 16] {
    laid(to, (cell(to[0]), cell(to[1])))
}

fn laid(v: Place, (cx, cy): (i16, i16)) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (i, v) in v.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    out[12..14].copy_from_slice(&cx.to_le_bytes());
    out[14..16].copy_from_slice(&cy.to_le_bytes());
    out
}

fn floats(b: &[u8; 16]) -> Place {
    std::array::from_fn(|i| f32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]]))
}

/// Where sixteen bytes of a place in a cell are in the world.
fn out_of_cell(b: &[u8; 16]) -> Place {
    let v = floats(b);
    let (cx, cy) = (i16::from_le_bytes([b[12], b[13]]), i16::from_le_bytes([b[14], b[15]]));
    [v[0] + CELL * f32::from(cx), v[1] + CELL * f32::from(cy), v[2]]
}

fn plausible(p: Place) -> bool {
    p.iter().all(|v| v.is_finite()) && p[0].abs() < 60_000.0 && p[1].abs() < 60_000.0 && p[2].abs() < 5_000.0
}

pub(super) fn apart(a: Place, b: Place) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum::<f32>().sqrt()
}

/// The player's body, if all that is known of it holds.
fn player() -> Option<Player> {
    let base = title()?;
    let body = pointer(pointer(base + HOLDER)? + BODY)?;
    if pointer(body)? != base + BODY_CLASS {
        return None;
    }
    let (node, solid) = (pointer(body + NODE)?, pointer(body + SOLID)?);
    if pointer(solid)? != base + SOLID_CLASS {
        return None;
    }
    let owner = pointer(solid + OWNER)?;
    if pointer(owner + SOLID)? != solid {
        return None;
    }
    let at = out_of_cell(&read(solid + SOLID_IN_CELL)?);
    let others = [out_of_cell(&read(body + IN_CELL)?), out_of_cell(&read(owner + IN_CELL)?), floats(&read(node + IN_WORLD)?)];
    // (A frame of a fast car's way lies between two of them.)
    (plausible(at) && others.iter().all(|o| plausible(*o) && apart(*o, at) < 25.0)).then_some(Player { body, owner, solid, node, at })
}

/// Where the player is.
pub(super) fn here() -> Option<Place> {
    player().map(|p| p.at)
}

/// The place under the map's cursor, a little over the ground (none: the map
/// was not opened yet).
pub(super) fn map_point() -> Option<Place> {
    let b = read::<12>(title()? + MAP_CURSOR)?;
    let [x, y, z] = std::array::from_fn(|i| f32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]]));
    (plausible([x, y, z]) && (x.abs() > 1.0 || y.abs() > 1.0)).then_some([x, y, z + OVER_GROUND])
}

/// Where the player was before the last jump.
static BEFORE: Mutex<Option<Place>> = Mutex::new(None);

pub(super) fn before() -> Option<Place> {
    *BEFORE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Until when the player takes a step.
static STEP: Mutex<Option<Instant>> = Mutex::new(None);

pub(super) fn step() -> bool {
    STEP.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|until| Instant::now() < until)
}

/// A step: a player leaning on something (as one left alone by a railing
/// does, and as the story starts) is held to where it leans, and drawn back
/// there over seconds from wherever it was put (run MT1). One that has taken
/// a step is not; one that leans takes a second to (run MT2), so the step is
/// asked for until it is made, this long at most (a wall may be in the way).
const STEP_FOR: Duration = Duration::from_millis(2500);
const STEP_MADE: f32 = 0.5;
/// How a jump is tried, one after the other: with a step or without, and how
/// long the player has stood still by then. What moves is put back where it
/// was: of 24 jumps within 1.2 s of a step one was made, of 12 from 2 s on
/// all were (run MT4). One that leans goes soon after its step, or it leans
/// again (run MT3).
const TRIES: [(bool, Duration); 4] = [
    (false, Duration::from_millis(2100)),
    (true, Duration::from_millis(700)),
    (false, Duration::from_millis(2400)),
    (true, Duration::from_millis(2400)),
];

/// Waits until the player has not moved for `still`.
fn rest(still: Duration) {
    let until = Instant::now() + Duration::from_secs(7);
    let (mut at, mut since) = (here(), Instant::now());
    while Instant::now() < until && since.elapsed() < still {
        std::thread::sleep(Duration::from_millis(30));
        let now = here();
        if let (Some(a), Some(b)) = (at, now)
            && apart(a, b) < 0.01
        {
            continue;
        }
        (at, since) = (now, Instant::now());
    }
}

fn take_step() {
    let from = here();
    let set = |until| *STEP.lock().unwrap_or_else(|e| e.into_inner()) = until;
    let until = Instant::now() + STEP_FOR;
    set(Some(until));
    while Instant::now() < until {
        std::thread::sleep(Duration::from_millis(25));
        if let (Some(from), Some(now)) = (from, here())
            && apart([now[0], now[1], 0.0], [from[0], from[1], 0.0]) > STEP_MADE
        {
            break;
        }
    }
    set(None);
}

fn put(p: &Player, to: Place, hold: Duration) -> bool {
    let (near, far) = (in_cell(to), in_world(to));
    let distant = apart(p.at, to) > FAR;
    let until = Instant::now() + if distant { WRITE_FAR } else { hold };
    let mut all = true;
    while Instant::now() < until {
        // (Another body since, after a death: not this one's any more.)
        if distant && player().is_some_and(|now| now.body != p.body) {
            return false;
        }
        for (at, bytes) in [(p.body + IN_CELL, &near), (p.owner + IN_CELL, &near), (p.solid + SOLID_IN_CELL, &near), (p.node + IN_WORLD, &far)] {
            all &= write(at, bytes);
        }
        std::thread::sleep(Duration::from_millis(if distant { 8 } else { 1 }));
    }
    all
}

/// What became of a player put at a place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Landed {
    There,
    Away,
    /// Through the ground.
    Fell,
}

/// Whether the player put at `to` stays there (it may fall `fall`).
fn lands(to: Place, fall: f32) -> Landed {
    let began = Instant::now();
    let near = |n: Place| apart([n[0], n[1], to[2]], to) < 3.0;
    while began.elapsed() < Duration::from_millis(1800) {
        std::thread::sleep(Duration::from_millis(50));
        match here() {
            Some(n) if near(n) && n[2] < to[2] - fall => return Landed::Fell,
            Some(n) if !near(n) && began.elapsed() > Duration::from_millis(600) => return Landed::Away,
            _ => {}
        }
    }
    if here().is_some_and(near) { Landed::There } else { Landed::Away }
}

/// A jump goes so far over its place: the player falls that much, unless the
/// title is stopped.
const DROP: f32 = 0.06;

/// A player that fell through the ground (the map's height is under the
/// world's, or the ground was not loaded yet) is put this much higher at
/// once, so many times: the longer it falls, the more it is hurt.
const HIGHER: f32 = 3.0;
const FALLS: u32 = 4;

/// Whether the player was written to `high` and is still there, not even let
/// down. The title may be stopped (its map or its pause is on the screen):
/// it then puts the player back where it was as it goes on (run MP9 of 1/12).
/// Or that is where the player stands (run MP15).
fn untouched(high: Place) -> bool {
    here().is_some_and(|n| apart(n, high) < DROP / 3.0)
}

/// Waits for a player at `high` to move; whether it did before another jump.
fn moves_on(high: Place, turn: u32) -> bool {
    let until = Instant::now() + Duration::from_secs(180);
    while Instant::now() < until && TURN.load(Relaxed) == turn {
        std::thread::sleep(Duration::from_millis(100));
        if !untouched(high) {
            return here().is_some();
        }
    }
    false
}

/// The jump asked for last.
static TURN: AtomicU32 = AtomicU32::new(0);

/// Puts the player at `to`, on a thread of its own; what to say meanwhile.
pub(super) fn jump(to: Place) -> String {
    go(to, FALL)
}

/// The same for the place under the map's cursor.
pub(super) fn jump_map() -> String {
    match map_point() {
        Some(to) => go(to, if to[2] - OVER_GROUND > 0.5 { FALL_MAP } else { FALL_SEA }),
        None => "Abra o mapa do jogo uma vez antes.".into(),
    }
}

fn go(to: Place, fall: f32) -> String {
    static BUSY: Mutex<()> = Mutex::new(());
    if !plausible(to) {
        return "Lugar sem sentido.".into();
    }
    let Some(from) = here() else {
        return "Não achei o personagem.".into();
    };
    let _ = std::thread::Builder::new().name("victory-jump".into()).spawn(move || {
        let Ok(one) = BUSY.try_lock() else { return };
        let mut one = Some(one);
        let turn = TURN.fetch_add(1, Relaxed) + 1;
        let mut there = false;
        let mut tries = TRIES.into_iter();
        let mut again = None;
        while let Some((step, still)) = again.take().or_else(|| tries.next()) {
            if step {
                rest(Duration::from_millis(300));
                take_step();
            }
            if step && still.as_millis() < 1000 {
                std::thread::sleep(still);
            } else {
                rest(still);
            }
            let Some(p) = player() else {
                super::menu::say("Não achei o personagem.");
                return;
            };
            let mut high = [to[0], to[1], to[2] + DROP];
            let written = put(&p, high, WRITE_FOR);
            let mut landed = lands(to, fall);
            // (One that falls is written to as it is: it never rests.)
            let mut falls = 0;
            while landed == Landed::Fell && falls < FALLS {
                falls += 1;
                high[2] += HIGHER;
                let Some(p) = player() else { break };
                put(&p, high, WRITE_HOLD);
                landed = lands(high, fall + HIGHER * falls as f32);
            }
            there = landed == Landed::There;
            let held = there && untouched(high);
            tracing::info!(?from, at = ?p.at, ?to, now = ?here(), step, written, ?landed, falls, held, "the settings menu: a jump");
            if held {
                super::menu::say("Pronto. Se o mapa estiver aberto, feche.");
                *BEFORE.lock().unwrap_or_else(|e| e.into_inner()) = Some(from);
                drop(one.take());
                if !moves_on(high, turn) {
                    return;
                }
                let Ok(next) = BUSY.try_lock() else { return };
                one = Some(next);
                std::thread::sleep(Duration::from_millis(300));
                // Back where it was: the same once more.
                let back = |n: Place| apart(n, from) < 3.0 && apart([n[0], n[1], to[2]], to) >= 3.0;
                if TURN.load(Relaxed) != turn || !here().is_some_and(back) {
                    return;
                }
                super::menu::say("Indo...");
                there = false;
                again = Some((step, still));
            }
            if there {
                break;
            }
        }
        drop(one);
        if there {
            *BEFORE.lock().unwrap_or_else(|e| e.into_inner()) = Some(from);
            super::menu::say("Pronto.");
        } else {
            super::menu::say("Não deu. Saia do veículo e tente parado.");
        }
    });
    "Indo...".into()
}

/// Diagnostics: `VICTORY_JUMPS=<s>:<x>:<y>:<z>[,<s>:<x>:<y>:<z>..]`: the player
/// is put at each place that many seconds after the world came on the screen,
/// for a run without hands in a place far from where its save begins.
#[cfg(feature = "diagnostics")]
pub(super) fn scripted() {
    glide_scripted();
    static ASKED: OnceLock<Vec<(f32, Place)>> = OnceLock::new();
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    static SINCE: OnceLock<Instant> = OnceLock::new();
    let asked = ASKED.get_or_init(|| std::env::var("VICTORY_JUMPS").map_or_else(|_| Vec::new(), |t| jumps(&t)));
    let Some(&(at, to)) = asked.get(NEXT.load(Relaxed)) else { return };
    if SINCE.get_or_init(Instant::now).elapsed().as_secs_f32() < at {
        return;
    }
    NEXT.fetch_add(1, Relaxed);
    let said = jump(to);
    tracing::info!(?to, said, "a jump of the run's script (VICTORY_JUMPS)");
}

/// A way the player is carried along: from when, how fast, its places and how
/// far along it each lies.
#[cfg(any(feature = "diagnostics", test))]
struct Way {
    after: f32,
    speed: f32,
    places: Vec<(f32, Place)>,
}

#[cfg(any(feature = "diagnostics", test))]
impl Way {
    /// `<s>:<m/s>`, and the file's lines: x, y and z each.
    fn read(numbers: &str, lines: &str) -> Option<Way> {
        let (after, speed) = numbers.split_once(':')?;
        let (after, speed) = (after.trim().parse::<f32>().ok()?, speed.trim().parse::<f32>().ok()?);
        let mut places: Vec<(f32, Place)> = Vec::new();
        for line in lines.lines() {
            let v: Vec<f32> = line.split_whitespace().filter_map(|w| w.parse().ok()).collect();
            let [x, y, z] = v[..] else { continue };
            if !plausible([x, y, z]) {
                return None;
            }
            let along = places.last().map_or(0.0, |(along, last)| along + apart(*last, [x, y, z]));
            places.push((along, [x, y, z]));
        }
        (places.len() >= 2 && speed > 0.0 && after >= 0.0).then_some(Way { after, speed, places })
    }

    /// The place `along` metres on; none past its end.
    fn at(&self, along: f32) -> Option<Place> {
        let next = self.places.partition_point(|(a, _)| *a <= along);
        let ((from, a), (to, b)) = (self.places.get(next.checked_sub(1)?)?, self.places.get(next)?);
        let part = if to > from { (along - from) / (to - from) } else { 0.0 };
        Some(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * part))
    }
}

/// Diagnostics: `VICTORY_GLIDE=<s>:<m/s>:<file>`: from that many seconds after
/// the world came on the screen the player is carried along the file's places
/// (a line each: x y z), for a run without hands that streams as a drive does
/// and is the same every time.
#[cfg(feature = "diagnostics")]
fn glide_scripted() {
    use std::sync::atomic::AtomicBool;
    static WAY: OnceLock<Option<Way>> = OnceLock::new();
    static SINCE: OnceLock<Instant> = OnceLock::new();
    static BEGUN: AtomicBool = AtomicBool::new(false);
    let way = WAY.get_or_init(|| {
        let text = std::env::var("VICTORY_GLIDE").ok()?;
        let mut parts = text.splitn(3, ':');
        let (after, speed, file) = (parts.next()?, parts.next()?, parts.next()?);
        let way = std::fs::read_to_string(file.trim()).ok().and_then(|lines| Way::read(&format!("{after}:{speed}"), &lines));
        if way.is_none() {
            tracing::warn!(text, "VICTORY_GLIDE: not read");
        }
        way
    });
    let Some(way) = way else { return };
    if SINCE.get_or_init(Instant::now).elapsed().as_secs_f32() < way.after || BEGUN.swap(true, Relaxed) {
        return;
    }
    let _ = std::thread::Builder::new().name("victory-glide".into()).spawn(move || carry(way));
}

/// [`read`] and [`write`] without a call of the kernel's. (At a thousand a
/// second `ReadProcessMemory` and `WriteProcessMemory` had the submitting
/// thread's `GetWriteWatch` take eight times as long, run MV0.)
#[cfg(feature = "diagnostics")]
fn peek<const N: usize>(at: usize) -> Option<[u8; N]> {
    if at < 0x1_0000 || at >> 47 != 0 {
        return None;
    }
    let mut out = [0u8; N];
    // SAFETY: room for N bytes; an address nothing is at makes the copy fail.
    unsafe { crate::safecopy::copy(out.as_mut_ptr(), at as *const u8, N) }.then_some(out)
}

#[cfg(feature = "diagnostics")]
fn poke(at: usize, bytes: &[u8; 16]) -> bool {
    // SAFETY: sixteen bytes to read from; the caller checked what is there,
    // and an address that cannot be written makes the copy fail.
    unsafe { crate::safecopy::copy(at as *mut u8, bytes.as_ptr(), 16) }
}

#[cfg(feature = "diagnostics")]
fn carry(way: &Way) {
    if !crate::safecopy::on() {
        tracing::warn!("VICTORY_GLIDE: no copies that can fail");
        return;
    }
    rest(Duration::from_millis(2100));
    let (Some(base), Some(mut p)) = (title(), player()) else {
        tracing::warn!("VICTORY_GLIDE: the player was not found");
        return;
    };
    tracing::info!(from = ?p.at, metres = way.places.last().map(|l| l.0), speed = way.speed, "VICTORY_GLIDE: carried along");
    let began = Instant::now();
    let mut last = way.places[0].1;
    // Looks that found the player where it was put; elsewhere; how far at most.
    let (mut there, mut away, mut far, mut said) = (0u32, 0u32, 0f32, 0u64);
    // Looks in a row that found the player elsewhere, and when the title was
    // last asked anew who the player is: it makes another body of it after a
    // death (run GC2: the old one was carried to the end, the player stood).
    let (mut lost, mut sought) = (0u32, Instant::now());
    while let Some(to) = way.at(began.elapsed().as_secs_f32() * way.speed) {
        let class = |at: usize| peek::<8>(at).map(|b| u64::from_le_bytes(b) as usize);
        let gone = class(p.body) != Some(base + BODY_CLASS) || class(p.solid) != Some(base + SOLID_CLASS);
        if (gone || lost > 50) && sought.elapsed() > Duration::from_millis(500) {
            sought = Instant::now();
            if let Some(now) = player() {
                if now.body != p.body {
                    tracing::info!(?to, at = ?now.at, "VICTORY_GLIDE: another body");
                }
                (p, lost) = (now, 0);
                continue;
            }
        }
        if gone {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        if let Some(now) = peek(p.solid + SOLID_IN_CELL).map(|b| out_of_cell(&b)) {
            let off = apart(now, last);
            if off < 1.0 {
                there += 1;
                lost = 0;
            } else {
                away += 1;
                lost += 1;
                far = far.max(off);
            }
        }
        let (near, world) = (in_cell(to), in_world(to));
        for (at, bytes) in [(p.body + IN_CELL, &near), (p.owner + IN_CELL, &near), (p.solid + SOLID_IN_CELL, &near), (p.node + IN_WORLD, &world)] {
            poke(at, bytes);
        }
        last = to;
        let seconds = began.elapsed().as_secs() / 10;
        if seconds != said {
            said = seconds;
            tracing::info!(?to, now = ?here(), there, away, far, "VICTORY_GLIDE: on the way");
            (there, away, far) = (0, 0, 0.0);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    tracing::info!(?last, seconds = began.elapsed().as_secs_f32(), "VICTORY_GLIDE: at its end");
}

#[cfg(any(feature = "diagnostics", test))]
fn jumps(text: &str) -> Vec<(f32, Place)> {
    let one = |text: &str| {
        let v = text.split(':').map(|w| w.trim().parse::<f32>().ok()).collect::<Option<Vec<_>>>()?;
        match v[..] {
            [s, x, y, z] if s >= 0.0 && plausible([x, y, z]) => Some((s, [x, y, z])),
            _ => None,
        }
    };
    text.split(',').filter_map(one).collect()
}

// ---- the user's places ----

/// The file they are kept in, beside the menu's (`lugares.txt`): a line each,
/// the place's number, x, y, z and, if it has one, its name.
fn file() -> Option<std::path::PathBuf> {
    Some(std::path::Path::new(&std::env::var_os("VICTORY_MENU_FILE")?).with_file_name("lugares.txt"))
}

/// A place of the user's, and its name ("" for none).
type Slot = Option<(Place, String)>;

fn parse(text: &str) -> [Slot; SLOTS] {
    let mut out = [const { None }; SLOTS];
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let [number, x, y, z, name @ ..] = &words[..] else { continue };
        let Some(i) = number.parse::<usize>().ok().filter(|i| (1..=SLOTS).contains(i)) else { continue };
        let (Ok(x), Ok(y), Ok(z)) = (x.parse(), y.parse(), z.parse()) else { continue };
        // (A number more is not a name: such a line says something else.)
        if plausible([x, y, z]) && name.first().is_none_or(|n| n.parse::<f32>().is_err()) {
            out[i - 1] = Some(([x, y, z], name.join(" ")));
        }
    }
    out
}

fn written(places: &[Slot; SLOTS]) -> String {
    let line = |i: usize, p: &Place, name: &str| format!("{} {:.2} {:.2} {:.2} {name}", i + 1, p[0], p[1], p[2]).trim_end().to_string() + "\r\n";
    places.iter().enumerate().filter_map(|(i, p)| p.as_ref().map(|(p, name)| line(i, p, name))).collect()
}

fn slots() -> std::sync::MutexGuard<'static, [Slot; SLOTS]> {
    static KEPT: OnceLock<Mutex<[Slot; SLOTS]>> = OnceLock::new();
    KEPT.get_or_init(|| Mutex::new(file().and_then(|f| std::fs::read_to_string(f).ok()).map_or([const { None }; SLOTS], |t| parse(&t))))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

pub(super) fn slot(i: usize) -> Option<Place> {
    slots()[i].as_ref().map(|s| s.0)
}

/// A place's name, or its number.
pub(super) fn name(i: usize) -> String {
    slots()[i].as_ref().map(|s| s.1.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Lugar {}", i + 1))
}

/// The first place that is not taken.
pub(super) fn free() -> Option<usize> {
    slots().iter().position(Option::is_none)
}

/// Gives a place up.
pub(super) fn clear(i: usize) {
    let mut all = slots();
    all[i] = None;
    if let Some(f) = file() {
        let _ = std::fs::write(f, written(&all));
    }
}

/// Keeps where the player is; what to say about it.
pub(super) fn keep(i: usize) -> String {
    let Some(mut at) = here() else {
        return "Não achei o personagem.".into();
    };
    // A little over the ground: the title lets it down on it.
    at[2] += 0.25;
    let mut all = slots();
    let name = all[i].take().map(|s| s.1).unwrap_or_default();
    all[i] = Some((at, name));
    tracing::info!(slot = i + 1, ?at, "the settings menu: a place kept");
    match file().map(|f| std::fs::write(f, written(&all))) {
        Some(Ok(())) => "Lugar guardado.".into(),
        Some(Err(e)) => {
            tracing::warn!(error = %e, "the settings menu: the places were not written");
            "Guardado só até fechar o jogo.".into()
        }
        None => "Guardado só até fechar o jogo.".into(),
    }
}

/// How far a place is, as shown.
pub(super) fn far(to: Place) -> String {
    match here() {
        None => String::new(),
        Some(at) => match apart(at, to) {
            m if m < 1000.0 => format!("{} m", m.round() as i64),
            m => format!("{:.1} km", m / 1000.0).replace('.', ","),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A place goes into its cell and out of it again, as the title lays it.
    #[test]
    fn a_place_goes_into_its_cell_and_back() {
        // As read from the title, in the cell -72, -173.
        let seen = laid([-5.589_843_8, -10.759_766, 3.077], (-72, -173));
        let at = out_of_cell(&seen);
        assert!(apart(at, [-2309.59, -5546.76, 3.077]) < 0.01, "{at:?}");
        assert!(apart(out_of_cell(&in_cell(at)), at) < 0.001);
        assert_eq!(in_cell(at)[12..], seen[12..]);
        for p in [[0.0, 0.0, 0.0], [15.9, -15.9, 4.0], [16.1, 40.0, -2.0], [-8895.07, -6306.84, 740.0]] {
            let b = in_cell(p);
            let v = floats(&b);
            assert!(v[0].abs() <= 16.0 && v[1].abs() <= 16.0, "{v:?}");
            assert!(apart(out_of_cell(&b), p) < 0.01);
            assert_eq!(floats(&in_world(p)), p);
            assert_eq!(in_world(p)[12..], b[12..]);
        }
    }

    /// The places' file is read back, and what is not a place is passed over.
    #[test]
    fn the_file_is_read_back() {
        let mut places = [const { None }; SLOTS];
        places[0] = Some(([1.25, -2.5, 3.0], String::new()));
        places[4] = Some(([-2352.71, -5522.37, 7.1], "Casa da praia".to_string()));
        assert_eq!(parse(&written(&places)), places);
        let odd = parse("99 1 2 3\n0 1 2 3\n2 1 2\n3 a b c\n4 1e9 0 0\n1 5 6 7 8\n2 5 6 7\n");
        assert!(odd.iter().enumerate().all(|(i, s)| s.is_some() == (i == 1)), "{odd:?}");
        assert_eq!(odd[1], Some(([5.0, 6.0, 7.0], String::new())));
        assert!(parse("").iter().all(Option::is_none));
    }

    /// A script of jumps: seconds and a place each; what is not one is passed over.
    #[test]
    fn a_script_of_jumps_is_read() {
        assert_eq!(jumps("20:-2352.71:-5522.37:7.1"), [(20.0, [-2352.71, -5522.37, 7.1])]);
        assert_eq!(jumps(" 5:1:2:3 , 60.5: 4:5:6"), [(5.0, [1.0, 2.0, 3.0]), (60.5, [4.0, 5.0, 6.0])]);
        assert!(jumps("").is_empty());
        assert_eq!(jumps("x:1:2:3,5:1:2,-1:1:2:3,5:1e9:0:0,5:1:2:3:4,7:1:2:3"), [(7.0, [1.0, 2.0, 3.0])]);
    }

    /// A way is read, and its places lie where they should along it.
    #[test]
    fn a_way_is_read_and_followed() {
        let way = Way::read("5:20", "0 0 0\n10 0 0\n\n10 10 5\n").unwrap();
        assert_eq!((way.after, way.speed, way.places.len()), (5.0, 20.0, 3));
        assert_eq!(way.at(0.0), Some([0.0, 0.0, 0.0]));
        assert_eq!(way.at(5.0), Some([5.0, 0.0, 0.0]));
        assert!(apart(way.at(10.0 + 125f32.sqrt() / 2.0).unwrap(), [10.0, 5.0, 2.5]) < 0.01);
        assert_eq!(way.at(100.0), None);
        assert!(Way::read("5:0", "0 0 0\n1 1 1").is_none() && Way::read("5:20", "0 0 0").is_none() && Way::read("x", "").is_none());
    }

    /// No title in a test: nothing is read and nothing is written.
    #[test]
    fn without_the_title_nothing_is_done() {
        assert!(here().is_none());
        assert_eq!(jump([0.0, 0.0, 0.0]), "Não achei o personagem.");
        assert_eq!(jump([f32::NAN, 0.0, 0.0]), "Lugar sem sentido.");
        assert!(read::<8>(8).is_none() && read::<8>(usize::MAX - 64).is_none());
    }
}
