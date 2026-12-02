//! What the launcher does: each step runs on a thread of its own and writes what it does into [`Shared`].

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::Threading::{CREATE_NEW_CONSOLE, CREATE_NO_WINDOW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::{pc, settings};

/// NVIDIA's SDK, from NVIDIA's own release: the one version `streamline.rs` knows the structures of.
const SDK_FROM: &str = "https://github.com/NVIDIA-RTX/Streamline/releases/download/v2.14.16/streamline-sdk-v2.14.16.zip";
const SDK_SIZE: u64 = 276_016_170;
const SDK_SHA256: &str = "32041e51db0cab709a271b72a352281b690c2abbd669a827809401a5dd23956b";
/// What is taken out of it: the libraries a player needs, with their licences.
const SDK_FILES: [&str; 20] = [
    "license.txt",
    "bin/x64/nis.license.txt",
    "bin/x64/nvngx_dlss.license.txt",
    "bin/x64/reflex.license.txt",
    "bin/x64/NvLowLatencyVk.dll",
    "bin/x64/nvngx_deepdvc.dll",
    "bin/x64/nvngx_dlss.dll",
    "bin/x64/nvngx_dlssd.dll",
    "bin/x64/nvngx_dlssg.dll",
    "bin/x64/sl.common.dll",
    "bin/x64/sl.deepdvc.dll",
    "bin/x64/sl.directsr.dll",
    "bin/x64/sl.dlss.dll",
    "bin/x64/sl.dlss_d.dll",
    "bin/x64/sl.dlss_g.dll",
    "bin/x64/sl.interposer.dll",
    "bin/x64/sl.nis.dll",
    "bin/x64/sl.nvperf.dll",
    "bin/x64/sl.pcl.dll",
    "bin/x64/sl.reflex.dll",
];
/// What Windows ought to have to give, RAM and paging file, in GB.
pub const COMMIT: f64 = 56.0;

/// Posted to the window when there is something new to draw.
pub const WM_NEWS: u32 = WM_APP + 1;
const LINES: usize = 4000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Plain,
    Head,
    Good,
    Warn,
    Bad,
    Dim,
}

#[derive(Default)]
pub struct Shared {
    pub log: Mutex<Vec<(Kind, String)>>,
    /// What runs now, and since when; whether it may be stopped.
    pub task: Mutex<Option<(String, Instant, bool)>>,
    /// How far it is: done and all.
    pub progress: Mutex<Option<(u64, u64)>>,
    pub busy: AtomicBool,
    pub stopped: AtomicBool,
    job: AtomicIsize,
    /// Whether Rust and the MSVC tools are there (none: not looked yet).
    pub tools: Mutex<Option<(bool, bool)>>,
    pub window: AtomicIsize,
}

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    fn hwnd(&self) -> HWND {
        self.window.load(SeqCst) as HWND
    }
    fn news(&self) {
        // SAFETY: posting to a window that is gone fails and does nothing.
        unsafe { PostMessageW(self.hwnd(), WM_NEWS, 0, 0) };
    }
    pub fn say(&self, kind: Kind, text: impl Into<String>) {
        let mut log = lock(&self.log);
        log.push((kind, text.into()));
        if log.len() > LINES {
            log.drain(..LINES / 4);
        }
        drop(log);
        self.news();
    }
    /// Ends what runs now, with all it started.
    pub fn stop(&self) {
        self.stopped.store(true, SeqCst);
        let job = self.job.load(SeqCst);
        if job != 0 {
            // SAFETY: a job handle of `run`, which closes it only after taking it out of here.
            unsafe { TerminateJobObject(job as HANDLE, 1) };
        }
    }
    /// Looks what is installed (asking for the MSVC tools starts a program, so not while painting).
    pub fn look(&self) {
        let found = (pc::which("cargo").is_some(), pc::msvc());
        *lock(&self.tools) = Some(found);
        self.news();
    }
    /// A yes or no of the player's, from any thread.
    pub fn ask(&self, text: &str) -> bool {
        // SAFETY: both texts end in zero.
        unsafe {
            MessageBoxW(
                self.hwnd(),
                pc::wide(text).as_ptr(),
                pc::wide("WelcomeToVice").as_ptr(),
                MB_YESNO | MB_ICONQUESTION,
            ) == IDYES
        }
    }
}

/// Everything a step needs to know; made anew for each.
#[derive(Clone, Default)]
pub struct Ctx {
    pub root: PathBuf,
    pub state_dir: PathBuf,
    pub card: pc::Card,
    pub game: PathBuf,
    pub cache: PathBuf,
    pub data: PathBuf,
    pub exe: PathBuf,
    pub console: String,
    pub changes: PathBuf,
    /// The settings, the player's changes and where Streamline is, which `all` is made of.
    pub base: Vec<settings::Setting>,
    pub over: BTreeMap<String, String>,
    pub sdk: Option<PathBuf>,
    pub all: BTreeMap<String, String>,
    pub shaders_done: Vec<String>,
    pub warmed: String,
}

/// The engine's program.
const GAME: [&str; 2] = ["WelcomeToViceGame.exe", "victory.exe"];

impl Ctx {
    /// The engine: under its new name, or the one an older source builds.
    pub fn victory(&self) -> PathBuf {
        let of = |name: &str| self.root.join(r"target\diag").join(name);
        GAME.iter().map(|n| of(n)).find(|p| p.is_file()).unwrap_or_else(|| of(GAME[0]))
    }
    pub fn settle(&mut self) {
        self.all = settings::effective(&self.base, &self.over, self.card.nvidia, self.sdk.as_deref());
    }
    fn early(&self) -> PathBuf {
        self.cache.join(r"pipelines\early-pipelines.txt")
    }
    pub fn known(&self) -> bool {
        self.early().is_file()
    }
    pub fn configured(&self) -> bool {
        !self.game.as_os_str().is_empty() && self.game.is_dir() && self.exe.is_file()
    }
    fn when(path: &Path) -> u128 {
        let time = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        time.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis())
    }
    /// What the shaders were translated for: the translator, its settings and the copy.
    pub fn shader_key(&self) -> String {
        let size = std::fs::metadata(&self.exe).map_or(0, |m| m.len());
        format!(
            "{}|{}/{size}/{}|{}",
            settings::shader_key(&self.root, &self.all),
            self.exe.display(),
            Self::when(&self.exe),
            self.cache.display()
        )
    }
    /// What the pipelines were made for: the driver, what runs drew with until then, and the above.
    pub fn warm_key(&self) -> String {
        format!("{}|{}|{}", self.card.driver, Self::when(&self.early()), self.shader_key())
    }
    pub fn shaders_ready(&self) -> bool {
        self.configured() && self.shaders_done.contains(&self.shader_key())
    }
    pub fn warm_ready(&self) -> bool {
        self.known() && self.warmed == self.warm_key()
    }
}

/// Executables a copy names itself (its GDK manifest), else those in its folder.
pub fn find_exes(game: &Path) -> Vec<PathBuf> {
    let manifest = settings::read(&game.join("MicrosoftGame.Config"));
    let named: Vec<PathBuf> = manifest
        .split("<Executable ")
        .skip(1)
        .filter_map(|t| t.split('>').next()?.split_once("Name=\"")?.1.split('"').next().map(|n| game.join(n)))
        .filter(|p| p.is_file())
        .collect();
    if !named.is_empty() {
        return named;
    }
    let Ok(dir) = std::fs::read_dir(game) else { return Vec::new() };
    let mut all: Vec<PathBuf> = dir
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")))
        .collect();
    all.sort();
    all
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Rust,
    Msvc,
    Dlss,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    All,
    Check,
    Install(Part),
    Build,
    Shaders,
    /// `--used`, `--near`, or every one.
    Pipelines(&'static str),
    Play,
}

impl Step {
    pub fn name(self) -> &'static str {
        match self {
            Step::All => "Preparar tudo",
            Step::Check => "Verificar o PC",
            Step::Install(Part::Rust) => "Instalar o Rust",
            Step::Install(Part::Msvc) => "Instalar as ferramentas MSVC",
            Step::Install(Part::Dlss) => "Instalar o DLSS",
            Step::Build => "Compilar o programa",
            Step::Shaders => "Preparar os shaders",
            Step::Pipelines(_) => "Preparar as pipelines",
            Step::Play => "Jogar",
        }
    }
}

/// What a finished step leaves to be remembered.
#[derive(Default)]
pub struct Done {
    pub sdk: Option<PathBuf>,
    pub shaders: Option<String>,
    pub warmed: Option<String>,
}

pub struct Worker {
    pub ctx: Ctx,
    pub shared: Arc<Shared>,
    pub done: Done,
}

impl Worker {
    fn say(&self, kind: Kind, text: impl Into<String>) {
        self.shared.say(kind, text);
    }
    fn bad(&self, text: impl Into<String>) -> bool {
        self.say(Kind::Bad, text);
        false
    }

    pub fn step(&mut self, step: Step) -> bool {
        if self.shared.stopped.load(SeqCst) {
            return false;
        }
        self.say(Kind::Head, step.name());
        *lock(&self.shared.task) = Some((step.name().into(), Instant::now(), true));
        match step {
            Step::All => self.all(),
            Step::Check => self.check(),
            Step::Install(Part::Rust) => self.rust(),
            Step::Install(Part::Msvc) => self.msvc(),
            Step::Install(Part::Dlss) => self.dlss(),
            Step::Build => self.build(),
            Step::Shaders => self.shaders(),
            Step::Pipelines(mode) => self.pipelines(mode),
            Step::Play => self.play(),
        }
    }

    fn all(&mut self) -> bool {
        if !self.step(Step::Check) || !self.ready() {
            return false;
        }
        // (Asked the first time only; afterwards it is there or was not wanted.)
        if self.ctx.card.nvidia && self.ctx.sdk.is_none() && !self.ctx.victory().is_file() {
            self.step(Step::Install(Part::Dlss));
        }
        if !self.step(Step::Build) {
            return false;
        }
        if self.ctx.shaders_ready() {
            self.say(Kind::Good, "Shaders: já prontos para este tradutor e estes ajustes.");
        } else if !self.step(Step::Shaders) {
            return false;
        }
        if self.ctx.known() && !self.step(Step::Pipelines("--used")) {
            return false;
        }
        let first = if self.ctx.known() { "" } else { " É a primeira partida: ela é lenta e serve para anotar as pipelines." };
        self.say(Kind::Good, "Tudo preparado.");
        if self.shared.ask(&format!("Tudo preparado.{first}\n\nAbrir o jogo agora?")) {
            return self.step(Step::Play);
        }
        true
    }

    fn check(&mut self) -> bool {
        let card = self.ctx.card.clone();
        self.say(Kind::Plain, format!("Placa: {} (driver {})", card.name, card.driver));
        let rust = self.rust();
        let fine = self.msvc() && rust;
        if card.nvidia {
            match &self.ctx.sdk {
                Some(dir) => self.say(Kind::Good, format!("DLSS instalado em {}.", dir.display())),
                None => self.say(Kind::Plain, "DLSS não instalado (opcional; página Instalar)."),
            }
        }
        let (ram, commit) = pc::memory();
        self.say(Kind::Plain, format!("Memória: {ram:.0} GB de RAM, {commit:.0} GB com o arquivo de paginação."));
        if commit < COMMIT {
            self.say(Kind::Warn, "Aumente o arquivo de paginação do Windows (página Instalar): o jogo chega a reservar 40 GB.");
        }
        for (what, dir) in [("cache", &self.ctx.cache), ("saves", &self.ctx.data)] {
            if let Some(free) = pc::free_gb(dir).filter(|f| *f < 30.0) {
                self.shared.say(Kind::Warn, format!("Só {free:.0} GB livres no disco da pasta de {what}."));
            }
        }
        // SAFETY: the call takes nothing.
        if unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() } != 0 {
            self.say(Kind::Warn, "Aberto como administrador: o driver guarda o cache noutro lugar. Abra normalmente.");
        }
        fine
    }

    fn rust(&self) -> bool {
        if pc::which("cargo").is_none() {
            self.say(Kind::Bad, "O Rust não está instalado.");
            let asked = "Instalar o Rust agora, pelo winget?";
            if !self.install(asked, &["install", "--id", "Rustlang.Rustup", "-e"]) || pc::which("cargo").is_none() {
                return self.bad("Instale o Rust por https://rustup.rs e abra o launcher de novo.");
            }
        }
        self.say(Kind::Good, "Rust instalado.");
        true
    }

    fn msvc(&self) -> bool {
        if !pc::msvc() {
            self.say(Kind::Bad, "As ferramentas de compilação MSVC não estão instaladas.");
            let asked = "Instalar o Visual Studio Build Tools (C++) agora, pelo winget? São alguns GB.";
            let parts = "--passive --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended";
            let args = ["install", "--id", "Microsoft.VisualStudio.2022.BuildTools", "-e", "--override", parts];
            if !self.install(asked, &args) || !pc::msvc() {
                return self.bad("Instale o Build Tools com \"Desenvolvimento para desktop com C++\".");
            }
        }
        self.say(Kind::Good, "Ferramentas de compilação MSVC instaladas.");
        true
    }

    /// NVIDIA's Streamline SDK, from NVIDIA to the player's own folder, once the player said yes.
    fn dlss(&mut self) -> bool {
        if !self.ctx.card.nvidia {
            return self.bad("O DLSS é só para placas NVIDIA RTX.");
        }
        let dir = self.ctx.state_dir.join("streamline-2.14.16");
        if !whole(&dir) {
            if !self.shared.ask(&format!(
                "Instalar o DLSS (NVIDIA Streamline 2.14.16)?\n\nSão {} MB, baixados do GitHub da própria NVIDIA:\n\
                 github.com/NVIDIA-RTX/Streamline\n\nFicam em {}\n\nO DLSS é da NVIDIA e tem licença própria, que vem \
                 junto com ele: ao instalar, você concorda com ela.",
                SDK_SIZE >> 20,
                dir.display()
            )) {
                self.say(Kind::Dim, "DLSS não instalado. Dá para instalar depois, na página Instalar.");
                return false;
            }
            match self.fetch_sdk(&dir) {
                Ok(()) => {}
                Err(_) if self.shared.stopped.load(SeqCst) => {
                    return self.bad("Parado. Se o download começou, da próxima vez continua de onde parou.");
                }
                Err(why) => return self.bad(format!("{why} Nada foi instalado.")),
            }
        }
        let x64 = dir.join(r"bin\x64");
        self.ctx.sdk = Some(x64.clone());
        self.ctx.settle();
        self.done.sdk = Some(x64);
        self.say(Kind::Good, "DLSS instalado. Liga e desliga em Jogar, e vale na próxima vez que abrir o jogo.");
        true
    }

    /// The SDK into `dir`: its archive, checked, then what is needed of it.
    fn fetch_sdk(&self, dir: &Path) -> Result<(), String> {
        let state = &self.ctx.state_dir;
        let failed = |what: &Path, e: std::io::Error| format!("Não consegui gravar {}: {e}.", what.display());
        std::fs::create_dir_all(state).map_err(|e| failed(state, e))?;
        if pc::free_gb(state).is_some_and(|f| f < 1.0) {
            return Err("Falta 1 GB livre no disco.".into());
        }
        let zip = state.join("streamline-sdk-v2.14.16.zip");
        if pc::file_size(&zip) != SDK_SIZE {
            // (What came before a stop is kept, and the rest asked for.)
            let part = zip.with_extension("zip.parte");
            if pc::file_size(&part) != SDK_SIZE {
                let (to, from) = (part.display().to_string(), sdk_from());
                let only = if cfg!(debug_assertions) { "=http,https" } else { "=https" };
                let args = ["-fL", "--proto", only, "-sS", "--retry", "3", "-C", "-", "-o", &to, &from];
                if !self.run_seen(&pc::system("curl.exe"), &args, &BTreeMap::new(), Some((&part, SDK_SIZE))) {
                    return Err("Não baixou. Tente de novo: continua de onde parou.".into());
                }
            }
            std::fs::rename(&part, &zip).map_err(|e| failed(&zip, e))?;
        }
        self.say(Kind::Plain, "Conferindo o arquivo...");
        if pc::sha256(&zip).ok().as_deref() != Some(SDK_SHA256) {
            let _ = std::fs::remove_file(&zip);
            return Err("O arquivo não é o da NVIDIA ou veio quebrado, e foi apagado. Tente de novo.".into());
        }
        self.say(Kind::Good, "É o arquivo da NVIDIA, inteiro (SHA-256 confere).");
        let new = dir.with_extension("novo");
        let _ = std::fs::remove_dir_all(&new);
        std::fs::create_dir_all(&new).map_err(|e| failed(&new, e))?;
        let (from, to) = (zip.display().to_string(), new.display().to_string());
        let mut args = vec!["-xf", from.as_str(), "-C", to.as_str()];
        args.extend(SDK_FILES);
        if !self.run(&pc::system("tar.exe"), &args, &BTreeMap::new()) || !whole(&new) {
            return Err("Não extraiu tudo.".into());
        }
        let _ = std::fs::remove_dir_all(dir);
        std::fs::rename(&new, dir).map_err(|e| failed(dir, e))?;
        let _ = std::fs::remove_file(&zip);
        Ok(())
    }

    /// winget in a window of its own, once the player said yes.
    fn install(&self, question: &str, args: &[&str]) -> bool {
        let Some(winget) = pc::which("winget") else {
            return self.bad("O winget não está neste Windows (é o \"Instalador de Aplicativo\" da Microsoft Store).");
        };
        if !self.shared.ask(question) {
            return false;
        }
        self.say(Kind::Dim, format!("> winget {}", args.join(" ")));
        Command::new(winget).args(args).creation_flags(CREATE_NEW_CONSOLE).status().is_ok_and(|s| s.success())
    }

    /// Whether the folders are there; says what is not.
    fn ready(&self) -> bool {
        let c = &self.ctx;
        if c.game.as_os_str().is_empty() || !c.game.is_dir() {
            return self.bad("Falta dizer onde está a sua cópia do jogo (Pastas).");
        }
        if !c.exe.is_file() {
            return self.bad("Falta escolher o executável do jogo (Pastas).");
        }
        for dir in [&c.cache, &c.data] {
            if inside(dir, &c.root) {
                return self.bad(format!("{} fica dentro da pasta do projeto; escolha outra (Pastas).", dir.display()));
            }
        }
        true
    }
    fn built(&self) -> bool {
        self.ctx.victory().is_file() || self.bad("Falta compilar o programa.")
    }
    fn free(&self) -> bool {
        let now = pc::running(&[GAME[0], GAME[1], "cargo.exe", "rustc.exe"]);
        now.is_empty() || self.bad(format!("Já está rodando: {}. Um processo pesado de cada vez.", now.join(", ")))
    }

    fn build(&mut self) -> bool {
        if !self.free() {
            return false;
        }
        let Some(cargo) = pc::which("cargo") else { return self.bad("O Rust não está instalado (Verificar o PC).") };
        self.say(Kind::Plain, "A primeira vez leva alguns minutos; depois só recompila o que mudou.");
        let args = ["build", "--locked", "--profile", "diag", "-p", "victory", "--features", "diagnostics"];
        if !self.run(&cargo, &args, &BTreeMap::new()) {
            return self.bad("A compilação não terminou; a causa está nas linhas acima.");
        }
        if !self.built() {
            return false;
        }
        self.say(Kind::Good, "Programa compilado.");
        true
    }

    fn shaders(&mut self) -> bool {
        if !self.ready() || !self.built() || !self.free() {
            return false;
        }
        self.say(Kind::Plain, "Traduz todos os shaders da sua cópia para o cache. Uns 10 minutos, só no processador.");
        let key = self.ctx.shader_key();
        let game = self.ctx.game.display().to_string();
        if !self.run(&self.ctx.victory(), &["shaders", &game], &self.ctx.all) {
            return self.bad("A tradução não terminou.");
        }
        self.ctx.shaders_done.push(key.clone());
        self.done.shaders = Some(key);
        self.say(Kind::Good, "Shaders prontos. (Alguns não traduzem mesmo; é esperado.)");
        true
    }

    fn pipelines(&mut self, mode: &str) -> bool {
        if !self.ready() || !self.built() || !self.free() {
            return false;
        }
        if !self.ctx.known() {
            self.say(Kind::Warn, "Ainda não há pipelines anotadas: jogue alguns minutos, feche o jogo e volte aqui.");
            return true;
        }
        self.say(Kind::Plain, "Pode parar quando quiser: da próxima vez continua de onde parou.");
        let key = self.ctx.warm_key();
        let args: Vec<&str> = ["warm", mode].into_iter().filter(|a| !a.is_empty()).collect();
        if !self.run(&self.ctx.victory(), &args, &self.ctx.all) {
            return self.bad("Não terminou; prepare de novo para continuar.");
        }
        self.ctx.warmed.clone_from(&key);
        self.done.warmed = Some(key);
        self.say(Kind::Good, "Pipelines prontas.");
        true
    }

    fn play(&mut self) -> bool {
        if !self.ready() || !self.built() || !self.free() {
            return false;
        }
        if !self.ctx.known() {
            self.say(Kind::Warn, "Primeira partida: tela preta e 1 a 2 FPS por um tempo são normais. Jogue alguns minutos e feche.");
        }
        let logs = self.ctx.state_dir.join("logs");
        let _ = std::fs::create_dir_all(&logs);
        let file = logs.join(format!("jogar_{}.err", pc::stamp()));
        let Ok(out) = std::fs::File::create(&file) else { return self.bad(format!("Não consegui criar {}.", file.display())) };
        self.say(Kind::Dim, format!("O log desta partida: {}", file.display()));
        let mut all = self.ctx.all.clone();
        all.insert("VICTORY_MENU_FILE".into(), self.ctx.changes.display().to_string());
        let exe = self.ctx.exe.display().to_string();
        let args = ["run", exe.as_str(), "--execute", "--console", self.ctx.console.as_str()];
        // (Not in a job: closing the launcher leaves the title alone.)
        let mut command = self.command(&self.ctx.victory(), &args, &all);
        let began = Instant::now();
        *lock(&self.shared.task) = Some(("Jogando".into(), began, false));
        let status = match out.try_clone() {
            Ok(copy) => command.stdout(out).stderr(copy).stdin(Stdio::null()).status(),
            Err(e) => Err(e),
        };
        // (Its F1 menu may close it to start it again: a new process goes on where this one ended.)
        while status.is_ok() && !pc::running(&GAME).is_empty() {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        match status {
            Ok(s) if s.success() => self.say(Kind::Good, format!("O jogo fechou depois de {}.", took(began))),
            Ok(s) => self.say(
                Kind::Warn,
                format!("O jogo fechou com código {}. Veja crashes.log, na pasta dos saves.", s.code().unwrap_or(-1)),
            ),
            Err(e) => return self.bad(format!("O jogo não abriu: {e}")),
        }
        if pc::running(&GAME).is_empty()
            && self.ctx.known()
            && !self.ctx.warm_ready()
            && self.shared.ask("Preparar agora as pipelines desta partida?\n\nEvita engasgos na próxima.")
        {
            return self.step(Step::Pipelines("--used"));
        }
        true
    }

    fn command(&self, program: &Path, args: &[&str], all: &BTreeMap<String, String>) -> Command {
        let mut c = Command::new(program);
        c.args(args).current_dir(&self.ctx.root).env("PATH", pc::search_path()).env("CARGO_TERM_COLOR", "never");
        // (Other settings left over in the environment go; where files are is victory.toml's.)
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("VICTORY_") {
                c.env_remove(&name);
            }
        }
        c.envs(all).creation_flags(CREATE_NO_WINDOW);
        c
    }

    /// Runs a tool to its end, its lines into the log; whether it ended well.
    fn run(&self, program: &Path, args: &[&str], all: &BTreeMap<String, String>) -> bool {
        self.run_seen(program, args, all, None)
    }

    /// [`Self::run`], how far it is being the size of a file it writes.
    fn run_seen(&self, program: &Path, args: &[&str], all: &BTreeMap<String, String>, file: Option<(&Path, u64)>) -> bool {
        let shown = program.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.say(Kind::Dim, format!("> {shown} {}", args.join(" ")));
        let began = Instant::now();
        let spawned =
            self.command(program, args, all).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
        let mut child = match spawned {
            Ok(c) => c,
            Err(e) => return self.bad(format!("Não abriu: {e}")),
        };
        // SAFETY: the job is this call's own and is closed at its end; a child that cannot be put into it runs on alone.
        let job = unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                std::mem::size_of_val(&limits) as u32,
            );
            AssignProcessToJobObject(job, child.as_raw_handle());
            job
        };
        self.shared.job.store(job as isize, SeqCst);
        if self.shared.stopped.load(SeqCst) {
            self.shared.stop();
        }
        let (out, err) = (child.stdout.take(), child.stderr.take());
        let over = AtomicBool::new(false);
        std::thread::scope(|s| {
            if let Some((file, whole)) = file {
                let over = &over;
                s.spawn(move || {
                    while !over.load(SeqCst) {
                        *lock(&self.shared.progress) = Some((pc::file_size(file), whole));
                        std::thread::sleep(std::time::Duration::from_millis(250));
                    }
                });
            }
            let readers = [out.map(|o| s.spawn(|| self.lines(o))), err.map(|e| s.spawn(|| self.lines(e)))];
            for r in readers.into_iter().flatten() {
                let _ = r.join();
            }
            over.store(true, SeqCst);
        });
        let status = child.wait();
        self.shared.job.store(0, SeqCst);
        // SAFETY: the handle made above, no longer in `shared`.
        unsafe { CloseHandle(job) };
        *lock(&self.shared.progress) = None;
        if self.shared.stopped.load(SeqCst) {
            return self.bad("Parado.");
        }
        let code = status.ok().and_then(|s| s.code()).unwrap_or(-1);
        self.say(Kind::Dim, format!("terminou em {}, código {code}", took(began)));
        code == 0
    }

    fn lines(&self, from: impl Read) {
        let mut from = BufReader::new(from);
        let mut bytes = Vec::new();
        while from.read_until(b'\n', &mut bytes).is_ok_and(|n| n > 0) {
            let text = String::from_utf8_lossy(&bytes);
            let text = text.trim_end();
            if let Some(p) = progress(text) {
                *lock(&self.shared.progress) = Some(p);
            }
            if !text.is_empty() {
                self.say(Kind::Plain, text);
            }
            bytes.clear();
        }
    }
}

/// Where the SDK is asked for (a build for tests may be told another place; what comes is checked all the same).
fn sdk_from() -> String {
    let other = if cfg!(debug_assertions) { std::env::var("WTV_TESTE_SDK").ok() } else { None };
    other.unwrap_or_else(|| SDK_FROM.to_owned())
}

/// Whether all of the SDK that is needed is in `dir`.
fn whole(dir: &Path) -> bool {
    SDK_FILES.iter().all(|f| pc::file_size(&dir.join(f.replace('/', "\\"))) > 0)
}

/// `2000 of 3219, 61 s` is how far `victory warm` is; `...; 3219 to make, 10 processes` how far it has to go.
fn progress(line: &str) -> Option<(u64, u64)> {
    if let Some((before, _)) = line.split_once(" to make,") {
        return Some((0, before.rsplit(' ').next()?.parse().ok().filter(|n| *n > 0)?));
    }
    let (done, rest) = line.split_once(" of ")?;
    Some((done.trim().parse().ok()?, rest.split(',').next()?.parse().ok().filter(|n| *n > 0)?))
}

pub fn took(since: Instant) -> String {
    let s = since.elapsed().as_secs();
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) }
}

/// Whether `path` lies in `root`.
pub fn inside(path: &Path, root: &Path) -> bool {
    let plain = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase() + "\\";
    plain(path).starts_with(&plain(root))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_how_far_the_warm_is() {
        assert_eq!(progress("88598 pipelines known, 12 made before (ab), 0 bad; 3219 to make, 10 processes"), Some((0, 3219)));
        assert_eq!(progress("2000 of 3219, 61 s"), Some((2000, 3219)));
        assert_eq!(progress("1 of those that failed"), None);
        assert_eq!(progress("   Compiling victory"), None);
    }

    #[test]
    fn a_folder_beside_the_project_is_not_in_it() {
        assert!(inside(Path::new(r"C:\a\Repo\cache"), Path::new(r"c:\a\repo")));
        assert!(inside(Path::new(r"C:\a\repo"), Path::new(r"C:\a\repo\")));
        assert!(!inside(Path::new(r"C:\a\repo-cache"), Path::new(r"C:\a\repo")));
    }
}
