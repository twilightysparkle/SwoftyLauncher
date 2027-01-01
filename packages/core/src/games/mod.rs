//! Every game the launcher knows, as a [`GameDef`]: its identity from `swofty_addon::game` and the
//! services it has. A game has a capability when it has the service behind it.

pub mod core_dir;
mod core_options;
pub mod detect;
pub mod f1_25;
pub mod f1_manager_24;
pub mod heroic;
pub mod overcooked_2;
pub mod store;
pub mod uninstall;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use swofty_addon::game::{GameId, GameInfo, Support};
use swofty_addon::manifest::Kind;

pub use core_options::{CoreOption, State as CoreOptionState};
pub use detect::{Detect, Found, Probe};

/// Whether `name`, a file name or a path with `/`, is the `._` AppleDouble file macOS leaves beside a file it
/// copies. It holds none of that file, and the launcher leaves it where it is.
pub fn is_apple_double(name: &str) -> bool {
    name.rsplit('/').next().is_some_and(|file| file.starts_with("._"))
}

/// An addon's car body bindings that are not what the game needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarBindings {
    pub addon: String,
    /// The cars with a binding that has no `body` slot: a car of theirs can stay unready for good.
    pub cars: Vec<String>,
    /// How many bindings could not be read.
    pub unread: usize,
}

/// A texture of an addon's file whose data does not match its header.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ShortTexture {
    pub addon: String,
    /// The file that holds it, inside one of the addon's folders.
    pub file: String,
    pub texture: String,
    pub have: u64,
    pub need: u64,
    pub fault: TextureFault,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextureFault {
    /// The archive holds fewer bytes than the header needs, so the game cannot create the texture.
    Short,
    /// The texture is whole, but its stream descriptor or mip file describes less than the header asks for, as
    /// injecting tools leave it. The game may well draw it.
    StaleStream,
}

impl ShortTexture {
    /// The file and the texture, without the folders of the texture's path.
    pub fn place(&self) -> String {
        let texture = self.texture.rsplit('/').next().unwrap_or(&self.texture);
        format!("{texture} in {}", self.file)
    }
}

/// Builds a profile for the game. Methods arrive when the build pipeline is split by game.
pub trait Build: Sync {
    /// Link the game's settings rows to the option indices in the native session document.
    fn link_option_pages(&self, _session: &mut crate::addons::settings::SessionSettings) {}

    /// Turns the game's registry sugar in an addon folder into manifest operations, right after the manifest loads.
    fn lower_manifest(
        &self,
        _dir: &std::path::Path,
        _m: &mut crate::manifest::AddonManifest,
    ) -> swofty_addon::Result<()> {
        Ok(())
    }

    /// The section of a report's summary on the teams the last session left on a standard car, empty when there
    /// are none.
    fn stock_car_summary(&self, _root: &Path) -> String {
        String::new()
    }

    /// Builds what Play places for the copy in `game_dir` with the addons on in `root`, in the data folder, without
    /// changing the copy or starting the game; gives a line for each thing built or left out.
    fn build(&self, _root: &Path, _game_dir: &Path) -> crate::Result<Vec<String>> {
        Err(crate::Error::Other(
            "this game builds through its profiles".into(),
        ))
    }

    /// What a switch in the launcher's environment changes in every build. Players of a room whose builds differ
    /// in it can load different data, so it counts in the core's print.
    fn switched(&self) -> Option<&'static str> {
        None
    }

    /// The textures of the files of `addons` whose data does not match their headers. Reads the files not
    /// read before, which can take minutes: nothing may wait for it.
    fn short_textures(
        &self,
        _store: &crate::store::Store,
        _profile: &str,
        _addons: &[String],
    ) -> Vec<ShortTexture> {
        Vec::new()
    }

    /// Those of [`Build::short_textures`] already found, without reading the files.
    fn known_short_textures(
        &self,
        _store: &crate::store::Store,
        _profile: &str,
        _addons: &[String],
    ) -> Vec<ShortTexture> {
        Vec::new()
    }

    /// The car body bindings of `addons` to warn about, among the files [`Build::short_textures`] has read.
    fn known_car_bindings(&self, _store: &crate::store::Store, _addons: &[String]) -> Vec<CarBindings> {
        Vec::new()
    }

    /// The sound files of the copy in `game_dir` too damaged to load.
    fn damaged_sound_files(&self, _game_dir: &Path) -> Vec<String> {
        Vec::new()
    }

    /// Takes out of `files` the sound files that the addons of `profile` supply in their place.
    fn drop_supplied_sound_files(
        &self,
        _files: &mut Vec<String>,
        _store: &crate::store::Store,
        _profile: &str,
    ) {
    }

    /// The damaged sound files of the copy in `game_dir` that no addon of `profile` supplies.
    fn unsupplied_sound_files(
        &self,
        game_dir: &Path,
        store: &crate::store::Store,
        profile: &str,
    ) -> Vec<String> {
        let mut files = self.damaged_sound_files(game_dir);
        self.drop_supplied_sound_files(&mut files, store, profile);
        files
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
    /// The addon files Play keeps between sessions (`files` of them) where the game loads mods from, so a start
    /// from the game's store has the addons too: in the game folder, or, `outside`, in the game's own folder of
    /// the player's app data. Taking them out is a restore; the next Play or addon change puts them back.
    KeptFiles { files: usize, outside: bool },
}

/// A career that Play with the addons on now would leave with a weekend that can't load: its race is in a track slot
/// that only an addon fills, and no addon on fills it. The launcher asks the player before it starts the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CareerAtRisk {
    /// The career's manager and save, such as `Alex Smith (save1)`.
    pub career: String,
    pub save: PathBuf,
    /// The track slot, by key.
    pub slot: String,
    /// The track it races there, as the installed addon that has it names it.
    pub track: Option<String>,
    /// That addon, which is off, by id and name.
    pub addon: Option<(String, String)>,
    /// The round of this season it races there next; none when only the seasons to come do.
    pub round: Option<i64>,
    /// The game's date of that round, `YYYY-MM-DD`.
    pub date: Option<String>,
    /// Its races there that haven't finished, by the game's race id: what a swap back to a stock track changes.
    pub races: Vec<i64>,
    /// The stock track [`Launch::put_back`] puts on that round, by name; none when no round of this season can change.
    pub back: Option<String>,
}

/// A track an old career's rounds can move to, by the id the track's addon has now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotChoice {
    pub to: i64,
    pub name: String,
    /// Its addon is on, so a career can play it.
    pub on: bool,
}

/// A career with rounds in a track slot a track addon of the old kind used (Sochi 16, Paul Ricard 8), where the addon now
/// has an id of its own. Play moves it after a backup; with more than one `choices` the player says which track those
/// rounds were, once per career, and [`Launch::migrate_careers`] takes the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CareerMigration {
    /// The career's id, which the answer names: its saves (autosave and save1 alike) share it.
    pub key: String,
    /// The manager's name.
    pub career: String,
    pub saves: Vec<PathBuf>,
    pub slot: i64,
    /// The stock track the slot is, such as "Paul Ricard".
    pub slot_name: String,
    /// The unfinished and finished rounds of those saves at the slot, by the game's race id.
    pub races: Vec<i64>,
    pub choices: Vec<SlotChoice>,
}

impl CareerAtRisk {
    /// The line for the log about this career.
    pub fn line(&self) -> String {
        f1_manager_24::tracks::careers::line(self)
    }
}

impl CareerMigration {
    /// The line for the log when the player is asked which track the rounds were.
    pub fn asking_line(&self) -> String {
        format!(
            "asking which track {}'s {} rounds were",
            self.career, self.slot_name
        )
    }

    /// More than one installed addon that is on had the slot: the player is asked.
    pub fn ask(&self) -> bool {
        self.choices.iter().filter(|c| c.on).count() > 1
    }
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

    /// The careers Play with the addons on in `root` now would leave with a weekend that can't load; the launcher
    /// asks about them before it starts the game.
    fn careers_at_risk(&self, _root: &Path) -> Vec<CareerAtRisk> {
        Vec::new()
    }

    /// How many career saves name tracks only the launcher's files give the game, so it crashes loading one without
    /// them. A save that can't be read isn't counted.
    fn careers_needing_files(&self, _root: &Path, _game_dir: Option<&Path>) -> usize {
        0
    }

    /// How many career saves [`Launch::careers_needing_files`] couldn't read; none when the saves folder itself
    /// couldn't be read.
    fn careers_unread(&self, _root: &Path, _game_dir: Option<&Path>) -> Option<usize> {
        Some(0)
    }

    /// How many of those careers Play would strand, starting the copy in `game_dir` without the launcher's files.
    fn stranded_careers(&self, _root: &Path, _game_dir: &Path) -> Vec<String> {
        Vec::new()
    }

    /// Old copies of the launcher's own files in the game folder of `game_dir`, which the game loads over the current
    /// ones; the launcher asks about them before it starts the game.
    fn old_copies(&self, _root: &Path, _game_dir: &Path) -> Vec<PathBuf> {
        Vec::new()
    }

    /// Moves every one of [`Launch::old_copies`] out of the game folder, or none, and gives where they went.
    fn move_old_copies(&self, _root: &Path, _game_dir: &Path) -> crate::Result<Option<PathBuf>> {
        Ok(None)
    }

    /// The newest career save of the copy in `game_dir` when it names tracks this copy can't load, which crashes the game at start; the F1 Manager page offers to move it aside.
    fn career_unloadable(&self, _root: &Path, _game_dir: &Path) -> Option<UnloadableCareer> {
        None
    }

    /// While the game runs: the newest career's look when the one the game mounted at launch is not its, so the
    /// game has to restart to show it.
    fn stale_look(&self, _root: &Path, _game_dir: &Path) -> Option<StaleLook> {
        None
    }

    /// A line about a mod installed in the copy in `game_dir` that makes the game's native core turn every capability
    /// off, crash protection included; none when there is none.
    fn mod_conflict(&self, _game_dir: &Path) -> Option<String> {
        None
    }

    /// A warning about a mod in the copy in `game_dir` that can clash with the addons on in `root`, which the page
    /// shows and Play logs; none when there is none. Unlike [`Launch::mod_conflict`] nothing is moved aside.
    fn mod_warning(&self, _root: &Path, _game_dir: &Path) -> Option<String> {
        None
    }

    /// Moves that mod into the launcher's backups, where it can be put back; says where it went.
    fn move_mod_aside(&self, _root: &Path, _game_dir: &Path) -> crate::Result<String> {
        Err(crate::Error::Other("this game has no mod to move".into()))
    }

    /// How many mods moved aside by [`Launch::move_mod_aside`] can still be put back.
    fn mod_asides(&self, _root: &Path) -> usize {
        0
    }

    /// Puts every mod moved aside back where it came from; says what it did.
    fn restore_mod_aside(&self, _root: &Path) -> crate::Result<String> {
        Err(crate::Error::Other("this game has no mod to put back".into()))
    }

    /// The installed addons whose tracks the copy in `game_dir` can't take, which need the Steam copy.
    fn needs_steam_copy(&self, _root: &Path, _game_dir: &Path) -> Vec<String> {
        Vec::new()
    }

    /// Whether the copy in `game_dir` can't take a track with an id of its own.
    fn own_ids_unavailable(&self, _game_dir: &Path) -> bool {
        false
    }

    /// A line for Settings when the launcher places no native files in the copy in `game_dir`, saying why.
    fn native_note(&self, _game_dir: &Path) -> Option<String> {
        None
    }

    /// Moves the career save `save` into the launcher's backups and out of the saves folder, saying where it went.
    fn move_career_aside(&self, _root: &Path, _save: &Path) -> crate::Result<AsideCareer> {
        Err(crate::Error::Other("this game has no careers to move".into()))
    }

    /// The careers moved aside that can still be put back, newest first.
    fn careers_aside(&self, _root: &Path) -> Vec<AsideCareer> {
        Vec::new()
    }

    /// Puts a career moved aside back in the saves folder.
    fn restore_career_aside(&self, _root: &Path, _aside: &AsideCareer) -> crate::Result<String> {
        Err(crate::Error::Other("this game has no careers to move".into()))
    }

    /// Before Play starts the game: repairs the newest save if it is a season career stuck at its first tutorial
    /// dialog, after a backup, and says what it did.
    fn fix_stuck_career(&self, _root: &Path, _game_dir: &Path) -> CareerFix {
        CareerFix::default()
    }

    /// [`Launch::fix_stuck_career`] again after a room's session start, for the career it put into a slot.
    fn fix_placed_career(&self, _root: &Path, _game_dir: &Path) -> CareerFix {
        CareerFix::default()
    }

    /// The careers with rounds in a free stock slot that an addon on now has at an id of its own.
    fn careers_to_migrate(&self, _root: &Path) -> Vec<CareerMigration> {
        Vec::new()
    }

    /// Moves those careers' rounds and records to the new ids, backing each save up first: the careers with one choice
    /// (that addon on), and the others as `answers` (career key, slot, id) settles them. Gives a line for each.
    fn migrate_careers(&self, _root: &Path, _answers: &[(String, i64, i64)]) -> crate::Result<Vec<String>> {
        Ok(Vec::new())
    }

    /// Puts [`CareerAtRisk::back`] on the rounds of this season `risk` races on a track that is off, in its save; the
    /// save it replaces is kept in the backups.
    fn put_back(&self, _root: &Path, _risk: &CareerAtRisk) -> crate::Result<()> {
        Err(crate::Error::Other("this game has no careers to change".into()))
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
    /// died, once their game isn't running, or, for a game whose Play keeps the addons in its folder, brings the
    /// folder in line with the addons on; gives a line for each thing done or left.
    fn tidy(&self, _root: &Path) -> Vec<String> {
        Vec::new()
    }

    /// [`Launch::tidy`] while addons are still being installed: a game whose addon files take long to rebuild
    /// leaves that for later.
    fn tidy_without_rebuild(&self, root: &Path) -> Vec<String> {
        self.tidy(root)
    }

    /// Whether a change to the addons is waiting for the game to close before [`Launch::tidy`] brings the game's files
    /// in line with it.
    fn waits_for_exit(&self, _root: &Path) -> bool {
        false
    }

    /// The game a Play pressed at `since` gave up waiting for that started after all, to follow as if
    /// [`Launch::start`] had found it.
    fn follow(&self, _root: &Path, _game_dir: &Path, _since: std::time::SystemTime) -> Option<Started> {
        None
    }

    /// Takes every file Play keeps in the game folder between sessions back out, for a game whose Play keeps them
    /// there; they go back in at the next Play. Gives a line for each thing done or left.
    fn restore(&self, _root: &Path) -> crate::Result<Vec<String>> {
        Err(crate::Error::Other(
            "this game's Play takes its files back out when the game closes".into(),
        ))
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
    relaunch: Option<Relaunch>,
    /// The game folder a restarted process must run from to keep the session going, when known.
    under: Option<PathBuf>,
}

/// A game its store may start again after it exits (the Epic Games Launcher does for a game started without its
/// sign-in): followed by its exe name, so a new process of the game keeps the session going, and for `grace` after
/// the last one is gone.
#[derive(Debug)]
pub struct Relaunch {
    pub grace: std::time::Duration,
    /// Called with what is left of the grace while no process of the game runs.
    pub gap: fn(std::time::Duration),
    seen: std::sync::Mutex<std::time::Instant>,
}

impl Relaunch {
    pub fn new(grace: std::time::Duration, gap: fn(std::time::Duration)) -> Self {
        Self {
            grace,
            gap,
            seen: std::sync::Mutex::new(std::time::Instant::now()),
        }
    }

    fn seen(&self, now: std::time::Instant, alive: bool) -> bool {
        let mut seen = self
            .seen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if alive {
            *seen = now;
            return true;
        }
        let gone = now.saturating_duration_since(*seen);
        match self.grace.checked_sub(gone) {
            Some(left) if !left.is_zero() => {
                (self.gap)(left);
                true
            }
            _ => false,
        }
    }
}

impl Followed {
    pub fn new(pid: u32, exe: &str) -> Self {
        Self {
            pid,
            exe: exe.to_owned(),
            probe: crate::platform::process::ExitProbe::open(pid).ok(),
            relaunch: None,
            under: None,
        }
    }

    /// Counts only processes of the exe that run from `dir` when judging a relaunch.
    pub fn within(mut self, dir: &Path) -> Self {
        self.under = Some(dir.to_path_buf());
        self
    }

    pub fn relaunching(mut self, relaunch: Relaunch) -> Self {
        self.relaunch = Some(relaunch);
        self
    }

    pub fn running(&self) -> bool {
        let mut listed = crate::platform::process::running_named(&self.exe);
        if let (Some(dir), Some(_)) = (&self.under, &self.relaunch) {
            listed.retain(|pid| {
                *pid == self.pid
                    || crate::platform::process::command_line(*pid).is_none_or(|line| runs_from(&line, dir))
            });
        }
        self.running_among(&listed, std::time::Instant::now())
    }

    /// Whether the game still runs given the pids of every process named like it, listed at `now`.
    pub fn running_among(&self, listed: &[u32], now: std::time::Instant) -> bool {
        match &self.relaunch {
            None => listed.contains(&self.pid),
            Some(r) => r.seen(now, !listed.is_empty()),
        }
    }
}

/// Whether the command line `line` runs a program from inside `dir`, with either slash in any case.
pub fn runs_from(line: &str, dir: &Path) -> bool {
    let norm = |t: &str| t.replace('\\', "/").to_ascii_lowercase();
    let dir = norm(&dir.to_string_lossy());
    let dir = dir.trim_end_matches('/');
    !dir.is_empty() && norm(line).contains(dir)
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
            fault: None,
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
    /// What the start keeps up while the game runs, such as F1 Manager 2024's options bridge; it stops with the start.
    pub serving: Option<Serving>,
}

/// Something a start keeps up while its game runs, stopped when dropped.
pub struct Serving {
    _kept: Box<dyn std::any::Any + Send>,
}

impl Serving {
    pub fn new(kept: impl std::any::Any + Send) -> Self {
        Self {
            _kept: Box::new(kept),
        }
    }
}

impl std::fmt::Debug for Serving {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Serving")
    }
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
    /// Why it isn't ready to play, though it is whole ([`store::Shelved::not_ready`]).
    pub not_ready: Vec<NotReady>,
    /// The native capabilities it asks for (F1 Manager 2024's Swofty Std native), shown like a permission.
    pub native: Vec<String>,
    /// What importing it left the player to know ([`store::Shelved::notes`]).
    pub notes: Vec<String>,
}

/// The warning for `careers` career saves that need the launcher's files, as the launcher's dialogs word it in
/// English.
pub fn needs_files_warning(careers: usize) -> String {
    match careers {
        1 => "1 career save uses add-on tracks and will crash the game without Swofty's files.".to_owned(),
        n => format!("{n} career saves use add-on tracks and will crash the game without Swofty's files."),
    }
}

/// A look the running game has to restart for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaleLook {
    /// The newest career's type, by name.
    pub career: String,
    /// The career was made with Create a Team, and the game loaded cars for one that wasn't.
    pub own_team: bool,
}

/// A career save naming tracks the copy can't load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnloadableCareer {
    pub save: PathBuf,
    pub career: String,
    /// The tracks, each as `Name (id)`.
    pub tracks: Vec<String>,
    /// The copy can't take tracks of an id of their own, so an addon's tracks need the Steam copy.
    pub needs_steam: bool,
    /// Whether an installed community multiplayer mod blocks this save's native track slots.
    pub blocked_by_community_mod: bool,
}

/// What [`Launch::fix_stuck_career`] did: `repaired`, `tutorial` and `warning` are for the player, `log` lines only
/// for the launcher's log.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CareerFix {
    pub repaired: Option<String>,
    pub tutorial: Option<String>,
    pub warning: Option<String>,
    pub log: Vec<String>,
}

/// A career save moved into the launcher's backups, which can be put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsideCareer {
    pub backup: PathBuf,
    pub original: PathBuf,
    pub career: String,
}

/// Why the Library shows an installed addon as not ready to play.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotReady {
    /// Its track takes the place of the game's own track in this slot (by key) in every career.
    StockTrack(String),
    /// Its track has this id of its own, past the game's tracks, which this launcher doesn't add to the game yet.
    NewTrackId(u32),
    /// A pak file set it holds can't be read or loaded any more, with why.
    Pak(String),
    /// It ships a DLL for the game, which this launcher doesn't load yet.
    NativePlugin,
}

/// An installed addon folder the store can't read, with why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    pub id: String,
    pub reason: String,
}

/// A save whose career type comes from an addon that is off or not installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CareerWarning {
    /// The save's name.
    pub save: String,
    /// The career type's name, such as `2021 Season`.
    pub career: String,
    pub addon: String,
    /// What the Library calls the addon; its id when it isn't installed.
    pub addon_name: String,
    pub installed: bool,
}

/// A career type an installed addon adds, with the saves of that type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddonCareer {
    /// `<addon id>/<key>`.
    pub id: String,
    pub name: String,
    pub year: Option<i64>,
    pub saves: Vec<String>,
}

/// The career types of a game's saves and addons.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Careers {
    pub warnings: Vec<CareerWarning>,
    /// The saves folder couldn't be read, so no warnings says nothing about the saves.
    pub unread: bool,
    /// The career types each installed addon adds, by addon id.
    pub of_addon: std::collections::BTreeMap<String, Vec<AddonCareer>>,
}

/// What a game's own addon store holds, addons in name order, and the conflicts between them its last build found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Listing {
    pub addons: Vec<Installed>,
    pub unreadable: Vec<Unreadable>,
    pub conflicts: Vec<Conflict>,
}

/// A target that several addons claim and only one can have, as a build resolved it: one `track` per slot, one
/// `ui.element` replacer per element, one file per path. The addons that lose show it on their pages, where the
/// player can pick the one that wins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflict {
    pub registry: String,
    /// What the addons claim in the registry: a slot, an element, a path.
    pub target: String,
    /// The addons that claim it, in load order.
    pub addons: Vec<String>,
    /// The addon that has it.
    pub winner: String,
    pub by: Won,
}

/// Why the winner of a [`Conflict`] has the target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Won {
    /// The player picked it.
    Pick,
    /// Its record has the higher `priority`.
    Priority,
    /// It loads later.
    LoadOrder,
}

impl Conflict {
    /// The name the player's pick for it is kept under: `<registry>/<target>`.
    pub fn key(&self) -> String {
        format!("{}/{}", self.registry, self.target)
    }

    /// Whether `addon` claims the target and another addon has it.
    pub fn lost_by(&self, addon: &str) -> bool {
        self.winner != addon && self.addons.iter().any(|a| a == addon)
    }
}

/// The addons of a game that keeps them in its own store under `<data>/games/<id>/`, apart from F1 25's
/// profiles and build.
pub trait Addons: Sync {
    /// The game's folder in the data folder `root`.
    fn dir(&self, root: &Path) -> PathBuf;
    /// Whether the running game reads the installed addons from their folders here (its assemblies and the files
    /// they load), so an update has to wait for it to close. A game Play gives copies of the addons' files to
    /// keeps playing those while the store changes.
    fn loads_in_place(&self) -> bool {
        false
    }
    /// The folder the addons are installed in.
    fn addons_dir(&self, root: &Path) -> PathBuf;
    /// The home launcher addons run against, for a game that has them.
    fn home(&self, _root: &Path) -> Option<std::sync::Arc<dyn crate::addons::home::Home>> {
        None
    }
    fn list(&self, root: &Path) -> Listing;
    /// Installs every addon the folder, zip or rar at `src` holds; each one installed comes back on.
    fn install(&self, root: &Path, src: &Path) -> Vec<crate::Result<Installed>>;
    /// Installs everything a drop holds: [`Addons::install`] for each path, with loose files that belong together
    /// made into one addon.
    fn install_many(&self, root: &Path, srcs: &[PathBuf]) -> Vec<crate::Result<Installed>> {
        srcs.iter().flat_map(|s| self.install(root, s)).collect()
    }
    fn set_enabled(&self, root: &Path, id: &str, on: bool) -> crate::Result<()>;
    fn uninstall(&self, root: &Path, id: &str) -> crate::Result<()>;

    /// The vanilla profile, then the game's own addon profiles by name.
    fn profile_names(&self, root: &Path) -> crate::Result<Vec<String>>;
    fn active_profile(&self, root: &Path) -> String;
    /// The profile `name`: its addons in load order, on or off, and their option values.
    fn profile(&self, root: &Path, name: &str) -> crate::Result<crate::profile::Profile>;
    /// Writes the active profile's load order and the addons it has on.
    fn save_profile(&self, root: &Path, p: &crate::profile::Profile) -> crate::Result<()>;
    /// Writes all of the profile `p`, active or not, its option values included.
    fn replace_profile(&self, root: &Path, p: &crate::profile::Profile) -> crate::Result<()>;
    /// Makes `to` the active profile; the game's files follow at the next apply.
    fn switch_profile(&self, root: &Path, to: &str) -> crate::Result<()>;
    /// Makes the profile `name`, a copy of `from` or with no addon on.
    fn create_profile(&self, root: &Path, name: &str, from: Option<&str>) -> crate::Result<()>;
    fn rename_profile(&self, root: &Path, from: &str, to: &str) -> crate::Result<()>;
    fn plan_profile_deletion(&self, root: &Path, name: &str) -> crate::Result<crate::store::ProfileDeletion>;
    fn delete_profile(&self, root: &Path, name: &str) -> crate::Result<crate::store::ProfileDeletion>;
    /// The Library's folders for the game's addons.
    fn folders(&self, root: &Path) -> crate::profile::folders::Folders;
    fn save_folders(&self, root: &Path, folders: &crate::profile::folders::Folders) -> crate::Result<()>;
    /// The Addon Browser's catalog for the game.
    fn feed(&self, root: &Path) -> crate::catalog::Feed;
    /// Downloads `v` of `addon` from the catalog, checks it and installs it. A new addon comes on; an update
    /// leaves it on or off, and where it is in the load order, as it was.
    fn install_listed(
        &self,
        root: &Path,
        addon: &crate::catalog::Addon,
        v: &crate::catalog::Version,
        progress: &dyn Fn(crate::catalog::requires::Event),
    ) -> crate::Result<Vec<crate::manifest::AddonManifest>>;

    /// Gives the conflict kept under `key` ([`Conflict::key`]) to `addon` from the next build on, or, with `None`,
    /// leaves it to the build's own rule again.
    fn pick(&self, _root: &Path, _key: &str, _addon: Option<&str>) -> crate::Result<()> {
        Err(crate::Error::Other(
            "this game's addons have no conflicts to pick in".into(),
        ))
    }

    /// The options of the game's own core with the values the next build uses, which the launcher lists in the
    /// game's Swofty card.
    fn core_options(&self, _root: &Path) -> Vec<CoreOption> {
        Vec::new()
    }

    /// Why Play would refuse the game's next build, such as the core missing a folder it needs, which the launcher
    /// shows on the game's Swofty card.
    fn core_problems(&self, _root: &Path) -> Vec<String> {
        Vec::new()
    }

    /// The career types of the game's saves and addons, which the Library warns about and lists on the addon's page.
    fn careers(&self, _root: &Path, _game_dir: Option<&Path>) -> Careers {
        Careers::default()
    }

    /// Sets one of the core's options from the next build on.
    fn set_core_option(&self, _root: &Path, id: &str, _value: serde_json::Value) -> crate::Result<()> {
        Err(crate::Error::Other(format!(
            "this game's core has no option {id}"
        )))
    }

    /// The options of the installed addon `id` with the values the next build uses, which the launcher lists under
    /// its row; none for an addon without options or a game whose addons have none.
    fn addon_options(&self, _root: &Path, _id: &str) -> Vec<CoreOption> {
        Vec::new()
    }

    /// Sets the option `key` of the addon `id` from the next build on.
    fn set_addon_option(
        &self,
        _root: &Path,
        id: &str,
        key: &str,
        _value: serde_json::Value,
    ) -> crate::Result<()> {
        Err(crate::Error::Other(format!("{id} has no option {key}")))
    }
}

/// What Discover offers for a game's addons: the categories its addons can have, the platforms they are tested on,
/// and whether any of them runs code. A game with no categories has a flat list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Discover {
    pub categories: &'static [crate::manifest::Category],
    pub platforms: &'static [crate::manifest::Platform],
    pub code: bool,
}

impl Discover {
    pub const NONE: Discover = Discover {
        categories: &[],
        platforms: &[],
        code: false,
    };
}

pub struct GameDef {
    pub info: &'static GameInfo,
    pub addon_kinds: &'static [Kind],
    pub discover: Discover,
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
        self.play_copy_in(&Probe::here(config))
    }

    pub fn play_copy_in(&self, probe: &Probe<'_>) -> Option<Found> {
        let found = self.find(probe);
        detect::play_copy(
            self.info,
            &found,
            probe.config.game_copies.get(self.info.id).map(PathBuf::as_path),
        )
        .cloned()
    }
}

pub static ALL: [&GameDef; 3] = [&f1_25::DEF, &overcooked_2::DEF, &f1_manager_24::DEF];

/// Puts back the add-on and level folders a game's own store was replacing when the launcher closed, then
/// deletes what installs cut short left behind.
pub fn recover_interrupted_installs(root: &Path) -> Vec<String> {
    let shelves = ALL.iter().filter_map(|d| d.addons);
    let levels = overcooked_2::levels::Store::new(root).dir_of(overcooked_2::levels::Origin::Downloaded);
    let parents: Vec<PathBuf> = shelves
        .clone()
        .map(|s| s.addons_dir(root))
        .chain([levels])
        .collect();
    let mut notes: Vec<String> = ALL
        .iter()
        .filter_map(|d| Some((d.info.id, d.addons?.addons_dir(root))))
        .flat_map(|(game, addons)| {
            crate::store::replaced::settle(root, game, &addons, crate::time::now_secs())
        })
        .collect();
    notes.extend(parents.iter().flat_map(|d| store::folders::recover(d)));
    let downloads = shelves.map(|s| s.dir(root).join(store::DOWNLOADS_DIR));
    notes.extend(
        parents
            .into_iter()
            .chain(downloads)
            .flat_map(|d| store::folders::sweep(&d)),
    );
    notes
}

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
