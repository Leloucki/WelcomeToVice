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
    pub all: BTreeMap<String, String>,
    pub shaders_done: Vec<String>,
    pub warmed: String,
}

impl Ctx {
    pub fn victory(&self) -> PathBuf {
        self.root.join(r"target\diag\victory.exe")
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
pub enum Step {
    All,
    Check,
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
            Step::Build => self.build(),
            Step::Shaders => self.shaders(),
            Step::Pipelines(mode) => self.pipelines(mode),
            Step::Play => self.play(),
        }
    }

    fn all(&mut self) -> bool {
        if !self.step(Step::Check) || !self.ready() || !self.step(Step::Build) {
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
        let mut fine = true;
        let card = self.ctx.card.clone();
        self.say(Kind::Plain, format!("Placa: {} (driver {})", card.name, card.driver));
        if pc::which("cargo").is_some() {
            self.say(Kind::Good, "Rust instalado.");
        } else {
            self.say(Kind::Bad, "O Rust não está instalado.");
            if self.install("Instalar o Rust agora, pelo winget?", &["install", "--id", "Rustlang.Rustup", "-e"])
                && pc::which("cargo").is_some()
            {
                self.say(Kind::Good, "Rust instalado.");
            } else {
                fine = self.bad("Instale o Rust por https://rustup.rs e abra o launcher de novo.");
            }
        }
        if pc::msvc() {
            self.say(Kind::Good, "Ferramentas de compilação MSVC instaladas.");
        } else {
            self.say(Kind::Bad, "As ferramentas de compilação MSVC não estão instaladas.");
            let parts = "--passive --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended";
            if self.install(
                "Instalar o Visual Studio Build Tools (C++) agora, pelo winget? São alguns GB.",
                &["install", "--id", "Microsoft.VisualStudio.2022.BuildTools", "-e", "--override", parts],
            ) && pc::msvc()
            {
                self.say(Kind::Good, "Ferramentas MSVC instaladas.");
            } else {
                fine = self.bad("Instale o Build Tools com \"Desenvolvimento para desktop com C++\".");
            }
        }
        let (ram, commit) = pc::memory();
        self.say(Kind::Plain, format!("Memória: {ram:.0} GB de RAM, {commit:.0} GB com o arquivo de paginação."));
        if commit < 56.0 {
            self.say(Kind::Warn, "Aumente o arquivo de paginação do Windows: o jogo chega a reservar 40 GB.");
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

    /// winget in a window of its own, once the player said yes.
    fn install(&self, question: &str, args: &[&str]) -> bool {
        let Some(winget) = pc::which("winget") else { return false };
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
        let now = pc::running(&["victory.exe", "cargo.exe", "rustc.exe"]);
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
        match status {
            Ok(s) if s.success() => self.say(Kind::Good, format!("O jogo fechou depois de {}.", took(began))),
            Ok(s) => self.say(
                Kind::Warn,
                format!("O jogo fechou com código {}. Veja crashes.log, na pasta dos saves.", s.code().unwrap_or(-1)),
            ),
            Err(e) => return self.bad(format!("O jogo não abriu: {e}")),
        }
        if pc::running(&["victory.exe"]).is_empty()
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
        std::thread::scope(|s| {
            if let Some(out) = out {
                s.spawn(|| self.lines(out));
            }
            if let Some(err) = err {
                s.spawn(|| self.lines(err));
            }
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
