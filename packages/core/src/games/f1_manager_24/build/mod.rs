//! The build a Play places: ONE generated set `zzzz_swofty_P.{pak,utoc,ucas}` in `<data>/games/f1_manager_24/build/`
//! holding the std lib, every addon's `ui/` files,
//! `swofty/registry.json` with the records that won, the movies that replace the game's, and the packages the build
//! changes, such as the merged game database; the loader that replaces the game's `RequireConfig.js` in a pak of its
//! own ([`hook::LOADER`]); and each `pak` addon's own containers under names that keep the load order. Records go through
//! [`records::resolve`] (schemas, layers, conflicts), then the appliers of the build-time registries, the `db` one
//! last. Nothing here touches the game folder: Play places [`Built::files`] in `Content/Paks/~mods/`.

pub mod addons;
pub mod apply;
pub mod cache;
pub mod careers;
pub mod container;
pub mod core_dir;
pub mod database;
pub mod held;
pub mod hook;
pub mod mount;
pub mod paks;
pub mod records;
pub mod registry;
pub mod schema;
pub mod stock;
pub mod ui;
pub mod wheels;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use swofty_formats::unreal::pak::PakWriter;

use self::addons::{Bridged, Folder, OnAddon, Source};
use self::container::Package;
use self::core_dir::CoreDir;
use self::records::{Dropped, Schemas};
use self::stock::{Paks, Stock};
use self::ui::{Tree, UI_ROOT};
use crate::games::Conflict;
use crate::games::f1_manager_24::tracks::generate::OLD_THINNING_ENV;
use crate::profile::resolver::glob_match;
use crate::{Result, io_err};

pub const BUILD_DIR: &str = "build";
pub const SAVED_FILE: &str = "built.json";
/// The generated set's name, without its extension.
pub const GENERATED: &str = "zzzz_swofty_P";
/// The set that holds the race-sim track tables when no player's pak outranks it. Its chunk version 99 gives it the
/// mount order 10001 in `Saved/Paks`, above an ordinary `_P` pak in `Content/Paks` (103 and up). A track mod's own copy
/// of the tables can sit higher (a TrackHub pak is chunk 9999 or 99999), so the build raises the chunk version above the
/// highest ([`hook::race_data_chunk`]) and builds on top of that copy.
pub const RACE_DATA_SET: &str = "zzzz_swofty_racedata_99_P";
/// What every generated pak's paths hang off: the game's root, three folders above the pak folder.
pub const MOUNT: &str = "../../../";

/// One file Play puts in `Content/Paks/~mods/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    /// Its name in `~mods/`.
    pub name: String,
    pub src: PathBuf,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Built {
    /// The inputs' hash; a build with the same one is placed again without building.
    pub hash: String,
    pub files: Vec<Placed>,
    /// What the build holds, for the log.
    pub lines: Vec<String>,
    /// What was left out, and why.
    pub warnings: Vec<String>,
    /// Targets more than one addon claims, with the one that has it: records of single-target registries and
    /// `ui.file`, two addons' files over one game file. The launcher shows them on the addons that lost.
    #[serde(default)]
    pub conflicts: Vec<Conflict>,
    /// Each addon on that asks for Swofty Std native capabilities, with the names it gave, in load order.
    #[serde(default)]
    pub native: Vec<(String, Vec<String>)>,
    /// Why Play mustn't place the build: Swofty Std's schemas folder is missing or unreadable, or records outside the
    /// [`records::COSMETIC`] registries were left out for a reason other than their addon being off.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<Problem>,
    /// For the player: the addons that are on whose database changes and career types the build leaves out, because
    /// the game can't read one of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<String>,
    /// The names past the game's stock track ids the build's tracks need, which `arm.json` carries for the
    /// `track.slots` capability ([`super::native::TrackSlot`]).
    #[serde(default)]
    pub track_slots: Vec<super::native::TrackSlot>,
    /// The DLLs the addons on ship, in load order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugins: Vec<super::plugins::Shipped>,
    /// An addon on has scripts in the game.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scripts: bool,
    /// The tracks addons added, for `plugins.json`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added_tracks: Vec<super::plugins::AddedTrack>,
    /// The career type look the build mounted its career-scoped pak sets for; none when no addon has such a set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<String>,
    /// Whether the look is a Create a Team career's; none when that changes none of the sets mounted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look_custom_team: Option<bool>,
    /// The career type databases the build made, in `careers/` beside the generated pak.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub careers: Vec<careers::CareerDb>,
    /// The game's own season as a season database ([`careers::stock_path`]), made along with [`Built::careers`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stock_career: Option<PathBuf>,
    /// The build placed the last one again instead of building.
    #[serde(skip)]
    pub reused: bool,
}

pub fn build_dir(root: &Path) -> PathBuf {
    root.join(addons::GAME_DIR).join(BUILD_DIR)
}

/// Why Play won't place a build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    pub text: String,
    /// The addons whose turning off gets past it; none for one of the launcher's own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub turn_off: Vec<Culprit>,
    /// Found by an applier, after the records were checked, so only a build finds it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub late: bool,
    /// Turning off one of `turn_off` is enough, not all of them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub either: bool,
}

/// An addon a [`Problem`] comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Culprit {
    pub id: String,
    /// What the Library calls it.
    pub name: String,
}

impl Problem {
    /// One of the launcher's own.
    fn own(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            turn_off: Vec::new(),
            late: false,
            either: false,
        }
    }

    /// `dropped` of the addons `on`; an addon that isn't among them is named by its id.
    fn of(on: &[OnAddon], dropped: &Dropped, late: bool) -> Self {
        let culprit = |id: &String| Culprit {
            id: id.clone(),
            name: on
                .iter()
                .find(|a| &a.id == id)
                .map_or_else(|| id.clone(), |a| a.name.clone()),
        };
        Self {
            text: dropped.text.clone(),
            turn_off: dropped.addons.iter().map(culprit).collect(),
            late,
            either: false,
        }
    }
}

/// A [`Problem`] for each pair of addons `on` of which one's `conflicts` names the other.
fn conflicting(on: &[OnAddon]) -> Vec<Problem> {
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    if !crate::games::f1_manager_24::native::api_on() {
        return Vec::new();
    }
    for (i, a) in on.iter().enumerate() {
        for c in a.declared().conflicts {
            for (j, o) in on.iter().enumerate() {
                let pair = (i.min(j), i.max(j));
                if i != j && glob_match(&c.id, &o.id) && !pairs.contains(&pair) {
                    pairs.push(pair);
                }
            }
        }
    }
    let culprit = |a: &OnAddon| Culprit {
        id: a.id.clone(),
        name: a.name.clone(),
    };
    pairs
        .into_iter()
        .map(|(i, j)| Problem {
            text: format!(
                "{} conflicts with {}, so only one of them can be on",
                on[i].name, on[j].name
            ),
            turn_off: vec![culprit(&on[i]), culprit(&on[j])],
            late: false,
            either: true,
        })
        .collect()
}

/// The copy of the game a build is for: what tells its base files apart, its Steam build when known, the
/// culture its text shows in when it isn't English, and the player's paks that hold files Swofty Std needs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Game {
    pub stamp: String,
    pub build: Option<String>,
    pub culture: Option<String>,
    /// The player's paks with files Swofty Std needs ([`hook::rivals`]), the one that wins first.
    pub rivals: Vec<hook::Rival>,
    /// The player's paks that couldn't be read to look for them.
    pub unread: Vec<String>,
    /// The player's containers with the game's race-sim track tables ([`hook::track_rivals`]), the one that wins first.
    pub track_rivals: Vec<hook::TrackRival>,
}

impl Game {
    pub fn of(game_dir: &Path) -> Self {
        let (rivals, mut unread) = hook::rivals(game_dir);
        let (track_rivals, unread_tracks) = hook::track_rivals(game_dir);
        unread.extend(unread_tracks);
        Self {
            stamp: Paks::new(game_dir).stamp(),
            build: stock::game_build(game_dir),
            culture: stock::game_culture(game_dir),
            rivals,
            unread,
            track_rivals,
        }
    }
}

/// The stand-ins the build makes and the log line for those it leaves out: when `own_ids_off` says the game can't have
/// ids of its own, no stand-in past the game's stock ids can be armed, while the ones the game's enum already names
/// (`COUNT`, Paul Ricard, Sochi) only need data entries and stay.
pub fn standins_to_build(
    standins: &[apply::StandIn],
    own_ids_off: Option<&str>,
) -> (Vec<apply::StandIn>, Option<String>) {
    let Some(why) = own_ids_off else {
        return (standins.to_vec(), None);
    };
    let (own, kept): (Vec<_>, Vec<_>) = standins
        .iter()
        .cloned()
        .partition(|s| s.id > super::tracks::MAX_ID);
    let line = (!own.is_empty()).then(|| {
        format!(
            "stand-ins left out, not available on this game build: {}: {why}",
            own.iter()
                .map(|s| format!("{} (id {})", s.name, s.id))
                .collect::<Vec<_>>()
                .join(", ")
        )
    });
    (kept, line)
}

/// What the launcher brings to a build: the std lib's folder, the registries' schemas and the appliers of the
/// build-time registries.
#[derive(Default)]
pub struct Std {
    pub core: Option<CoreDir>,
    pub schemas: Schemas,
    pub appliers: Vec<Box<dyn apply::Applier>>,
    /// What went wrong reading the schemas.
    pub warnings: Vec<String>,
    /// Why no build with this std lib can be trusted: its schemas folder is missing or unreadable.
    pub problems: Vec<String>,
    /// Why the build leaves out tracks with an id of their own, when it must ([`super::native::own_ids_off`]).
    pub own_ids_off: Option<String>,
}

impl Std {
    /// The std lib in `core` (when there is one) with the schemas [`core_dir::schemas_for`] finds.
    pub fn at(core: Option<CoreDir>) -> Self {
        let exe = std::env::current_exe().ok();
        let env = std::env::var_os(core_dir::SCHEMAS_ENV).map(PathBuf::from);
        let dir = core_dir::schemas_for(core.as_ref(), env, exe.as_deref());
        let (schemas, warnings) = match &dir {
            Some(dir) => Schemas::built_in().with_dir(dir),
            None => (Schemas::built_in(), Vec::new()),
        };
        let problems = match &core {
            Some(core) => schemas_problems(core, dir.as_deref(), &warnings),
            None => Vec::new(),
        };
        Self {
            core,
            schemas,
            appliers: apply::appliers(),
            warnings,
            problems,
            own_ids_off: None,
        }
    }

    /// The std lib this launcher came with.
    pub fn find() -> Self {
        Self::at(core_dir::find().filter(|c| CoreDir::holds_core(&c.0)))
    }
}

/// What is wrong with the schemas folder `dir` of the std lib in `core`, the one [`core_dir::schemas_for`] found,
/// with the `warnings` reading it gave: missing, unreadable, or with a schema that isn't JSON.
pub fn schemas_problems(core: &CoreDir, dir: Option<&Path>, warnings: &[String]) -> Vec<String> {
    let missing = |d: &Path| {
        format!(
            "Swofty Std's schemas folder {} is missing, so the build would leave the addons' records out",
            d.display()
        )
    };
    match dir {
        None => vec![missing(&core.0.join(core_dir::SCHEMAS))],
        Some(d) if !d.is_dir() => vec![missing(d)],
        Some(d) => match std::fs::read_dir(d) {
            Err(e) => vec![format!(
                "Swofty Std's schemas folder {} can't be read: {e}",
                d.display()
            )],
            Ok(_) => warnings
                .iter()
                .map(|w| format!("Swofty Std's schemas folder {}: {w}", d.display()))
                .collect(),
        },
    }
}

/// How many of a build's problems Play's refusal names.
const NAMED_PROBLEMS: usize = 5;

/// The way past `problems`: "Turn off <addon> in the Library to play without it.", naming each addon they come
/// from once, and "one of" the addons of a problem where one is enough; none when they are all the launcher's own.
pub fn way_out(problems: &[Problem]) -> Option<String> {
    let mut names: Vec<&str> = Vec::new();
    for c in problems.iter().filter(|p| !p.either).flat_map(|p| &p.turn_off) {
        if !names.contains(&c.name.as_str()) {
            names.push(&c.name);
        }
    }
    let mut choices: Vec<String> = Vec::new();
    for p in problems.iter().filter(|p| p.either) {
        if !p.turn_off.iter().any(|c| names.contains(&c.name.as_str())) {
            let pair: Vec<&str> = p.turn_off.iter().map(|c| c.name.as_str()).collect();
            choices.push(format!("one of {}", pair.join(" and ")));
        }
    }
    if names.is_empty() && choices.len() == 1 {
        return Some(format!("Turn off {} in the Library to play.", choices[0]));
    }
    let names: Vec<&str> = names
        .into_iter()
        .chain(choices.iter().map(String::as_str))
        .collect();
    let (last, rest) = names.split_last()?;
    Some(match rest {
        [] => format!("Turn off {last} in the Library to play without it."),
        _ => format!(
            "Turn off {} and {last} in the Library to play without them.",
            rest.join(", ")
        ),
    })
}

/// Why Play refuses a build with `problems`, whose summary is the file `summary`.
pub fn refusal(problems: &[Problem], summary: &Path) -> String {
    let named: Vec<&str> = problems
        .iter()
        .take(NAMED_PROBLEMS)
        .map(|p| p.text.as_str())
        .collect();
    let more = match problems.len().saturating_sub(NAMED_PROBLEMS) {
        0 => String::new(),
        n => format!("; and {n} more, all listed in {}", summary.display()),
    };
    let way_out = way_out(problems).map(|w| format!(". {w}")).unwrap_or_default();
    format!(
        "the addons' build for F1 Manager 2024 isn't whole, so nothing was placed in the game: {}{more}{way_out}",
        named.join("; ")
    )
}

/// `problems` as the game's Swofty card lists them: each one, then the [`way_out`].
pub fn lines(problems: &[Problem]) -> Vec<String> {
    problems
        .iter()
        .map(|p| p.text.clone())
        .chain(way_out(problems))
        .collect()
}

/// Why Play would refuse the next build of the addons on in the data folder `root`, as the launcher shows them on
/// the game's Swofty card before Play.
pub fn problems(root: &Path) -> Vec<String> {
    lines(&problems_with(&Folder::new(root), &Std::find(), &build_dir(root)))
}

/// What [`build`] would put in [`Built::problems`] for the addons `source` has on, with `std_lib`, without building:
/// the std lib's, the addons' records checked now, then the [`Problem::late`] ones of the last build in `dir` whose
/// addons are all still on.
pub fn problems_with(source: &dyn Source, std_lib: &Std, dir: &Path) -> Vec<Problem> {
    let (mut on, left) = source.on();
    addons::load_order(&mut on);
    let resolved = records::resolve(&on, &std_lib.schemas, &source.picks());
    let mut all: Vec<Problem> = std_lib
        .problems
        .iter()
        .map(|p| Problem::own(p))
        .chain(
            left.iter()
                .chain(&resolved.dropped)
                .map(|d| Problem::of(&on, d, false)),
        )
        .chain(conflicting(&on))
        .collect();
    let last = crate::read_json::<Built>(&dir.join(SAVED_FILE))
        .map(|b| b.problems)
        .unwrap_or_default();
    for p in last {
        let still_on = p.turn_off.iter().all(|c| on.iter().any(|a| a.id == c.id));
        if p.late && still_on && !all.iter().any(|q| q.text == p.text) {
            all.push(p);
        }
    }
    all
}

/// The build for the copy in `game_dir` with the addons on in the data folder `root`, with the Swofty Std native
/// files when an addon on asks for native capabilities ([`super::native::arm`]). The multiplayer room addon's
/// `native` list counts only while a room session holds a live grant for the copy ([`super::native::live_grant`]).
pub fn run(root: &Path, game_dir: &Path) -> Result<Built> {
    if !stock::paks_dir(game_dir).is_dir() {
        return Err(crate::Error::Other(format!(
            "this isn't the game's folder: {} has no {}; choose the folder that holds F1Manager24.exe and the \
             F1Manager24 folder",
            game_dir.display(),
            stock::PAKS_DIR
        )));
    }
    let folder = Folder::new(root);
    let source = Bridged::new(
        &folder,
        super::bridge::build_url(root),
        Some(super::home::Home::cached(root)),
        room_armed(game_dir, crate::catalog::now_secs()).is_some(),
    );
    let dist = super::native::find_dist();
    let mut std_lib = Std::find();
    std_lib.own_ids_off = super::native::own_ids_off(&build_dir(root), game_dir, dist.as_deref());
    let mut built = run_with(root, game_dir, &source, &std_lib)?;
    if std_lib.own_ids_off.is_none() {
        let mut slots = built.track_slots.clone();
        slots.sort_by_key(|s| s.id);
        if let Some(why) = super::native::track_slots_problem(&slots) {
            std_lib.own_ids_off = Some(why);
            built = run_with(root, game_dir, &source, &std_lib)?;
        }
    }
    let held = source.held();
    if !held.is_empty() {
        built.lines.push(format!(
            "native: the multiplayer room addon asks for {}; off for this start: no live session was asked for",
            held.join(", ")
        ));
    }
    super::native::arm(&build_dir(root), game_dir, dist.as_deref(), &mut built)?;
    Ok(built)
}

/// The room session's grant a build at `now` arms the multiplayer addon's `native` list with: a live one
/// ([`super::native::live_grant`]) the launcher wrote for this copy within [`super::native::GRANT_PICKUP`], so the
/// start that follows keeps it. No grant, or a stale, unreadable or empty one or one for another folder, arms nothing.
pub fn room_armed(game_dir: &Path, now: i64) -> Option<super::native::Grant> {
    super::native::live_grant(game_dir, now)
        .filter(|g| g.is_for(game_dir) && now - g.issued <= super::native::GRANT_PICKUP)
}

/// [`run`] with where the addons and the std lib come from.
pub fn run_with(root: &Path, game_dir: &Path, source: &dyn Source, std_lib: &Std) -> Result<Built> {
    build(
        &build_dir(root),
        source,
        &Paks::new(game_dir),
        &Game::of(game_dir),
        std_lib,
    )
}

const LOOK_LINE: &str = "career look ";

/// The log line for each addon with sets scoped to a career: the look chosen, why, and which of its sets mount.
fn look_lines(on: &[OnAddon], look: Option<&str>, why: Option<String>) -> Vec<String> {
    let Some(look) = look else {
        return Vec::new();
    };
    let why = why.unwrap_or_else(|| "no career information, treated as stock".to_owned());
    on.iter()
        .filter(|a| a.career_scoped())
        .map(|a| {
            let (mounted, left) = a.career_sets();
            format!(
                "{LOOK_LINE}{look}: {why}; {} mounts [{}], leaves out [{}]",
                a.id,
                mounted.join(", "),
                left.join(", ")
            )
        })
        .collect()
}

/// Builds into `dir` unless its last build had the same inputs.
pub fn build(
    dir: &Path,
    source: &dyn Source,
    stock: &dyn Stock,
    game: &Game,
    std_lib: &Std,
) -> Result<Built> {
    crate::now_doing("reading the addons");
    let (mut on, left) = source.on();
    let mut off_lines = Vec::new();
    if let Some(why) = std_lib.own_ids_off.as_deref() {
        on.retain(|a| {
            let own = super::tracks::own_id_tracks(&a.dir);
            if own {
                off_lines.push(format!(
                    "{}: treated as off, its tracks have an id of their own and need the Steam copy: {why}",
                    a.id
                ));
            }
            !own
        });
    }
    let cycle = addons::load_order(&mut on);
    let look = on.iter().any(OnAddon::career_scoped).then(|| {
        source
            .career_look()
            .unwrap_or_else(|| super::saves::career_type::STOCK.to_owned())
    });
    if let Some(look) = &look {
        let custom_team = source.career_custom_team();
        for a in on.iter_mut().filter(|a| a.career_scoped()) {
            a.career_look = Some(look.clone());
            a.custom_team = custom_team;
        }
    }
    let look_custom_team = on
        .iter()
        .any(OnAddon::splits_by_own_team)
        .then(|| source.career_custom_team());
    let look_lines = look_lines(&on, look.as_deref(), source.career_why());
    let race_base = hook::track_base(&game.track_rivals);
    let mut layered = stock::Layered::new(stock, &paks::containers(&on)).without(&paks::dropped(&on));
    if let Some((rival, Ok(()))) = &race_base {
        layered = layered.over_race_tables(&rival.path);
    }
    let stock: &dyn Stock = &layered;
    let picks = source.picks();
    let strings = source.strings();
    let core = std_lib.core.as_ref();
    let stamp = format!(
        "{} build {} culture {}",
        game.stamp,
        game.build.as_deref().unwrap_or("-"),
        game.culture.as_deref().unwrap_or("-")
    );
    let extra = format!(
        "{}\n{}\n{}",
        std_lib.schemas.fingerprint(),
        serde_json::to_string(&picks).unwrap_or_default(),
        serde_json::to_string(&strings).unwrap_or_default()
    );
    let track_ids = source.track_ids(&std_lib.schemas);
    let standins = source.standins(&std_lib.schemas);
    let startup_intro = source.startup_intro();
    let extra = format!("{extra}\nstandins {standins:?}\nstartup_intro {startup_intro}");
    let api = crate::games::f1_manager_24::native::api_on();
    let extra = match api {
        true => format!("{extra}\napi\ntrack ids {}", track_ids.stamp()),
        false => extra,
    };
    let old_thinning = std::env::var_os(OLD_THINNING_ENV).is_some();
    let extra = match old_thinning {
        true => format!("{extra}\nold thinning"),
        false => extra,
    };
    let bridge = source.bridge();
    let extra = match &bridge {
        Some(url) => format!("{extra}\nbridge {url}"),
        None => extra,
    };
    let extra = match std_lib.problems.is_empty() {
        true => extra,
        false => format!("{extra}\nproblems {}", std_lib.problems.join("\n")),
    };
    let extra = match &std_lib.own_ids_off {
        Some(why) => format!("{extra}\nown ids off {why}"),
        None => extra,
    };
    let extra = match &look {
        Some(look) => format!(
            "{extra}\ncareer look {look} custom team {}",
            source.career_custom_team()
        ),
        None => extra,
    };
    let extra = format!(
        "{extra}\n{}\n{}",
        hook::fingerprint(&game.rivals),
        hook::track_fingerprint(&game.track_rivals)
    );
    let hash = cache::inputs(&stamp, core.map(|c| c.0.as_path()), &extra, &on);
    if let Some(mut saved) = saved(dir).filter(|s| s.hash == hash) {
        saved.lines.retain(|l| !l.starts_with(LOOK_LINE));
        saved.lines.extend(look_lines);
        saved.reused = true;
        return Ok(saved);
    }
    super::play::give_way()?;
    std::fs::create_dir_all(dir).map_err(io_err(dir))?;
    let mut built = Built {
        hash,
        problems: std_lib
            .problems
            .iter()
            .map(|p| Problem::own(p))
            .chain(left.iter().map(|d| Problem::of(&on, d, false)))
            .chain(conflicting(&on))
            .collect(),
        plugins: match api {
            true => super::plugins::shipped(&on),
            false => Vec::new(),
        },
        scripts: api && on.iter().any(|a| a.entry.is_some()),
        warnings: left.into_iter().map(|d| d.text).collect(),
        native: on
            .iter()
            .filter(|a| !a.native.is_empty())
            .map(|a| (a.id.clone(), a.native.clone()))
            .collect(),
        look,
        look_custom_team,
        ..Built::default()
    };
    built.warnings.extend(std_lib.warnings.iter().cloned());
    built.warnings.extend(cycle);
    built.lines.extend(off_lines);
    built.lines.extend(look_lines);

    let mut tree = Tree::default();
    let versions = core.map(CoreDir::versions).unwrap_or_default();
    match core {
        Some(c) => {
            tree.core(&c.0);
            built.lines.push(format!(
                "std {} (core {})",
                versions.std.as_deref().unwrap_or("(no version)"),
                versions.core.as_deref().unwrap_or("(no version)")
            ));
        }
        None => built.warnings.push(
            "Swofty Std for F1 Manager 2024 is not installed with this launcher; addons' scripts won't start"
                .into(),
        ),
    }
    tree.addons(&on, &picks);
    built.warnings.append(&mut tree.warnings);
    built.warnings.extend(tree.conflicts.iter().map(records::text));
    built.conflicts = std::mem::take(&mut tree.conflicts);
    built.warnings.extend(stock.notes());
    if core.is_some() {
        built.warnings.extend(hook::check(stock));
    }
    built.warnings.extend(game.unread.iter().cloned());
    built.lines.push(format!(
        "{} addons on: {}",
        on.len(),
        on.iter()
            .map(|a| format!("{} {}", a.id, a.version))
            .collect::<Vec<_>>()
            .join(", ")
    ));

    if old_thinning {
        built.warnings.push(format!(
            "{OLD_THINNING_ENV} is set: every track's line is thinned by the older rule. Not for rooms, where every player's lines need the same points"
        ));
    }

    let mut resolved = records::resolve(&on, &std_lib.schemas, &picks);
    resolved.skip_core_intro = !startup_intro;
    built.warnings.extend(track_ids.warnings.iter().cloned());
    track_ids.apply(&mut resolved);
    built.warnings.append(&mut resolved.warnings);
    built
        .problems
        .extend(resolved.dropped.iter().map(|d| Problem::of(&on, d, false)));
    built.conflicts.extend(resolved.conflicts.iter().cloned());
    let counts: Vec<String> = resolved
        .records
        .iter()
        .map(|(name, list)| format!("{} {name}", list.len()))
        .collect();
    if !counts.is_empty() {
        built.lines.push(format!("records: {}", counts.join(", ")));
    }

    let work = dir.join("work");
    let (seed, left_out) = standins_to_build(&standins, std_lib.own_ids_off.as_deref());
    built.lines.extend(left_out);
    let mut out = apply::Out {
        standins: seed,
        ..apply::Out::default()
    };
    let cx = apply::Ctx {
        stock,
        on: &on,
        resolved: &resolved,
        work: &work,
        culture: game.culture.as_deref(),
        own_ids_off: std_lib.own_ids_off.as_deref(),
    };
    for applier in &std_lib.appliers {
        applier.apply(resolved.of(applier.registry()), &cx, &mut out);
    }
    clear(dir)?;
    let mut held = held::Held::default();
    let (merged, unread, made) = loop {
        let records = held.records(&resolved);
        let shared = held.changes(&out.db);
        let unscoped: Vec<_> = records
            .of("db")
            .iter()
            .filter(|r| r.careers().is_empty())
            .cloned()
            .collect();
        let (db_changes, unread) = database::changes(&unscoped, &on);
        let mut changes = shared.clone();
        changes.extend(db_changes);
        super::play::give_way()?;
        crate::now_doing("editing the game database");
        let merged = database::merge(stock, changes, &work);
        super::play::give_way()?;
        crate::now_doing("building the career databases");
        let made = careers::build(dir, stock, &on, &records, &shared, versions.std.as_deref(), &work)?;
        let unreadable = [merged.unreadable.as_slice(), made.unreadable.as_slice()].concat();
        for f in &unreadable {
            let text = format!("{}: the game can't read its database change: {}", f.id, f.error);
            if !built.warnings.contains(&text) {
                built.warnings.push(text);
            }
        }
        if !held.add(&on, &resolved, &unreadable) {
            break (merged, unread, made);
        }
    };
    built.left_out = held.lines(&on);
    if !api {
        built.left_out.extend(
            on.iter()
                .filter(|a| !a.declared().operations.is_empty())
                .map(|a| {
                    format!(
                        "{}: its DLL isn't available in F1 Manager yet, so it plays without it",
                        a.name
                    )
                }),
        );
    }
    built.warnings.extend(unread.iter().map(|d| d.text.clone()));
    built.problems.extend(
        out.dropped
            .iter()
            .chain(&unread)
            .chain(&merged.dropped)
            .map(|d| Problem::of(&on, d, true)),
    );
    built.lines.extend(out.lines.drain(..).chain(merged.lines));
    built
        .track_slots
        .extend(out.track_slots.drain(..).filter_map(|(name, id, base)| {
            Some(super::native::TrackSlot {
                name,
                id: u8::try_from(id).ok()?,
                base: u8::try_from(base).ok()?,
                content: true,
            })
        }));
    built
        .track_slots
        .extend(out.standin_slots.drain(..).filter_map(|(name, id, base)| {
            Some(super::native::TrackSlot {
                name,
                id: u8::try_from(id).ok()?,
                base: u8::try_from(base).ok()?,
                content: false,
            })
        }));
    built.added_tracks = std::mem::take(&mut out.added);
    built.added_tracks.sort_by_key(|t| t.id);
    built
        .warnings
        .extend(out.warnings.drain(..).chain(merged.warnings));
    let mut packages: Vec<Package> = merged.package.into_iter().collect();
    packages.append(&mut out.packages);
    let mut sets = std::mem::take(&mut out.sets);
    let (race_data, rest) = split_race_data(std::mem::take(&mut packages));
    packages = rest;
    if !race_data.is_empty() {
        let name = race_data_set(&game.track_rivals, race_base.as_ref(), &mut built);
        sets.push(container::Set {
            name,
            packages: race_data,
            files: Vec::new(),
        });
    }
    for (rel, bytes) in out.ui.drain(..) {
        tree.put(&rel, bytes);
    }

    if !strings.is_empty() {
        built.lines.push(format!("db editor texts: {}", strings.len()));
    }
    out.records.extend(strings);
    tree.record_files(&on, &resolved, &mut built.warnings);
    let registry = registry::Registry::new(
        registry::Versions {
            launcher: env!("CARGO_PKG_VERSION").to_owned(),
            std: versions.std.clone(),
            core: versions.core,
            game_build: game.build.clone(),
        },
        &on,
        &resolved,
        &out.records,
    );
    let home = source.home();
    for p in home.iter().flat_map(|h| h.pictures()) {
        tree.put(&format!("{}/{}", super::home::DIR, p.name), p.bytes.clone());
    }
    let registry = registry::Registry {
        api,
        bridge: bridge.map(registry::Bridge::at),
        home: home.map(|h| h.json(|p| format!("{}/{}", super::home::DIR, p.name))),
        careers: careers::list(&on, &resolved, &held, &mut tree, &mut built.warnings),
        look: built.look.clone(),
        look_sets: on
            .iter()
            .flat_map(|a| {
                a.paks.iter().filter_map(|p| {
                    Some(registry::LookSet {
                        addon: a.id.clone(),
                        set: p.set.clone(),
                        career: p.when.get(addons::CAREER)?.clone(),
                    })
                })
            })
            .collect(),
        off_tracks: standins
            .iter()
            .map(|s| registry::OffTrack {
                id: s.id,
                name: s.name.clone(),
                addon: s.addon.as_ref().map(|a| a.0.clone()),
                addon_name: s.addon.as_ref().map(|a| a.1.clone()),
            })
            .collect(),
        ..registry
    };
    tree.put(registry::PATH, registry.to_bytes());
    built.lines.push(format!(
        "ui: {} files, {} over the game's own",
        tree.files.len(),
        tree.overrides()
    ));

    let mut writer = PakWriter::new(MOUNT);
    for (rel, file) in &tree.files {
        writer.add(format!("{UI_ROOT}/{rel}"), file.src.read()?);
    }
    if !out.files.is_empty() {
        built.lines.push(format!(
            "files: {}",
            out.files
                .iter()
                .map(|(rel, _)| rel.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    for (rel, bytes) in out.files.drain(..) {
        writer.add(rel, bytes);
    }
    built.lines.extend(made.lines);
    built.warnings.extend(made.warnings);
    built
        .problems
        .extend(made.dropped.iter().map(|d| Problem::of(&on, d, true)));
    built.careers = made.dbs;
    built.stock_career = made.stock;
    super::play::give_way()?;
    crate::now_doing("writing the pak sets");
    let mut written = Vec::new();
    if !packages.is_empty() {
        match container::write(dir, &packages, &writer) {
            Ok(files) => {
                written = files;
                built.lines.push(format!(
                    "packages: {}",
                    packages
                        .iter()
                        .map(|p| p.path.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            Err(e) => {
                clear(dir)?;
                if out_of_space(&e) {
                    return Err(e);
                }
                built
                    .warnings
                    .push(format!("the changed packages are left out: {e}"));
            }
        }
    }
    if written.is_empty() {
        let pak = dir.join(format!("{GENERATED}.pak"));
        std::fs::write(&pak, writer.to_bytes()?).map_err(io_err(&pak))?;
        written.push(pak);
    }
    for set in &sets {
        super::play::give_way()?;
        match container::write_named(dir, &set.name, &set.packages, &set.files, &PakWriter::new(MOUNT)) {
            Ok(files) => written.extend(files),
            Err(e) if out_of_space(&e) => return Err(e),
            Err(e) => {
                built.problems.push(Problem {
                    text: format!("the container {} couldn't be written: {e}", set.name),
                    turn_off: Vec::new(),
                    late: true,
                    either: false,
                });
            }
        }
    }
    built.files.extend(written.into_iter().map(|src| Placed {
        name: src.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        src,
    }));

    let mut rewritten: Vec<String> = match dir.join(format!("{GENERATED}.utoc")).is_file() {
        true => packages.iter().map(|p| p.path.clone()).collect(),
        false => Vec::new(),
    };
    rewritten.extend(
        sets.iter()
            .flat_map(|s| s.packages.iter().map(|p| p.path.clone())),
    );
    let (placed, lines, warnings) = paks::placed(&on, dir, &rewritten)?;
    let (overlapping, overlap_warnings) = paks::overlaps(&on);
    built.conflicts.extend(overlapping);
    built.warnings.extend(overlap_warnings);
    built.files.extend(placed);
    built.lines.extend(lines);
    built.warnings.extend(warnings);
    if let Some(loader) = &tree.loader {
        let placed = loader_pak(
            dir,
            loader,
            &built.files,
            game,
            &mut built.lines,
            &mut built.warnings,
        )?;
        built.files.push(placed);
    }
    let layers = layered.used();
    if !layers.is_empty() {
        built
            .lines
            .push(format!("built over the pak addons' own: {}", layers.join(", ")));
    }
    crate::write_json(&dir.join(SAVED_FILE), &built)?;
    Ok(built)
}

/// Writes the core's `loader` into [`hook::LOADER`] in `dir`, behind the `RequireConfig.js` the game would use
/// without it: the one in the player's paks or the pak addons' sets (`files`) with the highest mount order. Says which
/// in `lines`, and in `warnings` each player's pak with other files the core needs or one that outranks the loader.
fn loader_pak(
    dir: &Path,
    loader: &Path,
    files: &[Placed],
    game: &Game,
    lines: &mut Vec<String>,
    warnings: &mut Vec<String>,
) -> Result<Placed> {
    let folder = place_folder();
    let at = |name: &str| match folder {
        mount::Folder::Content => format!("{}/{name}", stock::MODS_DIR),
        mount::Folder::Saved => name.to_owned(),
    };
    let key = stock::key();
    let own: Vec<(u64, String, Vec<u8>)> = files
        .iter()
        .filter(|f| f.name.to_ascii_lowercase().ends_with(".pak"))
        .filter_map(|f| {
            let reader = swofty_formats::unreal::pak::PakReader::open(&f.src, Some(&key)).ok()?;
            let config = reader.read(&format!("{UI_ROOT}/{}", hook::TARGET)).ok()?;
            Some((mount::order(folder, &at(&f.name)), f.name.clone(), config))
        })
        .collect();
    let ours = std::fs::read(loader).map_err(io_err(loader))?;
    let name = format!("{}.pak", hook::LOADER);
    let order = mount::order(folder, &at(&name));
    let winner = hook::winning(&game.rivals, &own);
    lines.push(format!(
        "loader: {name} (mount order {order}) holds the core's {}",
        hook::TARGET
    ));
    if let Some((pak, theirs, _)) = &winner {
        lines.push(format!(
            "loader: behind the {} of {pak} (mount order {theirs}), which the game would use without it; the core keeps its settings",
            hook::TARGET
        ));
    }
    for r in &game.rivals {
        if r.order >= order && r.config.is_some() {
            warnings.push(format!(
                "{} outranks Swofty Std's loader {name} (mount order {order}) with its own {}: SWOFTY won't start in game while it is in the Paks folder",
                r.named(),
                hook::TARGET
            ));
        }
        let pages: Vec<&str> = r
            .files
            .iter()
            .map(String::as_str)
            .filter(|f| *f != hook::TARGET)
            .collect();
        if !pages.is_empty() {
            warnings.push(format!(
                "{} replaces the game's {}, which load Swofty Core in every view; if SWOFTY doesn't show in game, take it out of the Paks folder",
                r.named(),
                pages.join(", ")
            ));
        }
    }
    let src = hook::write(dir, hook::merged(&ours, winner.map(|w| w.2)))?;
    Ok(Placed { name, src })
}

/// The last build in `dir`, when all its files are still there.
pub fn saved(dir: &Path) -> Option<Built> {
    let built: Built = crate::read_json(&dir.join(SAVED_FILE)).ok()?;
    let whole = built.files.iter().all(|f| f.src.is_file())
        && built.careers.iter().all(|c| c.path.is_file())
        && built.stock_career.iter().all(|p| p.is_file());
    whole.then_some(built)
}

fn place_folder() -> mount::Folder {
    match super::Place::current() {
        super::Place::Mods => mount::Folder::Content,
        super::Place::SavedPaks => mount::Folder::Saved,
    }
}

/// The name of the race-sim tables' set, with the log line or warning about the player's containers (`rivals`) that
/// hold the game's tables too: the set's chunk version goes above the highest of them, and the tables were built on
/// top of `base`, the winning one, when its copy reads.
fn race_data_set(
    rivals: &[hook::TrackRival],
    base: Option<&(&hook::TrackRival, std::result::Result<(), String>)>,
    built: &mut Built,
) -> String {
    let folder = place_folder();
    let Some(top) = rivals.first() else {
        return RACE_DATA_SET.to_owned();
    };
    let chunk = hook::race_data_chunk(folder, rivals);
    let name = hook::race_data_name(chunk.unwrap_or(hook::RACE_DATA_CHUNK));
    match base {
        Some((rival, Ok(()))) => built.lines.push(format!(
            "race data: built on top of {}, which holds the game's track tables; {name} outranks it",
            rival.named()
        )),
        Some((rival, Err(why))) => built.warnings.push(format!(
            "{} holds the game's track tables but they can't be read ({why}); the launcher's tracks are added to the game's own, so that pak's tracks won't load",
            rival.named()
        )),
        None => {}
    }
    if chunk.is_none() {
        built.warnings.push(format!(
            "{} replaces the game's track tables above the launcher's, so new tracks won't load; take it out of the Paks folder or drop it on the Library to import it as a track",
            top.named()
        ));
    }
    name
}

/// `packages` split into the race-sim track tables and the rest.
fn split_race_data(packages: Vec<Package>) -> (Vec<Package>, Vec<Package>) {
    packages.into_iter().partition(|p| {
        p.path == super::tracks::assets::TRACK_DATA || p.path == super::tracks::assets::AUTOGENERATED
    })
}

/// Whether `e` says the disk is full: a build that left something out for that must not be kept, or it is never
/// made again.
fn out_of_space(e: &crate::Error) -> bool {
    use swofty_formats::Error as Formats;
    match e {
        crate::Error::Io { source, .. }
        | crate::Error::Formats(Formats::Io(source) | Formats::IoAt { source, .. }) => {
            crate::platform::disk::is_full(source)
        }
        _ => false,
    }
}

/// Takes the last build's generated files out of `dir`.
fn clear(dir: &Path) -> Result<()> {
    for name in paks::EXTENSIONS
        .iter()
        .map(|ext| format!("{GENERATED}.{ext}"))
        .chain([format!("{}.pak", hook::LOADER)])
    {
        let path = dir.join(name);
        if path.exists() {
            std::fs::remove_file(&path).map_err(io_err(&path))?;
        }
    }
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let ours = name.starts_with(paks::SET_PREFIX)
            && paks::EXTENSIONS
                .iter()
                .any(|ext| name.ends_with(&format!("_P.{ext}")));
        if ours {
            std::fs::remove_file(entry.path()).map_err(io_err(&entry.path()))?;
        }
    }
    let saved = dir.join(SAVED_FILE);
    if saved.exists() {
        std::fs::remove_file(&saved).map_err(io_err(&saved))?;
    }
    Ok(())
}
