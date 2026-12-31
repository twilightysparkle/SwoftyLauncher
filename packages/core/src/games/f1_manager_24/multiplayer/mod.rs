//! F1 Manager 2024 multiplayer: rooms whose players share one career. The room client and the shared career's logic
//! are the signed `mp-f1m-launcher` module, which this launcher downloads, verifies and loads the way it hosts F1
//! 25's `mp-launcher`; this file loads it, sends it requests and reads its answers. The launcher keeps the save
//! container, the in-game Multiplayer addon and the game, and answers the module's own requests for them
//! ([`host`]). Every function here does nothing, or returns the reason, while the module isn't loaded.

pub mod attach;
pub mod block;
mod grant;
mod host;
pub mod launch;
pub mod one_start;
mod own_saves;
mod page;
pub mod report;
pub(super) mod room_save;
mod session;
pub mod switch;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub use host::ADDON_ID;
pub use page::{Day, Fault, Gate, LivePage, Notice, PageMember, Race, Seat, refused_players};
pub use session::{
    START_GRACE, off_in_room, own_track_ids, play_own, play_room_set, play_room_tracks, session_set,
    stated_addons,
};

use super::saves::look;
use crate::online::modules::library::{Hooks, Library, OpenError};
use crate::online::modules::newer::Watch;
use crate::online::modules::{self, Kind, Unavailable};
use crate::online::server::api::Api;
use crate::online::server::usage;

/// The module's name on the server and the ABI this launcher speaks to it.
pub const MODULE: &str = "mp-f1m-launcher";
pub const MODULE_ABI: u32 = 1;
/// The game a room plays, as rooms, careers and the account's multiplayer access name it.
pub const GAME: &str = "f1_manager_24";
/// Where the module keeps the server's save of the career this computer hosts, in the data folder.
const KEPT_SAVE: &str = "games/f1_manager_24/mp/base.sav";
/// The module's record of the room this launcher is in; gone once the room is left.
const ROOM_RECORD: &str = "games/f1_manager_24/mp/room.json";
/// How long a failed load stands for the same sign-in before the server is asked again: [`RETRY_SOON`] for a load
/// asked for directly, [`RETRY_LATER`] for one started in the background.
const RETRY_SOON: Duration = Duration::from_secs(30);
const RETRY_LATER: Duration = Duration::from_secs(15 * 60);

/// One opened module: the launcher's side of it for one data folder.
pub struct Client {
    library: Library,
    window: grant::Window,
    data: PathBuf,
    /// The copy of a start that makes a room's career with the room's parts armed ([`one_start`]).
    first: Mutex<Option<PathBuf>>,
}

enum State {
    Idle,
    Loading,
    Loaded(Arc<Client>),
    Failed(Failure),
}

struct Failure {
    why: Unavailable,
    at: Instant,
    token: String,
}

static STATE: Mutex<State> = Mutex::new(State::Idle);
static CHANGED: Condvar = Condvar::new();
/// Whether the server offers a newer module than the loaded one.
pub static NEWER: Watch = Watch::new(MODULE, MODULE_ABI);
static LINES: Mutex<ModuleLog> = Mutex::new(ModuleLog {
    waiting: Vec::new(),
    last: None,
});

/// What became of asking the server for the module, for the launcher's log. The same answer again is not repeated:
/// an open Multiplayer page asks every half minute.
struct ModuleLog {
    waiting: Vec<String>,
    last: Option<String>,
}

impl ModuleLog {
    fn add(&mut self, line: String) {
        if self.last.as_ref() != Some(&line) {
            self.waiting.push(line.clone());
            self.last = Some(line);
        }
    }
}

/// The lines about the module since the last call.
pub fn take_lines() -> Vec<String> {
    std::mem::take(&mut lock(&LINES).waiting)
}

/// The number asked for and what came back: the version, or why there is none.
fn asked_line(abi: u32, version: Option<&str>, failed: Option<&Unavailable>) -> String {
    let asked = format!("asked the server for room module {MODULE} number {abi}");
    let status = |e: &Unavailable| match e.status {
        0 => String::new(),
        status => format!(" (HTTP {status})"),
    };
    match (version, failed) {
        (Some(v), None) => format!("{asked}: version {v}"),
        (Some(v), Some(e)) => format!("{asked}: version {v}, which did not load: {}", e.why),
        (None, Some(e)) => format!("{asked}: none: {}{}", e.why, status(e)),
        (None, None) => asked,
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The module this process loaded, if it did.
pub fn loaded() -> Option<Arc<Client>> {
    match &*lock(&STATE) {
        State::Loaded(client) => Some(client.clone()),
        _ => None,
    }
}

/// Makes the module ready for the signed-in session `token`: fetched and verified (or the cached copy, or a debug
/// build's local file), then loaded once for this process with the data folder `data`. A load another thread runs
/// is waited for; a load that failed less than [`RETRY_SOON`] ago with the same `token` is answered with that
/// failure.
pub fn load(data: &Path, token: &str) -> Result<Arc<Client>, Unavailable> {
    load_unless(data, token, |f| f.at.elapsed() < RETRY_SOON)
}

/// [`load`] for what the page asks by itself: a download that broke off is not started again for [`RETRY_LATER`].
pub fn load_unasked(data: &Path, token: &str) -> Result<Arc<Client>, Unavailable> {
    load_unless(data, token, |f| {
        f.at.elapsed()
            < match f.why.broke_off {
                true => RETRY_LATER,
                false => RETRY_SOON,
            }
    })
}

fn load_unless(
    data: &Path,
    token: &str,
    stands: impl Fn(&Failure) -> bool,
) -> Result<Arc<Client>, Unavailable> {
    {
        let mut state = lock(&STATE);
        loop {
            match &*state {
                State::Loaded(client) => return Ok(client.clone()),
                State::Loading => state = CHANGED.wait(state).unwrap_or_else(|e| e.into_inner()),
                State::Failed(f) if f.token == token && stands(f) => {
                    return Err(f.why.clone());
                }
                State::Idle | State::Failed(_) => break,
            }
        }
        *state = State::Loading;
    }
    let api = Api::new(token);
    let found = modules::ensure(data, &api, MODULE, modules::platform(), MODULE_ABI, &|line| {
        lock(&LINES).add(line.to_owned());
    });
    let version = found.as_ref().ok().map(|m| m.version.clone());
    let opened = found.and_then(|module| {
        let client = Client::open(&module, data, api.server()).map_err(Unavailable::from)?;
        NEWER.loaded(&module);
        Ok(client)
    });
    lock(&LINES).add(asked_line(MODULE_ABI, version.as_deref(), opened.as_ref().err()));
    let mut state = lock(&STATE);
    let result = match opened {
        Ok(client) => {
            let client = Arc::new(client);
            *state = State::Loaded(client.clone());
            Ok(client)
        }
        Err(why) => {
            *state = State::Failed(Failure {
                why: why.clone(),
                at: Instant::now(),
                token: token.to_owned(),
            });
            Err(why)
        }
    };
    drop(state);
    CHANGED.notify_all();
    result
}

/// Starts [`load`] on its own thread unless the module is loaded, a load is running, or a load with the same
/// `token` failed less than [`RETRY_LATER`] ago. Returns at once.
pub fn load_in_background(data: &Path, token: &str) {
    match &*lock(&STATE) {
        State::Loaded(_) | State::Loading => return,
        State::Failed(f) if f.token == token && f.at.elapsed() < RETRY_LATER => return,
        State::Idle | State::Failed(_) => {}
    }
    let (data, token) = (data.to_path_buf(), token.to_owned());
    std::thread::Builder::new()
        .name("f1m-mp-module".into())
        .spawn(move || load(&data, &token).ok())
        .ok();
}

/// Settles a room session that ended while the launcher wasn't watching, once the game is closed: the player's own
/// addons come back on ([`play_own`]), and the room's career goes into its slot and the player's own autosave comes
/// back, loading the module with the signed-in token first when it isn't loaded yet and a room journal is on disk.
pub fn settle(root: &Path) -> Vec<String> {
    let mut lines = play_own(root, false, crate::catalog::now_secs());
    let Some(client) = module_for_settle(root, loaded(), || load_for_settle(root)) else {
        return lines;
    };
    let Some(saves) = super::saves::folder() else {
        return lines;
    };
    lines.extend(client.settle(&Here::read(root, &saves, None)));
    lines
}

/// The signed-in token a settle loads the module with, unless the server said the account isn't cleared for the game.
fn settle_token(session: Option<&crate::online::server::sign_in::Session>) -> Option<String> {
    session
        .filter(|s| s.allowed_in(GAME) != Some(false))
        .map(|s| s.token.clone())
}

/// The room journal the module keeps under the data folder while a room session is open: a settle has nothing to do
/// without it.
const SOLO_JOURNAL: [&str; 4] = ["games", "f1_manager_24", "mp", "solo.json"];

fn solo_journal(root: &Path) -> PathBuf {
    SOLO_JOURNAL
        .iter()
        .fold(root.to_path_buf(), |p, part| p.join(part))
}

/// The module a settle works with: the one loaded, else `load`ed only when a room journal is on disk (a launcher that
/// restarted after a room session), so a player who never used a room downloads and loads nothing here.
fn module_for_settle<C>(root: &Path, loaded: Option<C>, load: impl FnOnce() -> Option<C>) -> Option<C> {
    loaded.or_else(|| solo_journal(root).is_file().then(load).flatten())
}

/// Loads the module with the signed-in account's token.
fn load_for_settle(root: &Path) -> Option<Arc<Client>> {
    let token = settle_token(crate::online::server::sign_in::load(root).as_ref())?;
    load(root, &token).ok()
}

/// What this computer brings to a room, as the module reads it: the game's saves folder and game folder, Steam's
/// build of the game (none when Play starts a copy Steam didn't install), the addons on (by id and version) and whether the game runs.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Here {
    pub saves: PathBuf,
    pub game_dir: Option<PathBuf>,
    pub steam_build: Option<u64>,
    pub addons: Vec<(String, String)>,
    /// Every addon installed, on or off, by id and version: what a room session can play with, since it plays with
    /// exactly the room's addons on.
    pub installed: Vec<(String, String)>,
    /// The id this install gives each addon track, by `<addon>/<record key>` ([`super::tracks::ids::settle`]).
    pub track_ids: std::collections::BTreeMap<String, u32>,
    pub running: bool,
}

/// Steam's build number of the copy in `game_dir`: none when that copy isn't the one Steam installed, so an Epic Games
/// copy never goes by the Steam copy next to it, not even one of a version nobody knows. With no copy chosen, Steam's own.
fn steam_build(game_dir: Option<&Path>, roots: &[PathBuf]) -> Option<u64> {
    use crate::platform::steam;
    let app = swofty_addon::game::F1_MANAGER_24.steam_app_id()?;
    match game_dir {
        Some(dir) => steam::copy_in(app, dir, roots),
        None => roots.iter().find_map(|r| steam::find_app_in(r, app)),
    }?
    .build_id
}

impl Here {
    /// This computer for the data folder `root`, with the game's saves in `saves` and the copy Play starts in
    /// `game_dir`.
    pub fn read(root: &Path, saves: &Path, game_dir: Option<&Path>) -> Self {
        let steam_build = steam_build(game_dir, &crate::platform::steam::steam_roots());
        let store = super::addons::Store::new(root);
        let ids = |list: Vec<super::addons::Stored>| -> Vec<(String, String)> {
            list.into_iter()
                .map(|a| (a.manifest.id.clone(), a.manifest.version.to_string()))
                .filter(|(id, _)| id != ADDON_ID)
                .collect()
        };
        Self {
            saves: saves.to_path_buf(),
            game_dir: game_dir.map(Path::to_path_buf),
            steam_build,
            addons: ids(store.on()),
            installed: ids(store.read().0),
            track_ids: super::tracks::ids::Known::read(root).store,
            running: !super::play::running().is_empty(),
        }
    }
}

/// How far a player is with the career, for the room's list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    Host,
    /// Sent changes the host hasn't taken in yet.
    Waiting,
    /// Their last copy was made on the current version.
    Current,
    /// Their last copy was made on an older version.
    Behind,
    /// Sent nothing yet.
    #[default]
    Nothing,
}

/// A player in the room.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Member {
    pub user: String,
    pub name: String,
    pub host: bool,
    pub team: Option<i64>,
    pub team_name: Option<String>,
    pub standing: Standing,
    /// Not in the room, or only watching: the AI runs their team, which stays theirs.
    pub away: bool,
    /// The player's launcher lost the room, which waits for it until then, in Unix seconds. An older module or room
    /// server doesn't say.
    pub lost_until: Option<u64>,
}

/// The room this launcher is in, as the page shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Room {
    pub code: String,
    pub name: String,
    /// Whether this player hosts it: their game runs the career.
    pub host: bool,
    /// This player's account id.
    pub user: String,
    /// The server's id for the career the room plays, once the host has shared it.
    pub career: Option<String>,
    /// The room's own save slot.
    pub slot: Option<PathBuf>,
    /// The type of the room's career. None from a module that doesn't say, or while the room has no career.
    pub career_type: Option<look::Kind>,
    /// The team this player manages, and its name.
    pub team: Option<i64>,
    pub team_name: Option<String>,
    /// The career version this game has.
    pub version: u64,
    /// The career's day as last sent or taken.
    pub day: Option<i64>,
    pub members: Vec<Member>,
    /// What the host should know about the career.
    pub warnings: Vec<String>,
    /// What the last sync did, in words, and when it ran in Unix seconds.
    pub status: String,
    pub at: i64,
    /// The career's CareerID in its saves, which tells the DB Editor a save of the room's career.
    pub career_key: Option<String>,
    /// When the host's DB Editor opened the room's career, in Unix seconds, while it has it open.
    pub editing: Option<i64>,
    /// The host's edits this player took, newest last.
    pub edits: Vec<HostEdit>,
    /// The module takes the host's DB Editor edits of the room's career (`career.editing`, `career.edited`). A room
    /// read from an older module doesn't say so, and the DB Editor treats its saves as any other.
    pub host_edits: bool,
    /// The room's addons, which its sessions play with; empty from a module that doesn't keep them.
    pub addons: Vec<AddonAt>,
    /// The id the host's game gives each of the room's tracks, by `<addon>/<record key>`, which a guest's build
    /// takes. Empty from a module that doesn't say, and then each game keeps its own ids.
    pub track_ids: std::collections::BTreeMap<String, u8>,
    /// The module keeps the room's addon set and takes `room.addons`, `room.addons.update` and the installed addons.
    /// A room read from an older module doesn't say so, and the launcher leaves room addons and sessions as they were.
    pub room_addons: bool,
    /// The module says that the room is private. False for a public one, and from a module that doesn't say.
    pub private: bool,
    /// The module runs live sessions and asks `native.grant` for them while one starts. A room read from a module that
    /// doesn't say so arms no native capability.
    pub live: bool,
    /// The teams no player manages, with the career's names for them. None from an older server or module, or before
    /// the room knows its players.
    pub open_seats: Option<Vec<OpenSeat>>,
    /// The career Play opens by itself. None while the game is open, while the room's save isn't certain, and from a
    /// module that doesn't say.
    pub loads: Option<Loads>,
    /// The two saves the host has to choose between before anything more is sent to the room. None while there is
    /// nothing to choose, for a player who isn't the host, and from a module that doesn't ask.
    pub choice: Option<SaveChoice>,
    /// The host's save of the room is gone from the saves folder, and the module can put one back
    /// ([`Client::career_put_back`]). An older module doesn't say so.
    pub save_missing: bool,
    /// The host lets a plain next day go into each game that can take it without a load
    /// ([`Client::days_in_place`]). None from a module that doesn't have the choice.
    pub days_in_place: Option<bool>,
    /// Players keep their teams while they are away, and the host can free one ([`Client::free_team`]). An older module
    /// doesn't say so.
    pub keeps_teams: bool,
}

/// Two saves of the room's career of which neither carries on from the other.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct SaveChoice {
    /// The checksum of the room server's save, which the host's answer names.
    pub save: String,
    pub room: SaveAt,
    pub pc: SaveAt,
    /// The same in the module's words, which it also puts in [`Room::warnings`] for launchers that don't read this.
    pub line: String,
}

/// How far a save is. What can't be read is None.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct SaveAt {
    pub day: Option<i64>,
    /// The last race that is over in it.
    pub race: Option<LastRace>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct LastRace {
    pub day: Option<i64>,
    /// The `TrackID` in the career.
    pub track: Option<i64>,
}

/// The save the host goes on with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Keep {
    ThisPc,
    Room,
}

/// The room's career on this computer, which the game opens by itself after Play.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Loads {
    /// The save's name in the game's saves folder, such as `save4`.
    pub slot: String,
    pub team: String,
    /// The day this computer last sent or took, `2024-03-03`; the room can be further on.
    pub date: Option<String>,
    /// The same in the module's words, which it also puts in [`Room::warnings`] for launchers that don't read this.
    pub line: String,
}

/// A team in the room's career that no player manages yet.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct OpenSeat {
    /// The Formula 1 team id, 1 to 10.
    pub team: i64,
    pub name: String,
}

impl Room {
    /// What the host should know about the career, without the lines [`Room::loads`] and [`Room::choice`] stand for.
    pub fn told(&self) -> impl Iterator<Item = &String> {
        let loads = self.loads.as_ref().map(|l| &l.line);
        let choice = self.choice.as_ref().map(|c| &c.line);
        self.warnings
            .iter()
            .filter(move |w| Some(*w) != loads && Some(*w) != choice)
    }

    /// The addons the room's sessions play with: none from a module that doesn't keep the room's set
    /// ([`Room::room_addons`]), or in a room from before it did.
    pub fn played_set(&self) -> &[AddonAt] {
        match self.room_addons {
            true => &self.addons,
            false => &[],
        }
    }
}

/// A version of the room's career the host made in the DB Editor.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct HostEdit {
    pub version: u64,
    pub at: i64,
    /// What the host changed, in the DB Editor's words.
    pub summary: String,
}

/// What the DB Editor may do with a save, given the room this launcher is in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RoomCareer {
    /// The save isn't the room's career: the editor works as always.
    #[default]
    Not,
    /// The room's own save on the host's launcher: saving it sends the edit to the players.
    Host,
    /// The room's career on a player's launcher: read only, the host edits it.
    Member,
    /// Another save of the room's career on the host's launcher: read only, only the room's save reaches the players.
    Copy,
}

impl RoomCareer {
    /// What the editor may do with the save at `path` of the career `key`, while this launcher is in `room`. Nothing
    /// in a room from a module that doesn't take the host's edits ([`Room::host_edits`]).
    pub fn of(room: Option<&Room>, key: &str, path: &Path) -> Self {
        let Some(room) = room.filter(|r| {
            r.host_edits && (r.career_key.as_deref() == Some(key) || r.slot.as_deref() == Some(path))
        }) else {
            return Self::Not;
        };
        match (room.host, room.slot.as_deref() == Some(path)) {
            (false, _) => Self::Member,
            (true, true) => Self::Host,
            (true, false) => Self::Copy,
        }
    }

    pub fn read_only(self) -> bool {
        matches!(self, Self::Member | Self::Copy)
    }
}

/// The code of the room this data folder's launcher is in, when the save at `path` of the career `key` is that room's.
/// Read from the room's record on this computer, so it also answers before the module is loaded.
pub fn room_of_save(root: &Path, key: &str, path: &Path) -> Option<String> {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Record {
        code: String,
        slot: Option<PathBuf>,
        career_key: Option<String>,
    }
    let room: Record = crate::read_json(&root.join(ROOM_RECORD)).ok()?;
    let its =
        room.slot.as_deref() == Some(path) || (!key.is_empty() && room.career_key.as_deref() == Some(key));
    its.then_some(room.code)
}

/// A trade of drivers one player proposed to another: `give` are the proposer's drivers, `get` the other's, by
/// StaffID, and `cash` goes from the proposer to the other (negative: the other way).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Trade {
    pub id: String,
    /// The proposer and the player it is proposed to, by account id and name.
    pub from: String,
    pub from_name: String,
    pub to: String,
    pub to_name: String,
    pub give: Vec<i64>,
    pub get: Vec<i64>,
    pub cash: i64,
    pub note: String,
    /// `proposed`, `accepted`, `declined`, `withdrawn`, `expired`, `applied` or `refused`.
    pub status: String,
    /// The host's word on an accepted trade: `applied`, or the code of the rule that refused it.
    pub reason: String,
    /// The trade in words once applied, or why the host refused it.
    pub text: String,
    pub version: Option<u64>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// A driver of a team the trade dialog lists.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct TradeDriver {
    pub staff: i64,
    pub name: String,
    pub team: i64,
    /// The seat in the team: 1 and 2 race, 3 and up are reserves.
    pub pos: i64,
    pub race: bool,
    pub salary: i64,
    pub end_season: i64,
    pub number: Option<i64>,
    /// Why the driver can't be traded now, in words.
    pub locked: Option<String>,
}

/// The drivers of this player's team and of another player's, for a trade between them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct TradeDrivers {
    pub mine: Vec<TradeDriver>,
    pub theirs: Vec<TradeDriver>,
}

/// What a trade of drivers is to the player: a proposal to answer, one they made, or one the host dealt with.
pub mod trade {
    pub const PROPOSED: &str = "proposed";
    pub const ACCEPTED: &str = "accepted";
    pub const DECLINED: &str = "declined";
    pub const WITHDRAWN: &str = "withdrawn";
    pub const EXPIRED: &str = "expired";
    pub const APPLIED: &str = "applied";
    pub const REFUSED: &str = "refused";
}

/// An addon by id and version.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddonAt {
    pub id: String,
    pub version: String,
}

/// A room addon this computer doesn't have on at the room's version.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissingAddon {
    pub id: String,
    pub version: String,
    /// The version on here, if another one is.
    pub have: Option<String>,
}

impl MissingAddon {
    /// Whether the version here is newer than the room's.
    pub fn newer_here(&self) -> bool {
        let read = |v: &str| semver::Version::parse(v).ok();
        let (here, room) = (self.have.as_deref().and_then(read), read(&self.version));
        here.zip(room).is_some_and(|(here, room)| here > room)
    }
}

/// The room's addons next to this computer's, as the module reads them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RoomAddons {
    /// The room's set: the host's addons.
    pub addons: Vec<AddonAt>,
    pub missing: Vec<MissingAddon>,
    /// The addons on here that the room doesn't play with.
    pub other: Vec<AddonAt>,
}

/// One cell a script sets in the room's save: the column `field` of the row `rowid` of `table`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CellSet {
    pub table: String,
    pub rowid: i64,
    pub field: String,
    pub value: Value,
}

/// How far getting one room addon is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Got {
    /// The registry has it: its name and the size of its download.
    Found { name: String, size: u64 },
    /// So many bytes of the download are here.
    Bytes(u64),
    /// It waits for another change of the addons.
    Held,
    /// The download is here and is checked, unpacked and put in place.
    Installing,
    /// The copy it replaced is in this folder now.
    Kept(PathBuf),
}

/// Why a room addon didn't get here, with the error behind it for the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotGot {
    /// The registry or the download wasn't reached, or the connection broke.
    Offline(String),
    /// The registry has no such version of it.
    Unlisted(String),
    /// Only the player's click replaces the copy here: it isn't the registry's, so it may be their own work, or it is
    /// on another disk and has to be copied to be kept.
    Own(String),
    DiskFull(String),
    Failed(String),
}

impl NotGot {
    /// The error behind it.
    pub fn detail(&self) -> &str {
        match self {
            Self::Offline(e) | Self::Unlisted(e) | Self::Own(e) | Self::DiskFull(e) | Self::Failed(e) => e,
        }
    }

    fn of(e: &crate::Error) -> Self {
        let text = e.to_string();
        match e {
            crate::Error::NoSpace { .. } => Self::DiskFull(text),
            crate::Error::Io { source, .. } if crate::platform::disk::is_full(source) => Self::DiskFull(text),
            crate::Error::Io { source, .. } if source.kind() == std::io::ErrorKind::CrossesDevices => {
                Self::Own(text)
            }
            _ if text.contains(": HTTP 404") => Self::Unlisted(text),
            _ if text.starts_with(crate::updates::transfer::ADVICE)
                || text.starts_with("the download from ")
                || text.contains(": HTTP ") =>
            {
                Self::Offline(text)
            }
            _ => Self::Failed(text),
        }
    }
}

/// Gets the room addon `m` into the data folder `root` at the room's version from the registry (asked as `token`,
/// for an addon it shows only to some accounts), for room sessions, which turn it on ([`play_room_set`]), and tells
/// `report` how far it is. One installed here at that version is left as it is, and a new one stays off in the
/// player's own profile. A download that breaks off goes on from there the next time. A copy of it the registry doesn't
/// have is replaced only when the player `clicked`, and any copy it replaces is kept for a while
/// ([`crate::store::replaced`]). Gives a line for the log.
pub fn get_room_addon(
    root: &Path,
    token: Option<&str>,
    m: &MissingAddon,
    clicked: bool,
    report: &dyn Fn(Got),
) -> Result<String, NotGot> {
    get_room_addon_from(root, m, clicked, report, || {
        crate::catalog::fetch_one_as(root, &m.id, token)
    })
}

/// What the player has of `addon` that the registry doesn't, for the log: a version it never had, or a folder that
/// can't be read. None when nothing is here, or a version of the registry's.
fn own_copy(store: &super::addons::Store, addon: &crate::catalog::Addon) -> Option<String> {
    let (here, unreadable) = store.read();
    if let Some(u) = unreadable.iter().find(|u| u.id == addon.id) {
        return Some(format!("the {} here can't be read: {}", u.id, u.reason));
    }
    let have = &here.iter().find(|a| a.manifest.id == addon.id)?.manifest.version;
    let mut known = addon.versions.iter().chain(&addon.latest);
    (!known.any(|v| v.version == *have))
        .then(|| format!("the registry has no {} {have}, which is here", addon.id))
}

/// Says, for the log, that the copy of `id` here is on another disk than the data folder `root`.
fn on_another_disk(root: &Path, store: &super::addons::Store, id: &str) -> Option<String> {
    let dir = std::fs::canonicalize(store.addons_dir()).ok()?;
    let disk = |p: &Path| Some(crate::platform::disk::volume(p)?.id);
    let (addons, data) = (disk(&dir)?, disk(&std::fs::canonicalize(root).ok()?)?);
    (dir.join(id).exists() && addons != data)
        .then(|| format!("the {id} here is on another disk, in {}", dir.display()))
}

/// [`get_room_addon`] with what the registry says about the addon from `fetch`.
fn get_room_addon_from(
    root: &Path,
    m: &MissingAddon,
    clicked: bool,
    report: &dyn Fn(Got),
    fetch: impl FnOnce() -> Result<crate::catalog::Addon, crate::catalog::Trouble>,
) -> Result<String, NotGot> {
    use crate::catalog::{Stage, Trouble, requires::Event};
    let store = super::addons::Store::new(root);
    let here = store
        .read()
        .0
        .iter()
        .any(|a| a.manifest.id == m.id && a.manifest.version.to_string() == m.version);
    if here {
        return Ok(format!("{} {} is here already", m.id, m.version));
    }
    let was_on = store.on().iter().any(|a| a.manifest.id == m.id);
    let addon = fetch().map_err(|t| match t {
        Trouble::Failed(e) if e.contains("HTTP 404") => NotGot::Unlisted(e),
        Trouble::Offline(e) | Trouble::Failed(e) => NotGot::Offline(e),
    })?;
    let v = addon
        .listed()
        .into_iter()
        .find(|v| v.version.to_string() == m.version)
        .ok_or_else(|| NotGot::Unlisted(format!("the registry has no {} {}", m.id, m.version)))?;
    if !clicked && let Some(why) = own_copy(&store, &addon).or_else(|| on_another_disk(root, &store, &m.id)) {
        return Err(NotGot::Own(why));
    }
    report(Got::Found {
        name: addon.name.clone(),
        size: v.size,
    });
    let kept = store
        .install_for_room(root, &addon, v, clicked, &|e| {
            if let Event::Stage(stage) = e {
                report(match stage {
                    Stage::Downloading(n) => Got::Bytes(n),
                    Stage::Waiting => Got::Held,
                    Stage::Checking | Stage::Delta { .. } => return,
                    Stage::Verifying | Stage::Installing => Got::Installing,
                });
            }
        })
        .map_err(|e| NotGot::of(&e))?;
    if !was_on {
        store
            .set_enabled(&m.id, false)
            .map_err(|e| NotGot::Failed(format!("{}: {e}", m.id)))?;
    }
    let mut line = format!("installed {} {}", m.id, m.version);
    if let Some(kept) = kept {
        line += &format!(
            ", kept the copy it replaced as {}",
            kept.file_name().unwrap_or_default().display()
        );
        report(Got::Kept(kept));
    }
    Ok(line)
}

/// The room's addons `set` the data folder `root` hasn't installed at the room's version, with the version it has.
pub fn missing_room_addons(root: &Path, set: &[AddonAt]) -> Vec<MissingAddon> {
    let installed = super::addons::Store::new(root).read().0;
    set.iter()
        .filter(|a| {
            !installed
                .iter()
                .any(|i| i.manifest.id == a.id && i.manifest.version.to_string() == a.version)
        })
        .map(|a| MissingAddon {
            id: a.id.clone(),
            version: a.version.clone(),
            have: installed
                .iter()
                .find(|i| i.manifest.id == a.id)
                .map(|i| i.manifest.version.to_string()),
        })
        .collect()
}

/// The longest summary of a host's edit the module sends.
pub const SUMMARY_MAX: usize = 1000;
/// How many changes a summary names before it counts the rest.
const SUMMARY_NAMED: usize = 6;

/// What the host changed, for the players: the changes' labels in the order they were made, each once, the first
/// few named and the rest counted.
pub fn edit_summary<'a>(labels: impl IntoIterator<Item = &'a str>) -> String {
    let mut seen: Vec<&str> = Vec::new();
    for label in labels.into_iter().map(str::trim).filter(|l| !l.is_empty()) {
        if !seen.contains(&label) {
            seen.push(label);
        }
    }
    let mut text = seen
        .iter()
        .take(SUMMARY_NAMED)
        .copied()
        .collect::<Vec<_>>()
        .join("; ");
    if seen.len() > SUMMARY_NAMED {
        text.push_str(&format!("; and {} more", seen.len() - SUMMARY_NAMED));
    }
    match text.chars().count() > SUMMARY_MAX {
        true => text.chars().take(SUMMARY_MAX - 1).chain(['…']).collect(),
        false => text,
    }
}

/// A team on the team pick: free, or managed by another player.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub team: i64,
    pub name: String,
    pub taken: Option<String>,
}

/// A room as a player sees it before picking a team.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Look {
    pub code: String,
    pub name: String,
    pub host: String,
    /// Whether the host has shared the career yet.
    pub shared: bool,
    /// The ten teams a player can pick from.
    pub choices: Vec<Choice>,
    /// The team this player had in the career, which is still theirs.
    pub mine: Option<i64>,
    /// Why this computer can't play the career.
    pub problems: Vec<String>,
    /// The module can tell this room's addons before joining (`room.addons` with the code).
    pub room_addons: bool,
    /// The module says that the room is private. False for a public one, and from a module that doesn't say.
    pub private: bool,
}

/// A public room in the room list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Listed {
    pub code: String,
    pub name: String,
    pub host: Option<ListedHost>,
    pub members: u32,
    pub max_members: u32,
    /// The room's players, host first; empty from an older server.
    pub players: Vec<ListedPlayer>,
    /// Where the room's career is, as its host's launcher last reported it. None from an older server, or before the
    /// career is shared.
    pub career: Option<ListedCareer>,
}

/// A player of a listed room.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ListedPlayer {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub host: bool,
    /// The viewer's friend.
    pub friend: bool,
    /// The Formula 1 team they manage, once their game has synced.
    pub team: Option<i64>,
}

/// A listed room's career: its season, its round of the season and its game day, and how many addons it plays with.
/// Each is absent when the host's launcher didn't report it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ListedCareer {
    pub season: Option<i64>,
    pub round: Option<i64>,
    pub rounds: Option<i64>,
    pub day: Option<i64>,
    pub addon_count: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ListedHost {
    pub id: String,
    pub name: String,
}

/// Days of the room's career that the room server didn't have when its host left.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct LastDays {
    pub day: i64,
    /// Whether the room server has them now.
    pub saved: bool,
    /// The save on this computer that has them, such as `save4`. None when only the open game does.
    pub slot: Option<String>,
    /// Why they weren't saved.
    pub why: Option<String>,
}

impl LastDays {
    fn of(answer: Value) -> Option<Self> {
        serde_json::from_value(answer.get("last_days")?.clone()).ok()?
    }
}

/// A shared career the server keeps for this player.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Career {
    pub career_id: String,
    /// Whether this player owns it, which lets them host it.
    pub owned: bool,
    pub version: u64,
    /// When it last changed, in Unix seconds; 0 from a module that doesn't say.
    pub updated_at: i64,
    pub meta: Value,
    /// The players in it, its host first.
    pub members: Vec<CareerPlayer>,
    /// The invite code of the open room that plays it.
    pub room: Option<String>,
    /// Its save on the server.
    pub save: Option<StoredSave>,
    /// How this player gets rid of it, `delete` or `leave`; none from a server or module that can't do either.
    #[serde(deserialize_with = "or_none")]
    pub can: Option<String>,
}

/// A value this launcher can't read counts as not said, so a later server's never costs the player the whole list.
fn or_none<'de, D: serde::Deserializer<'de>, T: DeserializeOwned>(from: D) -> Result<Option<T>, D::Error> {
    let value = Value::deserialize(from)?;
    Ok(serde_json::from_value(value).ok().flatten())
}

/// The careers of a player, and the most a player can be in and store, when the module and the server say so.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Careers {
    pub careers: Vec<Career>,
    #[serde(deserialize_with = "or_none")]
    pub limit: Option<u64>,
    #[serde(deserialize_with = "or_none")]
    pub storage: Option<Storage>,
}

/// The bytes a player's careers take on the server, and how many they may take before a new one is refused.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct Storage {
    pub used: u64,
    pub limit: u64,
}

/// What became of this computer's save of a career that was deleted or left.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Dropped {
    /// The save that went to the module's folder of deleted careers, such as `save4`.
    pub moved: Option<String>,
    /// Saves of the career that are still in the game.
    pub stayed: Vec<String>,
    /// Why a save is still there that should have gone.
    pub trouble: Option<String>,
    /// How long the save that went is kept.
    pub days: u64,
}

/// The save the server keeps of a career.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct StoredSave {
    pub sha256: String,
}

/// The server's save of the room's career as the host last sent or took it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptSave {
    pub day: i64,
    pub sha256: String,
}

/// The copy of the server's save the module keeps while this computer hosts a room, as the server names it by its
/// checksum. None in no room, for a player who isn't the host, and when it can't be read.
pub fn kept_save(root: &Path) -> Option<KeptSave> {
    let bytes = std::fs::read(root.join(KEPT_SAVE)).ok()?;
    let day = super::saves::Save::parse(&bytes).ok()?.meta()?.day;
    (day > 0).then(|| KeptSave {
        day,
        sha256: crate::game_folder::baseline::sha256_bytes(&bytes),
    })
}

/// A player in a career the server keeps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CareerPlayer {
    pub user_id: String,
    pub name: String,
    pub owner: bool,
}

/// A refusal from the room server, or no answer at all (`status` 0).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Refusal {
    pub status: u16,
    /// The server's code for it, such as `unsupported` or `not_allowed`; empty when it gave none.
    pub reason: String,
    pub message: String,
}

impl Refusal {
    /// The module couldn't be loaded: refused for this account reads as `not_allowed`, none on the server as
    /// `unsupported`, and anything else as a passing failure.
    pub fn of(e: &Unavailable) -> Self {
        let (reason, message) = match e.kind {
            Kind::Refused if e.why.trim() == "none published" => (
                "unsupported",
                "the server doesn't offer F1 Manager 2024 multiplayer yet".to_owned(),
            ),
            Kind::Refused if e.status != 401 => ("not_allowed", e.why.clone()),
            _ => ("", e.why.clone()),
        };
        Self {
            status: e.status,
            reason: reason.into(),
            message,
        }
    }
}

/// The room's live connection.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "state", content = "why", rename_all = "snake_case")]
pub enum Link {
    /// In no room.
    Off,
    Connecting,
    Live,
    /// Lost; tried again shortly.
    Down(String),
    /// The room is gone for this player, and only joining or opening it again brings it back.
    Closed(String),
}

/// [`Live::link_code`] once the account opened the room on another computer.
pub const REPLACED: &str = "replaced";

/// What the room's watcher says now.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Live {
    /// None while no watcher runs.
    pub link: Option<Link>,
    /// Why there is no connection, as the module names it, such as [`REPLACED`]. None from an older module.
    pub link_code: Option<String>,
    /// How many seconds ago the room server's answer or its silence last gave `link`. None from an older module.
    pub link_age: Option<u64>,
    /// Whether each player's launcher is connected to the room, by account id.
    pub online: BTreeMap<String, bool>,
    /// The account ids of the players whose module is older than another player's.
    pub outdated: Vec<String>,
    /// The live room's state for this player, while a live session runs.
    #[serde(deserialize_with = "live_page")]
    pub live: Option<LivePage>,
}

/// The live page. One this launcher can't read is none, and the log says why: the room's connection beside it stands.
fn live_page<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<LivePage>, D::Error> {
    let page = Value::deserialize(d)?;
    Ok(serde_json::from_value(page).unwrap_or_else(|e| {
        lock(&LINES).add(format!(
            "the room's live page is not what the launcher reads: {e}"
        ));
        None
    }))
}

/// Which launcher flow a room from a link opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plays {
    Manager,
    Other,
}

/// What a new room plays: a career the server keeps for the player. Rooms are never made from a save: a new career
/// the game just made goes through [`Client::create_new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Career(String),
}

fn choose_args(token: &str, here: &Here, keep: Keep, save: &str) -> Value {
    json!({ "token": token, "here": here, "keep": keep, "save": save })
}

#[derive(Deserialize)]
struct Lines {
    lines: Vec<String>,
}

/// The answer to `careers`: the list alone from a module that doesn't know the limit.
fn careers_of(answer: Value) -> Result<Careers, String> {
    match answer {
        Value::Array(_) => serde_json::from_value(answer).map(|careers| Careers {
            careers,
            ..Careers::default()
        }),
        _ => serde_json::from_value(answer),
    }
    .map_err(|e| format!("the answer to `careers` is not what the launcher reads: {e}"))
}

impl Client {
    /// Opens the verified `module` for the data folder `data` and the room server `server`.
    pub fn open(module: &modules::Module, data: &Path, server: &str) -> Result<Client, OpenError> {
        let config = json!({
            "data": data,
            "server": server,
            "launcher": crate::updates::release::current_version().to_string(),
            "module": module.version,
        });
        let window = grant::Window::default();
        let held = window.clone();
        let root = data.to_path_buf();
        let hooks = Hooks {
            call: Box::new(move |request| {
                if request.get("op").and_then(Value::as_str) == Some("usage") {
                    return Ok(json!(usage::enabled(&root)));
                }
                grant::answer(request, &held, &grant::listed(), crate::catalog::now_secs())
                    .unwrap_or_else(|| host::answer(request))
            }),
            notify: Box::new(|_| {}),
        };
        Library::open(module, MODULE_ABI, &config, hooks).map(|library| Client {
            library,
            window,
            data: data.to_path_buf(),
            first: Mutex::default(),
        })
    }

    fn call(&self, op: &str, args: Value) -> Result<Value, String> {
        self.library.call(op, args)
    }

    fn read<T: DeserializeOwned>(&self, op: &str, args: Value) -> Result<T, String> {
        serde_json::from_value(self.call(op, args)?)
            .map_err(|e| format!("the answer to `{op}` is not what the launcher reads: {e}"))
    }

    /// The room this launcher is in, if any.
    pub fn room(&self) -> Option<Room> {
        serde_json::from_value(self.call("room", Value::Null).ok()?).ok()
    }

    /// The public rooms of F1 Manager 2024 for the signed-in session `token`.
    pub fn rooms(&self, token: &str) -> Result<Vec<Listed>, Refusal> {
        #[derive(Deserialize)]
        struct Answer {
            #[serde(default)]
            rooms: Vec<Listed>,
            #[serde(default)]
            refused: Option<Refusal>,
        }
        let answer: Answer = self
            .read("rooms", json!({ "token": token }))
            .map_err(|message| Refusal {
                message,
                ..Refusal::default()
            })?;
        match answer.refused {
            Some(r) => Err(r),
            None => Ok(answer.rooms),
        }
    }

    /// The careers the server keeps for this player.
    pub fn careers(&self, token: &str) -> Result<Vec<Career>, String> {
        self.read("careers", json!({ "token": token }))
    }

    /// The addons the career of `room` states on the server ([`stated_addons`]), None when the server doesn't say.
    pub fn room_states(&self, token: &str, room: &Room) -> Option<Vec<AddonAt>> {
        let id = room.career.as_ref().filter(|_| room.room_addons)?;
        let careers = self.careers(token).ok()?;
        stated_addons(&careers.iter().find(|c| c.career_id == *id)?.meta)
    }

    /// The same with the most careers this player can be in and what they store.
    pub fn careers_limited(&self, token: &str) -> Result<Careers, String> {
        careers_of(self.call("careers", json!({ "token": token, "limited": true }))?)
    }

    /// Deletes this player's career `id` for every player (`everyone`), or leaves another player's. The game must be
    /// closed and this launcher in no room.
    pub fn drop_career(&self, token: &str, here: &Here, id: &str, everyone: bool) -> Result<Dropped, String> {
        self.read(
            "career.drop",
            json!({ "token": token, "here": here, "career": id, "everyone": everyone }),
        )
    }

    /// Opens a room that plays the career of `source`, with this player (`user`) as its host, listed when `public`.
    pub fn create(
        &self,
        token: &str,
        user: &str,
        here: &Here,
        source: &Source,
        public: bool,
    ) -> Result<Room, String> {
        let mut args = json!({ "token": token, "user": user, "here": here, "public": public });
        match source {
            Source::Career(id) => args["career"] = json!(id),
        }
        self.read("create", args)
    }

    /// Opens a room that plays the new career the game just saved into `slot` (a file in the saves folder), named
    /// `name` when given, listed when `listed`. The module checks the career is new and marks it multiplayer's.
    pub fn create_new(
        &self,
        token: &str,
        user: &str,
        here: &Here,
        slot: &Path,
        name: Option<&str>,
        listed: bool,
    ) -> Result<Room, String> {
        let args = json!({
            "token": token, "user": user, "here": here, "save": slot, "name": name, "listed": listed
        });
        self.read("room.create_new", args)
    }

    /// Joins the room `code` and reads its career's teams for the team pick.
    pub fn look(&self, token: &str, user: &str, here: &Here, code: &str) -> Result<Look, String> {
        self.read(
            "look",
            json!({ "token": token, "user": user, "here": here, "code": code }),
        )
    }

    /// Frees the team of the player `user`, who is away, for anyone to take. They stay in the career.
    pub fn free_team(&self, user: &str) -> Result<Room, String> {
        self.read("team.free", json!({ "user": user }))
    }

    /// The game of the room `code` from a link that doesn't say it.
    pub fn plays(&self, token: &str, code: &str) -> Plays {
        match self.call("plays", json!({ "token": token, "code": code })) {
            Ok(v) if v == "manager" => Plays::Manager,
            _ => Plays::Other,
        }
    }

    /// Joins the room `code` to manage the team `team`, as the account `user` whose display name is `display`.
    pub fn join(
        &self,
        token: &str,
        user: &str,
        display: &str,
        here: &Here,
        code: &str,
        team: Option<i64>,
    ) -> Result<Room, String> {
        self.read(
            "join",
            json!({ "token": token, "user": user, "display": display, "here": here, "code": code,
                    "team": team.unwrap_or(-1), "spectator": team.is_none() }),
        )
    }

    /// Leaves the room `code` on the server after a look that didn't end in a join.
    pub fn forget(&self, token: &str, code: &str) -> Result<(), String> {
        self.call("forget", json!({ "token": token, "code": code }))
            .map(drop)
    }

    /// Leaves the room this launcher is in. The career's save stays in its slot. Gives what became of the host's days
    /// that the room server didn't have; None when there were none or the module doesn't say.
    pub fn leave(&self, token: &str) -> Result<Option<LastDays>, String> {
        self.call("leave", json!({ "token": token })).map(LastDays::of)
    }

    /// Opens the room again for its career after it closed, as its host.
    pub fn reopen(&self, token: &str, here: &Here) -> Result<Room, String> {
        self.read("reopen", json!({ "token": token, "here": here }))
    }

    /// Joins the host's new room `code` for the same career after the old room closed.
    pub fn rejoin(&self, token: &str, here: &Here, code: &str) -> Result<Room, String> {
        self.read("rejoin", json!({ "token": token, "here": here, "code": code }))
    }

    /// Starts the room's watcher with the signed-in session `token`, or keeps the one running with it.
    pub fn live_start(&self, token: &str, here: &Here) -> Result<(), String> {
        self.call("live.start", json!({ "token": token, "here": here }))
            .map(drop)
    }

    /// Stops the room's watcher.
    pub fn live_stop(&self) {
        self.call("live.stop", Value::Null).ok();
    }

    /// What the room's watcher says now.
    pub fn live(&self) -> Live {
        self.read("live.state", Value::Null).unwrap_or_default()
    }

    /// The room's manager deals as player `player` sees them (the host's book, filtered to the deals they are in).
    pub fn deals(&self, player: &str) -> Result<Vec<Value>, String> {
        let answer: Value = self.read("deals.book", json!({ "player": player }))?;
        Ok(answer["deals"].as_array().cloned().unwrap_or_default())
    }

    /// Sends a deal topic (`deals.offer`, `deals.counter`, `deals.accept`, `deals.decline`) to the room's host.
    pub fn deal_send(&self, topic: &str, body: Value) -> Result<(), String> {
        self.call("deals.send", json!({ "topic": topic, "body": body }))
            .map(drop)
    }

    /// The host's DB Editor opened (`on`) or closed the room's career: players' copies wait while it is open.
    pub fn career_editing(&self, on: bool) -> Result<Room, String> {
        self.read("career.editing", json!({ "on": on }))
    }

    /// The host's DB Editor saved the room's save at `save`, changing what `summary` says: the module sends it to
    /// the room as the host's edit, which the players take before their next session.
    pub fn career_edited(
        &self,
        token: &str,
        here: &Here,
        save: &Path,
        summary: &str,
    ) -> Result<Room, String> {
        self.read(
            "career.edited",
            json!({ "token": token, "here": here, "save": save, "summary": summary }),
        )
    }

    /// The host's answer to [`Room::choice`]: the room goes on from the save `keep` names. `save` is
    /// [`SaveChoice::save`]; refused when the module asks about another save by now. This only records the answer: the
    /// module copies the other save to the backups and replaces it with the next upload or start.
    pub fn career_choose(&self, token: &str, here: &Here, keep: Keep, save: &str) -> Result<Room, String> {
        self.read("career.choose", choose_args(token, here, keep, save))
    }

    /// Puts a save of the room's career back where [`Room::save_missing`] says there is none: this computer's furthest,
    /// or the room server's when it has none. Only while the game is closed.
    pub fn career_put_back(&self, token: &str, here: &Here) -> Result<Room, String> {
        self.read("career.put_back", json!({ "token": token, "here": here }))
    }

    /// The room's addons next to the ones on here: the room this launcher is in, or with `code` a room looked at and
    /// not joined yet.
    pub fn room_addons(&self, token: &str, here: &Here, code: Option<&str>) -> Result<RoomAddons, String> {
        let mut args = json!({ "token": token, "here": here });
        if let Some(code) = code {
            args["code"] = json!(code);
        }
        self.read("room.addons", args)
    }

    /// The host's "Update room addons" between sessions: the addons on in `here` become the room's set, which goes to
    /// the players with a new version right away. Refused, naming them, for addons the registry doesn't offer.
    pub fn room_addons_update(&self, token: &str, here: &Here) -> Result<Room, String> {
        self.read("room.addons.update", json!({ "token": token, "here": here }))
    }

    /// The DB Editor's save of the room's career for a script: sets the cells `set` in the room's save at `save` on
    /// the host's launcher, writes it after a backup and sends it to the room as the host's edit, with `summary` or
    /// the cells set as its summary.
    pub fn career_edit(
        &self,
        token: &str,
        here: &Here,
        save: &Path,
        set: &[CellSet],
        summary: Option<&str>,
    ) -> Result<Room, String> {
        self.read(
            "career.edit",
            json!({ "token": token, "here": here, "save": save, "set": set, "summary": summary }),
        )
    }

    /// Sets what the game does at its main menu when the launcher starts it for the room: load the room's slot, or
    /// run New Career for the room and save it into a new slot. Set it after the room is open and before
    /// [`Client::session_start`]; it replaces an earlier intent and forgets its outcome.
    pub fn set_launch_intent(&self, intent: &launch::LaunchIntent) -> Result<(), String> {
        launch::keep_trace(&self.data.join("games").join("f1_manager_24"));
        self.call("launch.set", json!({ "intent": intent }))?;
        if let launch::LaunchIntent::Create { career, .. } = intent {
            look::start_as(&self.data, Some(look::Look::of_new(career.as_deref())));
        }
        Ok(())
    }

    /// How the game's launch went: poll it while the game runs. `Created { slot }` is the launcher's cue to hand the
    /// slot to the module (`room.create_new`).
    pub fn launch_outcome(&self) -> Result<launch::LaunchOutcome, String> {
        self.read("launch.outcome", Value::Null)
    }

    /// Forgets the launch intent and its outcome.
    pub fn clear_launch_intent(&self) -> Result<(), String> {
        self.call("launch.clear", Value::Null).map(drop)
    }

    /// Proposes a trade to the player `to`: this player's drivers `give` for theirs `get`, with `cash` from this player
    /// to them (negative: the other way). Refused with the game's reason when this player's copy of the career
    /// wouldn't allow it.
    pub fn trade_propose(
        &self,
        token: &str,
        to: &str,
        give: &[i64],
        get: &[i64],
        cash: i64,
        note: &str,
    ) -> Result<Trade, String> {
        self.read(
            "trade.propose",
            json!({ "token": token, "to": to, "give": give, "get": get, "cash": cash, "note": note }),
        )
    }

    /// The trades this player is in; the host's, every one of the career.
    pub fn trades(&self, token: &str) -> Result<Vec<Trade>, String> {
        #[derive(Deserialize)]
        struct Trades {
            trades: Vec<Trade>,
        }
        self.read::<Trades>("trade.list", json!({ "token": token }))
            .map(|t| t.trades)
    }

    /// This player's `accept`, `decline` or `withdraw` of the trade `id`.
    pub fn trade_act(&self, token: &str, id: &str, action: &str) -> Result<Trade, String> {
        let op = match action {
            "accept" => "trade.accept",
            "decline" => "trade.decline",
            "withdraw" => "trade.withdraw",
            other => return Err(format!("a trade can't be `{other}`")),
        };
        self.read(op, json!({ "token": token, "id": id }))
    }

    /// The drivers of this player's team and of the player `with`'s, each with what stops a trade of them.
    pub fn trade_drivers(&self, with: &str) -> Result<TradeDrivers, String> {
        self.read("trade.drivers", json!({ "with": with }))
    }

    /// Reports this computer's live-ready check for the room, the launcher's `live.report`.
    pub fn live_report(&self, here: &Here, report: &report::Report) -> Result<(), String> {
        self.call("live.report", json!({ "here": here, "live": report }))
            .map(drop)
    }

    /// The players of the host's room whose launcher hasn't said yet what their game can do; none from a module that
    /// can't tell. [`Client::session_start`] doesn't need them all: a module that can tell starts without.
    pub fn live_silent(&self) -> Vec<String> {
        #[derive(Deserialize)]
        struct Answer {
            players: Vec<String>,
        }
        self.read::<Answer>("live.silent", Value::Null)
            .map(|a| a.players)
            .unwrap_or_default()
    }

    /// The host's advance without `member`: the days, or the session start, go on without them.
    pub fn live_without(&self, member: &str) -> Result<(), String> {
        self.call("live.without", json!({ "member": member })).map(drop)
    }

    /// The host's choice whether days go into each game without a load, from the next day on. It stays with the room.
    pub fn days_in_place(&self, on: bool) -> Result<Room, String> {
        self.read("room.days_in_place", json!({ "on": on }))
    }

    /// Gets the room ready before the launcher starts the game for it in the copy `game_dir`: the room's save synced
    /// and in the list the game reads at start, the player's own autosave kept aside, and the in-game page's bridge.
    /// From here to [`Client::session_exited`], a module that runs live sessions may ask `native.grant` for the room.
    /// Gives a line for anything that went wrong, and refuses the start of a room session the module can't make live.
    pub fn session_start(&self, game_dir: &Path) -> Result<Vec<String>, String> {
        room_save::forget();
        self.window
            .open(grant::Opened::of(self.room().as_ref(), game_dir));
        if let Some(room) = self.room().filter(|r| !r.host)
            && let Some(dir) = super::saves::folder_for(Some(game_dir))
        {
            own_saves::copy_in_background(self.data.clone(), dir, room.slot, |line| lock(&LINES).add(line));
        }
        match self.read::<Lines>("session.start", Value::Null) {
            Ok(mut a) => {
                a.lines.extend(self.play_rooms_look());
                a.lines
                    .extend(room_save::ready(self.room().and_then(|r| r.slot).as_deref()));
                Ok(a.lines)
            }
            Err(e) if self.room().is_some() => Err(e),
            Err(e) => Ok(vec![e]),
        }
    }

    /// The game is built with the look of the room's career, not of the newest save on this computer. A room without a
    /// career keeps the look of the one its game makes. Gives a line with the reason.
    fn play_rooms_look(&self) -> Option<String> {
        let room = self.room().filter(|r| r.career.is_some())?;
        let look = look::Look::of_room(&self.data, room.slot.as_deref(), room.career_type.as_ref());
        let line = format!("cars and pictures of career {}: {}", look.id_or_stock(), look.why);
        look::start_as(&self.data, Some(look));
        Some(line)
    }

    /// Goes on with the room's game that is open already in the copy `game_dir`, started by an earlier launcher with
    /// `grant`, which this launcher owns from here to [`Client::session_exited`]. Nothing is synced, no save is put in
    /// place and no career is loaded: the game holds it. Gives a line for what it did.
    pub fn session_attach(
        &self,
        game_dir: &Path,
        grant: &super::native::Grant,
    ) -> Result<Vec<String>, String> {
        let mut lines = self
            .read::<Lines>("session.attach", json!({ "room": grant.room, "grant": grant }))?
            .lines;
        self.window
            .open(grant::Opened::of(self.room().as_ref(), game_dir));
        super::native::take_grant(game_dir, grant).map_err(|e| e.to_string())?;
        lines.extend(self.play_rooms_look());
        Ok(lines)
    }

    /// After the game the launcher started for the room closed, or a start that didn't start it: the bridge stops,
    /// the career's newest save goes into the room's slot, and the player's own autosave comes back.
    pub fn session_exited(&self) -> Vec<String> {
        let mut lines = self
            .read::<Lines>("session.exited", Value::Null)
            .map_or_else(|e| vec![e], |a| a.lines);
        look::start_as(&self.data, None);
        room_save::forget();
        own_saves::told(&self.data);
        lines.extend(self.end_first_start());
        lines.extend(self.window.end());
        lines
    }

    /// Settles a room session that ended while no launcher watched, once the game is closed.
    pub fn settle(&self, here: &Here) -> Vec<String> {
        own_saves::putting_back(&self.data, || {
            self.read::<Lines>("settle", json!({ "here": here }))
                .map_or_else(|e| vec![e], |a| a.lines)
        })
    }

    /// Whether the room's career replaced a save of this player's own in the slot of `room`: one that was there and was
    /// not what the room had written. The old file is in the save backups. Until the room's game is closed again.
    pub fn replaced_own_save(&self, room: &Room) -> bool {
        !room.host
            && room
                .slot
                .as_ref()
                .is_some_and(|slot| own_saves::replaced(&self.data, slot))
    }
}
