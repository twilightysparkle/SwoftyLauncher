//! The News desk: mail and news articles a player writes into a career's inbox, the way the game writes its own. A
//! story is a `Mail_Inbox` row with its body sections, an optional group of attachment cards and link buttons. Its
//! sender is a person (their face and team colour come with their StaffID), a team, the FIA, the board, Swofty News
//! or any name. Text goes into the save as the game's literals; text a literal can't hold goes through
//! [`strings`](super::strings).

use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use super::db::{Cell, Db, sql};
use super::edit::{Change, Writer};
use super::{Career, loc, names, strings};
use crate::{Error, Result};

/// Whether a box run has shown the game takes News desk stories and inbox changes; the launcher shows the Inbox and
/// News desk only then, while the CLI makes them for box runs either way.
pub const PROVEN: bool = true;

/// A mail, or a news article: filed under News, from a journalist's desk.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StoryKind {
    #[default]
    Mail,
    News,
}

/// Text a player wrote: in one language, or by language code (`en` required).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Words {
    One(String),
    Many(BTreeMap<String, String>),
}

impl Default for Words {
    fn default() -> Self {
        Words::One(String::new())
    }
}

impl From<&str> for Words {
    fn from(s: &str) -> Self {
        Words::One(s.to_owned())
    }
}

impl Words {
    fn english(&self) -> &str {
        match self {
            Words::One(s) => s,
            Words::Many(m) => m.get("en").map_or("", String::as_str),
        }
    }
}

/// Who a story is from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sender {
    /// A person, by StaffID: a driver, a team's staff, anyone the career has.
    Staff(i64),
    /// A team, by TeamID, with its logo.
    Team(i64),
    Fia,
    /// The player's board.
    Board,
    #[default]
    Swofty,
    Named {
        name: Words,
        #[serde(default)]
        role: Option<Words>,
        /// An icon of the game's, such as `journalism`, `FIA`, `board`, `podium` or `helmet`.
        #[serde(default)]
        icon: Option<String>,
    },
}

/// A block of the story's body.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Block {
    pub title: Option<Words>,
    /// Paragraphs split by blank lines.
    pub text: Words,
    /// A picture of the game's, by its path under `UITextures`, such as `TeamPrincipals/team_3_var_1`.
    pub image: Option<String>,
    pub caption: Option<Words>,
}

/// The colour of a card row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mood {
    #[default]
    Neutral,
    Bad,
    Good,
    Warning,
}

/// A card row's value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Value {
    Text(Words),
    Number(f64),
    Money(i64),
    /// In percent: 75 is 75%.
    Percent(f64),
}

/// An attachment card, as the game draws them under a mail.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Card {
    /// A person's card with their face, by StaffID.
    Person {
        id: i64,
        #[serde(default)]
        note: Option<Words>,
    },
    /// A team's card with its logo, by TeamID.
    Team {
        id: i64,
        #[serde(default)]
        note: Option<Words>,
    },
    /// A circuit's card, by TrackID.
    Track { id: i64 },
    /// A label and a value.
    Row {
        label: Words,
        value: Value,
        #[serde(default)]
        mood: Mood,
        #[serde(default)]
        icon: Option<String>,
    },
    /// A box of text.
    Text { text: Words },
}

/// Where a link button goes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// A person's page, by StaffID.
    Person(i64),
    /// A person's scouting page, by StaffID.
    Scouting(i64),
    Drivers,
    Standings,
    /// A race's results, by RaceID.
    Race(i64),
    Board,
    Finances,
    Calendar,
    /// An address of the game's own, such as `HQ.ID/102`.
    Address(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub to: Target,
    #[serde(default)]
    pub label: Option<Words>,
}

/// The inbox categories a story is filed under, in the order of the game's bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Board,
    Car,
    Contracts,
    Finances,
    Hq,
    News,
    PitCrew,
    Race,
    Scouting,
    Sponsorship,
    Staff,
    Standings,
    Vote,
}

impl Category {
    pub const ALL: [Category; 13] = [
        Category::Board,
        Category::Car,
        Category::Contracts,
        Category::Finances,
        Category::Hq,
        Category::News,
        Category::PitCrew,
        Category::Race,
        Category::Scouting,
        Category::Sponsorship,
        Category::Staff,
        Category::Standings,
        Category::Vote,
    ];

    /// The category's bit in `Mail_Inbox.Filters`.
    pub fn bit(self) -> i64 {
        1 << Category::ALL.iter().position(|c| *c == self).unwrap_or(0)
    }

    pub fn name(self) -> &'static str {
        match self {
            Category::Board => "Board",
            Category::Car => "Car",
            Category::Contracts => "Contracts",
            Category::Finances => "Finances",
            Category::Hq => "HQ",
            Category::News => "News",
            Category::PitCrew => "Pit crew",
            Category::Race => "Race",
            Category::Scouting => "Scouting",
            Category::Sponsorship => "Sponsorship",
            Category::Staff => "Staff",
            Category::Standings => "Standings",
            Category::Vote => "Regulation vote",
        }
    }

    /// The categories whose bits `filters` has.
    pub fn of(filters: i64) -> Vec<Category> {
        Category::ALL
            .into_iter()
            .filter(|c| filters & c.bit() != 0)
            .collect()
    }
}

/// A story to write.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Story {
    pub kind: StoryKind,
    pub from: Sender,
    pub subject: Words,
    pub body: Vec<Block>,
    /// The cards' heading.
    pub heading: Option<Words>,
    pub cards: Vec<Card>,
    pub links: Vec<Link>,
    /// The day it arrived, `YYYY-MM-DD`: today when none, and never after today.
    pub date: Option<String>,
    /// Must be read before the days go on, like the game's flagged mail.
    pub important: bool,
    pub flagged: bool,
    /// The icon in the inbox list, when not the sender's.
    pub icon: Option<String>,
    pub categories: Vec<Category>,
}

/// A driver a story can come from or show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Person {
    pub id: i64,
    pub name: String,
    pub team: i64,
}

/// The F1 race drivers, by team and seat.
pub fn people(db: &Db) -> Result<Vec<Person>> {
    let mut stmt = db
        .conn
        .prepare(
            "SELECT c.StaffID, b.FirstName, b.LastName, c.TeamID FROM Staff_Contracts c \
             JOIN Staff_GameData g ON g.StaffID = c.StaffID JOIN Staff_BasicData b ON b.StaffID = c.StaffID \
             JOIN Teams t ON t.TeamID = c.TeamID \
             WHERE c.ContractType = 0 AND g.StaffType = 0 AND t.Formula = 1 AND c.PosInTeam <= 2 \
             ORDER BY c.TeamID, c.PosInTeam",
        )
        .map_err(sql)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql)?;
    Ok(rows
        .into_iter()
        .map(|(id, first, last, team)| Person {
            id,
            name: loc::plain(&format!("[StaffName_FullName:Forename={first}:Surname={last}]")),
            team,
        })
        .collect())
}

/// The pictures of the game a story can show, as (path, what it is).
pub fn pictures() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (team, name) in TEAM_LOGOS.iter().take(10) {
        out.push((
            format!("TeamPrincipals/team_{team}_var_1"),
            format!("{} team principal", names::spaced(name)),
        ));
        out.push((
            format!("CarsScreen/Cars_Team{team}"),
            format!("{} car", names::spaced(name)),
        ));
    }
    for t in TRACK_ART {
        out.push((
            format!("Scenarios/{t}"),
            format!("{} scenario art", names::spaced(t)),
        ));
        out.push((format!("Tracks/{t}"), format!("{} circuit", names::spaced(t))));
    }
    for (p, what) in [
        ("Logos/Fia", "FIA logo"),
        ("Logos/F1White", "F1 logo"),
        ("Frontend/NewCareer", "New career art"),
        ("Frontend/HQ", "Headquarters"),
        ("Frontend/StartingGrid", "Starting grid"),
        ("Frontend/RaceReplay", "Race replay"),
    ] {
        out.push((p.to_owned(), what.to_owned()));
    }
    out
}

/// The game's logo texture names by TeamID (`TeamLogoConfig.js`).
const TEAM_LOGOS: [(i64, &str); 31] = [
    (1, "Ferrari"),
    (2, "McLaren"),
    (3, "Redbull"),
    (4, "Mercedes"),
    (5, "Alpine"),
    (6, "Williams"),
    (7, "Haas"),
    (8, "Alphatauri"),
    (9, "AlphaRomeo"),
    (10, "AstonMartin"),
    (11, "PremaRacing"),
    (12, "VirtuosiRacing"),
    (13, "Carlin"),
    (14, "Hitech"),
    (15, "ArtGrandPrix"),
    (16, "MpMotorsport"),
    (17, "Charouz"),
    (18, "Dams"),
    (19, "CamposRacing"),
    (20, "VanAmersfoortRacing"),
    (21, "Trident"),
    (22, "PremaRacing"),
    (23, "Trident"),
    (24, "ArtGrandPrix"),
    (25, "Hitech"),
    (26, "VanAmersfoortRacing"),
    (27, "MpMotorsport"),
    (28, "CamposRacing"),
    (29, "Carlin"),
    (30, "JenzerMotorsport"),
    (31, "Charouz"),
];

const TRACK_ART: [&str; 25] = [
    "AbuDhabi",
    "Australia",
    "Austria",
    "Azerbaijan",
    "Bahrain",
    "Belgium",
    "Brazil",
    "Canada",
    "China",
    "France",
    "GreatBritain",
    "Hungary",
    "Italy1",
    "Italy2",
    "Japan",
    "Mexico",
    "Monaco",
    "Netherlands",
    "Qatar",
    "SaudiArabia",
    "Singapore",
    "Spain",
    "USA1",
    "USA2",
    "USA3",
];

/// The link addresses' first parts the game knows (`InboxLinkTree.js`).
const SCREENS: [&str; 10] = [
    "Dashboard",
    "Calendar",
    "Inbox",
    "Cars",
    "HQ",
    "Staff",
    "Scouting",
    "Finances",
    "Board",
    "Standings",
];

fn bad(what: impl Into<String>) -> Error {
    Error::Other(what.into())
}

/// An icon of the game's (`journalism`) or a picture's path (`TeamLogos/Standard/Ferrari`).
fn icon_ok(icon: &str) -> bool {
    !icon.is_empty()
        && icon.len() <= 120
        && icon
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '/')
        && !icon.starts_with('/')
}

/// A picture for a body block: a path under `UITextures`, or a full texture reference with a quote in it, which the
/// game takes as it is.
fn picture_ok(image: &str) -> bool {
    (icon_ok(image) && image.contains('/'))
        || (image.contains('\'') && image.len() <= 300 && !image.contains(['"', '(', ')', '\\']))
}

/// The text of a story turned into the game's: kept keys, literals, and keys of texts that go to the data folder.
struct Pen {
    career: String,
    mail: i64,
    texts: Vec<(String, strings::Texts)>,
}

impl Pen {
    fn put(&mut self, w: &Words, what: &str, body: bool) -> Result<String> {
        let (en, langs) = match w {
            Words::One(s) => (s.trim().to_owned(), None),
            Words::Many(m) => {
                let en = m
                    .get("en")
                    .map(|s| s.trim().to_owned())
                    .ok_or_else(|| bad(format!("{what}: the English text (en) is missing")))?;
                (en, (m.len() > 1).then(|| m.clone()))
            }
        };
        if en.is_empty() {
            return Err(bad(format!("{what} is empty")));
        }
        if langs.is_none() && loc::is_expr(&en) {
            return Ok(en);
        }
        let shape = |t: &str| match body {
            true => loc::paragraphs(t),
            false => t.trim().replace(['\n', '\r'], " "),
        };
        if langs.is_none()
            && let Some(l) = loc::literal(&shape(&en))
        {
            return Ok(l);
        }
        if self.career.is_empty() {
            return Err(bad(format!(
                "{what}: this save has no career id, so text with | [ or ], or in several languages, can't be kept"
            )));
        }
        let key = strings::key(&self.career, self.mail, self.texts.len());
        let texts = match langs {
            Some(m) => m
                .iter()
                .filter(|(_, t)| !t.trim().is_empty())
                .map(|(l, t)| (l.clone(), shape(t)))
                .collect(),
            None => BTreeMap::from([("en".to_owned(), shape(&en))]),
        };
        self.texts.push((key.clone(), texts));
        Ok(format!("[{key}]"))
    }

    fn maybe(&mut self, w: &Option<Words>, what: &str, body: bool) -> Result<Option<String>> {
        match w {
            Some(w) if !w.english().trim().is_empty() => self.put(w, what, body).map(Some),
            _ => Ok(None),
        }
    }
}

/// The columns a sender fills.
struct Sent {
    reference: i64,
    name: Option<String>,
    role: Option<String>,
    icon: Option<String>,
    list_icon: String,
    label: String,
}

pub(super) fn one<T: rusqlite::types::FromSql>(
    db: &Db,
    q: &str,
    p: impl rusqlite::Params,
) -> Result<Option<T>> {
    db.conn.query_row(q, p, |r| r.get(0)).optional().map_err(sql)
}

/// A person's full name as the game writes one.
pub(super) fn full_name(db: &Db, staff: i64) -> Result<Option<String>> {
    let names: Option<(String, String)> = db
        .conn
        .query_row(
            "SELECT FirstName, LastName FROM Staff_BasicData WHERE StaffID = ?1",
            [staff],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(sql)?;
    Ok(names.map(|(f, l)| format!("[StaffName_FullName:Forename={f}:Surname={l}]")))
}

/// The team a person is under contract with now, by the order the editor uses: F1 first, then the first seat.
fn team_of(db: &Db, staff: i64) -> Result<Option<i64>> {
    one(
        db,
        "SELECT c.TeamID FROM Staff_Contracts c JOIN Teams t ON t.TeamID = c.TeamID \
         WHERE c.StaffID = ?1 AND c.ContractType = 0 ORDER BY t.Formula, c.PosInTeam LIMIT 1",
        [staff],
    )
}

pub(super) fn team_key(db: &Db, team: i64) -> Result<String> {
    let found: Option<(Option<String>, Option<String>)> = db
        .conn
        .query_row(
            "SELECT TeamNameLocKey, TeamName FROM Teams WHERE TeamID = ?1",
            [team],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(sql)?;
    let (key, name) = found.ok_or_else(|| bad(format!("the career has no team {team}")))?;
    Ok(key
        .filter(|k| !k.is_empty())
        .or_else(|| name.and_then(|n| loc::literal(&n)))
        .unwrap_or_else(|| names::literal("Team")))
}

fn sender(db: &Db, w: &mut Pen, s: &Sender, news: bool) -> Result<Sent> {
    let named = |name: &str, role: &str, icon: &str| Sent {
        reference: -1,
        name: Some(names::literal(name)),
        role: Some(names::literal(role)),
        icon: Some(icon.to_owned()),
        list_icon: icon.to_owned(),
        label: name.to_owned(),
    };
    Ok(match s {
        Sender::Staff(id) => {
            let kind: i64 = one(
                db,
                "SELECT StaffType FROM Staff_GameData WHERE StaffID = ?1",
                [id],
            )?
            .ok_or_else(|| bad(format!("the career has no person {id}")))?;
            let label = full_name(db, *id)?.map(|n| loc::plain(&n)).unwrap_or_default();
            Sent {
                reference: *id,
                name: None,
                role: None,
                icon: None,
                list_icon: match (news, kind) {
                    (true, _) => "journalism",
                    (false, 0) => "helmet",
                    _ => "staff",
                }
                .into(),
                label,
            }
        }
        Sender::Team(id) => {
            let key = team_key(db, *id)?;
            let logo = TEAM_LOGOS.iter().find(|(t, _)| t == id).map(|(_, n)| *n);
            Sent {
                reference: -1,
                label: loc::plain(&key),
                name: Some(key),
                role: Some(names::literal("Official statement")),
                icon: Some("genericTeam".into()),
                list_icon: logo.map_or_else(|| "genericTeam".into(), |l| format!("TeamLogos/Standard/{l}")),
            }
        }
        Sender::Fia => named("FIA", "Federation Internationale de l'Automobile", "FIA"),
        Sender::Board => {
            let team: Option<i64> = one(db, "SELECT TeamID FROM Player", [])?;
            let role = match team {
                Some(t) => team_key(db, t)?,
                None => names::literal("Board of directors"),
            };
            Sent {
                role: Some(role),
                ..named("The Board", "", "board")
            }
        }
        Sender::Swofty => named("Swofty News", "Motorsport news", "journalism"),
        Sender::Named { name, role, icon } => {
            let icon = icon.clone().unwrap_or_else(|| "journalism".into());
            if !icon_ok(&icon) || icon.contains('/') {
                return Err(bad(format!("{icon:?} is not one of the game's icons")));
            }
            Sent {
                reference: -1,
                name: Some(w.put(name, "the sender's name", false)?),
                role: w.maybe(role, "the sender's role", false)?,
                list_icon: icon.clone(),
                icon: Some(icon),
                label: name.english().trim().to_owned(),
            }
        }
    })
}

/// One attachment row and its values.
struct Stat {
    name: String,
    kind: i64,
    status: i64,
    icon: Option<String>,
    values: Vec<(f64, i64)>,
    strings: Vec<String>,
}

fn decimals(n: f64) -> i64 {
    match n.fract() == 0.0 {
        true => 0,
        false => 2,
    }
}

fn card(db: &Db, w: &mut Pen, c: &Card) -> Result<Stat> {
    let status = |m: &Mood| match m {
        Mood::Neutral => 0,
        Mood::Bad => 1,
        Mood::Good => 2,
        Mood::Warning => 3,
    };
    Ok(match c {
        Card::Person { id, note } => {
            one::<i64>(db, "SELECT StaffID FROM Staff_GameData WHERE StaffID = ?1", [id])?
                .ok_or_else(|| bad(format!("the card's person {id} is not in the career")))?;
            let team = team_of(db, *id)?;
            let note = match w.maybe(note, "the person card's note", false)? {
                Some(n) => Some(n),
                None => team.map(|t| team_key(db, t)).transpose()?,
            };
            Stat {
                name: String::new(),
                kind: 10,
                status: 0,
                icon: None,
                values: vec![(*id as f64, 0), (-1.0, 0), (team.unwrap_or(-1) as f64, 0)],
                strings: note.into_iter().collect(),
            }
        }
        Card::Team { id, note } => {
            team_key(db, *id)?;
            Stat {
                name: String::new(),
                kind: 18,
                status: 0,
                icon: None,
                values: vec![(*id as f64, 0)],
                strings: w
                    .maybe(note, "the team card's note", false)?
                    .into_iter()
                    .collect(),
            }
        }
        Card::Track { id } => {
            one::<i64>(db, "SELECT TrackID FROM Races_Tracks WHERE TrackID = ?1", [id])?
                .ok_or_else(|| bad(format!("the game has no track {id}")))?;
            Stat {
                name: String::new(),
                kind: 21,
                status: 0,
                icon: None,
                values: vec![(*id as f64, 0)],
                strings: Vec::new(),
            }
        }
        Card::Row {
            label,
            value,
            mood,
            icon,
        } => {
            if let Some(i) = icon
                && (!icon_ok(i) || i.contains('/'))
            {
                return Err(bad(format!("{i:?} is not one of the game's icons")));
            }
            let name = w.put(label, "a card row's label", false)?;
            let (kind, values, strings) = match value {
                Value::Text(t) => (0, vec![], vec![w.put(t, "a card row's value", false)?]),
                Value::Number(n) => (2, vec![(*n, decimals(*n))], vec![]),
                Value::Money(m) => (5, vec![(*m as f64, 0)], vec![]),
                Value::Percent(p) => (12, vec![(*p, decimals(*p).min(1))], vec![]),
            };
            Stat {
                name,
                kind,
                status: status(mood),
                icon: icon.clone(),
                values,
                strings,
            }
        }
        Card::Text { text } => Stat {
            name: w.put(text, "a card's text", false)?,
            kind: 19,
            status: 0,
            icon: None,
            values: vec![(0.0, 0)],
            strings: Vec::new(),
        },
    })
}

/// A link's address, label and icon.
fn link(db: &Db, w: &mut Pen, l: &Link) -> Result<(String, String, String)> {
    let person = |id: i64| -> Result<String> {
        full_name(db, id)?.ok_or_else(|| bad(format!("the link's person {id} is not in the career")))
    };
    let (address, label, icon) = match &l.to {
        Target::Person(id) => (format!("Staff.Details/{id}"), person(*id)?, "helmet"),
        Target::Scouting(id) => (format!("Scouting.ScoutDetails/{id}"), person(*id)?, "scouting"),
        Target::Drivers => ("Staff.Drivers/".into(), "[MAIL_GOTO_DRIVERS]".into(), "helmet"),
        Target::Standings => (
            "Standings.Championship/0".into(),
            names::literal("Standings"),
            "podium",
        ),
        Target::Race(id) => {
            one::<i64>(db, "SELECT RaceID FROM Races WHERE RaceID = ?1", [id])?
                .ok_or_else(|| bad(format!("the career has no race {id}")))?;
            (
                format!("Standings.GrandPrix.Details/{id}.1"),
                names::literal("Race results"),
                "flag",
            )
        }
        Target::Board => ("Board.Confidence/".into(), names::literal("Board"), "board"),
        Target::Finances => ("Finances/".into(), names::literal("Finances"), "cash"),
        Target::Calendar => ("Calendar/".into(), names::literal("Calendar"), "calendar"),
        Target::Address(a) => {
            let screen = a.split(['/', '.']).next().unwrap_or_default();
            if !SCREENS.contains(&screen) || a.contains(['[', ']', '|', ' ']) {
                return Err(bad(format!(
                    "{a:?} is not a link address of the game's (one of {} with its parts, such as HQ.ID/102)",
                    SCREENS.join(", ")
                )));
            }
            let label = l
                .label
                .as_ref()
                .ok_or_else(|| bad(format!("the link to {a} needs a label")))?;
            (a.clone(), w.put(label, "a link's label", false)?, "inbox")
        }
    };
    let label = match (&l.to, &l.label) {
        (Target::Address(_), _) | (_, None) => label,
        (_, Some(own)) => w.put(own, "a link's label", false)?,
    };
    Ok((address, label, icon.to_owned()))
}

/// The id the next mail takes.
pub(super) fn next_mail(db: &Db) -> Result<i64> {
    let seq: Option<i64> = one(
        db,
        "SELECT seq FROM sqlite_sequence WHERE name = 'Mail_Inbox'",
        [],
    )?;
    let top: Option<Option<i64>> = one(db, "SELECT max(MailID) FROM Mail_Inbox", [])?;
    Ok(seq.unwrap_or(0).max(top.flatten().unwrap_or(0)) + 1)
}

pub(super) fn next_id(db: &Db, table: &str, column: &str) -> Result<i64> {
    let top: Option<Option<i64>> = one(db, &format!("SELECT max({column}) FROM {table}"), [])?;
    Ok(top.flatten().unwrap_or(0) + 1)
}

/// The day a story arrives: its date, or today; never after today, nor before the career began.
fn arrival(db: &Db, date: Option<&str>) -> Result<i64> {
    let today: i64 =
        one(db, "SELECT Day FROM Player_State", [])?.ok_or_else(|| bad("the career has no day"))?;
    let Some(date) = date.map(str::trim).filter(|d| !d.is_empty()) else {
        return Ok(today);
    };
    let day = names::day(date).ok_or_else(|| bad(format!("{date} is not a YYYY-MM-DD date")))?;
    if day > today {
        return Err(bad(format!(
            "{date} is after the career's today, {}: mail arrives today or before",
            names::date(today)
        )));
    }
    let first: Option<i64> = one(db, "SELECT FirstGameDay FROM Player", []).ok().flatten();
    if let Some(first) = first.filter(|f| day < *f) {
        return Err(bad(format!(
            "{date} is before the career began, on {}",
            names::date(first)
        )));
    }
    Ok(day)
}

/// Every row a story makes, worked out before anything is written.
struct Rows {
    mail: i64,
    day: i64,
    subject: String,
    from: Sent,
    filters: i64,
    sections: Vec<[Option<String>; 4]>,
    heading: String,
    stats: Vec<Stat>,
    links: Vec<(String, String, String)>,
}

fn rows(db: &Db, career: &str, story: &Story) -> Result<(Rows, Vec<(String, strings::Texts)>)> {
    let mail = next_mail(db)?;
    let mut w = Pen {
        career: career.to_owned(),
        mail,
        texts: Vec::new(),
    };
    let news = story.kind == StoryKind::News;
    let day = arrival(db, story.date.as_deref())?;
    let subject = w.put(&story.subject, "the headline", false)?;
    let mut from = sender(db, &mut w, &story.from, news)?;
    if let Some(icon) = &story.icon {
        if !icon_ok(icon) {
            return Err(bad(format!("{icon:?} is not an icon or a picture of the game's")));
        }
        from.list_icon = icon.clone();
    }
    let mut filters = story.categories.iter().fold(0, |f, c| f | c.bit());
    if news {
        filters |= Category::News.bit();
    }
    let mut sections = Vec::new();
    for (i, b) in story.body.iter().enumerate() {
        let what = format!("block {}", i + 1);
        if let Some(img) = &b.image
            && !picture_ok(img)
        {
            return Err(bad(format!(
                "{what}: {img:?} is not a picture of the game's, such as TeamPrincipals/team_3_var_1"
            )));
        }
        sections.push([
            w.maybe(&b.title, &format!("{what}'s title"), false)?,
            Some(w.put(&b.text, &format!("{what}'s text"), true)?),
            b.image.clone(),
            w.maybe(&b.caption, &format!("{what}'s caption"), false)?,
        ]);
    }
    let heading = match &story.heading {
        Some(h) if !h.english().trim().is_empty() => w.put(h, "the cards' heading", false)?,
        _ => names::literal(" "),
    };
    let stats = story
        .cards
        .iter()
        .map(|c| card(db, &mut w, c))
        .collect::<Result<Vec<_>>>()?;
    let links = story
        .links
        .iter()
        .map(|l| link(db, &mut w, l))
        .collect::<Result<Vec<_>>>()?;
    for (i, (a, _, _)) in links.iter().enumerate() {
        if links[..i].iter().any(|(b, _, _)| b == a) {
            return Err(bad(format!("two links go to {a}")));
        }
    }
    Ok((
        Rows {
            mail,
            day,
            subject,
            from,
            filters,
            sections,
            heading,
            stats,
            links,
        },
        w.texts,
    ))
}

fn text(t: &Option<String>) -> Cell {
    t.as_ref().map_or(Cell::Null, |t| Cell::Text(t.clone()))
}

fn insert(w: &mut Writer, r: &Rows, story: &Story) -> Result<()> {
    let block = Cell::Int(i64::from(story.important));
    w.insert(
        "Mail_Inbox",
        &[
            ("MailID", Cell::Int(r.mail)),
            ("Day", Cell::Int(r.day)),
            ("Subject", Cell::Text(r.subject.clone())),
            ("Icon", Cell::Text(r.from.list_icon.clone())),
            ("ReferenceID", Cell::Int(r.from.reference)),
            ("SenderName", text(&r.from.name)),
            ("SenderSubLabel", text(&r.from.role)),
            ("SenderIcon", text(&r.from.icon)),
            ("StretchOddAttachments", Cell::Int(1)),
            ("Filters", Cell::Int(r.filters)),
            ("Unread", Cell::Int(1)),
            ("BlockType", block.clone()),
            ("InitialBlockType", block),
            ("OnReadTrigger", Cell::Int(0)),
            ("Flagged", Cell::Int(i64::from(story.flagged))),
        ],
    )?;
    for (i, [title, body, image, caption]) in r.sections.iter().enumerate() {
        w.insert(
            "Mail_Inbox_Sections",
            &[
                ("MailID", Cell::Int(r.mail)),
                ("Number", Cell::Int(i as i64 + 1)),
                ("Title", text(title)),
                ("Text", text(body)),
                ("Image", text(image)),
                ("ImageCaption", text(caption)),
            ],
        )?;
    }
    if !r.stats.is_empty() {
        let attachment = next_id(w.db(), "Mail_Inbox_Attachments", "AttachmentID")?;
        w.insert(
            "Mail_Inbox_Attachments",
            &[
                ("AttachmentID", Cell::Int(attachment)),
                ("MailID", Cell::Int(r.mail)),
                ("Name", Cell::Text(r.heading.clone())),
            ],
        )?;
        let first = next_id(w.db(), "Mail_Inbox_AttachmentStats", "AttachmentStatID")?;
        for (stat, s) in (first..).zip(&r.stats) {
            w.insert(
                "Mail_Inbox_AttachmentStats",
                &[
                    ("AttachmentStatID", Cell::Int(stat)),
                    ("AttachmentID", Cell::Int(attachment)),
                    ("Name", Cell::Text(s.name.clone())),
                    ("Type", Cell::Int(s.kind)),
                    ("Status", Cell::Int(s.status)),
                    ("Icon", text(&s.icon)),
                ],
            )?;
            for (n, (v, d)) in s.values.iter().enumerate() {
                let value = match v.fract() == 0.0 {
                    true => Cell::Int(*v as i64),
                    false => Cell::Real(*v),
                };
                w.insert(
                    "Mail_Inbox_AttachmentStats_Values",
                    &[
                        ("AttachmentStatID", Cell::Int(stat)),
                        ("Number", Cell::Int(n as i64 + 1)),
                        ("Value", value),
                        ("NumOfDecimals", Cell::Int(*d)),
                    ],
                )?;
            }
            for (n, v) in s.strings.iter().enumerate() {
                w.insert(
                    "Mail_Inbox_AttachmentStats_StringValues",
                    &[
                        ("AttachmentStatID", Cell::Int(stat)),
                        ("Number", Cell::Int(n as i64 + 1)),
                        ("Value", Cell::Text(v.clone())),
                    ],
                )?;
            }
        }
    }
    for (n, (address, label, icon)) in r.links.iter().enumerate() {
        w.insert(
            "Mail_Inbox_Links",
            &[
                ("MailID", Cell::Int(r.mail)),
                ("Address", Cell::Text(address.clone())),
                ("LinkNumber", Cell::Int(n as i64)),
                ("Label", Cell::Text(label.clone())),
                ("Icon", Cell::Text(icon.clone())),
            ],
        )?;
    }
    Ok(())
}

/// What a story will look like in the inbox list, before it is written: (sender, headline, date).
pub fn preview(db: &Db, story: &Story) -> Result<(String, String, String)> {
    let (r, texts) = rows(db, "PREVIEW", story)?;
    Ok((
        r.from.label.clone(),
        preview_text(&texts, &r.subject),
        names::date(r.day),
    ))
}

/// A text as written: its words from `texts` when it is one of their keys, else the expression read out.
fn preview_text(texts: &[(String, strings::Texts)], t: &str) -> String {
    let key = t.trim_start_matches('[').trim_end_matches(']');
    texts
        .iter()
        .find(|(k, _)| k == key)
        .and_then(|(_, m)| m.get("en").cloned())
        .unwrap_or_else(|| loc::plain(t))
}

impl Career {
    /// Writes `story` into the inbox; text the save can't hold goes into the data folder `root`. Gives the changes,
    /// the new mail's row first.
    pub fn post(&mut self, story: &Story, root: &Path) -> Result<Vec<Change>> {
        let career = self.meta().map(|m| m.career_id).unwrap_or_default();
        let (rows, texts) = rows(&self.db, &career, story)?;
        let label = format!(
            "News desk: \"{}\" from {}",
            preview_text(&texts, &rows.subject),
            rows.from.label
        );
        strings::put(root, &career, &texts)?;
        let written = self.write(|w| {
            w.label(label);
            insert(w, &rows, story)
        });
        match written {
            Ok((_, made)) => Ok(made),
            Err(e) => {
                if !texts.is_empty() {
                    let keys: Vec<String> = texts.iter().map(|(k, _)| k.clone()).collect();
                    strings::remove(root, &career, &keys).ok();
                }
                Err(e)
            }
        }
    }
}

#[cfg(test)]
#[path = "news_tests.rs"]
mod tests;
