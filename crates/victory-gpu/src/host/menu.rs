//! The settings menu: F1 while one of our windows has the focus (and
//! `VICTORY_MENU` is not `0`), or a pad's LB, RB and d-pad down together. A
//! panel at the left of the picture: W and S (or the arrows) pick a row, A
//! and D change it, E (Enter) uses it, Q or Esc goes back. While it is shown
//! the title gets neither keyboard nor pad. Most of what it holds changes at
//! once (`crate::live`); what does not says so. "Save" writes
//! `VICTORY_MENU_FILE`, a batch file of `set NAME=value` lines the launcher
//! calls after its own settings (`jogar.cmd`). It also shows the frame rate
//! (`VICTORY_MENU_COUNTER`), small, at the top right.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_DOWN, VK_ESCAPE, VK_F1, VK_LEFT, VK_RETURN, VK_RIGHT, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::{Host, HostList, menu_ui, travel};

/// Seven rows of five dots, the leftmost the highest bit (letters, digits
/// and some signs; lower case is drawn as upper case).
#[rustfmt::skip]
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
    use std::sync::atomic::{AtomicU32, AtomicU64};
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

/// The profiles (for the next start): the render scale of the title's
/// FidelityFX path (`VICTORY_FFX_SCALE`, set when the title is loaded;
/// none: the title's own 2/3) and the name. DLSS's mode follows the scale.
/// (DLAA, a scale of 1.0, is not one: the title stopped at its own
/// breakpoint, +0x2219650, while loading, run PF1 of 28/11; its upscaler's
/// context is made for 1280x720 at most. 0.58 and 0.5 ran, PF2/PF3.)
const PROFILES: [(Option<&str>, &str); 3] = [(None, "Qualidade"), (Some("0.58"), "Balanceado"), (Some("0.5"), "Desempenho")];

/// Frame generation chosen for the next start, when this one has none
/// (`u32::MAX`: not chosen: off).
static FRAMEGEN_NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

fn framegen_next() -> bool {
    FRAMEGEN_NEXT.load(Relaxed) == 1
}

/// The profile and ray tracing chosen for the next start (`u32::MAX`: not
/// looked at yet; then as this start has them).
static PROFILE_NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);
static RAY_TRACING_NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

/// This start's profile (by [`PROFILES`]).
fn profile_now() -> usize {
    let scale = std::env::var("VICTORY_FFX_SCALE").ok().and_then(|v| v.trim().parse::<f32>().ok());
    match scale {
        Some(s) if s > 0.54 && s < 0.62 => 1,
        Some(s) if s <= 0.54 => 2,
        _ => 0,
    }
}

/// This start's ray tracing (`VICTORY_BVH_BUILDER=1`).
fn ray_tracing_now() -> bool {
    std::env::var_os("VICTORY_BVH_BUILDER").is_some_and(|v| v == "1")
}

fn profile_next() -> usize {
    let p = PROFILE_NEXT.load(Relaxed);
    if p == u32::MAX { profile_now() } else { p as usize }
}

fn ray_tracing_next() -> bool {
    let r = RAY_TRACING_NEXT.load(Relaxed);
    if r == u32::MAX { ray_tracing_now() } else { r == 1 }
}

/// The profile one step on or back (for the next start).
fn change_profile(up: bool) {
    let n = PROFILES.len();
    let next = if up { (profile_next() + 1) % n } else { (profile_next() + n - 1) % n };
    PROFILE_NEXT.store(next as u32, Relaxed);
    tracing::info!(profile = PROFILES[next].1, "the settings menu: profile (next start)");
}

/// Ray tracing on or off (for the next start).
fn change_ray_tracing() {
    let next = !ray_tracing_next();
    RAY_TRACING_NEXT.store(u32::from(next), Relaxed);
    tracing::info!(on = next, "the settings menu: ray tracing (next start)");
}

/// The DLSS models in the menu's order (`crate::streamline::dlss_preset`'s
/// numbers): the default, J, K, L, M.
const MODELS: [u32; 5] = [0, 10, 11, 12, 13];

/// Whether one of our windows has the focus.
fn focused() -> bool {
    let mut process = 0;
    // SAFETY: plain queries; room for the answer.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == std::process::id()
}

/// The DLSS model one step on or back (the default, J, K, L, M), at once.
fn change_model(up: bool) {
    if !crate::streamline::dlss() {
        return;
    }
    let now = crate::streamline::dlss_preset();
    let i = MODELS.iter().position(|&m| m == now).unwrap_or(0);
    let next = MODELS[if up { (i + 1) % MODELS.len() } else { (i + MODELS.len() - 1) % MODELS.len() }];
    crate::streamline::set_dlss_preset(next);
    tracing::info!(model = crate::streamline::dlss_preset_name(next), "the settings menu: DLSS model");
}

/// The model's name in the menu.
fn model_name(p: u32) -> &'static str {
    match crate::streamline::dlss_preset_name(p) {
        "" => "Padrão",
        name => name,
    }
}

/// Frame generation one step more or less (off, 2x .. as many as the card
/// makes), at once.
fn change_frames(up: bool) {
    let (started, now, most) = crate::streamline::frames_now();
    if !started {
        // Not started this time (`VICTORY_FRAMEGEN=0`): on or off for the next.
        let next = !framegen_next();
        FRAMEGEN_NEXT.store(u32::from(next), Relaxed);
        tracing::info!(on = next, "the settings menu: frame generation (next start)");
        return;
    }
    let next = if up { (now + 1) % (most + 1) } else { (now + most) % (most + 1) };
    crate::streamline::set_frames(next);
    tracing::info!(frames = next, "the settings menu: frame generation");
}


// ---- what the menu holds ----

/// What an item is.
#[derive(Clone, Copy)]
enum Kind {
    /// A number kept in `crate::live` under the name of the environment
    /// variable it stands for; shown times `show` with `unit`.
    Num { var: &'static str, default: f32, min: f32, max: f32, step: f32, show: f32, unit: &'static str, zero: &'static str },
    /// A switch kept the same way.
    Tog { var: &'static str, default: bool },
    /// The shaders of some passes of the title's, left out (`crate::live`
    /// turns them back on): clouds and motion blur.
    Pass { group: Pass, default: bool },
    Frames,
    Model,
    Profile,
    RayTracing,
    Textures,
    Detail,
    /// The profile, the distance of detail and the textures together.
    Preset,
    /// A place that can be gone to: one known from the start, one of the
    /// user's, the one before the last jump, some metres up.
    Known(usize),
    Slot(usize),
    Before,
    Lift,
    Counter,
    Save,
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Pass {
    Clouds,
    Blur,
}

struct Item {
    label: &'static str,
    help: &'static str,
    kind: Kind,
    /// Only the next start has it.
    later: bool,
}

struct Page {
    title: &'static str,
    /// A character of the system's icon face.
    icon: char,
    help: &'static str,
    items: &'static [Item],
}

const fn num(
    label: &'static str,
    help: &'static str,
    var: &'static str,
    default: f32,
    (min, max, step): (f32, f32, f32),
    show: f32,
    unit: &'static str,
    zero: &'static str,
) -> Item {
    Item { label, help, kind: Kind::Num { var, default, min, max, step, show, unit, zero }, later: false }
}

const fn place(i: usize) -> Item {
    Item { label: travel::KNOWN[i].0, help: "E leva você até lá. Use a pé e fora de missão.", kind: Kind::Known(i), later: false }
}

const fn slot(i: usize, label: &'static str) -> Item {
    Item { label, help: "E vai até lá (vazio: guarda). D guarda onde você está agora.", kind: Kind::Slot(i), later: false }
}

const PAGES: &[Page] = &[
    Page {
        title: "Qualidade",
        icon: '\u{E9E9}',
        help: "Os níveis do jogo: desempenho, balanceado, qualidade.",
        items: &[
            Item { label: "Predefinição", help: "Muda a resolução interna, o detalhe e as texturas juntos.", kind: Kind::Preset, later: true },
            Item { label: "Resolução interna", help: "O tamanho em que o jogo desenha, antes do DLSS.", kind: Kind::Profile, later: true },
            Item { label: "Distância de detalhe", help: "Até onde o jogo desenha com detalhe. É o que mais pesa.", kind: Kind::Detail, later: true },
            Item { label: "Texturas", help: "Um nível a menos baixou a VRAM de 83% para 75%. De longe é igual.", kind: Kind::Textures, later: true },
            Item { label: "Nuvens", help: "Volumes de nuvem no céu. Sem elas o céu fica limpo.", kind: Kind::Pass { group: Pass::Clouds, default: true }, later: false },
            Item { label: "Borrão de movimento", help: "Borra ao girar a câmera.", kind: Kind::Pass { group: Pass::Blur, default: true }, later: false },
            Item { label: "Ray tracing", help: "Pesado: ~16 ms a mais por quadro e a placa no limite.", kind: Kind::RayTracing, later: true },
        ],
    },
    Page {
        title: "Imagem",
        icon: '\u{E7F4}',
        help: "Quadros gerados e DLSS.",
        items: &[
            Item { label: "Quadros gerados", help: "A placa cria quadros entre os reais. Fica mais liso; o controle responde igual.", kind: Kind::Frames, later: false },
            Item { label: "Modelo do DLSS", help: "Qual modelo reconstrói a imagem. Muda na hora.", kind: Kind::Model, later: false },
        ],
    },
    Page {
        title: "Luz",
        icon: '\u{E706}',
        help: "A luz dentro das casas, sem ray tracing.",
        items: &[
            num("Reflexos", "Teto do brilho refletido. Baixo tira o branco da pele, dos olhos e do chão.", "VICTORY_REFLECT_MOST", 0.0, (0.0, 1.0, 0.05), 100.0, "%", "Do jogo"),
            num("Luz mínima", "Clareia os cantos escuros.", "VICTORY_AMBIENT_FLOOR", 0.0, (0.0, 0.6, 0.05), 100.0, "%", "Do jogo"),
            num("Poeira no ar", "Limite da luz na poeira e nos vidros. Zero deixa como o jogo faz.", "VICTORY_AMBIENT_ALPHA", 0.0, (0.0, 8.0, 0.5), 1.0, "x", "Do jogo"),
            num("Neblina interna", "Quanto o ar do cômodo pode brilhar. Zero deixa como o jogo faz.", "VICTORY_AMBIENT_AIR", 0.0, (0.0, 4.0, 0.25), 1.0, "x", "Do jogo"),
            num("Clarão", "Quantas vezes a luz do jogo pode passar da estimada.", "VICTORY_AMBIENT_MOST", 4.0, (1.0, 6.0, 0.5), 1.0, "x", ""),
            num("Luz da casa", "Força da luz que substitui o ray tracing. Zero desliga.", "VICTORY_AMBIENT", 0.8, (0.0, 1.2, 0.1), 100.0, "%", "Desligada"),
            Item { label: "Sombra nos cantos", help: "Usa a profundidade certa da cena.", kind: Kind::Tog { var: "VICTORY_AMBIENT_DEPTH", default: false }, later: false },
        ],
    },
    Page {
        title: "Desempenho",
        icon: '\u{E945}',
        help: "Chaves de CPU.",
        items: &[
            Item { label: "Escrita ao lado", help: "1,4 ms a menos por quadro nos nossos testes.", kind: Kind::Tog { var: "VICTORY_STORE_BESIDE", default: false }, later: false },
            Item { label: "Prioridade alta", help: "Testada: sem ganho provado.", kind: Kind::Tog { var: "VICTORY_SUBMIT_PRIORITY", default: false }, later: false },
            Item { label: "Textura em espera cinza", help: "Cinza no lugar de preto quando a placa está cheia.", kind: Kind::Tog { var: "VICTORY_HELD_NEUTRAL", default: false }, later: false },
        ],
    },
    Page {
        title: "Teleporte",
        icon: '\u{E707}',
        help: "Vai para um lugar do mapa, ou guarda onde você está.",
        items: &[
            place(0),
            place(1),
            place(2),
            place(3),
            slot(0, "Lugar 1"),
            slot(1, "Lugar 2"),
            slot(2, "Lugar 3"),
            slot(3, "Lugar 4"),
            slot(4, "Lugar 5"),
            Item { label: "Voltar", help: "Volta para onde você estava antes do último salto.", kind: Kind::Before, later: false },
            Item { label: "Subir 3 m", help: "Para sair de um buraco ou de dentro de algo.", kind: Kind::Lift, later: false },
        ],
    },
    Page {
        title: "Contador",
        icon: '\u{E916}',
        help: "O número no canto da tela.",
        items: &[Item { label: "Mostrar", help: "Só o FPS, FPS e tempo do quadro, ou nada.", kind: Kind::Counter, later: false }],
    },
];

/// The rows under the pages on the first screen.
const ROOT_EXTRA: &[Item] = &[
    Item { label: "Salvar", help: "Guarda tudo para o próximo início (menu.cmd).", kind: Kind::Save, later: false },
    Item { label: "Fechar", help: "Volta para o jogo.", kind: Kind::Close, later: false },
];

/// The counter's name in `crate::live` and what it shows: 0 nothing, 1 the
/// rate, 2 the rate and the frame's time.
const COUNTER: &str = "VICTORY_MENU_COUNTER";
const COUNTER_NAMES: [&str; 3] = ["Nada", "Só o FPS", "FPS e tempo"];

fn counter() -> usize {
    crate::live::number(COUNTER)
        .or_else(|| std::env::var(COUNTER).ok().and_then(|v| v.trim().parse::<f32>().ok()))
        .map_or(0, |v| (v as usize).min(2))
}

/// The textures' levels asked for the next start (`u32::MAX`: as this one).
static TEXTURES_NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);
const TEXTURE_NAMES: [&str; 3] = ["Normal", "1 nível a menos", "2 níveis a menos"];

fn textures_now() -> usize {
    let v = std::env::var("VICTORY_TEXTURE_DROP").unwrap_or_default();
    v.split(',').next().and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0).min(2)
}

fn textures_next() -> usize {
    match TEXTURES_NEXT.load(Relaxed) {
        u32::MAX => textures_now(),
        n => n as usize,
    }
}

/// The share of the title's distances of detail (`lod_mult` in
/// `VICTORY_TC_SET`, which the title's tables are given as they load).
const DETAILS: [(&str, &str); 4] = [("1", "Normal"), ("0.6", "60%"), ("0.4", "40%"), ("0.25", "25%")];
/// The one asked for the next start (`u32::MAX`: as this one).
static DETAIL_NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);

/// The share `VICTORY_TC_SET` (`set`) asks for.
fn detail_in(set: &str) -> f32 {
    set.split(',')
        .filter_map(|e| e.split_once('='))
        .find(|(name, _)| name.trim() == "lod_mult")
        .and_then(|(_, v)| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(1.0)
}

/// `VICTORY_TC_SET` (`set`) with another share, its other names kept.
fn with_detail(set: &str, share: &str) -> String {
    let mut list: Vec<String> =
        set.split(',').map(str::trim).filter(|e| !e.is_empty() && e.split('=').next().map(str::trim) != Some("lod_mult")).map(str::to_string).collect();
    if share != "1" {
        list.push(format!("lod_mult={share}"));
    }
    list.join(",")
}

fn detail_set() -> String {
    std::env::var("VICTORY_TC_SET").unwrap_or_default()
}

/// The entry nearest to this start's share.
fn detail_now() -> usize {
    let now = detail_in(&detail_set());
    let off = |i: usize| (DETAILS[i].0.parse::<f32>().unwrap_or(1.0) - now).abs();
    (0..DETAILS.len()).min_by(|&a, &b| off(a).total_cmp(&off(b))).unwrap_or(0)
}

fn detail_next() -> usize {
    match DETAIL_NEXT.load(Relaxed) {
        u32::MAX => detail_now(),
        n => n as usize,
    }
}

/// The presets: the profile, the distance of detail and the textures.
/// (The title's own preset is not shown on this console, and the one in its
/// `settings.xml` changes nothing: runs Q0a to Q3 of 29/11.)
const PRESETS: [(&str, [usize; 3]); 3] = [("Qualidade", [0, 0, 0]), ("Balanceado", [1, 2, 1]), ("Desempenho", [2, 3, 2])];

/// The preset the next start has, if it is one.
fn preset_next() -> Option<usize> {
    let now = [profile_next(), detail_next(), textures_next()];
    PRESETS.iter().position(|(_, p)| *p == now)
}

fn change_preset(up: bool) {
    let n = PRESETS.len();
    let next = match preset_next() {
        Some(i) if up => (i + 1) % n,
        Some(i) => (i + n - 1) % n,
        None if up => 0,
        None => n - 1,
    };
    let [profile, detail, textures] = PRESETS[next].1;
    PROFILE_NEXT.store(profile as u32, Relaxed);
    DETAIL_NEXT.store(detail as u32, Relaxed);
    TEXTURES_NEXT.store(textures as u32, Relaxed);
    tracing::info!(preset = PRESETS[next].0, "the settings menu: a preset (next start)");
}

/// Whether the player is to take a step (`travel`'s).
pub(crate) fn step() -> bool {
    travel::step()
}

/// Says `note` under the rows (from another thread).
pub(super) fn say(note: &str) {
    let mut s = state();
    s.note = note.into();
    s.changed = true;
}

/// A press on a row of places; what to say about it (none: not such a row).
fn go(item: &Item, what: Press) -> Option<String> {
    let used = what == Press::Use;
    Some(match item.kind {
        Kind::Known(i) if used => travel::jump(travel::KNOWN[i].1),
        Kind::Slot(i) => match travel::slot(i) {
            Some(to) if used => travel::jump(to),
            None if used => travel::keep(i),
            _ if what == Press::Right => travel::keep(i),
            _ => String::new(),
        },
        Kind::Before if used => match travel::before() {
            Some(to) => travel::jump(to),
            None => "Você ainda não saltou.".into(),
        },
        Kind::Lift if used => match travel::here() {
            Some([x, y, z]) => travel::jump([x, y, z + 3.0]),
            None => "Não achei o personagem.".into(),
        },
        Kind::Known(_) | Kind::Before | Kind::Lift => String::new(),
        _ => return None,
    })
}

/// What a number is now: the menu's, or the environment's.
fn number_now(var: &str, default: f32) -> f32 {
    crate::live::number(var)
        .or_else(|| std::env::var(var).ok().and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite()))
        .unwrap_or(default)
}

fn switch_now(var: &str, default: bool) -> bool {
    crate::live::switch(var).unwrap_or_else(|| match std::env::var_os(var) {
        Some(v) => v == "1",
        None => default,
    })
}

/// The shaders of a pass as `VICTORY_SKIP_PIPELINES` has them.
const CLOUDS: [&str; 2] = ["1f69e52b2cb228b9", "0908c3a85098c08c"];
const BLUR: [&str; 4] = ["9f3ecb8d133084bf", "51e19585b4753814", "aaabcd7a8ec90db8", "2a00e6082220d9a5"];

impl Pass {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Pass::Clouds => "VICTORY_MENU_CLOUDS",
            Pass::Blur => "VICTORY_MENU_BLUR",
        }
    }
    fn hashes(self) -> &'static [&'static str] {
        match self {
            Pass::Clouds => &CLOUDS,
            Pass::Blur => &BLUR,
        }
    }
}

/// What the menu says about the pass a shader belongs to: none, or whether
/// its draws are left out (`pipeline::skipped_shader`).
pub(crate) fn skips(hash: &str) -> Option<bool> {
    for pass in [Pass::Clouds, Pass::Blur] {
        if let Some(on) = crate::live::switch(pass.name())
            && pass.hashes().contains(&hash)
        {
            return Some(!on);
        }
    }
    None
}

/// Whether the environment leaves out the passes at all (the menu's first
/// word on it).
fn pass_now(pass: Pass, default: bool) -> bool {
    crate::live::switch(pass.name()).unwrap_or_else(|| {
        let skip = std::env::var("VICTORY_SKIP_PIPELINES").unwrap_or_default();
        if skip.split(',').any(|h| pass.hashes().contains(&h.trim())) { false } else { default }
    })
}

/// The menu's screen: a page or the first one, and the row chosen on each.
struct State {
    page: Option<usize>,
    root: usize,
    item: usize,
    note: String,
    changed: bool,
}

static STATE: Mutex<State> = Mutex::new(State { page: None, root: 0, item: 0, note: String::new(), changed: true });

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// A press: what it asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Press {
    Toggle,
    Up,
    Down,
    Left,
    Right,
    Use,
    Back,
}

const ROOT_ROWS: usize = PAGES.len() + ROOT_EXTRA.len();

/// The items of the screen that shows.
fn rows(s: &State) -> usize {
    match s.page {
        Some(p) => PAGES[p].items.len(),
        None => ROOT_ROWS,
    }
}

fn press(what: Press) {
    if what == Press::Toggle {
        let was = OPEN.fetch_xor(true, Relaxed);
        let mut s = state();
        s.page = None;
        s.note.clear();
        s.changed = true;
        tracing::info!(open = !was, "the settings menu");
        return;
    }
    if !open() {
        return;
    }
    let mut s = state();
    s.changed = true;
    let n = rows(&s);
    let row = if s.page.is_some() { s.item } else { s.root };
    match what {
        Press::Up | Press::Down => {
            let next = if what == Press::Down { (row + 1) % n } else { (row + n - 1) % n };
            if s.page.is_some() { s.item = next } else { s.root = next }
            s.note.clear();
        }
        Press::Back => {
            if s.page.is_some() {
                s.page = None;
            } else {
                OPEN.store(false, Relaxed);
            }
        }
        Press::Use | Press::Right | Press::Left => match s.page {
            None if row < PAGES.len() => {
                if what != Press::Left {
                    s.page = Some(row);
                    s.item = 0;
                }
            }
            None => {
                if what == Press::Use {
                    match ROOT_EXTRA[row - PAGES.len()].kind {
                        Kind::Save => s.note = save(),
                        _ => OPEN.store(false, Relaxed),
                    }
                }
            }
            Some(p) => {
                let item = &PAGES[p].items[row];
                match go(item, what) {
                    Some(note) => s.note = note,
                    None => change(item, what != Press::Left),
                }
            }
        },
        Press::Toggle => {}
    }
}

/// The item one step on or back.
fn change(item: &Item, up: bool) {
    match item.kind {
        Kind::Num { var, default, min, max, step, .. } => {
            let now = number_now(var, default);
            let next = (now + if up { step } else { -step }).clamp(min, max);
            // Steps of a sixteenth do not add up: to the nearest of them.
            let next = ((next - min) / step).round() * step + min;
            crate::live::set(var, next.clamp(min, max));
            tracing::info!(var, value = next, "the settings menu: a number");
        }
        Kind::Tog { var, default } => {
            let next = !switch_now(var, default);
            crate::live::set(var, f32::from(u8::from(next)));
            tracing::info!(var, on = next, "the settings menu: a switch");
        }
        Kind::Pass { group, default } => {
            let next = !pass_now(group, default);
            crate::live::set(group.name(), f32::from(u8::from(next)));
            tracing::info!(?group, on = next, "the settings menu: a pass");
        }
        Kind::Frames => change_frames(up),
        Kind::Model => change_model(up),
        Kind::Profile => change_profile(up),
        Kind::RayTracing => change_ray_tracing(),
        Kind::Textures => {
            let n = TEXTURE_NAMES.len();
            let next = if up { (textures_next() + 1) % n } else { (textures_next() + n - 1) % n };
            TEXTURES_NEXT.store(next as u32, Relaxed);
        }
        Kind::Detail => {
            let n = DETAILS.len();
            let next = if up { (detail_next() + 1) % n } else { (detail_next() + n - 1) % n };
            DETAIL_NEXT.store(next as u32, Relaxed);
            tracing::info!(share = DETAILS[next].0, "the settings menu: distance of detail (next start)");
        }
        Kind::Preset => change_preset(up),
        Kind::Counter => {
            let next = if up { (counter() + 1) % 3 } else { (counter() + 2) % 3 };
            crate::live::set(COUNTER, next as f32);
        }
        Kind::Known(_) | Kind::Slot(_) | Kind::Before | Kind::Lift | Kind::Save | Kind::Close => {}
    }
}

/// The name a value is shown by.
fn value(item: &Item) -> String {
    match item.kind {
        Kind::Num { var, default, show, unit, zero, .. } => {
            if !zero.is_empty() && number_now(var, default) == 0.0 {
                return zero.into();
            }
            let v = number_now(var, default) * show;
            let t = if (v - v.round()).abs() < 0.005 { format!("{}", v.round() as i64) } else { format!("{v:.2}").trim_end_matches('0').to_string() };
            format!("{}{unit}", t.replace('.', ","))
        }
        Kind::Tog { var, default } => on_off(switch_now(var, default)),
        Kind::Pass { group, default } => on_off(pass_now(group, default)),
        Kind::Frames => {
            let (started, frames, _) = crate::streamline::frames_now();
            if !started {
                if framegen_next() { "2x ao reabrir".into() } else { "Desligado".into() }
            } else if frames == 0 {
                "Desligado".into()
            } else {
                format!("{}x", frames + 1)
            }
        }
        Kind::Model => {
            if crate::streamline::dlss() { model_name(crate::streamline::dlss_preset()).into() } else { "Sem DLSS".into() }
        }
        Kind::Profile => PROFILES[profile_next()].1.into(),
        Kind::RayTracing => on_off(ray_tracing_next()),
        Kind::Textures => TEXTURE_NAMES[textures_next()].into(),
        Kind::Detail => DETAILS[detail_next()].1.into(),
        Kind::Preset => preset_next().map_or("Personalizado", |i| PRESETS[i].0).into(),
        Kind::Known(i) => travel::far(travel::KNOWN[i].1),
        Kind::Slot(i) => travel::slot(i).map_or_else(|| "Vazio".into(), travel::far),
        Kind::Before => travel::before().map_or_else(String::new, travel::far),
        Kind::Counter => COUNTER_NAMES[counter()].into(),
        Kind::Lift | Kind::Save | Kind::Close => String::new(),
    }
}

fn on_off(on: bool) -> String {
    if on { "Ligado".into() } else { "Desligado".into() }
}

/// How far along a number is, for its bar (none: no bar).
fn along(item: &Item) -> Option<f32> {
    match item.kind {
        Kind::Num { var, default, min, max, .. } => Some(((number_now(var, default) - min) / (max - min)).clamp(0.0, 1.0)),
        _ => None,
    }
}

/// Whether a value differs from what this start had.
fn altered(item: &Item) -> bool {
    match item.kind {
        Kind::Num { var, .. } => crate::live::number(var).is_some(),
        Kind::Tog { var, .. } => crate::live::switch(var).is_some(),
        Kind::Pass { group, .. } => crate::live::switch(group.name()).is_some(),
        Kind::Textures => TEXTURES_NEXT.load(Relaxed) != u32::MAX && textures_next() != textures_now(),
        Kind::Detail => detail_next() != detail_now(),
        Kind::Profile => profile_next() != profile_now(),
        Kind::Preset => profile_next() != profile_now() || detail_next() != detail_now() || textures_next() != textures_now(),
        Kind::RayTracing => ray_tracing_next() != ray_tracing_now(),
        _ => false,
    }
}

/// Writes what is set for the next start into `VICTORY_MENU_FILE` (a batch
/// file of `set NAME=value` lines the launcher calls after its own
/// settings), keeping the lines it does not know; what to say about it.
fn save() -> String {
    let Some(file) = std::env::var_os("VICTORY_MENU_FILE") else {
        return "Sem arquivo (VICTORY_MENU_FILE).".into();
    };
    let mut ours: Vec<(String, String)> = Vec::new();
    let mut put = |name: &str, value: String| ours.push((name.to_string(), value));
    let (started, frames, _) = crate::streamline::frames_now();
    if started {
        put("VICTORY_FRAMEGEN", "1".into());
        put("VICTORY_FRAMEGEN_X", frames.to_string());
    } else {
        put("VICTORY_FRAMEGEN", u8::from(framegen_next()).to_string());
        put("VICTORY_FRAMEGEN_X", if framegen_next() { "1".into() } else { "0".into() });
    }
    if crate::streamline::dlss() {
        put("VICTORY_DLSS_PRESET", crate::streamline::dlss_preset_name(crate::streamline::dlss_preset()).to_string());
    }
    put("VICTORY_FFX_SCALE", PROFILES[profile_next()].0.unwrap_or("").to_string());
    put("VICTORY_BVH_BUILDER", u8::from(ray_tracing_next()).to_string());
    put("VICTORY_TEXTURE_DROP", if textures_next() == 0 { String::new() } else { format!("{},1024", textures_next()) });
    // (Only what the menu changed: a share of one's own in the settings stays.)
    if DETAIL_NEXT.load(Relaxed) != u32::MAX {
        put("VICTORY_TC_SET", with_detail(&detail_set(), DETAILS[detail_next()].0));
    }
    put(COUNTER, counter().to_string());
    for page in PAGES {
        for item in page.items {
            match item.kind {
                Kind::Num { var, .. } => {
                    if let Some(v) = crate::live::number(var) {
                        put(var, format!("{}", (v * 1000.0).round() / 1000.0));
                    }
                }
                Kind::Tog { var, .. } => {
                    if let Some(v) = crate::live::switch(var) {
                        put(var, u8::from(v).to_string());
                    }
                }
                _ => {}
            }
        }
    }
    // The passes: the list of shaders left out, as this start's, with the
    // menu's passes put in or taken out.
    if [Pass::Clouds, Pass::Blur].iter().any(|p| crate::live::switch(p.name()).is_some()) {
        let now = std::env::var("VICTORY_SKIP_PIPELINES").unwrap_or_default();
        let mut list: Vec<String> = now.split(',').map(str::trim).filter(|h| h.len() == 16).map(str::to_string).collect();
        for pass in [Pass::Clouds, Pass::Blur] {
            if let Some(on) = crate::live::switch(pass.name()) {
                list.retain(|h| !pass.hashes().contains(&h.as_str()));
                if !on {
                    list.extend(pass.hashes().iter().map(|h| h.to_string()));
                }
            }
        }
        put("VICTORY_SKIP_PIPELINES", if list.is_empty() { "none".into() } else { list.join(",") });
    }
    let before = std::fs::read_to_string(&file).unwrap_or_default();
    let known = |line: &str| {
        let rest = line.trim().strip_prefix("set ").or_else(|| line.trim().strip_prefix("SET "))?;
        let name = rest.split('=').next()?.trim().trim_matches('"').to_string();
        ours.iter().any(|(n, _)| *n == name).then_some(())
    };
    let mut lines: Vec<String> =
        before.lines().filter(|l| known(l).is_none() && !l.starts_with("rem Salvo") && !l.starts_with("rem Perfil")).map(str::to_string).collect();
    lines.retain(|l| !l.trim().is_empty());
    lines.insert(0, "rem Salvo pelo menu do VIctory; aplicado depois do config.cmd".into());
    lines.extend(ours.iter().map(|(n, v)| format!("set {n}={v}")));
    match std::fs::write(&file, lines.join("\r\n") + "\r\n") {
        Ok(()) => {
            tracing::info!(file = %std::path::Path::new(&file).display(), "the settings menu: saved");
            "Salvo para o próximo início.".into()
        }
        Err(e) => {
            tracing::warn!(error = %e, "the settings menu: not saved");
            "Erro ao salvar.".into()
        }
    }
}

/// Keys the menu reads, and what they ask for: W/S/A/D, E and Q, the arrows,
/// Enter, Backspace, Esc, F1.
const KEYS: [(u16, Press); 13] = [
    (VK_F1, Press::Toggle),
    (b'W' as u16, Press::Up),
    (b'S' as u16, Press::Down),
    (b'A' as u16, Press::Left),
    (b'D' as u16, Press::Right),
    (b'E' as u16, Press::Use),
    (b'Q' as u16, Press::Back),
    (VK_UP, Press::Up),
    (VK_DOWN, Press::Down),
    (VK_LEFT, Press::Left),
    (VK_RIGHT, Press::Right),
    (VK_RETURN, Press::Use),
    (VK_ESCAPE, Press::Back),
];

/// A key held gives its press again: after this long, and then every so long.
const AGAIN: (Duration, Duration) = (Duration::from_millis(380), Duration::from_millis(95));

/// Whether a press held gives itself again.
fn again(p: Press) -> bool {
    matches!(p, Press::Up | Press::Down | Press::Left | Press::Right)
}

/// Reads the keys every 10 ms on a thread of its own, from the first present
/// on: a frame of the title lasts 60 ms, and a short press would be missed.
fn listen() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let _ = std::thread::Builder::new().name("victory-menu-keys".into()).spawn(|| {
            let mut since = [None::<Instant>; KEYS.len()];
            let mut gone = [false; KEYS.len()];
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
                            press(what);
                        }
                        Some(at) if again(what) && open() => {
                            let wait = if gone[i] { AGAIN.1 } else { AGAIN.0 };
                            if at.elapsed() >= wait {
                                since[i] = Some(Instant::now());
                                gone[i] = true;
                                press(what);
                            }
                        }
                        Some(_) => {}
                    }
                }
            }
        });
    });
}

/// A pad's raw buttons (XInput's bits), from the thread that reads the pads;
/// whether the title's pad must look idle: while the menu is shown, the
/// buttons that open it are held, or the buttons that closed it still are.
pub(crate) fn pad(buttons: u16) -> bool {
    const UP: u16 = 1;
    const DOWN: u16 = 2;
    const LEFT: u16 = 4;
    const RIGHT: u16 = 8;
    const LB: u16 = 0x100;
    const RB: u16 = 0x200;
    const A: u16 = 0x1000;
    const B: u16 = 0x2000;
    struct Was {
        buttons: u16,
        since: Option<Instant>,
        repeated: bool,
        chord: bool,
        blocked: bool,
    }
    static WAS: Mutex<Was> = Mutex::new(Was { buttons: 0, since: None, repeated: false, chord: false, blocked: false });
    if !on() {
        return false;
    }
    let mut was = WAS.lock().unwrap_or_else(|e| e.into_inner());
    let chord = buttons & (LB | RB | DOWN) == LB | RB | DOWN;
    let opened = open();
    if chord && !was.chord {
        press(Press::Toggle);
        was.blocked = true;
    }
    was.chord = chord;
    let new = buttons & !was.buttons;
    if opened && !chord {
        let table = [(UP, Press::Up), (DOWN, Press::Down), (LEFT, Press::Left), (RIGHT, Press::Right), (A, Press::Use), (B, Press::Back)];
        for (bit, what) in table {
            if new & bit != 0 {
                press(what);
                (was.since, was.repeated) = (Some(Instant::now()), false);
            }
        }
        if let Some((bit, what)) = table.iter().copied().find(|(bit, what)| buttons & bit != 0 && again(*what)) {
            let wait = if was.repeated { AGAIN.1 } else { AGAIN.0 };
            if was.buttons & bit != 0 && was.since.is_some_and(|at| at.elapsed() >= wait) {
                press(what);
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
const PEACH: [u8; 3] = [255, 180, 128];

/// The panel's width and its place at 1080 lines.
const PANEL_W: i32 = 520;
const PANEL_X: i32 = 72;
const PANEL_Y: i32 = 122;
/// Rows on a screen before it scrolls.
const VISIBLE: usize = 9;

/// The menu's picture for a screen that high.
fn paint(writer: &mut menu_ui::Writer, height: u32, title_fps: f64) -> menu_ui::Canvas {
    use menu_ui::Face;
    let k = height as f32 / 1080.0;
    let px = |v: f32| (v * k).round() as i32;
    let s = state();
    let page = s.page.map(|p| &PAGES[p]);
    let (n, chosen) = match page {
        Some(p) => (p.items.len(), s.item),
        None => (ROOT_ROWS, s.root),
    };
    let first = chosen.saturating_sub(VISIBLE - 1).min(n.saturating_sub(VISIBLE));
    let shown = n.min(VISIBLE);
    let (w, row_h, head_h, foot_h) = (px(PANEL_W as f32), px(54.0), px(110.0), px(182.0));
    let slant = px(20.0);
    let body_h = row_h * shown as i32;
    let h = head_h + body_h + foot_h;
    let mut c = menu_ui::Canvas::new(w as usize, h as usize);
    c.slanted((0, w), (slant as f32, 0.0), (h as f32, (h - slant) as f32), SLATE, 0.985);

    // The heading: the screen's name and where the list is.
    let title = page.map_or("VICTORY", |p| p.title).to_uppercase();
    writer.text(&mut c, (px(34.0), px(34.0)), Face::Head, px(58.0), WHITE, 1.0, &title);
    writer.right(&mut c, (w - px(34.0), px(62.0)), Face::Head, px(26.0), MIST, 1.0, &format!("{} / {}", chosen + 1, n));

    for i in 0..shown {
        let at = first + i;
        let y = head_h + row_h * i as i32;
        let sel = at == chosen;
        if sel {
            c.chosen((px(12.0), y), (w - px(12.0), y + row_h));
        } else {
            c.rect((px(34.0), y + row_h - 1), (w - px(34.0), y + row_h), WHITE, 0.09);
        }
        let ink = if sel { DARK } else { WHITE };
        let (label, icon, item) = match page {
            Some(p) => (p.items[at].label, None, Some(&p.items[at])),
            None if at < PAGES.len() => (PAGES[at].title, Some(PAGES[at].icon), None),
            None => (ROOT_EXTRA[at - PAGES.len()].label, None, Some(&ROOT_EXTRA[at - PAGES.len()])),
        };
        let text_y = y + (row_h - px(36.0)) / 2;
        let left = match icon {
            Some(ch) => {
                let t: String = ch.to_string();
                writer.text(&mut c, (px(34.0), y + (row_h - px(27.0)) / 2), Face::Icon, px(26.0), ink, 1.0, &t);
                px(78.0)
            }
            None => px(34.0),
        };
        writer.text(&mut c, (left, text_y), Face::Body, px(27.0), ink, 1.0, label);
        if let Some(item) = item.filter(|it| !matches!(it.kind, Kind::Save | Kind::Close)) {
            let v = value(item);
            let colour = if sel { WHITE } else if altered(item) { PEACH } else { MIST };
            let mut right = w - px(34.0);
            writer.right(&mut c, (right, text_y), Face::Body, px(25.0), colour, 1.0, &v);
            if let Some(t) = along(item) {
                let used = writer.width(Face::Body, px(25.0), "100%").max(writer.width(Face::Body, px(25.0), &v));
                right -= used + px(14.0);
                let (bx, by) = (right - px(112.0), y + row_h / 2 - px(3.0));
                // (On the chosen row the bar lies over the grey end.)
                c.rect((bx, by), (right, by + px(6.0)), WHITE, 0.26);
                c.rect((bx, by), (bx + (px(112.0) as f32 * t) as i32, by + px(6.0)), WHITE, 1.0);
            }
            if sel && item.later {
                // Said in the foot.
            }
        }
        if n > VISIBLE {
            // Where the list is.
            let track = (head_h, head_h + body_h);
            let len = (body_h as usize * VISIBLE / n) as i32;
            let top = track.0 + ((body_h - len) as usize * first / (n - VISIBLE).max(1)) as i32;
            c.rect((w - px(9.0), track.0), (w - px(5.0), track.1), WHITE, 0.10);
            c.rect((w - px(9.0), top), (w - px(5.0), top + len), WHITE, 0.55);
        }
    }

    // The foot: what the row is for, and the buttons.
    let help = match page {
        Some(p) => p.items[chosen].help,
        None if chosen < PAGES.len() => PAGES[chosen].help,
        None => ROOT_EXTRA[chosen - PAGES.len()].help,
    };
    let later = matches!(page, Some(p) if p.items[chosen].later);
    let fy = head_h + body_h + px(16.0);
    let mut used = writer.paragraph(&mut c, (px(34.0), fy), w - px(68.0), Face::Body, px(22.0), px(28.0), [214, 216, 226], help);
    if later {
        used += writer.paragraph(&mut c, (px(34.0), fy + used), w - px(68.0), Face::Body, px(22.0), px(28.0), PEACH, "Vale ao reabrir o jogo.");
    }
    let _ = used;
    if !s.note.is_empty() {
        let note = s.note.clone();
        writer.text(&mut c, (px(34.0), fy + px(62.0)), Face::Body, px(22.0), PEACH, 1.0, &note);
    }
    let _ = title_fps;
    let keys: [(&[&str], &str); 4] = [(&["W", "S"], "Escolher"), (&["A", "D"], "Mudar"), (&["E"], "Usar"), (&["Q"], "Voltar")];
    let mut x = px(34.0);
    let ky = h - slant - px(30.0);
    for (caps, what) in keys {
        x += writer.text(&mut c, (x, ky), Face::Head, px(22.0), WHITE, 1.0, &what.to_uppercase()) + px(6.0);
        for cap in caps {
            disc(&mut c, (x, ky + px(1.0)), (px(24.0), px(24.0)), WHITE);
            let inner = writer.width(Face::Head, px(17.0), cap);
            writer.text(&mut c, (x + (px(24.0) - inner) / 2, ky + px(3.0)), Face::Head, px(17.0), DARK, 1.0, cap);
            x += px(26.0);
        }
        x += px(10.0);
    }
    c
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

/// The counter's picture: none for "nothing".
fn paint_counter(writer: &mut menu_ui::Writer, height: u32, title_fps: f64) -> Option<menu_ui::Canvas> {
    use menu_ui::Face;
    let mode = counter();
    if mode == 0 {
        return None;
    }
    let k = height as f32 / 1080.0;
    let px = |v: f32| (v * k).round() as i32;
    let (w, h) = (px(260.0), px(64.0));
    let mut c = menu_ui::Canvas::new(w as usize, h as usize);
    let (big, small) = (format!("{title_fps:.0}"), format!("{:.1} ms", 1000.0 / title_fps.max(1.0)).replace('.', ","));
    // A soft dark edge so it reads over a bright sky.
    for (dx, dy) in [(0, 2), (1, 1), (-1, 1), (0, 0)] {
        let shade = if (dx, dy) == (0, 0) { WHITE } else { [0, 0, 0] };
        let a = if (dx, dy) == (0, 0) { 1.0 } else { 0.5 };
        let used = writer.text(&mut c, (px(4.0) + dx, px(2.0) + dy), Face::Head, px(52.0), shade, a, &big);
        if mode == 2 {
            writer.text(&mut c, (px(4.0) + dx + used + px(12.0), px(25.0) + dy), Face::Head, px(24.0), shade, a, &small);
        }
    }
    Some(c)
}

/// The menu of a presenter.
pub(super) struct Menu {
    writer: Option<menu_ui::Writer>,
    panel: Option<menu_ui::Overlay>,
    counter: Option<menu_ui::Overlay>,
    failed: bool,
    /// The title's frame rate: presents counted since `since`, and the last
    /// rate.
    since: Instant,
    presents: u32,
    fps: f64,
    /// What the panel and the counter were last painted from.
    painted: (bool, u32, u64),
    counted: (usize, u32, i64),
}

impl Menu {
    pub(super) fn new() -> Menu {
        Menu {
            writer: None,
            panel: None,
            counter: None,
            failed: false,
            since: Instant::now(),
            presents: 0,
            fps: 0.0,
            painted: (false, 0, 0),
            counted: (usize::MAX, 0, -1),
        }
    }

    /// Records the menu's and the counter's pictures onto `back` (a buffer of
    /// the swap chain of that size and format, in the state to be copied
    /// into); counts the title's presents for its frame rate.
    pub(super) fn draw(&mut self, host: &Host, list: &HostList, back: &ID3D12Resource, (width, height): (u32, u32), format: DXGI_FORMAT) {
        note_world();
        if !on() {
            return;
        }
        listen();
        self.presents += 1;
        let elapsed = self.since.elapsed();
        if elapsed >= Duration::from_millis(500) {
            self.fps = f64::from(self.presents) / elapsed.as_secs_f64();
            (self.since, self.presents) = (Instant::now(), 0);
        }
        let opened = open();
        if self.failed || (!opened && counter() == 0) {
            return;
        }
        if self.writer.is_none() {
            self.writer = menu_ui::Writer::new();
        }
        let Some(writer) = &mut self.writer else {
            self.failed = true;
            return;
        };
        let made = |of: &mut Option<menu_ui::Overlay>| -> bool {
            if of.as_ref().is_none_or(|o| o.format() != format) {
                match menu_ui::Overlay::new(host, format) {
                    Ok(o) => *of = Some(o),
                    Err(e) => {
                        tracing::warn!(error = %e, "the settings menu cannot be drawn");
                        return false;
                    }
                }
            }
            true
        };
        // Not the title's: the frame recorder leaves it out.
        #[cfg(feature = "diagnostics")]
        let _ours = crate::replay::record::unrecorded();
        if opened {
            if !made(&mut self.panel) {
                self.failed = true;
                return;
            }
            let panel = self.panel.as_mut().expect("made above");
            let changed = std::mem::take(&mut state().changed);
            if changed || !self.painted.0 || self.painted.1 != height || !panel.has() {
                let canvas = paint(writer, height, self.fps);
                panel.set(host, &canvas);
                self.painted = (true, height, 0);
            }
            let k = height as f32 / 1080.0;
            let at = ((PANEL_X as f32 * k) as u32, (PANEL_Y as f32 * k) as u32);
            if at.0 < width && at.1 < height {
                panel.record(host, &list.list, back, at);
            }
        } else {
            self.painted.0 = false;
        }
        if counter() != 0 {
            if !made(&mut self.counter) {
                return;
            }
            let key = (counter(), height, (self.fps * 10.0) as i64);
            let overlay = self.counter.as_mut().expect("made above");
            if self.counted != key || !overlay.has() {
                if let Some(canvas) = paint_counter(writer, height, self.fps) {
                    overlay.set(host, &canvas);
                }
                self.counted = key;
            }
            let k = height as f32 / 1080.0;
            // (Top left: the title's money is at the top right, its map at the
            // bottom left, its buttons at the bottom right.)
            overlay.record(host, &list.list, back, ((40.0 * k) as u32, (22.0 * k) as u32));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every row has a name and a help text that can be written, values are
    /// shown and change by a step, and nothing goes past the panel.
    #[test]
    fn the_rows_can_be_shown() {
        let Some(mut writer) = menu_ui::Writer::new() else { return };
        for (p, page) in PAGES.iter().enumerate() {
            assert!(!page.help.is_empty() && !page.items.is_empty());
            for (i, item) in page.items.iter().enumerate() {
                {
                    let mut s = state();
                    (s.page, s.item) = (Some(p), i);
                }
                assert!(!item.label.is_empty() && !item.help.is_empty(), "{}", item.label);
                let _ = value(item);
                let w = writer.width(menu_ui::Face::Body, 27, item.label);
                assert!(w < 300, "{}: {w}", item.label);
                let canvas = paint(&mut writer, 1080, 27.0);
                assert!(canvas.w == PANEL_W as usize && canvas.h > 200);
            }
        }
        let mut s = state();
        (s.page, s.root) = (None, 0);
        drop(s);
        let canvas = paint(&mut writer, 1080, 27.0);
        assert!(canvas.h > 300);
        assert!(paint_counter(&mut writer, 1080, 27.0).is_none());
        crate::live::set(COUNTER, 2.0);
        assert!(paint_counter(&mut writer, 1080, 27.0).is_some());
    }

    /// A number goes a step at a time, to its ends, and is written as shown.
    #[test]
    fn numbers_go_by_steps() {
        let light = PAGES.iter().find(|p| p.title == "Luz").expect("the page");
        let item = &light.items[0];
        let Kind::Num { var, max, .. } = item.kind else { panic!("a number") };
        crate::live::set(var, 0.0);
        assert_eq!(value(item), "Do jogo");
        for _ in 0..4 {
            change(item, true);
        }
        assert_eq!(value(item), "20%");
        for _ in 0..100 {
            change(item, true);
        }
        assert_eq!(crate::live::number(var), Some(max));
        change(item, false);
        assert_eq!(value(item), "95%");
        let last = &light.items[3];
        let Kind::Num { var, .. } = last.kind else { panic!("a number") };
        crate::live::set(var, 1.5);
        assert_eq!(value(last), "1,5x");
    }

    /// The distance of detail is one name among those of the variable.
    #[test]
    fn detail_is_one_name_of_the_set() {
        assert_eq!(detail_in(""), 1.0);
        assert_eq!(detail_in("lod_mult=0.4"), 0.4);
        assert_eq!(detail_in("dir_shadow_num_cascades=2, lod_mult = 0.25"), 0.25);
        assert_eq!(detail_in("lod_mult_grass=0.1"), 1.0);
        assert_eq!(detail_in("lod_mult=x"), 1.0);
        assert_eq!(with_detail("", "0.4"), "lod_mult=0.4");
        assert_eq!(with_detail("lod_mult=0.4", "1"), "");
        assert_eq!(with_detail("a=2,lod_mult=0.4,lod_mult_grass=0.1", "0.25"), "a=2,lod_mult_grass=0.1,lod_mult=0.25");
        for (share, _) in DETAILS {
            assert_eq!(detail_in(&with_detail("", share)), share.parse::<f32>().unwrap());
        }
    }

    /// A preset sets the three it stands for, and is told from them.
    #[test]
    fn presets_set_what_they_stand_for() {
        change_preset(true);
        let first = preset_next().expect("a preset");
        for k in 1..=PRESETS.len() {
            change_preset(true);
            assert_eq!(preset_next(), Some((first + k) % PRESETS.len()));
        }
        change_preset(false);
        let i = preset_next().expect("a preset");
        assert_eq!([profile_next(), detail_next(), textures_next()], PRESETS[i].1);
        for (_, [profile, detail, textures]) in PRESETS {
            assert!(profile < PROFILES.len() && detail < DETAILS.len() && textures < TEXTURE_NAMES.len());
        }
    }

    /// The passes' shaders are named by the menu, and no other's are.
    #[test]
    fn passes_name_their_shaders() {
        assert_eq!(skips("1f69e52b2cb228b9"), None);
        crate::live::set(Pass::Clouds.name(), 0.0);
        assert_eq!(skips("1f69e52b2cb228b9"), Some(true));
        assert_eq!(skips("ffffffffffffffff"), None);
        crate::live::set(Pass::Clouds.name(), 1.0);
        assert_eq!(skips("0908c3a85098c08c"), Some(false));
    }
}
