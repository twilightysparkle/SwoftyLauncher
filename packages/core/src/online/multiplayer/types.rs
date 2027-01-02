//! The data the session module reports, as the pages render it. Field names are the module's JSON.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::row_ids::Overrides;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Category {
    #[serde(rename = "f1-2026")]
    F12026,
    #[serde(rename = "f1-2025")]
    F12025,
}

impl Category {
    pub fn as_str(self) -> &'static str {
        match self {
            Category::F12026 => "f1-2026",
            Category::F12025 => "f1-2025",
        }
    }
}

impl std::fmt::Display for Category {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Screen {
    MainMenu,
    LanLobby,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    None,
    Host,
    Client,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cover {
    pub step: String,
    pub percent: u8,
}

/// The step a game names while its cover is lifted and the player has its menus (`LIFTED_STEP` in the core's
/// room_cover_logic.hpp).
pub const LIFTED_STEP: &str = "Waiting for you in F1 25";

/// The steps a game names while it tells the player that it has no profile, with its cover gone (`save_step` in the
/// core's room_cover_logic.hpp).
pub const SAVE_STEPS: [&str; 2] = ["F1 25 didn't load your save", "F1 25 hasn't loaded your save yet"];

/// What the game last reported about itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameStatus {
    pub screen: Screen,
    pub in_session: bool,
    pub role: Role,
    #[serde(default)]
    pub configured: bool,
    #[serde(default, rename = "self")]
    pub self_member: u8,
    #[serde(default)]
    pub base: u16,
    #[serde(default)]
    pub cover: Option<Cover>,
    #[serde(default)]
    pub room_failed: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
}

impl GameStatus {
    /// The launch cover hides the game's own menus now.
    pub fn covered(&self) -> bool {
        self.cover
            .as_ref()
            .is_some_and(|c| c.step != LIFTED_STEP && !SAVE_STEPS.contains(&c.step.as_str()))
    }
}

/// The content name of the F1 2026 cars in [`RoomContent::host`].
pub const F1_2026: &str = "f1_2026";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub avatar: Option<String>,
}

/// What a room is for: races, or one 2-player career.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomMode {
    #[default]
    Race,
    Career,
}

impl RoomMode {
    pub fn is_race(&self) -> bool {
        *self == Self::Race
    }
}

impl<'de> Deserialize<'de> for RoomMode {
    /// A mode this launcher doesn't know reads as a race room, as does a module or a server that names none.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match Value::deserialize(d)?.as_str() {
            Some("career") => Self::Career,
            _ => Self::Race,
        })
    }
}

/// How many players a career room holds.
pub const CAREER_PLAYERS: u8 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub public: bool,
    pub max_members: u8,
    pub category: Category,
    /// A race room leaves it out, so a module from before career rooms takes its settings.
    #[serde(default, skip_serializing_if = "RoomMode::is_race")]
    pub mode: RoomMode,
    /// The career a career room continues; `None` starts a new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub career_id: Option<String>,
    /// A new career's kind ([`CareerKind`]); a continued career keeps its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// A new career's setup, kept by the room server as sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<Value>,
    /// The addons a new career's set is made from ([`SetCandidate`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidates: Option<Vec<SetCandidate>>,
}

impl RoomSettings {
    /// [`RoomInfo::takes_any_addon`] of the room these settings open.
    pub fn takes_any_addon(&self) -> bool {
        !self.public && self.mode.is_race()
    }
}

impl Default for RoomSettings {
    fn default() -> Self {
        Self {
            name: None,
            public: true,
            max_members: 10,
            category: Category::F12026,
            mode: RoomMode::Race,
            career_id: None,
            kind: None,
            setup: None,
            candidates: None,
        }
    }
}

impl RoomSettings {
    /// A career room's settings: two players, continuing `career_id` or starting a new career. It is never
    /// listed: whoever joined a listed one would become the career's partner for good.
    pub fn career(name: Option<String>, career_id: Option<String>) -> Self {
        Self {
            name,
            public: false,
            max_members: CAREER_PLAYERS,
            mode: RoomMode::Career,
            career_id,
            ..Self::default()
        }
    }

    /// A new career's room with its `kind`, `setup` and the `candidates` its addon set is made from.
    pub fn new_career(
        name: Option<String>,
        kind: CareerKind,
        setup: Option<Value>,
        candidates: Vec<SetCandidate>,
    ) -> Self {
        Self {
            kind: Some(kind.as_str().to_owned()),
            setup,
            candidates: Some(candidates),
            ..Self::career(name, None)
        }
    }
}

/// What a career played in a room is: the game's own season, the F1 2026 season, or a career that moves
/// through the seasons.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum CareerKind {
    #[default]
    Standard,
    F12026,
    Progressive,
}

impl CareerKind {
    pub const ALL: [CareerKind; 3] = [Self::Standard, Self::F12026, Self::Progressive];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard_2025",
            Self::F12026 => "f1_2026",
            Self::Progressive => "progressive",
        }
    }

    /// The kind the room server names; a career it names none for is a standard one.
    pub fn of(name: Option<&str>) -> Option<Self> {
        match name.map(str::trim) {
            None | Some("" | "standard_2025") => Some(Self::Standard),
            Some("f1_2026") => Some(Self::F12026),
            Some("progressive") => Some(Self::Progressive),
            Some(_) => None,
        }
    }

    /// The addons a career of this kind can't be played without, whether or not the player has them on: its own
    /// addon first, then the ones that addon requires.
    pub fn addons(self) -> &'static [&'static str] {
        match self {
            Self::Standard => &[],
            Self::F12026 => &[F1_2026_ADDON],
            Self::Progressive => &[PROGRESSIVE_ADDON, MY_TEAM_EXISTING_ADDON],
        }
    }

    /// The options a career of this kind sets on its own addon from the career's `setup`: Progressive's
    /// starting season, career type and R&D mode. Empty for a kind with no such options or a setup without them.
    pub fn setup_options(self, setup: Option<&Value>) -> BTreeMap<String, Value> {
        let mut out = BTreeMap::new();
        let Some(setup) = setup.filter(|_| self == Self::Progressive) else {
            return out;
        };
        if let Some(year) = setup.get("start_year").and_then(Value::as_u64) {
            out.insert("start_season".to_owned(), Value::String(year.to_string()));
        }
        if let Some(single) = setup.get("single_season").and_then(Value::as_bool) {
            let kind = if single { "single" } else { "progressive" };
            out.insert("career_type".to_owned(), Value::String(kind.to_owned()));
        }
        if let Some(rnd) = setup
            .get("rnd_mode")
            .and_then(Value::as_str)
            .filter(|r| !r.is_empty())
        {
            out.insert("rnd_mode".to_owned(), Value::String(rnd.to_owned()));
        }
        out
    }

    /// Whether `id` is an addon some kind of career brings along by itself.
    pub fn brought(id: &str) -> bool {
        Self::ALL.iter().any(|k| k.addons().contains(&id))
    }

    /// The seasons a new career of this kind with `setup` plays on SWOFTY season addons: [`Self::seasons_at`]
    /// its starting season.
    pub fn seasons(self, setup: Option<&Value>) -> Vec<u16> {
        self.seasons_at(setup, None)
    }

    /// The seasons a Progressive career with `setup` needs SWOFTY season addons for while it plays `now`
    /// (its starting season when `None`): that season, and the one after it unless it plays a single season.
    /// Seasons from [`PACKLESS_FROM`] on need no season addon.
    pub fn seasons_at(self, setup: Option<&Value>, now: Option<u16>) -> Vec<u16> {
        let Some(setup) = setup.filter(|_| self == Self::Progressive) else {
            return Vec::new();
        };
        let Some(start) = setup
            .get("start_year")
            .and_then(Value::as_u64)
            .and_then(|y| u16::try_from(y).ok())
        else {
            return Vec::new();
        };
        let single = setup.get("single_season").and_then(Value::as_bool) == Some(true);
        let from = if single {
            start
        } else {
            now.map_or(start, |now| now.max(start))
        };
        let last = if single { from } else { from.saturating_add(1) };
        (from..=last).filter(|y| *y < PACKLESS_FROM).collect()
    }

    /// The addons a new career of this kind with `setup` plays: [`Self::set_addons_at`] its starting season.
    pub fn set_addons(self, setup: Option<&Value>) -> Vec<String> {
        self.set_addons_at(setup, None)
    }

    /// The addons a career of this kind with `setup` plays while in season `now`, made from the career and
    /// never from a player's profile, in load order: each season's SWOFTY addon with its Real Liveries
    /// companion ([`Self::seasons_at`]), the kind's own addons, then the Co-op Career Editor. A companion the
    /// Addon Browser doesn't offer is left out ([`is_companion`]); the rest are needed.
    pub fn set_addons_at(self, setup: Option<&Value>, now: Option<u16>) -> Vec<String> {
        let mut out = season_addons(&self.seasons_at(setup, now));
        out.extend(self.addons().iter().map(|id| (*id).to_owned()));
        out.push(COOP_EDITOR_ADDON.to_owned());
        out
    }

    /// The content every player of a career of this kind must own.
    pub fn needs(self) -> Option<&'static str> {
        (self == Self::F12026).then_some(F1_2026)
    }
}

/// The addon that plays an F1 2026 career in a room.
pub const F1_2026_ADDON: &str = "swofty.coop-f1-2026";
/// The addon that plays a career through the seasons.
pub const PROGRESSIVE_ADDON: &str = "swofty.swofty-seasons-progressive";
/// The addon Progressive requires, so a Progressive career's set carries it too.
pub const MY_TEAM_EXISTING_ADDON: &str = "swofty.my-team-existing";
/// The editor every Co-op career's set carries.
pub const COOP_EDITOR_ADDON: &str = "swofty.coop-career-editor";
/// The first season Progressive plays without a SWOFTY season addon.
pub const PACKLESS_FROM: u16 = 2025;
const SEASON_ADDON: &str = "swofty.swofty-seasons-";
const COMPANION_SUFFIX: &str = "-real";

/// The SWOFTY addon of `year`'s season.
pub fn season_addon(year: u16) -> String {
    format!("{SEASON_ADDON}{year}")
}

/// The Real Liveries companion of `year`'s SWOFTY addon.
pub fn companion_addon(year: u16) -> String {
    format!("{SEASON_ADDON}{year}{COMPANION_SUFFIX}")
}

/// The season of a SWOFTY season addon, and whether it is the Real Liveries companion.
pub fn season_of(id: &str) -> Option<(u16, bool)> {
    let rest = id.strip_prefix(SEASON_ADDON)?;
    let (year, companion) = match rest.strip_suffix(COMPANION_SUFFIX) {
        Some(year) => (year, true),
        None => (rest, false),
    };
    (year.len() == 4 && year.bytes().all(|b| b.is_ascii_digit()))
        .then(|| year.parse().ok())
        .flatten()
        .map(|y| (y, companion))
}

/// Whether a career plays on without `id` when the Addon Browser doesn't offer it: a Real Liveries companion.
pub fn is_companion(id: &str) -> bool {
    season_of(id).is_some_and(|(_, companion)| companion)
}

/// Each of `years`' SWOFTY season addon followed by its Real Liveries companion.
pub fn season_addons(years: &[u16]) -> Vec<String> {
    years
        .iter()
        .flat_map(|year| [season_addon(*year), companion_addon(*year)])
        .collect()
}

/// Where `id` sorts in a career's load order: the season addons first, by season with each companion after its
/// season, then the rest, which a stable sort keeps as they were.
pub fn load_rank(id: &str) -> (bool, u16, bool) {
    season_of(id).map_or((true, 0, false), |(year, companion)| (false, year, companion))
}

/// The season a Progressive career plays, from its addons' shared state (`{addon: {version, data}}`, the
/// career's newest copy on the room server): the season Progressive last applied, else the one it started in.
pub fn progressive_season(shared: &Value) -> Option<u16> {
    let entry = shared.get(PROGRESSIVE_ADDON)?.get("data")?.get("entry")?;
    let year = |key: &str| {
        entry
            .get(key)
            .and_then(Value::as_u64)
            .filter(|y| *y > 0)
            .and_then(|y| u16::try_from(y).ok())
    };
    year("applied_year").or_else(|| year("start"))
}

/// One addon a career's set is made from, as the room server takes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetCandidate {
    pub id: String,
    pub name: String,
    pub version: String,
    /// The SHA-256 of the Addon Browser download, in lowercase.
    pub registry: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub builtin: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cosmetic: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<BTreeMap<String, Value>>,
}

/// An addon of a career's set, or one left out of it with `why` and what it `needs`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetEntry {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub builtin: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    /// The names of `needs`, in its order, as the room server names them: an addon that is off or not installed
    /// is in neither of a verdict's lists.
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Vec::is_empty")]
    pub needs_names: Vec<String>,
}

impl SetEntry {
    /// The name to show: the addon's, else its id.
    pub fn label(&self) -> &str {
        if self.name.trim().is_empty() {
            &self.id
        } else {
            &self.name
        }
    }
}

/// The room server's answer on a set made from candidates: the addons it uses, the ones it leaves out and
/// why, and the ones each player keeps as their own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetVerdict {
    #[serde(default)]
    pub policy: String,
    #[serde(default, deserialize_with = "lenient")]
    pub uses: Vec<SetEntry>,
    #[serde(default, deserialize_with = "lenient")]
    pub left_out: Vec<SetEntry>,
    #[serde(default, deserialize_with = "lenient")]
    pub cosmetic: Vec<SetEntry>,
}

/// The answer to updating a saved career's set: the new set's revision and verdict, and the addons it
/// drops, with the ones that hold shared career data.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetUpdate {
    #[serde(default, deserialize_with = "id_text")]
    pub career_id: Option<String>,
    #[serde(default)]
    pub rev: u64,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(flatten)]
    pub verdict: SetVerdict,
    #[serde(default, deserialize_with = "lenient")]
    pub dropped: Vec<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub dropped_with_data: Vec<String>,
    /// Whether an addon that joins the career now gets ids of its own there that stay the same for both players.
    /// `None` from a room server that doesn't keep them for addons that join later.
    #[serde(default)]
    pub later_ids: Option<bool>,
    /// The addons that join the career and can't be in one build with another of its addons.
    #[serde(default, deserialize_with = "lenient")]
    pub conflicts: Vec<SetConflict>,
}

/// Two addons of a set, by name, of which one declares that it conflicts with the other.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetConflict {
    pub addon: String,
    pub other: String,
}

/// A saved career's set as the careers list sums it up.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetSummary {
    #[serde(default)]
    pub rev: u64,
    #[serde(default)]
    pub digest: Option<String>,
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub left_out: u32,
}

/// A room's career set as the room server keeps it: the addons, the ones left out, and the ones the Addon
/// Browser no longer has.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CareerSet {
    #[serde(default)]
    pub rev: u64,
    #[serde(default)]
    pub digest: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub set: Vec<SetEntry>,
    #[serde(default, deserialize_with = "lenient")]
    pub left_out: Vec<SetEntry>,
    #[serde(default, deserialize_with = "lenient")]
    pub unavailable: Vec<SetEntry>,
}

/// A career's set as a game is built from it, in the shape of [`HostPrint`]'s addons and options.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CareerProfile {
    #[serde(default)]
    pub rev: u64,
    #[serde(default, deserialize_with = "lenient")]
    pub addons: Vec<HostAddon>,
    #[serde(default, deserialize_with = "lenient")]
    pub options: BTreeMap<String, BTreeMap<String, Value>>,
}

/// One member's problem with a career room's terms, in the room server's words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermsProblem {
    #[serde(default)]
    pub member: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub me: bool,
    #[serde(default)]
    pub lack: String,
    pub text: String,
}

/// What a career room plays, from a module and a room server that keep it: the career's kind and setup, its
/// set and the profile both games are built from, and what each member lacks of it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CareerTerms {
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub setup: Option<Value>,
    #[serde(default)]
    pub needs: Option<String>,
    #[serde(default)]
    pub plan: bool,
    #[serde(default, deserialize_with = "lenient")]
    pub addons: Option<CareerSet>,
    #[serde(default, deserialize_with = "lenient")]
    pub profile: Option<CareerProfile>,
    #[serde(default, deserialize_with = "lenient")]
    pub cosmetic: Vec<SetEntry>,
    #[serde(default, deserialize_with = "lenient")]
    pub problems: Vec<TermsProblem>,
    #[serde(default, deserialize_with = "lenient")]
    pub refused: Vec<SetEntry>,
}

impl CareerTerms {
    /// The ids the career's set leaves out, which stay off in its profile whatever this launcher makes of them.
    pub fn left_out(&self) -> Vec<String> {
        self.addons
            .iter()
            .flat_map(|s| &s.left_out)
            .map(|e| e.id.clone())
            .collect()
    }
}

/// A career's id as text, from a module that sends it as text or as the game's number.
fn id_text<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(id) => Some(id).filter(|id| !id.is_empty()),
        Value::Number(id) => Some(id.to_string()),
        _ => None,
    })
}

/// A member of a [`Career`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CareerMember {
    pub user_id: String,
    pub name: String,
    #[serde(default)]
    pub avatar: Option<String>,
}

/// One of the player's 2-player careers, as the room server lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Career {
    pub career_id: String,
    /// When it was created and last saved, in Unix seconds.
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
    /// One higher with each save.
    #[serde(default)]
    pub version: u64,
    /// The kind of career ([`CareerKind`]), from a server that names it.
    #[serde(default, alias = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The career's setup, as its host made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<Value>,
    /// The career's addon set, from a server that keeps one; `None` for a career from before sets.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub addons: Option<SetSummary>,
    /// The user id of the member who started it, who alone can delete it.
    #[serde(default)]
    pub owner: String,
    /// Whether the signed-in player is that member. A server that doesn't say leaves it false.
    #[serde(default)]
    pub owned: bool,
    #[serde(default)]
    pub members: Vec<CareerMember>,
    /// The code of the open room that plays it now.
    #[serde(default)]
    pub room: Option<String>,
    /// Who hosts `room`, from a server that says.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub room_host: Option<CareerMember>,
    /// Whether `room` only waits for its host, who lost the connection.
    #[serde(default, deserialize_with = "lenient")]
    pub room_held: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomSummary {
    pub code: String,
    pub name: String,
    pub host: User,
    pub members: u32,
    pub max_members: u32,
    pub category: String,
    #[serde(default)]
    pub mode: RoomMode,
    #[serde(default)]
    pub digest: Option<String>,
    #[serde(default)]
    pub addons: Option<RoomAddons>,
    #[serde(default)]
    pub created_at: u64,
    /// Who is in the room, the host first, from a server that lists them; `members` stays the count.
    #[serde(default)]
    pub players: Vec<RoomPlayer>,
}

/// Someone in an open room, as the room list shows them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomPlayer {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub host: bool,
    /// Only the caller's friends carry it.
    #[serde(default)]
    pub friend: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomAddons {
    pub count: u32,
    #[serde(default)]
    pub tracks: Vec<String>,
    #[serde(default)]
    pub list: Vec<RoomAddon>,
    /// The host's launcher version, from a server that lists it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launcher: Option<String>,
    /// The SHA-256 of the host's game executable, from a server that lists it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game: Option<String>,
    /// The host's F1 25 FileVersion, from a server that lists it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dlc: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomAddon {
    pub id: String,
    pub name: String,
    /// The version, Addon Browser download, load order place and built-in flag of the host's copy, from a
    /// server that lists them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<usize>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub builtin: bool,
}

/// The host's addons as the host's fingerprint lists them, which the session module reports beside its state
/// once the host's fingerprint arrived.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HostPrint {
    pub digest: String,
    #[serde(default)]
    pub launcher: String,
    #[serde(default)]
    pub exe_sha256: String,
    /// The host's F1 25 FileVersion, from a module and a host launcher that know it.
    #[serde(default)]
    pub game_version: Option<String>,
    #[serde(default)]
    pub dlc: Option<bool>,
    #[serde(default)]
    pub addons: Vec<HostAddon>,
    /// Addon id to option id to value.
    #[serde(default)]
    pub options: BTreeMap<String, BTreeMap<String, Value>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostAddon {
    pub id: String,
    pub name: String,
    pub version: semver::Version,
    /// The SHA-256 of the Addon Browser download the host's copy came from.
    #[serde(default)]
    pub registry: Option<String>,
    /// What the host's copy holds, from a host launcher and a session module that name it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// Its place in the host's load order among the addons that change game data.
    #[serde(default)]
    pub order: Option<usize>,
    #[serde(default)]
    pub builtin: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemberStage {
    Starting,
    Loading,
    InLobby,
}

impl MemberStage {
    pub fn word(self) -> &'static str {
        match self {
            Self::Starting => "Starting the game",
            Self::Loading => "Loading",
            Self::InLobby => "In the lobby",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    SigningIn,
    Joining,
    Connecting,
    StartingGame,
    Loading,
    InLobby,
}

/// The one step a session is at, with a percentage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub step: Step,
    pub label: String,
    pub percent: u8,
}

/// Something the player has to act on, as one plain sentence and whether trying again can help.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    pub text: String,
    pub retry: bool,
    /// One more sentence on what is wrong, shown under the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Where one step of a session stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    Pending,
    Active,
    Done,
    Failed,
    Skipped,
    /// A state a newer module names that this launcher doesn't know.
    #[serde(other)]
    Unknown,
}

/// What stopped a step: a stable code for logs, the sentence to show, and what can fix it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepProblem {
    pub code: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Whether trying again can help; without it the session's [`Problem`] says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry: Option<bool>,
    #[serde(default, deserialize_with = "lenient", skip_serializing_if = "Vec::is_empty")]
    pub fix_plan: Vec<FixStep>,
    /// See [`SessionStep::warns`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub warning: bool,
}

/// One step of a session, in the order the module lists them. The module names the step by `id` (`account`,
/// `room`, `addons`, `build`, `game`, `network`, `lobby`, `race`); the launcher gives it its title.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionStep {
    pub id: String,
    pub state: StepState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<StepProblem>,
    /// See [`SessionStep::warns`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub warning: bool,
}

impl SessionStep {
    /// A done step whose problem is a warning: something differs that the session goes on with, such as an
    /// addon difference the room launch can't fix while the game still starts. The module marks it
    /// `warning: true` on the step or on its problem.
    pub fn warns(&self) -> bool {
        self.state == StepState::Done && self.problem.as_ref().is_some_and(|p| self.warning || p.warning)
    }
}

/// A value a module may send in a shape this launcher doesn't read, read as its default instead of failing the
/// document around it.
fn lenient<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(d: D) -> Result<T, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).unwrap_or_default())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "phase", content = "reason", rename_all = "snake_case")]
pub enum Phase {
    Connecting(String),
    WaitingForGame(String),
    InLobby,
    Racing,
    Ended(String),
    Failed(String),
}

impl Phase {
    pub fn is_over(&self) -> bool {
        matches!(self, Phase::Ended(_) | Phase::Failed(_))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomInfo {
    pub code: String,
    pub name: String,
    pub public: bool,
    pub category: String,
    pub max_members: u32,
    pub started: bool,
    pub host: String,
    #[serde(default)]
    pub mode: RoomMode,
    /// A career room's career: `None` until the game creates it, unless the room continues one.
    #[serde(default, deserialize_with = "id_text")]
    pub career_id: Option<String>,
}

impl RoomInfo {
    pub fn is_career(&self) -> bool {
        self.mode == RoomMode::Career
    }

    /// Whether the host may bring any addon: a private race room. Its host's list names the cosmetic ones that
    /// aren't the Addon Browser's too, so everyone needs them. A public room takes only the Addon Browser's, and
    /// so does a career, whose room is never listed.
    pub fn takes_any_addon(&self) -> bool {
        !self.public && !self.is_career()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintMatch {
    Unknown,
    Matches,
    Differs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelayStatus {
    None,
    Pending,
    Ready,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberStats {
    pub packets_out: u64,
    pub bytes_out: u64,
    pub packets_in: u64,
    pub bytes_in: u64,
    /// Round-trip asks this player's bridge sent to the member's; 0 from a module before the asks.
    #[serde(default)]
    pub probes_out: u64,
    /// The answered asks' round trips; `None` until one comes back, and from a module before the asks.
    #[serde(default)]
    pub rtt: Option<Rtt>,
}

/// Round trips from this player's bridge to a member's and back through the relay, in microseconds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rtt {
    pub last_us: u32,
    pub min_us: u32,
    /// The first round trip, then 7/8 of the value before plus 1/8 of each new one.
    pub smoothed_us: u32,
    pub samples: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberState {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub number: u8,
    pub ip: String,
    pub host: bool,
    pub me: bool,
    pub connected: bool,
    pub fingerprint: PrintMatch,
    pub relay: RelayStatus,
    pub stage: Option<MemberStage>,
    /// The member's game has frozen, as their launcher says; never set by a module that doesn't say it.
    #[serde(default)]
    pub frozen: bool,
    pub traffic: Option<MemberStats>,
    /// Another member's session module is newer; a module from before the notice doesn't say.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outdated: bool,
    /// The gameplay addons whose copy on the other side holds other files at the same version, as "name version":
    /// each guest's to the host, the host's to a guest. An older module or launcher on either side doesn't say.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_copies: Vec<String>,
    /// The member's launcher lost the room, which waits for it until then, in Unix seconds. An older module or room
    /// server doesn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lost_until: Option<u64>,
}

/// The module asks the launcher to start the game for the session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LaunchAsk {
    /// Changes with each ask, so the launcher acts once on each.
    pub seq: u32,
    /// What the build borrows from the host for this session.
    #[serde(default)]
    pub row_ids: Option<Overrides>,
    pub id_addons: usize,
    pub setting_addons: usize,
    /// The game is running but isn't what the session needs: the launcher closes it first.
    pub restart: bool,
    pub why: String,
    /// The direct start request the game reads at boot.
    #[serde(default)]
    pub direct_start: String,
    /// In a career room whose career has an addon set: the set the game is built from, for the host and the
    /// partner alike.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub profile: Option<CareerProfile>,
    /// The digest of this player's fingerprint the module worked `row_ids` out from; `None` from a module that
    /// doesn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomContent {
    pub host: Option<String>,
    pub owns_f1_2026: BTreeMap<String, bool>,
}

impl RoomContent {
    pub fn needs_f1_2026(&self) -> bool {
        self.host.as_deref() == Some(F1_2026)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionState {
    pub phase: Phase,
    pub host: bool,
    pub room: Option<RoomInfo>,
    pub self_member: Option<u8>,
    pub members: Vec<MemberState>,
    /// How this player's content differs from the host's, as the module reports it.
    pub mismatches: Vec<Value>,
    pub lobby_connected: bool,
    pub relay: Option<String>,
    pub base: Option<u16>,
    /// Traffic counters, as the module reports them.
    pub bridge: Option<Value>,
    pub game: Option<GameStatus>,
    pub last_error: Option<String>,
    pub launch: Option<LaunchAsk>,
    pub content: RoomContent,
    /// A career room's terms, from a module that reads them.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub career: Option<CareerTerms>,
    /// The step and the problem the module derives from this state; not part of the state's JSON.
    #[serde(skip)]
    pub progress: Option<Progress>,
    #[serde(skip)]
    pub problem: Option<Problem>,
    /// The steps the module reports beside this state, in order; empty from a module older than them.
    #[serde(skip)]
    pub steps: Vec<SessionStep>,
}

impl SessionState {
    pub fn new(host: bool) -> Self {
        Self {
            phase: Phase::Connecting("starting".into()),
            host,
            room: None,
            self_member: None,
            members: Vec::new(),
            mismatches: Vec::new(),
            lobby_connected: false,
            relay: None,
            base: None,
            bridge: None,
            game: None,
            last_error: None,
            launch: None,
            content: RoomContent::default(),
            career: None,
            steps: Vec::new(),
            progress: None,
            problem: None,
        }
    }

    /// The step the module reported with this state.
    pub fn step(&self) -> Progress {
        self.progress.clone().unwrap_or(Progress {
            step: Step::Connecting,
            label: "Connecting".into(),
            percent: 0,
        })
    }
}

/// One step of bringing this player's content in line with the host's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum FixStep {
    Install {
        id: String,
        name: String,
        version: semver::Version,
        sha256: Option<String>,
    },
    Disable {
        id: String,
        name: String,
    },
    SetOption {
        addon: String,
        option: String,
        value: Option<Value>,
    },
    Reorder {
        order: Vec<String>,
    },
    Manual {
        line: String,
    },
}
