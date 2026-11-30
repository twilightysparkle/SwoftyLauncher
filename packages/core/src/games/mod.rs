//! Every game the launcher knows, as a [`GameDef`]: its identity from `swofty_addon::game` and the
//! services it has. A game has a capability when it has the service behind it.

pub mod detect;
pub mod f1_25;
pub mod overcooked_2;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use swofty_addon::game::{GameId, GameInfo, Support};
use swofty_addon::manifest::Kind;

pub use detect::{Detect, Found, Probe};

/// Builds a profile for the game. Methods arrive when the build pipeline is split by game.
pub trait Build: Sync {
    /// Turns the game's registry sugar in an addon folder into manifest operations, right after the manifest loads.
    fn lower_manifest(
        &self,
        _dir: &std::path::Path,
        _m: &mut crate::manifest::AddonManifest,
    ) -> swofty_addon::Result<()> {
        Ok(())
    }
}

/// Places the game's mod loader. F1 25's arrives when its loader placing is split by game.
pub trait Loader: Sync {
    /// The folder of the in-game core the launcher starts the game with, when this launcher has one.
    fn core_dir(&self) -> Option<PathBuf> {
        None
    }
}

/// How a start brings the game up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct How {
    /// Start the game's exe itself, even for a store's copy: the store's overlay isn't in a game it didn't start.
    pub direct: bool,
    /// The store's client may be started when it is closed (`launch.start_store`).
    pub start_store: bool,
}

impl Default for How {
    fn default() -> Self {
        Self {
            direct: false,
            start_store: true,
        }
    }
}

/// What a start reports on its way: lines for the log, and the stage for the launcher's status line.
pub type Note<'a> = &'a mut dyn FnMut(crate::platform::ClientNote);

/// A change on this computer Play makes once, with the player's go-ahead, before it can start a game the way it
/// should.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Setup {
    /// The game's Steam launch option, which has Steam start the game through the launcher so Steam's overlay
    /// works. Steam keeps its settings in memory, so it closes while the option is set and, when `restarts`, opens
    /// again after.
    SteamLaunchOption { restarts: bool },
}

/// A program for the caller to run in its own place: what Steam's launch option turns Steam's launch into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exec {
    pub program: String,
    pub args: Vec<String>,
    /// Variables set on top of the environment the caller has.
    pub env: Vec<(String, String)>,
    /// Where the program's output goes, when it has its own file.
    pub output: Option<PathBuf>,
    /// What the start did, for its log.
    pub notes: Vec<String>,
    /// The copy's folder when the program plays a session no Play follows (one Steam's own Play started), whose
    /// usage the caller reports.
    pub unfollowed: Option<PathBuf>,
}

/// Starts the game. F1 25's arrives when its launching is split by game.
pub trait Launch: Sync {
    /// Starts the copy in `game_dir` with the in-game core and the addons on in `root`'s data folder.
    fn start(&self, _root: &Path, _game_dir: &Path, _how: How, _note: Note<'_>) -> crate::Result<Started> {
        Err(crate::Error::Other(
            "this game is started through its own Play".into(),
        ))
    }

    /// [`Launch::start`], with the core playing the custom level in the folder `level` once the main menu shows.
    fn start_level(
        &self,
        _root: &Path,
        _game_dir: &Path,
        _level: &Path,
        _how: How,
        _note: Note<'_>,
    ) -> crate::Result<Started> {
        Err(crate::Error::Other("this game has no custom levels".into()))
    }

    /// The change [`Launch::start`] needs made first to start the copy in `game_dir` the way it should, when it
    /// needs one; an error when the copy can't start now, such as when it is running already, so nothing is asked
    /// or changed first.
    fn setup(&self, _root: &Path, _game_dir: &Path) -> crate::Result<Option<Setup>> {
        Ok(None)
    }

    /// Makes the change [`Launch::setup`] names.
    fn set_up(&self, _root: &Path, _game_dir: &Path, _note: Note<'_>) -> crate::Result<()> {
        Ok(())
    }

    /// The change Play made for the copy in `game_dir` that is still there and can be taken back.
    fn made_setup(&self, _root: &Path, _game_dir: &Path) -> Option<Setup> {
        None
    }

    /// Takes back the change [`Launch::made_setup`] names; Play makes it again when it needs it.
    fn undo_setup(&self, _root: &Path, _game_dir: &Path, _note: Note<'_>) -> crate::Result<()> {
        Ok(())
    }

    /// What the game's Steam launch option runs when Steam starts the game: Steam's launch `command`
    /// (`%command%`) turned into the game's start with the core, given the environment Steam set (`env`).
    fn wrap_steam(
        &self,
        _root: &Path,
        _command: &[String],
        _env: &dyn Fn(&str) -> Option<String>,
    ) -> crate::Result<Exec> {
        Err(crate::Error::Other(
            "this game has no Steam launch option of its own".into(),
        ))
    }

    /// The session folder of the game running now that this data folder started, when one is.
    fn running_session(&self, _root: &Path) -> Option<PathBuf> {
        None
    }

    /// Takes out of the game folder what sessions of this data folder left there when the launcher or the game
    /// died, once their game isn't running; gives a line for each thing done or left.
    fn tidy(&self, _root: &Path) -> Vec<String> {
        Vec::new()
    }
}

/// The game process a start follows.
#[derive(Debug)]
pub enum Process {
    /// The process the launcher spawned itself.
    Spawned(std::process::Child),
    /// A game its store started, followed by its pid.
    Found(Followed),
}

/// A game process the launcher didn't spawn, followed by its pid and exe file name. On Windows its handle is kept
/// open so its exit code can still be read once it has exited.
#[derive(Debug)]
pub struct Followed {
    pub pid: u32,
    /// The exe file name the game runs as, such as `Overcooked2.exe`.
    pub exe: String,
    probe: Option<crate::platform::process::ExitProbe>,
}

impl Followed {
    pub fn new(pid: u32, exe: &str) -> Self {
        Self {
            pid,
            exe: exe.to_owned(),
            probe: crate::platform::process::ExitProbe::open(pid).ok(),
        }
    }

    pub fn running(&self) -> bool {
        crate::platform::process::running_named(&self.exe).contains(&self.pid)
    }
}

/// How a game the launcher followed ended.
#[derive(Debug)]
pub enum Exit {
    Status(std::process::ExitStatus),
    /// The exit code of a game its store started (Windows).
    Code(u32),
    /// A game its store started is gone; the system keeps no exit code for it.
    Gone,
}

/// The signals a game's process dies of when it crashes.
#[cfg(target_os = "linux")]
const CRASH_SIGNALS: [i32; 5] = [
    libc::SIGSEGV,
    libc::SIGBUS,
    libc::SIGILL,
    libc::SIGFPE,
    libc::SIGABRT,
];

impl Exit {
    fn code(&self) -> Option<i32> {
        match self {
            Self::Status(status) => status.code(),
            Self::Code(code) => Some(*code as i32),
            Self::Gone => None,
        }
    }

    fn crash_signal(&self) -> Option<i32> {
        #[cfg(target_os = "linux")]
        if let Self::Status(status) = self {
            return std::os::unix::process::ExitStatusExt::signal(status)
                .filter(|s| CRASH_SIGNALS.contains(s));
        }
        None
    }

    /// How the session of `game` that ended this way ended: stopped when the player pressed Stop in the launcher
    /// (`stopped`), a quit on exit code 0, a crash on a crash code or a crash signal, else unknown.
    pub fn session_end(&self, game: &str, stopped: bool) -> crate::session::SessionEnd {
        use crate::session::{Ending, SessionEnd};
        let exit_code = self.code();
        let end = |end, crash_code, reason| SessionEnd {
            end,
            exit_code,
            crash_code,
            reason,
        };
        if stopped {
            return end(
                Ending::Stopped,
                None,
                format!("Stop in the launcher closed {game}; {game} {self}"),
            );
        }
        match exit_code {
            Some(0) => end(Ending::Quit, None, format!("{game} exited with code 0")),
            Some(c) if crate::session::crash_code(c as u32) => end(
                Ending::Crash,
                Some(c as u32),
                format!("{game} exited with a crash code ({:#010x})", c as u32),
            ),
            Some(c) => end(Ending::Unknown, None, format!("{game} exited with code {c}")),
            None if self.crash_signal().is_some() => {
                end(Ending::Crash, None, format!("{game} crashed ({self})"))
            }
            None => end(
                Ending::Unknown,
                None,
                format!("{game} {self}, and the session could not read its exit code"),
            ),
        }
    }
}

impl std::fmt::Display for Exit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Status(status) => write!(f, "{status}"),
            Self::Code(code) => write!(f, "exit code {code}"),
            Self::Gone => f.write_str("exited"),
        }
    }
}

/// A game [`Launch::start`] started: the process it follows and the session it plays.
#[derive(Debug)]
pub struct Started {
    pub process: Process,
    /// The session folder: `session.json`, the core's log and status, and the game's own output.
    pub session: PathBuf,
    /// The exe the game runs as, to find its pid when a wrapper started it.
    pub exe: PathBuf,
    /// Files placed in the game folder for this session, taken out again by [`Started::finish`].
    pub placed: Vec<PathBuf>,
    /// The record of [`Started::placed`] kept until they are out, so a later start can finish the job.
    pub record: Option<PathBuf>,
}

impl Started {
    /// The process the start follows: the one it spawned, or the game its store started.
    pub fn pid(&self) -> u32 {
        match &self.process {
            Process::Spawned(child) => child.id(),
            Process::Found(game) => game.pid,
        }
    }

    /// The pid of the game itself: the spawned process, or the one it started that runs [`Started::exe`].
    pub fn game_pid(&self) -> u32 {
        match &self.process {
            Process::Spawned(_) => {
                crate::platform::process::descendant_running(self.pid(), &self.exe).unwrap_or(self.pid())
            }
            Process::Found(game) => game.pid,
        }
    }

    /// How the game ended, once it has; None while it runs.
    pub fn exited(&mut self) -> Option<Exit> {
        match &mut self.process {
            Process::Spawned(child) => child.try_wait().ok().flatten().map(Exit::Status),
            Process::Found(game) if game.running() => None,
            Process::Found(game) => Some(
                game.probe
                    .as_ref()
                    .and_then(|p| p.exit_code())
                    .map_or(Exit::Gone, Exit::Code),
            ),
        }
    }

    /// Waits for the game to end.
    pub fn wait(&mut self) -> std::io::Result<Exit> {
        if let Process::Spawned(child) = &mut self.process {
            return child.wait().map(Exit::Status);
        }
        loop {
            if let Some(exit) = self.exited() {
                return Ok(exit);
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    }

    /// Takes the files placed for this session back out of the game folder, and their record once they are out;
    /// a file that stays (still open on Windows) keeps the record for [`Launch::tidy`].
    pub fn finish(&self) {
        let mut left = false;
        for path in &self.placed {
            if let Err(e) = std::fs::remove_file(path)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                eprintln!(
                    "swofty-core: could not take {} out of the game folder: {e}",
                    path.display()
                );
                left = true;
            }
        }
        if let Some(record) = self.record.as_ref().filter(|_| !left) {
            std::fs::remove_file(record).ok();
        }
    }
}

/// One addon a game's own addon store holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Installed {
    /// The addon as the catalog and the Addon Browser see it.
    pub manifest: crate::manifest::AddonManifest,
    pub dir: PathBuf,
    pub enabled: bool,
    /// The addon's `icon` file, when it names one that is there.
    pub icon: Option<PathBuf>,
    /// It adds content custom levels use, so a level can list it.
    pub level_content: bool,
}

/// An installed addon folder the store can't read, with why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    pub id: String,
    pub reason: String,
}

/// What a game's own addon store holds, addons in name order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Listing {
    pub addons: Vec<Installed>,
    pub unreadable: Vec<Unreadable>,
}

/// The addons of a game that keeps them in its own store under `<data>/games/<id>/`, apart from F1 25's
/// profiles and build.
pub trait Addons: Sync {
    /// The game's folder in the data folder `root`.
    fn dir(&self, root: &Path) -> PathBuf;
    /// The folder the addons are installed in.
    fn addons_dir(&self, root: &Path) -> PathBuf;
    fn list(&self, root: &Path) -> Listing;
    /// Installs every addon the folder, zip or rar at `src` holds; each one installed comes back on.
    fn install(&self, root: &Path, src: &Path) -> Vec<crate::Result<Installed>>;
    fn set_enabled(&self, root: &Path, id: &str, on: bool) -> crate::Result<()>;
    fn uninstall(&self, root: &Path, id: &str) -> crate::Result<()>;
    /// The Addon Browser's catalog for the game.
    fn feed(&self, root: &Path) -> crate::catalog::Feed;
    /// Downloads `v` of `addon` from the catalog, checks it and installs it.
    fn install_listed(
        &self,
        root: &Path,
        addon: &crate::catalog::Addon,
        v: &crate::catalog::Version,
        progress: &dyn Fn(crate::catalog::requires::Event),
    ) -> crate::Result<Vec<crate::manifest::AddonManifest>>;
}

pub struct GameDef {
    pub info: &'static GameInfo,
    pub addon_kinds: &'static [Kind],
    pub online: bool,
    pub time_trial: bool,
    /// Custom levels the launcher lists, shares and plays, made in the game's own editor.
    pub levels: bool,
    pub detect: &'static dyn Detect,
    pub build: Option<&'static dyn Build>,
    pub loader: Option<&'static dyn Loader>,
    pub launch: Option<&'static dyn Launch>,
    /// The game's own addon store; F1 25's addons go through its profiles and build instead.
    pub addons: Option<&'static dyn Addons>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub play: bool,
    pub build: bool,
    pub native_core: bool,
    pub online: bool,
    pub time_trial: bool,
    pub addons: bool,
    pub levels: bool,
}

impl GameDef {
    pub fn caps(&self) -> Capabilities {
        Capabilities {
            play: self.info.support == Support::Full && self.launch.is_some(),
            build: self.build.is_some(),
            native_core: self.loader.is_some(),
            online: self.online,
            time_trial: self.time_trial,
            addons: !self.addon_kinds.is_empty() || self.addons.is_some(),
            levels: self.levels && self.launch.is_some(),
        }
    }

    pub fn accepts_kind(&self, kind: Kind) -> bool {
        self.addon_kinds.contains(&kind)
    }

    pub fn find(&self, probe: &Probe<'_>) -> Vec<Found> {
        self.detect.find(self.info, probe)
    }

    /// The copy Play uses: the one picked in the game switcher while it is still found, else the first one found.
    pub fn play_copy(&self, config: &crate::session::Config) -> Option<Found> {
        let found = self.find(&Probe::here(config));
        detect::play_copy(&found, config.game_copies.get(self.info.id).map(PathBuf::as_path)).cloned()
    }
}

pub static ALL: [&GameDef; 2] = [&f1_25::DEF, &overcooked_2::DEF];

pub fn def(game: GameId) -> &'static GameDef {
    ALL.iter()
        .copied()
        .find(|d| d.info.game == game)
        .expect("every GameId has a GameDef")
}

pub fn by_id(id: &str) -> Option<&'static GameDef> {
    GameId::parse(id).map(def)
}

/// The game the addon in `dir` names in its `swofty.json` `compat.game`, when it is one the launcher knows.
pub fn addon_game(dir: &Path) -> Option<GameId> {
    let text = std::fs::read(dir.join(crate::manifest::MANIFEST_FILE)).ok()?;
    let doc: serde_json::Value = serde_json::from_slice(&text).ok()?;
    GameId::parse(doc.get("compat")?.get("game")?.as_str()?)
}

/// Why the addon in `dir` is not installed for `game`: its `swofty.json` names another game the launcher knows.
pub fn other_game_refusal(dir: &Path, game: GameId) -> Option<String> {
    let made_for = addon_game(dir).filter(|g| *g != game)?;
    let text = std::fs::read(dir.join(crate::manifest::MANIFEST_FILE)).ok()?;
    let doc: serde_json::Value = serde_json::from_slice(&text).ok()?;
    let name = doc
        .get("name")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("this addon");
    Some(format!(
        "{name} is an addon for {}, not {}; pick {} in the bottom left of the launcher to install it",
        made_for.info().name,
        game.info().name,
        made_for.info().name
    ))
}
