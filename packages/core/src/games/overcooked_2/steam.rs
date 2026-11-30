//! Starting Overcooked 2 through Steam, so Steam's overlay works in the game, and with it Invite Friends: Steam
//! only gives its overlay to a game it starts itself.
//!
//! On Windows, Play asks Steam for `-applaunch 728880` with the core's settings as the game's arguments
//! ([`launch::core_launch`]): Doorstop's `--doorstop-*`, `-logFile` and [`launch::SESSION_ARG`] naming the session
//! file. On Linux, Steam can't give one launch an environment of its own, so Overcooked 2's Steam launch option
//! runs the launcher's CLI around the game, through [`GUARD`]: `"<cli>" --game overcooked_2 run -- %command%`.
//! Play leaves the session it wrote in [`PENDING_FILE`] and asks Steam to start the game; the CLI that Steam runs
//! takes it, puts in what the core needs and becomes the game ([`wrap`]). Steam's own Play runs the CLI too, which
//! then writes a session of its own, so the game Steam's library starts loads the addons that are on as well.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

use super::addons::Store;
use super::core_dir::{self, CoreDir};
use super::launch::{self, Build, LINUX_EXE, Os, WINDOWS_EXE};
use super::{placed, session};
use crate::game_folder::copies::same_dir;
use crate::games::{Exec, Followed, How, Note, Process, Setup, Started};
use crate::platform::ClientNote;
use crate::platform::steam::{self, GameInstall, LaunchOptionsChange, client};
use crate::{Error, Result};

pub const APP_ID: u32 = 728_880;
/// The launch Play left for Steam's launch option, in the game's data folder.
pub const PENDING_FILE: &str = "steam-launch.json";
/// How long Play waits for the game Steam starts.
pub const FIND_TIMEOUT: Duration = Duration::from_secs(90);
/// How long a launch Play left waits for Steam to run the launch option: as long as Play waits, so a launch Play
/// gave up on is never played by a later start from Steam's library.
pub const PENDING_LIFE: Duration = FIND_TIMEOUT;
/// What the launch option did last, in the game's data folder and in the session it played.
pub const LOG_FILE: &str = "steam-launch.log";
/// Why the launch option started the game without the core, in the session Play left.
pub const ERROR_FILE: &str = "steam-launch-error.txt";
pub const COMMAND: &str = "%command%";
/// The 32-bit Linux build, which Steam has a launch for too; Doorstop's Linux library is 64-bit only.
const LINUX_EXE_32: &str = "Overcooked2.x86";
/// A game found by its start time alone must have started this close to the request or after it.
const START_SLACK: Duration = Duration::from_secs(2);

/// The Steam install of Overcooked 2 when the copy in `game_dir` is Steam's.
pub fn steam_copy(game_dir: &Path) -> Option<GameInstall> {
    steam_copy_in(game_dir, &steam::steam_roots())
}

pub fn steam_copy_in(game_dir: &Path, roots: &[PathBuf]) -> Option<GameInstall> {
    roots
        .iter()
        .filter_map(|r| steam::find_app_in(r, APP_ID))
        .find(|g| same_dir(&g.dir, game_dir))
}

/// The `sh` script Overcooked 2's launch option runs the CLI with: the CLI when it is there, else Steam's command
/// as Steam gave it, after the `--`, so Steam's Play still starts the game once the launcher's folder has moved or
/// gone.
pub const GUARD: &str =
    r#"[ -x "$0" ] && exec "$0" "$@"; while [ "$1" != -- ]; do shift; done; shift; exec "$@""#;

/// The launcher's part of Overcooked 2's Steam launch option, which goes before Steam's `%command%`: the CLI, and
/// the data folder when it isn't the default one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wrapper {
    pub cli: PathBuf,
    pub data_dir: Option<PathBuf>,
}

impl Wrapper {
    /// The wrapper for the launcher that runs the CLI `cli` with the data folder `root`.
    pub fn new(cli: &Path, root: &Path) -> Self {
        Self::with_default(cli, root, &crate::data::paths::platform_data_dir())
    }

    pub fn with_default(cli: &Path, root: &Path, default: &Path) -> Self {
        let abs = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
        let root = abs(root);
        Self {
            cli: abs(cli),
            data_dir: (root != abs(default)).then_some(root),
        }
    }

    /// `/bin/sh -c '<GUARD>' "<cli>" [--data-dir "<data>"] --game overcooked_2 run --`.
    pub fn prefix(&self) -> String {
        let mut out = format!(
            "/bin/sh -c '{GUARD}' {}",
            sh_quote(&self.cli.display().to_string())
        );
        if let Some(data) = &self.data_dir {
            out += &format!(" --data-dir {}", sh_quote(&data.display().to_string()));
        }
        out + &format!(" --game {} run --", super::DEF.info.id)
    }

    /// The launch option for a player who has none of their own.
    pub fn text(&self) -> String {
        format!("{} {COMMAND}", self.prefix())
    }

    fn is(&self, found: &WrapperAt) -> bool {
        found.guarded
            && found.cli == self.cli.display().to_string()
            && found.data_dir.as_deref().map(PathBuf::from) == self.data_dir
    }
}

/// `text` in double quotes for `sh`, which Steam runs launch options with.
fn sh_quote(text: &str) -> String {
    let mut out = String::from('"');
    for c in text.chars() {
        if matches!(c, '"' | '\\' | '$' | '`') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// The characters `sh` ends a word at outside quotes besides spaces: `;`, `&` and `|` between commands, `<` and
/// `>` for redirects, and the brackets of a subshell.
fn is_operator(c: char) -> bool {
    matches!(c, ';' | '&' | '|' | '<' | '>' | '(' | ')')
}

/// The words of a launch option as `sh` splits them, each with the bytes it covers; a run of operator characters
/// ([`is_operator`]) is a word of its own.
fn words(text: &str) -> Vec<(String, Range<usize>)> {
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some(&(start, c)) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        let mut word = String::new();
        let mut end = start;
        if is_operator(c) {
            while let Some(&(at, c)) = chars.peek().filter(|(_, c)| is_operator(*c)) {
                chars.next();
                end = at + c.len_utf8();
                word.push(c);
            }
            out.push((word, start..end));
            continue;
        }
        while let Some(&(at, c)) = chars.peek() {
            if c.is_whitespace() || is_operator(c) {
                break;
            }
            chars.next();
            end = at + c.len_utf8();
            match c {
                '\'' => {
                    for (at, c) in chars.by_ref() {
                        end = at + c.len_utf8();
                        if c == '\'' {
                            break;
                        }
                        word.push(c);
                    }
                }
                '"' => {
                    while let Some((at, c)) = chars.next() {
                        end = at + c.len_utf8();
                        match c {
                            '"' => break,
                            '\\' => match chars.peek() {
                                Some(&(at, n)) if matches!(n, '"' | '\\' | '$' | '`') => {
                                    chars.next();
                                    end = at + n.len_utf8();
                                    word.push(n);
                                }
                                _ => word.push('\\'),
                            },
                            c => word.push(c),
                        }
                    }
                }
                '\\' => {
                    if let Some((at, n)) = chars.next() {
                        end = at + n.len_utf8();
                        word.push(n);
                    }
                }
                c => word.push(c),
            }
        }
        out.push((word, start..end));
    }
    out
}

/// A launcher wrapper in a launch option: its bytes up to the `%command%` it runs, its CLI and data folder, and
/// whether it runs the CLI through [`GUARD`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrapperAt {
    pub span: Range<usize>,
    pub cli: String,
    pub data_dir: Option<String>,
    pub guarded: bool,
}

/// The first launcher wrapper for Overcooked 2 in `options`: a `swofty` program, its `--data-dir`, `--game
/// overcooked_2 run --` and `%command%` as a word of its own, with the `sh -c '<script>'` before the program when
/// there is one.
pub fn find_wrapper(options: &str) -> Option<WrapperAt> {
    let w = words(options);
    let id = super::DEF.info.id;
    let word = |j: usize| w.get(j).map(|(s, _)| s.as_str());
    for (i, (program, span)) in w.iter().enumerate() {
        let name = program.rsplit(['/', '\\']).next().unwrap_or_default();
        if !name.eq_ignore_ascii_case("swofty") && !name.eq_ignore_ascii_case("swofty.exe") {
            continue;
        }
        let (mut j, mut data_dir, mut game) = (i + 1, None, false);
        loop {
            match word(j) {
                Some("--data-dir") => {
                    data_dir = word(j + 1).map(str::to_owned);
                    j += 2;
                }
                Some(a) if a.starts_with("--data-dir=") => {
                    data_dir = Some(a["--data-dir=".len()..].to_owned());
                    j += 1;
                }
                Some("--game") => {
                    game = word(j + 1) == Some(id);
                    j += 2;
                }
                Some(a) if a.starts_with("--game=") => {
                    game = &a["--game=".len()..] == id;
                    j += 1;
                }
                _ => break,
            }
        }
        if game && word(j) == Some("run") && word(j + 1) == Some("--") && word(j + 2) == Some(COMMAND) {
            let shell = i.checked_sub(3).filter(|&s| {
                matches!(word(s), Some("sh" | "/bin/sh" | "/usr/bin/sh")) && word(s + 1) == Some("-c")
            });
            return Some(WrapperAt {
                span: shell.map_or(span.start, |s| w[s].1.start)..w[j + 2].1.start,
                cli: program.clone(),
                data_dir,
                guarded: shell.is_some_and(|s| word(s + 2) == Some(GUARD)),
            });
        }
    }
    None
}

/// `options` with `wrapper` around Steam's `%command%`: what was before the first `%command%` word stays before
/// the wrapper and what was after it stays after, and options without a `%command%` are the game's arguments,
/// after it. A launcher wrapper already there, for another CLI or data folder, is replaced. None when the only
/// `%command%` is inside a word, such as a quoted `sh -c "… %command%"`, where the wrapper can't go before it.
pub fn with_wrapper(options: &str, wrapper: &Wrapper) -> Option<String> {
    let base = without_wrapper(options);
    let command = words(&base).into_iter().find(|(w, _)| w == COMMAND);
    match command {
        Some((_, span)) => Some(format!(
            "{}{} {}",
            &base[..span.start],
            wrapper.prefix(),
            &base[span.start..]
        )),
        None if base.contains(COMMAND) => None,
        None if base.trim().is_empty() => Some(wrapper.text()),
        None => Some(format!("{} {}", wrapper.text(), base.trim())),
    }
}

/// `options` with `wrapper` in them, as [`with_wrapper`] puts it, checked: Steam must run this launcher's wrapper
/// with them, and putting it in again must change nothing, so Play never changes them twice.
pub fn wrapped(options: &str, wrapper: &Wrapper) -> Result<String> {
    with_wrapper(options, wrapper)
        .filter(|after| {
            find_wrapper(after).is_some_and(|found| wrapper.is(&found))
                && with_wrapper(after, wrapper).as_deref() == Some(after.as_str())
        })
        .ok_or_else(|| {
            Error::Other(format!(
                "the launcher can't put its part in Overcooked 2's Steam launch options {options:?}: it goes \
                 just before Steam's {COMMAND}, which has to be a word of its own, outside quotes"
            ))
        })
}

/// `options` without any launcher wrapper for Overcooked 2; a `%command%` left on its own is no launch option.
pub fn without_wrapper(options: &str) -> String {
    let mut out = options.to_owned();
    while let Some(found) = find_wrapper(&out) {
        out.replace_range(found.span, "");
    }
    match out.trim() == COMMAND {
        true => String::new(),
        false => out,
    }
}

/// Each Steam user of `steam_root` and their launch options for Overcooked 2, empty when they set none or their
/// file doesn't read.
pub fn launch_options(steam_root: &Path) -> Vec<(String, String)> {
    let path = steam::launch_options_path("728880");
    steam::user_configs(steam_root)
        .into_iter()
        .map(|(user, file)| {
            let options = std::fs::read_to_string(&file)
                .ok()
                .and_then(|s| steam::vdf::parse(&s))
                .and_then(|v| v.path(&path).and_then(steam::vdf::Vdf::str).map(str::to_owned))
                .unwrap_or_default();
            (user, options)
        })
        .collect()
}

/// What a Linux start through Steam reads of the computer: Steam's launch option runs the CLI there.
#[derive(Debug, Clone)]
pub struct Look<'a> {
    /// The launcher's data folder.
    pub root: &'a Path,
    /// The Steam install that has the game.
    pub steam_root: &'a Path,
    /// The launcher's CLI, when it was found.
    pub cli: Option<PathBuf>,
    /// Whether the Steam is Flatpak's, whose launch options run inside its sandbox.
    pub flatpak: bool,
    /// Whether Steam runs this session itself (Steam Deck Game Mode), where it can't close.
    pub steam_session: bool,
}

impl<'a> Look<'a> {
    pub fn here(root: &'a Path, install: &'a GameInstall) -> Self {
        let flatpak = std::env::var_os("HOME").is_some_and(|home| {
            install
                .steam_root
                .starts_with(Path::new(&home).join(".var/app").join(client::FLATPAK_APP))
        }) || matches!(
            client::starter(&[&install.steam_root]),
            Some(client::Starter::Flatpak(_))
        );
        Self {
            root,
            steam_root: &install.steam_root,
            cli: crate::platform::cli::find(root),
            flatpak,
            steam_session: client::steam_session(),
        }
    }
}

/// Whether Steam's launch option can start Overcooked 2 with the core, on Linux.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Linux {
    /// Every Steam user's launch option runs this launcher's wrapper.
    Ready,
    /// The wrapper can go in every user's launch option; Steam closes for it while it runs.
    Needs(Wrapper),
    /// Play starts the game itself, for this reason.
    Cannot(String),
}

/// What [`Linux`] state `look` finds. Every user's options are put together with the wrapper first and checked,
/// so a file that doesn't read or options the wrapper can't go in make Play start the game itself instead of
/// asking to close Steam for a change that would fail.
pub fn linux(look: &Look<'_>) -> Linux {
    if look.flatpak {
        return Linux::Cannot(
            "Overcooked 2's Steam is Flatpak's, whose launch options run inside its sandbox, where the launcher's \
             program isn't"
                .into(),
        );
    }
    if steam::user_configs(look.steam_root).is_empty() {
        return Linux::Cannot("Steam has no signed-in user to set Overcooked 2's launch option for".into());
    }
    let Some(cli) = &look.cli else {
        return Linux::Cannot(format!(
            "the launcher's {} program, which Steam's launch option runs, wasn't found",
            crate::platform::cli::CLI
        ));
    };
    let wrapper = Wrapper::new(cli, look.root);
    match steam::plan_launch_options(look.steam_root, APP_ID, |o| wrapped(o, &wrapper)) {
        Err(e) => Linux::Cannot(e.to_string()),
        Ok(plan) => match plan.iter().find(|c| c.before != c.after) {
            None => Linux::Ready,
            Some(change) if look.steam_session => Linux::Cannot(format!(
                "Steam runs this session and can't close to set Overcooked 2's launch option; to play through \
                 Steam, set its launch options in Steam to: {}",
                change.after
            )),
            Some(_) => Linux::Needs(wrapper),
        },
    }
}

/// The Steam client, as changing a launch option needs it: Steam is closed while its config files change.
pub trait Client {
    fn running(&mut self) -> bool;
    /// Why Steam mustn't close now, when it mustn't: a game it started is running, or it runs the session.
    fn busy(&mut self) -> Option<String>;
    fn shut_down(&mut self) -> Result<()>;
    /// Starts Steam and waits until it is signed in.
    fn start(&mut self, note: Note<'_>) -> Result<()>;
}

/// The Steam client of the Steam install at `steam_root` on this computer.
pub struct HereClient {
    pub steam_root: PathBuf,
}

/// How long Steam gets to close when asked.
pub const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(60);

fn already_running(pid: u32) -> Error {
    Error::Other(format!(
        "Overcooked 2 is already running (pid {pid}); close it and press Play again"
    ))
}

impl Client for HereClient {
    fn running(&mut self) -> bool {
        client::status().state != client::State::Stopped
    }

    fn busy(&mut self) -> Option<String> {
        let close = |what: String| {
            format!(
                "Steam has to close to change Overcooked 2's launch option, and {what}: close it and try again"
            )
        };
        if client::steam_session() {
            return Some(
                "Steam runs this session (Steam Deck Game Mode) and can't close to change Overcooked 2's launch \
                 option; change it in Steam instead"
                    .into(),
            );
        }
        if let Some((pid, _)) = running_here().first() {
            return Some(close(format!("Overcooked 2 is running (pid {pid})")));
        }
        if crate::platform::process::game_running() {
            return Some(close("F1 25 is running".into()));
        }
        client::running_app().map(|app| close(format!("a game Steam started is running (app {app})")))
    }

    fn shut_down(&mut self) -> Result<()> {
        let starter = client::starter(&[&self.steam_root])
            .ok_or_else(|| Error::Other("Steam was not found on this computer".into()))?;
        client::shut_down(
            client::status,
            || starter.spawn(&["-shutdown"]),
            client::Wait {
                timeout: SHUTDOWN_TIMEOUT,
                poll: client::POLL_INTERVAL,
            },
        )
        .map_err(|e| Error::Other(e.to_string()))
    }

    fn start(&mut self, note: Note<'_>) -> Result<()> {
        crate::platform::Steam
            .start_client(Some(&self.steam_root), note)
            .map(|_| ())
            .map_err(Error::Other)
    }
}

/// Sets every Steam user's launch options for Overcooked 2 to what `change` makes of them. Every user's new
/// options are put together and checked before anything else, so a file that doesn't read or options `change`
/// refuses leave Steam as it was; so does a Steam that is [`Client::busy`]. A running Steam is closed for the
/// change and started again after, signed in, even when the change failed. Nothing happens when no user's
/// options change.
pub fn change_options(
    steam_root: &Path,
    client: &mut dyn Client,
    note: Note<'_>,
    change: impl Fn(&str) -> Result<String>,
) -> Result<Vec<LaunchOptionsChange>> {
    let planned = steam::plan_launch_options(steam_root, APP_ID, &change)?;
    if planned.iter().all(|c| c.before == c.after) {
        return Ok(planned);
    }
    let running = client.running();
    if running {
        if let Some(why) = client.busy() {
            return Err(Error::Other(why));
        }
        note(ClientNote::Stage("Closing Steam…"));
        note(ClientNote::Log(
            "closing Steam: it writes its settings back when it exits, so launch options only change while it is closed"
                .into(),
        ));
        client.shut_down()?;
    }
    let changed = steam::set_launch_options(steam_root, APP_ID, &change);
    if let Ok(changed) = &changed {
        for c in changed.iter().filter(|c| c.before != c.after) {
            note(ClientNote::Log(format!(
                "Overcooked 2's launch options for Steam user {}: {:?} -> {:?} (the file from before the launcher \
                 first changed it is {})",
                c.user,
                c.before,
                c.after,
                c.backup.as_deref().unwrap_or(&c.file).display()
            )));
        }
    }
    if running {
        note(ClientNote::Stage("Starting Steam…"));
        client.start(note)?;
    }
    changed
}

/// Puts `wrapper` in every Steam user's launch options for Overcooked 2, as [`change_options`] does.
pub fn set_wrapper(
    steam_root: &Path,
    wrapper: &Wrapper,
    client: &mut dyn Client,
    note: Note<'_>,
) -> Result<Vec<LaunchOptionsChange>> {
    change_options(steam_root, client, note, |o| wrapped(o, wrapper))
}

/// Takes the launcher's wrapper out of every Steam user's launch options for Overcooked 2, as
/// [`change_options`] does; whatever else a player had there stays.
pub fn remove_wrapper(
    steam_root: &Path,
    client: &mut dyn Client,
    note: Note<'_>,
) -> Result<Vec<LaunchOptionsChange>> {
    change_options(steam_root, client, note, |o| Ok(without_wrapper(o)))
}

/// `options` with a launcher wrapper that runs the CLI of the install moved from `from` to `to` running the CLI
/// there instead; the data folder stays, as the installer leaves it where it is, and any other options stay as
/// they are.
pub fn moved(options: &str, from: &Path, to: &Path) -> Result<String> {
    let Some(found) = find_wrapper(options) else {
        return Ok(options.to_owned());
    };
    let Ok(rel) = Path::new(&found.cli).strip_prefix(from) else {
        return Ok(options.to_owned());
    };
    wrapped(
        options,
        &Wrapper {
            cli: to.join(rel),
            data_dir: found.data_dir.map(PathBuf::from),
        },
    )
}

/// Points Overcooked 2's Steam launch option at the install the installer moved from `from` to `to`, for every
/// Steam install that has the game, as [`follow_move_in`] does; a line for each Steam install it had to change.
pub fn follow_move(from: &Path, to: &Path, note: Note<'_>) -> Vec<String> {
    steam::steam_roots()
        .into_iter()
        .filter(|r| steam::find_app_in(r, APP_ID).is_some())
        .filter_map(|steam_root| {
            let mut client = HereClient {
                steam_root: steam_root.clone(),
            };
            follow_move_in(&steam_root, from, to, &mut client, note)
        })
        .collect()
}

/// Points the launch option of the Steam install at `steam_root` at the install moved from `from` to `to` while
/// `client` is closed. A running Steam writes its settings back when it exits, so it is left as it is: the option
/// still starts the game, without the core ([`GUARD`]), and the launcher's Play asks to set it again. What it did,
/// when the option ran the moved install.
pub fn follow_move_in(
    steam_root: &Path,
    from: &Path,
    to: &Path,
    client: &mut dyn Client,
    note: Note<'_>,
) -> Option<String> {
    let needs = launch_options(steam_root)
        .iter()
        .any(|(_, o)| moved(o, from, to).is_ok_and(|m| m != *o));
    if !needs {
        return None;
    }
    if client.running() {
        return Some(format!(
            "Steam is running, so Overcooked 2's launch option still runs the launcher in {}; press Play in the \
             launcher to set it again",
            from.display()
        ));
    }
    Some(
        match change_options(steam_root, client, note, |o| moved(o, from, to)) {
            Ok(_) => format!(
                "Overcooked 2's launch option runs the launcher in {} now",
                to.display()
            ),
            Err(e) => format!("Overcooked 2's launch option couldn't follow the move: {e}"),
        },
    )
}

/// The launch Play left for Steam's launch option to play.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    /// The session file the launch plays.
    pub session: PathBuf,
    /// The core Play would have started the game with.
    pub core: PathBuf,
    /// When Play left it, in seconds since 1970.
    pub at: i64,
}

impl Pending {
    pub fn path(store: &Store) -> PathBuf {
        store.dir.join(PENDING_FILE)
    }

    pub fn write(&self, store: &Store) -> Result<()> {
        std::fs::create_dir_all(&store.dir).map_err(crate::io_err(&store.dir))?;
        crate::write_json(&Self::path(store), self)
    }

    /// The launch Play left, taken so no other start plays it: None without one, or with one older than
    /// [`PENDING_LIFE`] at `now`.
    pub fn take(store: &Store, now: i64) -> Option<Self> {
        let path = Self::path(store);
        let taken = path.with_extension(format!("taken-{}", std::process::id()));
        std::fs::rename(&path, &taken).ok()?;
        let pending: Option<Self> = crate::read_json(&taken).ok();
        std::fs::remove_file(&taken).ok();
        let life = PENDING_LIFE.as_secs() as i64;
        pending.filter(|p| p.at <= now + 5 && now - p.at <= life)
    }

    /// Takes back the launch Play left for `session`, when Steam's launch option hasn't taken it yet.
    pub fn withdraw(store: &Store, session: &Path) {
        let path = Self::path(store);
        if crate::read_json::<Self>(&path).is_ok_and(|p| p.session == session) {
            std::fs::remove_file(&path).ok();
        }
    }
}

/// The exe of Overcooked 2 in Steam's launch `command`, and the build it is.
fn game_exe(command: &[String]) -> Option<(usize, Build)> {
    command.iter().enumerate().rev().find_map(|(i, arg)| {
        let name = arg.rsplit(['/', '\\']).next().unwrap_or_default();
        if name.eq_ignore_ascii_case(LINUX_EXE) || name.eq_ignore_ascii_case(LINUX_EXE_32) {
            Some((i, Build::Linux))
        } else if name.eq_ignore_ascii_case(WINDOWS_EXE) {
            Some((
                i,
                if cfg!(windows) {
                    Build::Windows
                } else {
                    Build::Proton
                },
            ))
        } else {
            None
        }
    })
}

fn shell_join(args: &[String]) -> String {
    args.iter()
        .map(
            |a| match a.is_empty() || a.contains(|c: char| c.is_whitespace() || "\"'\\$`".contains(c)) {
                true => sh_quote(a),
                false => a.clone(),
            },
        )
        .collect::<Vec<_>>()
        .join(" ")
}

/// What Overcooked 2's Steam launch option runs for the data folder `root`: Steam's launch `command` with the core
/// put in, for the caller to exec so Steam follows the game. `env` reads the environment Steam gave. It plays the
/// launch Play left ([`Pending`]), or, when the player pressed Play in Steam, writes a session of its own, which no
/// Play follows ([`Exec::unfollowed`]). A launch the core can't be put in still starts, as Steam gave it, so
/// Steam's Play always starts the game; why is in the notes, and in the session for the Play waiting on it
/// ([`ERROR_FILE`]).
pub fn wrap(
    root: &Path,
    command: &[String],
    env: &dyn Fn(&str) -> Option<String>,
    launcher: &str,
    now: i64,
) -> Result<Exec> {
    wrap_with(root, command, env, launcher, now, &core_dir::require)
}

/// [`wrap`], with `find_core` for the core when no launch from Play names one.
pub fn wrap_with(
    root: &Path,
    command: &[String],
    env: &dyn Fn(&str) -> Option<String>,
    launcher: &str,
    now: i64,
    find_core: &dyn Fn() -> Result<CoreDir>,
) -> Result<Exec> {
    let Some(program) = command.first() else {
        return Err(Error::Other(
            "Steam gave no command; the launch option needs %command% after --".into(),
        ));
    };
    let store = Store::new(root);
    let mut notes = vec![format!("Steam's command: {}", shell_join(command))];
    let mut session_dir = None;
    let exec = match core_into(
        &store,
        command,
        env,
        launcher,
        now,
        find_core,
        &mut notes,
        &mut session_dir,
    ) {
        Ok(exec) => exec,
        Err(e) => {
            notes.push(format!("starting Overcooked 2 without Swofty Core: {e}"));
            if let Some(dir) = &session_dir {
                std::fs::write(dir.join(ERROR_FILE), e.to_string()).ok();
            }
            Exec {
                program: program.clone(),
                args: command[1..].to_vec(),
                env: Vec::new(),
                output: None,
                notes: Vec::new(),
                unfollowed: None,
            }
        }
    };
    notes.push(format!("running: {} {}", program, shell_join(&exec.args)));
    for (k, v) in &exec.env {
        notes.push(format!("with {k}={v}"));
    }
    let text = notes.iter().map(|n| format!("{n}\n")).collect::<String>();
    std::fs::create_dir_all(&store.dir).ok();
    std::fs::write(store.dir.join(LOG_FILE), &text).ok();
    if let Some(dir) = &session_dir {
        std::fs::write(dir.join(LOG_FILE), &text).ok();
    }
    Ok(Exec { notes, ..exec })
}

#[allow(clippy::too_many_arguments)]
fn core_into(
    store: &Store,
    command: &[String],
    env: &dyn Fn(&str) -> Option<String>,
    launcher: &str,
    now: i64,
    find_core: &dyn Fn() -> Result<CoreDir>,
    notes: &mut Vec<String>,
    session_dir: &mut Option<PathBuf>,
) -> Result<Exec> {
    notes.extend(placed::sweep_here(store).lines());
    let pending = Pending::take(store, now);
    if let Some(p) = &pending {
        *session_dir = p.session.parent().map(Path::to_path_buf);
    }
    let mut command = command.to_vec();
    let (at, build) = game_exe(&command).ok_or_else(|| {
        Error::Other(format!(
            "Steam's command names neither {LINUX_EXE} nor {WINDOWS_EXE}"
        ))
    })?;
    let exe = std::path::absolute(&command[at]).unwrap_or_else(|_| PathBuf::from(&command[at]));
    let game_dir = exe
        .parent()
        .ok_or_else(|| Error::Other(format!("{} has no folder", exe.display())))?
        .to_path_buf();
    if exe
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case(LINUX_EXE_32))
    {
        let wide = game_dir.join(LINUX_EXE);
        if !wide.is_file() {
            return Err(Error::Other(format!(
                "Steam started the 32-bit {LINUX_EXE_32}, which Swofty Core can't load into, and there is no {LINUX_EXE}"
            )));
        }
        notes.push(format!(
            "Steam named the 32-bit {LINUX_EXE_32}; starting {LINUX_EXE} in its place"
        ));
        command[at] = wide.display().to_string();
    }
    let unfollowed = pending.is_none().then(|| game_dir.clone());
    let (dir, core) = match pending {
        Some(pending) => {
            let dir = pending
                .session
                .parent()
                .map(Path::to_path_buf)
                .ok_or_else(|| Error::Other("Play left a launch without a session folder".into()))?;
            notes.push(format!("playing the session Play left: {}", dir.display()));
            session::reshow(&dir, build.paths())?;
            let core = match CoreDir::holds_core(&pending.core) {
                true => CoreDir(pending.core),
                false => find_core()?,
            };
            (dir, core)
        }
        None => {
            let core = find_core()?;
            let written = session::write(store, &game_dir, launcher, now, None, build.paths())?;
            notes.push(format!(
                "no launch from the launcher's Play waiting, so Steam's own Play: wrote the session {}",
                written.dir.display()
            ));
            *session_dir = Some(written.dir.clone());
            (written.dir, core)
        }
    };
    let core_launch = launch::core_launch(
        build,
        &game_dir,
        &core,
        &dir.join(session::SESSION_FILE),
        env("LD_PRELOAD").as_deref(),
        env("WINEDLLOVERRIDES").as_deref(),
    );
    if !core_launch.place.is_empty() {
        let mut record = placed::Record::new(&game_dir, build.exe(), &core_launch.place)?;
        record.pid = Some(std::process::id());
        record.write(&dir)?;
        if let Err(e) = launch::place_all(&core_launch.place) {
            std::fs::remove_file(placed::record_path(&dir)).ok();
            return Err(e);
        }
        for p in &core_launch.place {
            notes.push(format!("placed {}", p.path().display()));
        }
    }
    let mut env = core_launch.env;
    if build == Build::Linux {
        env.retain(|(k, _)| k != "LD_PRELOAD");
        command.splice(at..at, preload_step(&core));
    }
    let mut args = command[1..].to_vec();
    args.extend(core_launch.args);
    Ok(Exec {
        program: command[0].clone(),
        args,
        env,
        output: Some(dir.join(session::OUTPUT_FILE)),
        notes: Vec::new(),
        unfollowed,
    })
}

/// The step Steam's command runs the native game through: it puts Doorstop first in the `LD_PRELOAD` the game gets,
/// before Steam's own entries, such as its overlay, and becomes the game. Only the game loads Doorstop, not Steam's
/// processes between the launch option and the game, whose output Doorstop's hooks would change.
fn preload_step(core: &CoreDir) -> [String; 4] {
    [
        "/bin/sh".to_owned(),
        "-c".to_owned(),
        PRELOAD_SCRIPT.to_owned(),
        core.doorstop_linux().display().to_string(),
    ]
}

const PRELOAD_SCRIPT: &str = r#"export LD_PRELOAD="$0${LD_PRELOAD:+:$LD_PRELOAD}"; exec "$@""#;

/// Whether Steam's own program is here to ask for `-applaunch`: a `steam://` link can't give the game arguments.
fn can_applaunch(steam_root: &Path) -> bool {
    matches!(
        client::starter(&[steam_root]),
        Some(client::Starter::Exe(_) | client::Starter::Flatpak(_))
    )
}

/// The first of `paths` that still has a space in its Windows short form ([`crate::platform::disk::spaceless`]):
/// Steam splits the arguments `-applaunch` gives the game at spaces.
pub fn spaced(paths: &[PathBuf]) -> Option<PathBuf> {
    paths
        .iter()
        .find(|p| {
            crate::platform::disk::spaceless(p)
                .to_string_lossy()
                .contains(' ')
        })
        .cloned()
}

/// The folders the game's arguments name on Windows: the core's, and the sessions folder, made when it isn't there
/// so its short name can be read.
fn argument_paths(core: &CoreDir, store: &Store) -> Vec<PathBuf> {
    let sessions = store.sessions_dir();
    std::fs::create_dir_all(&sessions).ok();
    vec![core.target_assembly(), sessions]
}

/// How Play starts a copy.
#[derive(Debug, Clone, PartialEq)]
pub enum Route {
    /// Steam starts the copy it installed.
    Steam(GameInstall),
    /// The launcher starts the exe itself, with why it doesn't go through Steam when it would have.
    Direct(Option<String>),
}

/// How Play starts the copy in `game_dir` with `core` for the data folder `root` on `os`.
pub fn route(root: &Path, game_dir: &Path, core: &CoreDir, os: Os, how: How) -> Result<Route> {
    if how.direct {
        return Ok(Route::Direct(None));
    }
    let Some(install) = steam_copy(game_dir) else {
        return Ok(Route::Direct(Some(
            "this copy of Overcooked 2 isn't one Steam installed".into(),
        )));
    };
    if !can_applaunch(&install.steam_root) {
        return Ok(Route::Direct(Some(
            "Steam's program wasn't found on this computer".into(),
        )));
    }
    match os {
        Os::Windows => match spaced(&argument_paths(core, &Store::new(root))) {
            Some(path) => Ok(Route::Direct(Some(format!(
                "{} has a space in it, and Windows keeps no short name for it without one; Steam would split \
                 the game's arguments there",
                path.display()
            )))),
            None => Ok(Route::Steam(install)),
        },
        Os::Linux => match linux(&Look::here(root, &install)) {
            Linux::Ready => Ok(Route::Steam(install)),
            Linux::Cannot(why) => Ok(Route::Direct(Some(why))),
            Linux::Needs(_) => Err(Error::Other(
                "Overcooked 2's Steam launch option isn't set: press Play in the launcher once to set it, run \
                 swofty --game overcooked_2 play --set-up-steam, or start the game without Steam with --direct"
                    .into(),
            )),
        },
    }
}

/// The change Play needs first for the copy in `game_dir`: on Linux, Overcooked 2's Steam launch option, when a
/// Steam copy's users don't all run this launcher's wrapper yet and it can go in ([`Linux::Needs`]). An error
/// instead, before anything is asked or changed, when the game is running already or Steam would have to close
/// while it mustn't ([`Client::busy`]).
pub fn setup(root: &Path, game_dir: &Path) -> Result<Option<Setup>> {
    if Os::here() != Os::Linux {
        return Ok(None);
    }
    let Some(install) = steam_copy(game_dir).filter(|i| can_applaunch(&i.steam_root)) else {
        return Ok(None);
    };
    let mut client = HereClient {
        steam_root: install.steam_root.clone(),
    };
    setup_with(&Look::here(root, &install), &mut client, &running_here())
}

/// [`setup`] for what `look` finds, with `client` the Steam that would close for it and `running` the Overcooked
/// 2 games running now.
pub fn setup_with(
    look: &Look<'_>,
    client: &mut dyn Client,
    running: &[(u32, &'static str)],
) -> Result<Option<Setup>> {
    if !matches!(linux(look), Linux::Needs(_)) {
        return Ok(None);
    }
    if let Some((pid, _)) = running.first() {
        return Err(already_running(*pid));
    }
    let restarts = client.running();
    if let Some(why) = client.busy().filter(|_| restarts) {
        return Err(Error::Other(why));
    }
    Ok(Some(Setup::SteamLaunchOption { restarts }))
}

/// Sets Overcooked 2's Steam launch option for the copy in `game_dir`, as [`setup`] asks.
pub fn set_up(root: &Path, game_dir: &Path, note: Note<'_>) -> Result<()> {
    let install = steam_copy(game_dir).ok_or_else(|| {
        Error::Other(format!(
            "{} isn't a Steam copy of Overcooked 2",
            game_dir.display()
        ))
    })?;
    let mut client = HereClient {
        steam_root: install.steam_root.clone(),
    };
    set_up_with(&Look::here(root, &install), &mut client, &running_here(), note)
}

/// [`set_up`] for what `look` finds, with `client` the Steam that closes for it and `running` the Overcooked 2
/// games running now.
pub fn set_up_with(
    look: &Look<'_>,
    client: &mut dyn Client,
    running: &[(u32, &'static str)],
    note: Note<'_>,
) -> Result<()> {
    match linux(look) {
        Linux::Ready => Ok(()),
        Linux::Cannot(why) => Err(Error::Other(why)),
        Linux::Needs(_) if !running.is_empty() => Err(already_running(running[0].0)),
        Linux::Needs(wrapper) => set_wrapper(look.steam_root, &wrapper, client, note).map(|_| ()),
    }
}

/// Overcooked 2's Steam launch option as the launcher set it for the Steam that installed the copy in
/// `game_dir`, when some Steam user still has a launcher wrapper in theirs.
pub fn made_setup(game_dir: &Path) -> Option<Setup> {
    let install = steam_copy(game_dir)?;
    launch_options(&install.steam_root)
        .iter()
        .any(|(_, o)| find_wrapper(o).is_some())
        .then(|| Setup::SteamLaunchOption {
            restarts: client::status().state != client::State::Stopped,
        })
}

/// Takes the launcher's wrapper out of Overcooked 2's Steam launch option for the Steam that installed the copy
/// in `game_dir`, as [`remove_wrapper`] does.
pub fn undo_setup(game_dir: &Path, note: Note<'_>) -> Result<()> {
    let install = steam_copy(game_dir).ok_or_else(|| {
        Error::Other(format!(
            "{} isn't a Steam copy of Overcooked 2",
            game_dir.display()
        ))
    })?;
    let mut client = HereClient {
        steam_root: install.steam_root.clone(),
    };
    remove_wrapper(&install.steam_root, &mut client, note).map(|_| ())
}

/// What a start through Steam asks of the computer.
pub trait Computer {
    /// The Overcooked 2 games running now, with the exe each runs as.
    fn running(&mut self) -> Vec<(u32, &'static str)>;
    /// Brings Steam up and signed in.
    fn bring_up(&mut self, note: Note<'_>) -> Result<()>;
    /// Asks Steam to start Overcooked 2 with `args` for the game.
    fn applaunch(&mut self, args: &[String]) -> Result<()>;
    /// The game that plays the session file `session` (as the game names it, `shown`), started since `since`.
    fn find(&mut self, session: &Path, shown: &str, since: SystemTime) -> Option<(u32, &'static str)>;
    fn wait(&self) -> client::Wait {
        client::Wait {
            timeout: FIND_TIMEOUT,
            poll: client::POLL_INTERVAL,
        }
    }
}

/// This computer, with the Steam that installed the game.
pub struct Here {
    pub install: GameInstall,
    pub start_store: bool,
}

fn running_here() -> Vec<(u32, &'static str)> {
    let named = |exe: &'static str| {
        crate::platform::process::running_named(exe)
            .into_iter()
            .map(move |pid| (pid, exe))
    };
    named(LINUX_EXE).chain(named(WINDOWS_EXE)).collect()
}

impl Computer for Here {
    fn running(&mut self) -> Vec<(u32, &'static str)> {
        running_here()
    }

    fn bring_up(&mut self, note: Note<'_>) -> Result<()> {
        let ready = crate::platform::Steam
            .bring_up_for(&self.install.dir, self.start_store, note)
            .map_err(Error::Other)?;
        match ready {
            crate::platform::ClientReady::LeftClosed => Err(Error::Other(
                "Steam isn't running and starting it is turned off (Settings > Start Steam automatically); open \
                 Steam and press Play again"
                    .into(),
            )),
            _ => Ok(()),
        }
    }

    fn applaunch(&mut self, args: &[String]) -> Result<()> {
        let starter = client::starter(&[&self.install.steam_root])
            .ok_or_else(|| Error::Other("Steam was not found on this computer".into()))?;
        let mut all = vec!["-applaunch".to_owned(), APP_ID.to_string()];
        all.extend(args.iter().cloned());
        let mut child = starter
            .spawn(&all)
            .map_err(|e| Error::Other(format!("could not ask Steam to start Overcooked 2: {e}")))?;
        std::thread::spawn(move || child.wait().ok());
        Ok(())
    }

    fn find(&mut self, session: &Path, shown: &str, since: SystemTime) -> Option<(u32, &'static str)> {
        let mut by_time = None;
        for (pid, exe) in running_here() {
            if let Some(file) = crate::platform::process::env_of(pid, session::ENV) {
                if launch::Paths::read(&file) == session {
                    return Some((pid, exe));
                }
                continue;
            }
            if let Some(line) = crate::platform::process::command_line(pid) {
                if line.contains(shown) {
                    return Some((pid, exe));
                }
                continue;
            }
            let fresh = crate::platform::process::started_at(pid).is_some_and(|t| t + START_SLACK >= since);
            if fresh {
                by_time = Some((pid, exe));
            }
        }
        by_time
    }
}

/// Starts the copy in `game_dir` through Steam with `core`, for the data folder `root` on `os`: writes the
/// session, puts in what the launch needs (Doorstop's dll on Windows, the launch Play leaves for the launch option
/// on Linux), asks Steam to start the game, and follows the game Steam starts for the session.
#[allow(clippy::too_many_arguments)]
pub fn start(
    core: &CoreDir,
    root: &Path,
    game_dir: &Path,
    os: Os,
    launcher: &str,
    play_level: Option<&Path>,
    computer: &mut dyn Computer,
    note: Note<'_>,
) -> Result<Started> {
    let store = Store::new(root);
    if let Some((pid, _)) = computer.running().first() {
        return Err(already_running(*pid));
    }
    for line in placed::sweep_here(&store).lines() {
        note(ClientNote::Log(line));
    }
    computer.bring_up(note)?;
    let build = match os {
        Os::Windows => Build::Windows,
        Os::Linux if launch::needs_proton(game_dir, os) => Build::Proton,
        Os::Linux => Build::Linux,
    };
    let now = crate::catalog::now_secs();
    let written = session::write(&store, game_dir, launcher, now, play_level, build.paths())?;
    let dir = written.dir.clone();
    let shown = match os {
        Os::Windows => crate::platform::disk::spaceless(&written.path),
        Os::Linux => build.paths().show(&written.path),
    }
    .display()
    .to_string();
    let mut record = None;
    let args = match os {
        Os::Windows => {
            let mut launch = launch::core_launch(build, game_dir, core, &written.path, None, None);
            for arg in launch.args.iter_mut().filter(|a| a.contains(' ')) {
                *arg = crate::platform::disk::spaceless(Path::new(arg))
                    .display()
                    .to_string();
            }
            if let Some(arg) = launch.args.iter().find(|a| a.contains(' ')) {
                std::fs::remove_dir_all(&dir).ok();
                return Err(Error::Other(format!(
                    "{arg} has a space in it that Windows keeps no short name for, and Steam would split the                      game's arguments there; start the game without Steam with --direct"
                )));
            }
            let placed_record = placed::Record::new(game_dir, build.exe(), &launch.place)?;
            placed_record.write(&dir)?;
            if let Err(e) = launch::place_all(&launch.place) {
                std::fs::remove_file(placed::record_path(&dir)).ok();
                return Err(e);
            }
            record = Some(placed_record);
            launch.args
        }
        Os::Linux => {
            Pending {
                session: written.path.clone(),
                core: core.0.clone(),
                at: now,
            }
            .write(&store)?;
            Vec::new()
        }
    };
    let give_up = |why: Error| {
        match os {
            Os::Windows => {
                placed::take_out(&dir);
            }
            Os::Linux => Pending::withdraw(&store, &written.path),
        }
        why
    };
    note(ClientNote::Log(format!(
        "asking Steam to start Overcooked 2 for the session {}",
        dir.display()
    )));
    note(ClientNote::Stage("Waiting for Steam to start Overcooked 2…"));
    let since = SystemTime::now();
    if let Err(e) = computer.applaunch(&args) {
        return Err(give_up(e));
    }
    let wait = computer.wait();
    let asked = Instant::now();
    let (pid, exe) = loop {
        if let Ok(why) = std::fs::read_to_string(dir.join(ERROR_FILE)) {
            return Err(Error::Other(format!(
                "Steam's launch option started Overcooked 2 without Swofty Core: {}",
                why.trim()
            )));
        }
        if let Some(found) = computer.find(&written.path, &shown, since) {
            break found;
        }
        if asked.elapsed() >= wait.timeout {
            let hint = match os {
                Os::Linux => {
                    "; if Steam started it without your addons, its launch option for Overcooked 2 was changed: press \
                     Play again to set it"
                }
                Os::Windows => "",
            };
            return Err(give_up(Error::Other(format!(
                "Steam didn't start Overcooked 2 within {} s; check Steam for an update or a message waiting, then \
                 press Play again{hint}",
                wait.timeout.as_secs()
            ))));
        }
        std::thread::sleep(wait.poll);
    };
    note(ClientNote::Log(format!(
        "Steam started Overcooked 2 (pid {pid}) after {:.1} s",
        asked.elapsed().as_secs_f64()
    )));
    let record = match record {
        Some(mut record) => {
            record.pid = Some(pid);
            if let Err(e) = record.write(&dir) {
                note(ClientNote::Log(e.to_string()));
            }
            Some(record)
        }
        None => placed::Record::read(&dir),
    };
    Ok(Started {
        process: Process::Found(Followed::new(pid, exe)),
        session: dir.clone(),
        exe: game_dir.join(exe),
        placed: record
            .iter()
            .flat_map(|r| r.files.iter().map(|f| f.path.clone()))
            .collect(),
        record: record.map(|_| placed::record_path(&dir)),
    })
}
