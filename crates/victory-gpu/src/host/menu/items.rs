//! What the settings menu holds: its pages, what each row is, its value, how
//! it changes and what of it is kept for the next start.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use super::super::travel;
use super::passes::{self, GROUPS};
use super::{Press, store};

/// What a row is.
#[derive(Clone, Copy)]
pub(super) enum Kind {
    /// A heading, which cannot be chosen.
    Head,
    /// A number kept in `crate::live` under the name of the environment
    /// variable it stands for; shown times `show` with `unit`.
    Num { var: &'static str, default: f32, min: f32, max: f32, step: f32, show: f32, unit: &'static str, zero: &'static str },
    /// A switch kept the same way.
    Tog { var: &'static str, default: bool },
    /// One of some names, kept the same way by its place among them.
    Sel { var: &'static str, default: usize, names: &'static [&'static str] },
    /// The shaders of some passes of the title's, left out.
    Pass(usize),
    /// One of some names for the next start.
    Next(Choice),
    /// The internal resolution, the distance of detail and the textures.
    Preset,
    Frames,
    /// The light from voxels (`crate::voxlight`): at once when the title was
    /// started with it, else for the next start.
    Light,
    /// A place that can be gone to: the one under the cursor of the title's
    /// map, one known from the start, one of the user's, the one before the
    /// last jump, some metres up; and a new one.
    Map,
    Known(usize),
    Slot(usize),
    Keep,
    Before,
    Lift,
    /// A profile of the user's, and everything as it is without one.
    Profile(usize),
    ResetAll,
}

/// What is chosen for the next start.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Choice {
    Scale,
    Detail,
    Textures,
    RayTracing,
    Window,
    Sharp,
    Model,
}

pub(super) struct Item {
    pub(super) label: &'static str,
    pub(super) help: &'static str,
    pub(super) kind: Kind,
    /// Only the next start has it.
    pub(super) later: bool,
    /// What it was measured to take or give, as said under the rows.
    pub(super) measured: &'static str,
    /// A character of the system's icon face.
    pub(super) icon: char,
    /// Not yet seen to leave the picture right: only with `VICTORY_MENU_ALL=1`.
    pub(super) tried: bool,
}

pub(super) struct Page {
    pub(super) title: &'static str,
    pub(super) items: &'static [Item],
}

const PLAIN: Item = Item { label: "", help: "", kind: Kind::Head, later: false, measured: "", icon: '\0', tried: true };

const fn head(label: &'static str) -> Item {
    Item { label, ..PLAIN }
}

const fn item(label: &'static str, help: &'static str, kind: Kind) -> Item {
    Item { label, help, kind, ..PLAIN }
}

const fn later(label: &'static str, help: &'static str, kind: Kind, measured: &'static str) -> Item {
    Item { label, help, kind, later: true, measured, ..PLAIN }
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
    item(label, help, Kind::Num { var, default, min, max, step, show, unit, zero })
}

const fn percent(label: &'static str, help: &'static str, var: &'static str, default: f32, (min, max): (f32, f32)) -> Item {
    num(label, help, var, default, (min, max, 0.05), 100.0, "%", "")
}

const fn tog(label: &'static str, help: &'static str, var: &'static str, default: bool, measured: &'static str) -> Item {
    Item { label, help, kind: Kind::Tog { var, default }, measured, ..PLAIN }
}

/// A pass that was not yet seen to be one the picture can be without.
const fn pass(label: &'static str, help: &'static str, group: usize) -> Item {
    Item { label, help, kind: Kind::Pass(group), tried: false, ..PLAIN }
}

const fn place(i: usize) -> Item {
    Item { label: travel::KNOWN[i].0, help: GO, kind: Kind::Known(i), icon: '\u{E707}', ..PLAIN }
}

const fn slot(i: usize) -> Item {
    Item { label: "Lugar", help: GO_OWN, kind: Kind::Slot(i), icon: '\u{E734}', ..PLAIN }
}

const fn profile(i: usize, label: &'static str) -> Item {
    Item { label, help: PROFILE, kind: Kind::Profile(i), ..PLAIN }
}

const GO: &str = "Leva você até lá. Use a pé, parado e fora de missão.";
const GO_OWN: &str = "Leva você até lá. Para a direita guarda aqui onde você está; DEL esvazia.";
const PROFILE: &str = "Usa o que está guardado (vazio: guarda). Para a direita guarda os ajustes de agora.";

pub(super) const LEVEL: &str = "VICTORY_MENU_COUNTER";
pub(super) const CORNER: &str = "VICTORY_HUD_CORNER";
pub(super) const SIZE: &str = "VICTORY_HUD_SIZE";
pub(super) const BACK: &str = "VICTORY_HUD_BACK";
pub(super) const ROWS: [&str; 5] = ["VICTORY_HUD_CARD", "VICTORY_HUD_CPU", "VICTORY_HUD_VRAM", "VICTORY_HUD_RAM", "VICTORY_HUD_DLSS"];
pub(super) const LIMIT: &str = "VICTORY_MENU_LIMIT";
/// Frames a second, by the places of the limit's names.
pub(super) const LIMITS: [f32; 6] = [0.0, 30.0, 40.0, 50.0, 60.0, 90.0];
pub(super) const COLOURS: [&str; 4] = ["VICTORY_GRADE_BRIGHT", "VICTORY_GRADE_CONTRAST", "VICTORY_GRADE_COLOUR", "VICTORY_GRADE_SHARP"];

pub(super) static PAGES: [Page; 7] = [
    Page {
        title: "Qualidade",
        items: &[
            head("Geral"),
            later("Predefinição", "Muda a resolução interna, a distância de detalhe e as texturas juntas.", Kind::Preset, ""),
            later("Resolução interna", "O tamanho em que o jogo desenha, antes do DLSS.", Kind::Next(Choice::Scale), ""),
            later(
                "Distância de detalhe",
                "Até onde o jogo desenha com detalhe. É o que mais pesa na cidade.",
                Kind::Next(Choice::Detail),
                "Medido: 5 a 7 ms a menos andando, com 40% ou 25%.",
            ),
            later(
                "Ray tracing",
                "Luz e reflexos por raios, pelos núcleos da placa. Usa mais VRAM.",
                Kind::Next(Choice::RayTracing),
                "Medido: cerca de 2 ms a mais, parado.",
            ),
            head("Texturas"),
            later(
                "Texturas",
                "Um nível a menos poupa memória da placa. De longe é igual.",
                Kind::Next(Choice::Textures),
                "Medido: com 1 nível a menos a VRAM foi de 83% para 75%.",
            ),
            later(
                "Nitidez das texturas",
                "Deixa o chão e as paredes mais nítidos ou mais suaves.",
                Kind::Next(Choice::Sharp),
                "Medido: chão 38% mais nítido em \"Mais nítida\", sem custo.",
            ),
            head("Reflexos"),
            num("Força dos reflexos", "Teto do brilho refletido. Baixo tira o branco da pele, dos olhos e do chão.", "VICTORY_REFLECT_MOST", 0.0, (0.0, 1.0, 0.05), 100.0, "%", "Do jogo"),
            head("Efeitos"),
            item("Nuvens", "Volumes de nuvem no céu. Sem elas o céu fica limpo.", Kind::Pass(passes::CLOUDS_PASS)),
            item("Borrão de movimento", "Borra ao girar a câmera.", Kind::Pass(passes::BLUR_PASS)),
            item("Partículas", "Fumaça, fogo, poeira e respingos.", Kind::Pass(passes::PARTICLES_PASS)),
            pass("Espuma da água", "A espuma nas ondas e atrás dos barcos.", passes::FOAM_PASS),
            pass("Bloom", "O brilho em volta das luzes fortes.", passes::BLOOM_PASS),
            pass("Neblina volumétrica", "Raios de luz e neblina com volume.", passes::FOG_PASS),
            pass("Calor no ar", "O ar tremendo sobre o que é quente.", passes::HAZE_PASS),
            pass("Clarão da lente", "Estrelas em volta das luzes.", passes::FLARE_PASS),
            pass("Desfoque de fundo", "O fundo fora de foco.", passes::DOF_PASS),
            pass("Poças", "Poças d'água no chão.", passes::PUDDLES_PASS),
            head("Cores"),
            percent("Brilho", "Clareia ou escurece a imagem inteira.", COLOURS[0], 1.0, (0.5, 1.5)),
            percent("Contraste", "Distância entre o claro e o escuro.", COLOURS[1], 1.0, (0.5, 1.5)),
            percent("Saturação", "Força das cores. Em zero a imagem fica cinza.", COLOURS[2], 1.0, (0.0, 2.0)),
            percent("Nitidez da imagem", "Realça os contornos da imagem pronta.", COLOURS[3], 0.0, (0.0, 1.0)),
        ],
    },
    Page {
        title: "Imagem",
        items: &[
            item("Quadros gerados", "A placa cria quadros entre os reais. Fica mais liso; o controle responde igual.", Kind::Frames),
            later("Modelo do DLSS", "Qual modelo reconstrói a imagem. Se o NVIDIA App escolhe um, vale o dele.", Kind::Next(Choice::Model), ""),
        ],
    },
    Page {
        title: "Luz",
        items: &[
            Item {
                measured: "Medido: cerca de 0,4 ms da placa.",
                ..item(
                    "Luz nova",
                    "Luz rebatida e reflexos sem ray tracing, no lugar da Luz da casa. Só age com o ray tracing desligado.",
                    Kind::Light,
                )
            },
            num("Luz da casa", "Força da luz que fica no lugar do ray tracing. Zero desliga.", "VICTORY_AMBIENT", 0.8, (0.0, 1.2, 0.1), 100.0, "%", "Desligada"),
            num("Luz mínima", "Clareia os cantos escuros.", "VICTORY_AMBIENT_FLOOR", 0.0, (0.0, 0.6, 0.05), 100.0, "%", "Do jogo"),
            num("Poeira no ar", "Limite da luz na poeira e nos vidros. Zero deixa como o jogo faz.", "VICTORY_AMBIENT_ALPHA", 0.0, (0.0, 8.0, 0.5), 1.0, "x", "Do jogo"),
            num("Neblina interna", "Quanto o ar do cômodo pode brilhar. Zero deixa como o jogo faz.", "VICTORY_AMBIENT_AIR", 0.0, (0.0, 4.0, 0.25), 1.0, "x", "Do jogo"),
            num("Clarão", "Quantas vezes a luz do jogo pode passar da estimada.", "VICTORY_AMBIENT_MOST", 4.0, (1.0, 6.0, 0.5), 1.0, "x", ""),
            tog("Sombra nos cantos", "Usa a profundidade certa da cena.", "VICTORY_AMBIENT_DEPTH", false, ""),
        ],
    },
    Page {
        title: "Tela",
        items: &[
            item(
                "Limite de FPS",
                "Segura a imagem numa taxa fixa.",
                Kind::Sel { var: LIMIT, default: 0, names: &["Sem limite", "30", "40", "50", "60", "90"] },
            ),
            later("Tamanho da janela", "O maior tamanho da janela. O que o jogo desenha não muda.", Kind::Next(Choice::Window), ""),
            head("Processador e placa"),
            tog("Escrita ao lado", "Escritas do jogo sem trocar a proteção da memória.", "VICTORY_STORE_BESIDE", false, "Medido: 1,4 ms a menos por quadro."),
            tog("Prioridade alta", "A thread que envia os desenhos passa na frente.", "VICTORY_SUBMIT_PRIORITY", false, "Medido na tela: piora o ritmo dos quadros."),
            tog("Textura em espera cinza", "Cinza no lugar de preto quando a placa está cheia.", "VICTORY_HELD_NEUTRAL", false, ""),
        ],
    },
    Page {
        title: "Teleporte",
        items: &[
            Item {
                label: "Ponto do mapa",
                help: "No mapa do jogo, ponha o cursor no lugar (ou escolha na lista ao lado) e feche o mapa. Use a pé e parado.",
                kind: Kind::Map,
                icon: '\u{E819}',
                ..PLAIN
            },
            head("Key Lento"),
            place(0),
            place(1),
            place(2),
            place(3),
            head("Lojas e serviços"),
            place(4),
            place(5),
            place(6),
            place(7),
            place(8),
            place(9),
            head("Roupas"),
            place(10),
            place(11),
            place(12),
            place(13),
            place(14),
            head("Outros"),
            place(15),
            place(16),
            head("Meus lugares"),
            slot(0),
            slot(1),
            slot(2),
            slot(3),
            slot(4),
            slot(5),
            slot(6),
            slot(7),
            slot(8),
            slot(9),
            Item { label: "Guardar onde estou", help: "Acrescenta este lugar à lista.", kind: Kind::Keep, icon: '\u{E710}', ..PLAIN },
            head("Salto"),
            Item { label: "Voltar", help: "Volta para onde você estava antes do último salto.", kind: Kind::Before, icon: '\u{E7A7}', ..PLAIN },
            Item { label: "Subir 3 m", help: "Para sair de um buraco ou de dentro de algo.", kind: Kind::Lift, icon: '\u{E74A}', ..PLAIN },
        ],
    },
    Page {
        title: "Overlay",
        items: &[
            item(
                "Nível",
                "O que aparece no canto da tela. F3 troca a qualquer hora.",
                Kind::Sel { var: LEVEL, default: 0, names: &["Nada", "Só o FPS", "FPS e tempo", "Completo", "Com gráfico"] },
            ),
            item(
                "Canto",
                "Onde ele fica.",
                Kind::Sel { var: CORNER, default: 0, names: &["Acima, à esquerda", "Acima, à direita", "Abaixo, à esquerda", "Abaixo, à direita"] },
            ),
            num("Tamanho", "O tamanho das letras.", SIZE, 1.0, (0.7, 1.6, 0.1), 100.0, "%", ""),
            num("Fundo", "Quanto o fundo cobre a imagem. Em zero ficam só as letras.", BACK, 0.8, (0.0, 1.0, 0.1), 100.0, "%", "Sem fundo"),
            head("Linhas do completo"),
            tog("Placa", "Uso e temperatura da placa.", ROWS[0], true, ""),
            tog("Processador", "Uso e temperatura. A temperatura vem do MSI Afterburner, se ele estiver aberto.", ROWS[1], true, ""),
            tog("VRAM", "Memória da placa em uso.", ROWS[2], true, ""),
            tog("RAM", "Memória do PC em uso.", ROWS[3], true, ""),
            tog("DLSS", "De que tamanho para que tamanho a imagem vai.", ROWS[4], true, ""),
        ],
    },
    Page {
        title: "Perfis",
        items: &[
            profile(0, "Perfil 1"),
            profile(1, "Perfil 2"),
            profile(2, "Perfil 3"),
            profile(3, "Perfil 4"),
            head("Tudo"),
            item("Restaurar tudo", "Volta todos os ajustes ao padrão. Pede uma segunda vez.", Kind::ResetAll),
        ],
    },
];

/// Whether a row is on its page now.
pub(super) fn visible(it: &Item) -> bool {
    static ALL: OnceLock<bool> = OnceLock::new();
    let all = *ALL.get_or_init(|| std::env::var_os("VICTORY_MENU_ALL").is_some_and(|v| v == "1"));
    if !it.tried && !all {
        return false;
    }
    match it.kind {
        Kind::Slot(i) => travel::slot(i).is_some(),
        Kind::Keep => travel::free().is_some(),
        Kind::Before => travel::before().is_some(),
        // (The old light does nothing while the new one is on.)
        Kind::Num { var, .. } | Kind::Tog { var, .. } if var.starts_with("VICTORY_AMBIENT") => !light_on(),
        // (Passes are only left out by a build with the diagnostics.)
        Kind::Pass(_) => cfg!(any(feature = "diagnostics", test)),
        _ => true,
    }
}

/// The limit's place among its names.
pub(super) fn limit() -> usize {
    choice_now(LIMIT, 0, LIMITS.len() - 1)
}

pub(super) fn can_choose(it: &Item) -> bool {
    !matches!(it.kind, Kind::Head) && visible(it)
}

// ---- values ----

/// What a number was set to when the title started.
fn started(var: &str) -> Option<f32> {
    std::env::var(var).ok().and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite())
}

/// What a number is now: the menu's, or the environment's.
pub(super) fn number_now(var: &str, default: f32) -> f32 {
    crate::live::number(var).or_else(|| started(var)).unwrap_or(default)
}

pub(super) fn switch_now(var: &str, default: bool) -> bool {
    crate::live::switch(var).unwrap_or_else(|| switch_started(var, default))
}

fn switch_started(var: &str, default: bool) -> bool {
    std::env::var_os(var).filter(|v| !v.is_empty()).map_or(default, |v| v == "1")
}

pub(super) fn choice_now(var: &str, default: usize, most: usize) -> usize {
    (number_now(var, default as f32).max(0.0) as usize).min(most)
}

const LATER: usize = 7;
/// The places chosen for the next start (`u32::MAX`: as this one has them).
static NEXT: [AtomicU32; LATER] = [const { AtomicU32::new(u32::MAX) }; LATER];
/// Frame generation for the next start, when this one has none.
static FRAMES_NEXT: AtomicU32 = AtomicU32::new(u32::MAX);

/// The render scale of the title's FidelityFX path, set when the title is
/// loaded (none: its own 2/3). DLSS's mode follows it. (A scale of 1.0 is not
/// one: the title stops at a breakpoint of its own while loading, run PF1.)
const SCALES: [(&str, &str); 3] = [("", "Qualidade"), ("0.58", "Balanceado"), ("0.5", "Desempenho")];
/// The share of the title's distances of detail (`lod_mult`).
const DETAILS: [(&str, &str); 4] = [("1", "Normal"), ("0.6", "60%"), ("0.4", "40%"), ("0.25", "25%")];
const TEXTURES: [(&str, &str); 3] = [("", "Normal"), ("1,1024", "1 nível a menos"), ("2,1024", "2 níveis a menos")];
const SWITCH: [(&str, &str); 2] = [("0", "Desligado"), ("1", "Ligado")];
const WINDOWS: [(&str, &str); 5] = [("", "A tela toda"), ("2560x1440", "2560x1440"), ("1920x1080", "1920x1080"), ("1600x900", "1600x900"), ("1280x720", "1280x720")];

/// A step toward sharper or smoother textures (`crate::sampler`).
const SHARPS: [(&str, &str); 5] = [("", "Do jogo"), ("-0.5", "Mais nítida"), ("-1", "Muito nítida"), ("0.5", "Mais suave"), ("1", "Bem suave")];

/// The DLSS models. (Not changed while the title runs: each one's working
/// memory is 80 MB and the one before is in use by lists under way; changed
/// at once it was made anew every frame, player's run of 1/12.)
const MODELS: [(&str, &str); 5] = [("", "Padrão"), ("J", "J"), ("K", "K"), ("L", "L"), ("M", "M")];

const DETAIL_SET: &str = "VICTORY_TC_SET";

impl Choice {
    fn values(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Choice::Scale => &SCALES,
            Choice::Detail => &DETAILS,
            Choice::Textures => &TEXTURES,
            Choice::RayTracing => &SWITCH,
            Choice::Window => &WINDOWS,
            Choice::Sharp => &SHARPS,
            Choice::Model => &MODELS,
        }
    }

    fn var(self) -> &'static str {
        match self {
            Choice::Scale => "VICTORY_FFX_SCALE",
            Choice::Detail => DETAIL_SET,
            Choice::Textures => "VICTORY_TEXTURE_DROP",
            Choice::RayTracing => "VICTORY_BVH_BUILDER",
            Choice::Window => "VICTORY_WINDOW_MAX",
            Choice::Sharp => "VICTORY_MIP_BIAS",
            Choice::Model => "VICTORY_DLSS_PRESET",
        }
    }

    /// The place of what `text` (the variable) says.
    fn of(self, text: &str) -> usize {
        let number = |t: &str| t.trim().parse::<f32>().ok();
        match self {
            Choice::Scale => match number(text) {
                Some(s) if s > 0.54 && s < 0.62 => 1,
                Some(s) if s <= 0.54 => 2,
                _ => 0,
            },
            Choice::Detail => {
                let now = detail_in(text);
                let off = |i: usize| (number(DETAILS[i].0).unwrap_or(1.0) - now).abs();
                (0..DETAILS.len()).min_by(|&a, &b| off(a).total_cmp(&off(b))).unwrap_or(0)
            }
            Choice::Textures => text.split(',').next().and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0).min(2),
            Choice::RayTracing => usize::from(text.trim() == "1"),
            Choice::Window | Choice::Model => self.values().iter().position(|(v, _)| v.eq_ignore_ascii_case(text.trim())).unwrap_or(0),
            Choice::Sharp => {
                let now = number(text);
                self.values().iter().position(|(v, _)| number(v) == now).unwrap_or(0)
            }
        }
    }

    /// As this start has it.
    fn now(self) -> usize {
        self.of(&std::env::var(self.var()).unwrap_or_default())
    }

    /// As the next start has it.
    pub(super) fn next(self) -> usize {
        match NEXT[self as usize].load(Relaxed) {
            u32::MAX => self.now(),
            n => (n as usize).min(self.values().len() - 1),
        }
    }

    fn set(self, i: usize) {
        NEXT[self as usize].store(i as u32, Relaxed);
        let value = self.values()[i].0;
        let text = match self {
            Choice::Detail => with_detail(&std::env::var(DETAIL_SET).unwrap_or_default(), value),
            _ => value.to_string(),
        };
        tracing::info!(choice = ?self, value, "the settings menu: for the next start");
        store::put(self.var(), text);
    }

    fn turn(self, up: bool) {
        self.set(turned(self.next(), self.values().len(), up));
    }
}

fn turned(i: usize, n: usize, up: bool) -> usize {
    if up { (i + 1) % n } else { (i + n - 1) % n }
}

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

/// The presets: the internal resolution, the distance of detail and the
/// textures. (The title's own preset is not shown on this console, and the
/// one in its `settings.xml` changes nothing: runs Q0a to Q3 of 29/11.)
const PRESETS: [(&str, [usize; 3]); 3] = [("Qualidade", [0, 0, 0]), ("Balanceado", [1, 2, 1]), ("Desempenho", [2, 3, 2])];
const PRESET_OF: [Choice; 3] = [Choice::Scale, Choice::Detail, Choice::Textures];

/// The preset the next start has, if it is one.
fn preset_next() -> Option<usize> {
    let now = PRESET_OF.map(Choice::next);
    PRESETS.iter().position(|(_, p)| *p == now)
}

fn set_preset(i: usize) {
    for (choice, to) in PRESET_OF.into_iter().zip(PRESETS[i].1) {
        choice.set(to);
    }
}

fn turn_preset(up: bool) {
    set_preset(match preset_next() {
        Some(i) => turned(i, PRESETS.len(), up),
        None if up => 0,
        None => PRESETS.len() - 1,
    });
}

/// Frame generation: `to` frames between two of the title's (0: off).
fn set_frames(to: u32) {
    let (started, _, most) = crate::streamline::frames_now();
    if started {
        crate::streamline::set_frames(to.min(most));
        store::put("VICTORY_FRAMEGEN", "1");
        store::put("VICTORY_FRAMEGEN_X", to.min(most).to_string());
    } else {
        // (Not started this time: on or off for the next.)
        FRAMES_NEXT.store(u32::from(to != 0), Relaxed);
        store::put("VICTORY_FRAMEGEN", u32::from(to != 0).to_string());
        store::put("VICTORY_FRAMEGEN_X", u32::from(to != 0).to_string());
    }
}

fn frames_next() -> bool {
    FRAMES_NEXT.load(Relaxed) == 1
}

fn turn_frames(up: bool) {
    let (started, now, most) = crate::streamline::frames_now();
    if started {
        set_frames(turned(now as usize, most as usize + 1, up) as u32);
    } else {
        set_frames(u32::from(!frames_next()));
    }
}

const LIGHT: &str = "VICTORY_VOXEL_LIGHT";
/// The light for the next start, when this one was started without it.
static LIGHT_NEXT: AtomicU32 = AtomicU32::new(u32::MAX);

/// Whether `text` (the variable) asks for the light: its passes are made then
/// (`crate::voxlight`), and it can be turned off and on at once.
fn light_asked(text: &str) -> bool {
    !text.is_empty() && text != "0"
}

fn light_ready() -> bool {
    light_asked(&std::env::var(LIGHT).unwrap_or_default())
}

/// Whether it is on now.
fn light_on() -> bool {
    light_ready() && crate::live::switch(LIGHT).unwrap_or(true)
}

/// Whether the next start was given it and this one has none.
fn light_waits() -> bool {
    !light_ready() && LIGHT_NEXT.load(Relaxed) == 1
}

fn set_light(on: bool) {
    if light_ready() {
        crate::live::set(LIGHT, f32::from(u8::from(on)));
    } else {
        LIGHT_NEXT.store(u32::from(on), Relaxed);
    }
    store::put(LIGHT, u8::from(on).to_string());
}

/// The lists of shaders left out that the environment has.
const SKIP: &str = "VICTORY_SKIP_PIPELINES";
/// A bit for each of [`GROUPS`]: those the menu or the environment's own
/// variable says something about, and those that are left out.
static SAID: AtomicU32 = AtomicU32::new(u32::MAX);
static LEFT_OUT: AtomicU32 = AtomicU32::new(0);

/// As the environment has the pass: by its variable, or by the list.
fn pass_started(group: usize) -> bool {
    match std::env::var(GROUPS[group].var).ok().as_deref().map(str::trim) {
        Some("0") => false,
        Some("1") => true,
        _ => {
            let skip = std::env::var(SKIP).unwrap_or_default();
            !skip.split(',').any(|h| GROUPS[group].hashes.contains(&h.trim()))
        }
    }
}

fn pass_now(group: usize) -> bool {
    crate::live::switch(GROUPS[group].var).unwrap_or_else(|| pass_started(group))
}

/// What is left out, for the threads that draw.
fn pass_marks() {
    let (mut said, mut left) = (0, 0);
    for (i, g) in GROUPS.iter().enumerate() {
        let own = std::env::var(g.var).is_ok_and(|v| matches!(v.trim(), "0" | "1"));
        if crate::live::switch(g.var).is_some() || own {
            said |= 1 << i;
            left |= u32::from(!pass_now(i)) << i;
        }
    }
    LEFT_OUT.store(left, Relaxed);
    SAID.store(said, Relaxed);
}

fn set_pass(group: usize, on: bool) {
    let g = &GROUPS[group];
    crate::live::set(g.var, f32::from(u8::from(on)));
    store::put(g.var, u8::from(on).to_string());
    // (The list as an older menu wrote it has the pass too: out of it.)
    let list = std::env::var(SKIP).unwrap_or_default();
    if list.split(',').any(|h| g.hashes.contains(&h.trim())) {
        let rest: Vec<&str> = list.split(',').map(str::trim).filter(|h| h.len() == 16 && passes::of(h).is_none()).collect();
        store::put(SKIP, if rest.is_empty() { "none".into() } else { rest.join(",") });
        for (i, other) in GROUPS.iter().enumerate() {
            if i != group && other.hashes.iter().any(|h| list.contains(h)) {
                store::put(other.var, u8::from(pass_now(i)).to_string());
            }
        }
    }
    pass_marks();
}

/// What the menu says about the pass a shader belongs to: none, or whether
/// its draws are left out (`pipeline::skipped_shader`).
#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
pub(super) fn skips(hash: &str) -> Option<bool> {
    let mut said = SAID.load(Relaxed);
    if said == u32::MAX {
        pass_marks();
        said = SAID.load(Relaxed);
    }
    if said == 0 {
        return None;
    }
    let group = passes::of(hash)?;
    (said >> group & 1 != 0).then(|| LEFT_OUT.load(Relaxed) >> group & 1 != 0)
}

fn on_off(on: bool) -> String {
    if on { "Ligado".into() } else { "Desligado".into() }
}

/// The name a value is shown by.
pub(super) fn value(it: &Item) -> String {
    match it.kind {
        Kind::Num { var, default, show, unit, zero, .. } => {
            let now = number_now(var, default);
            if !zero.is_empty() && now == 0.0 {
                return zero.into();
            }
            let v = now * show;
            let t = if (v - v.round()).abs() < 0.005 { format!("{}", v.round() as i64) } else { format!("{v:.2}").trim_end_matches('0').to_string() };
            format!("{}{unit}", t.replace('.', ","))
        }
        Kind::Tog { var, default } => on_off(switch_now(var, default)),
        Kind::Sel { var, default, names } => names[choice_now(var, default, names.len() - 1)].into(),
        Kind::Pass(group) => on_off(pass_now(group)),
        Kind::Next(Choice::Model) if !crate::streamline::dlss() => "Sem DLSS".into(),
        Kind::Next(Choice::Model) if !crate::streamline::driver_model().is_empty() => {
            format!("{} (NVIDIA App)", crate::streamline::driver_model())
        }
        Kind::Next(choice) => choice.values()[choice.next()].1.into(),
        Kind::Preset => preset_next().map_or("Personalizado", |i| PRESETS[i].0).into(),
        Kind::Frames => match crate::streamline::frames_now() {
            (false, ..) if frames_next() => "2x ao reabrir".into(),
            (false, ..) | (true, 0, _) => "Desligado".into(),
            (true, n, _) => format!("{}x", n + 1),
        },
        Kind::Light if light_waits() => "Ligada ao reabrir".into(),
        Kind::Light => if light_on() { "Ligada" } else { "Desligada" }.into(),
        Kind::Map => travel::map_point().map_or_else(|| "Abra o mapa".into(), travel::far),
        Kind::Known(i) => travel::far(travel::KNOWN[i].1),
        Kind::Slot(i) => travel::slot(i).map_or_else(String::new, travel::far),
        Kind::Before => travel::before().map_or_else(String::new, travel::far),
        Kind::Profile(i) => if store::filled(i) { "Guardado" } else { "Vazio" }.into(),
        Kind::Head | Kind::Keep | Kind::Lift | Kind::ResetAll => String::new(),
    }
}

/// A row's name.
pub(super) fn label(it: &Item) -> String {
    match it.kind {
        Kind::Slot(i) => travel::name(i),
        _ => it.label.into(),
    }
}

/// How far along a number is, for its bar (none: no bar).
pub(super) fn along(it: &Item) -> Option<f32> {
    match it.kind {
        Kind::Num { var, default, min, max, .. } => Some(((number_now(var, default) - min) / (max - min)).clamp(0.0, 1.0)),
        _ => None,
    }
}

/// Whether a row has arrows: it goes from value to value.
pub(super) fn turns(it: &Item) -> bool {
    matches!(it.kind, Kind::Num { .. } | Kind::Tog { .. } | Kind::Sel { .. } | Kind::Pass(_) | Kind::Next(_) | Kind::Preset | Kind::Frames | Kind::Light)
}

/// What a value was measured to take or give a frame, in short.
pub(super) fn cost(it: &Item) -> &'static str {
    match it.kind {
        Kind::Next(Choice::Detail) if Choice::Detail.next() >= 2 => "-5 ms",
        Kind::Next(Choice::RayTracing) if Choice::RayTracing.next() == 1 => "+2 ms",
        Kind::Tog { var: "VICTORY_STORE_BESIDE", default } if switch_now("VICTORY_STORE_BESIDE", default) => "-1,4 ms",
        _ => "",
    }
}

/// Whether a value differs from what this start had.
pub(super) fn altered(it: &Item) -> bool {
    match it.kind {
        Kind::Num { var, default, .. } => crate::live::number(var).is_some_and(|v| (v - started(var).unwrap_or(default)).abs() > 1e-4),
        Kind::Tog { var, default } => crate::live::switch(var).is_some_and(|v| v != switch_started(var, default)),
        Kind::Sel { var, default, names } => {
            let most = names.len() - 1;
            crate::live::number(var).is_some() && choice_now(var, default, most) != (started(var).unwrap_or(default as f32).max(0.0) as usize).min(most)
        }
        Kind::Pass(group) => pass_now(group) != pass_started(group),
        Kind::Next(choice) => choice.next() != choice.now(),
        Kind::Preset => PRESET_OF.iter().any(|c| c.next() != c.now()),
        Kind::Frames => !crate::streamline::frames_now().0 && frames_next(),
        Kind::Light => light_waits() || (light_ready() && !light_on()),
        _ => false,
    }
}

/// How many changes wait for the next start.
pub(super) fn waiting() -> usize {
    let rows = PAGES.iter().flat_map(|p| p.items);
    let count = rows.filter(|it| matches!(it.kind, Kind::Next(_) | Kind::Frames) && altered(it)).count();
    count + usize::from(light_waits()) + usize::from(store::profile_waits())
}

/// The item one step on or back.
pub(super) fn change(it: &Item, up: bool) {
    match it.kind {
        Kind::Num { var, default, min, max, step, .. } => {
            let now = number_now(var, default);
            let next = (now + if up { step } else { -step }).clamp(min, max);
            // Steps of a twentieth do not add up: to the nearest of them.
            set_number(var, (((next - min) / step).round() * step + min).clamp(min, max));
        }
        Kind::Tog { var, default } => set_switch(var, !switch_now(var, default)),
        Kind::Sel { var, default, names } => set_number(var, turned(choice_now(var, default, names.len() - 1), names.len(), up) as f32),
        Kind::Pass(group) => set_pass(group, !pass_now(group)),
        Kind::Next(Choice::Model) if !crate::streamline::dlss() => return,
        Kind::Next(choice) => choice.turn(up),
        Kind::Preset => turn_preset(up),
        Kind::Frames => turn_frames(up),
        Kind::Light => set_light(!light_on() && !light_waits()),
        _ => return,
    }
    tracing::info!(row = it.label, value = value(it), "the settings menu: changed");
    super::grade::refresh();
}

fn set_number(var: &'static str, to: f32) {
    crate::live::set(var, to);
    store::put(var, format!("{}", (to * 1000.0).round() / 1000.0));
}

fn set_switch(var: &'static str, to: bool) {
    crate::live::set(var, f32::from(u8::from(to)));
    store::put(var, u8::from(to).to_string());
}

/// The item as it is without anyone's word.
pub(super) fn reset(it: &Item) {
    match it.kind {
        Kind::Num { var, default, .. } => set_number(var, default),
        Kind::Tog { var, default } => set_switch(var, default),
        Kind::Sel { var, default, .. } => set_number(var, default as f32),
        Kind::Pass(group) => set_pass(group, true),
        Kind::Next(choice) => choice.set(0),
        Kind::Preset => set_preset(0),
        Kind::Frames => set_frames(0),
        Kind::Light => set_light(true),
        Kind::Slot(i) => travel::clear(i),
        _ => return,
    }
    super::grade::refresh();
}

pub(super) fn reset_all() {
    for it in PAGES.iter().flat_map(|p| p.items) {
        if !matches!(it.kind, Kind::Slot(_) | Kind::Preset) {
            reset(it);
        }
    }
    tracing::info!("the settings menu: everything as it is by itself");
}

/// A press on a row that does something; what to say about it (none: it is
/// not such a row).
pub(super) fn used(it: &Item, what: Press) -> Option<String> {
    let use_ = what == Press::Use;
    Some(match it.kind {
        Kind::Map if use_ => travel::jump_map(),
        Kind::Known(i) if use_ => travel::jump(travel::KNOWN[i].1),
        Kind::Slot(i) => match travel::slot(i) {
            Some(to) if use_ => travel::jump(to),
            _ if what == Press::Right => travel::keep(i),
            _ => String::new(),
        },
        Kind::Keep if use_ => travel::free().map_or_else(|| "A lista está cheia.".into(), travel::keep),
        Kind::Before if use_ => travel::before().map_or_else(|| "Você ainda não saltou.".into(), travel::jump),
        Kind::Lift if use_ => match travel::here() {
            Some([x, y, z]) => travel::jump([x, y, z + 3.0]),
            None => "Não achei o personagem.".into(),
        },
        Kind::Profile(i) => match what {
            Press::Use if store::filled(i) => store::take(i),
            Press::Use | Press::Right => store::keep(i),
            _ => String::new(),
        },
        Kind::Map | Kind::Known(_) | Kind::Keep | Kind::Before | Kind::Lift => String::new(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(label: &str) -> &'static Item {
        PAGES.iter().flat_map(|p| p.items).find(|i| i.label == label).expect("the row")
    }

    /// A number goes a step at a time, to its ends, is written as shown, and
    /// goes back.
    #[test]
    fn numbers_go_by_steps() {
        let it = find("Força dos reflexos");
        reset(it);
        assert_eq!(value(it), "Do jogo");
        for _ in 0..4 {
            change(it, true);
        }
        assert_eq!(value(it), "20%");
        for _ in 0..100 {
            change(it, true);
        }
        assert_eq!(value(it), "100%");
        change(it, false);
        assert_eq!(value(it), "95%");
        reset(it);
        assert_eq!(value(it), "Do jogo");
        let air = find("Neblina interna");
        crate::live::set("VICTORY_AMBIENT_AIR", 1.5);
        assert_eq!(value(air), "1,5x");
        let bright = find("Brilho");
        for _ in 0..3 {
            change(bright, true);
        }
        assert_eq!(value(bright), "115%");
        reset(bright);
        assert_eq!(value(bright), "100%");
    }

    /// Without the light's passes it is for the next start, and waits; the
    /// old light's rows stay. Its default is on.
    #[test]
    fn the_light_waits_for_a_start_with_it() {
        assert!(!light_asked("") && !light_asked("0") && light_asked("1") && light_asked("show"));
        let it = find("Luz nova");
        assert!(turns(it) && can_choose(it) && !altered(it));
        assert_eq!(value(it), "Desligada");
        change(it, true);
        assert_eq!((value(it).as_str(), altered(it), light_waits()), ("Ligada ao reabrir", true, true));
        assert!(waiting() >= 1);
        assert!(visible(find("Luz da casa")) && visible(find("Sombra nos cantos")));
        change(it, true);
        assert_eq!((value(it).as_str(), light_waits()), ("Desligada", false));
        // (On by default, as the project's settings have it.)
        reset(it);
        assert_eq!((value(it).as_str(), altered(it), light_waits()), ("Ligada ao reabrir", true, true));
        change(it, true);
        assert_eq!((value(it).as_str(), altered(it), light_waits()), ("Desligada", false, false));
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
        for (i, (share, _)) in DETAILS.iter().enumerate() {
            assert_eq!(Choice::Detail.of(&with_detail("", share)), i);
        }
    }

    #[test]
    fn choices_are_told_by_their_values() {
        for c in [Choice::Scale, Choice::Textures, Choice::RayTracing, Choice::Window, Choice::Sharp, Choice::Model] {
            for (i, (v, _)) in c.values().iter().enumerate() {
                assert_eq!(c.of(v), i, "{c:?} {v}");
            }
        }
        assert_eq!(Choice::Window.of("1600X900"), 3);
        assert_eq!((turned(0, 3, false), turned(2, 3, true)), (2, 0));
    }

    /// A preset sets the three it stands for, and is told from them.
    #[test]
    fn presets_set_what_they_stand_for() {
        set_preset(1);
        assert_eq!(preset_next(), Some(1));
        assert_eq!(PRESET_OF.map(Choice::next), PRESETS[1].1);
        turn_preset(true);
        assert_eq!(preset_next(), Some(2));
        turn_preset(true);
        assert_eq!(preset_next(), Some(0));
        Choice::Textures.set(2);
        assert_eq!(preset_next(), None);
        assert_eq!(value(find("Predefinição")), "Personalizado");
        set_preset(0);
    }

    /// The passes' shaders are named by the menu, and no other's are.
    #[test]
    fn passes_name_their_shaders() {
        assert_eq!(skips("1f69e52b2cb228b9"), None);
        set_pass(passes::CLOUDS_PASS, false);
        assert_eq!(skips("1f69e52b2cb228b9"), Some(true));
        assert_eq!(skips("ffffffffffffffff"), None);
        assert_eq!(skips("9f3ecb8d133084bf"), None);
        set_pass(passes::CLOUDS_PASS, true);
        assert_eq!(skips("0908c3a85098c08c"), Some(false));
        assert!(pass_now(passes::CLOUDS_PASS));
    }

    /// Every row has a name, and one that can be chosen a help text; none is
    /// kept under two names.
    #[test]
    fn rows_are_named() {
        for page in &PAGES {
            assert!(page.items.iter().any(can_choose), "{}", page.title);
            for it in page.items {
                assert!(!it.label.is_empty(), "{}", page.title);
                assert!(matches!(it.kind, Kind::Head) || !it.help.is_empty(), "{}", it.label);
                let _ = (value(it), label(it), along(it), cost(it), altered(it));
            }
        }
        assert_eq!(LIMITS.len(), 6);
    }
}
