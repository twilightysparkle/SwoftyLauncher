//! A career's kind and addon set: what the New career popup offers and sends, the room server's verdict on a
//! set and what the Update addons popup shows. A career's set is made from the career itself (its kind, its
//! seasons and the extras picked for it), never from a player's profile. The reads at the bottom run off the
//! UI thread.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;
use std::path::Path;

use serde_json::{Value, json};
use swofty_core::addons::files::{SinceInstall, since_install};
use swofty_core::catalog::{self, Addon};
use swofty_core::install::Game;
use swofty_core::manifest::{AddonManifest, Category};
use swofty_core::online::multiplayer::client as diag;
use swofty_core::online::multiplayer::matching::{self, CareerOptions, Own};
use swofty_core::online::multiplayer::types::{
    COOP_EDITOR_ADDON, Career, CareerKind, PACKLESS_FROM, PROGRESSIVE_ADDON, SetCandidate, SetEntry,
    SetUpdate, SetVerdict, companion_addon, load_rank, progressive_season, season_addon, season_addons,
    season_of,
};
use swofty_core::profile::resolver;
use swofty_core::store::Store;
use swofty_i18n::{tr, trf, trn};

use crate::ui::format::capitalised;

/// The first Progressive version that plays a single season.
const SINGLE_SEASON_FROM: semver::Version = semver::Version::new(0, 12, 0);
/// The seasons a Progressive career starts in when its addon doesn't list them.
const SEASONS: RangeInclusive<u16> = 2008..=2025;
/// The Progressive option that lists the seasons it starts in.
const START_SEASON: &str = "start_season";

/// Whether this player's game owns the F1 2026 content, as F1 25 last told the launcher.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Owns {
    Yes,
    No,
    #[default]
    Unknown,
}

impl Owns {
    /// From `entitlements.json`, which the game writes as it starts: in `<game>/swofty/`, or in the data folder when
    /// the game folder refuses it. The newer file counts.
    pub(crate) fn read(data: &Path, dir: &Path) -> Self {
        let said = swofty_core::stdlib::entitlements::found(Some(data), Some(dir))
            .and_then(|file| std::fs::read_to_string(file).ok())
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|v| v.get("f1_2026")?.as_bool());
        match said {
            Some(true) => Self::Yes,
            Some(false) => Self::No,
            None => Self::Unknown,
        }
    }
}

pub(crate) fn kind_name(kind: CareerKind) -> &'static str {
    match kind {
        CareerKind::Standard => tr("Standard 2025"),
        CareerKind::F12026 => tr("F1 2026"),
        CareerKind::Progressive => tr("Progressive"),
    }
}

pub(crate) fn kind_about(kind: CareerKind) -> &'static str {
    match kind {
        CareerKind::Standard => tr("F1 25's own Two Player Career, in the 2025 season."),
        CareerKind::F12026 => tr("The 2026 season. You and your partner both need the F1 2026 content."),
        CareerKind::Progressive => tr("A career through the seasons, from the year you pick."),
    }
}

/// How a Progressive career's cars move on: each season's real pace alone, or R&D on top of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Rnd {
    #[default]
    RealLife,
    Hybrid,
}

impl Rnd {
    pub(crate) const ALL: [Rnd; 2] = [Self::RealLife, Self::Hybrid];

    /// The value of Progressive's `rnd_mode` option.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::RealLife => "real_life",
            Self::Hybrid => "hybrid",
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::RealLife => tr("Real life"),
            Self::Hybrid => tr("Hybrid"),
        }
    }

    pub(crate) fn about(self) -> &'static str {
        match self {
            Self::RealLife => tr("Each season's car brings that year's pace, with no R&D."),
            Self::Hybrid => tr("R&D on top of each season's car."),
        }
    }
}

/// What the Progressive addon offers: a single season and an R&D mode from version 0.12.0, and the seasons it
/// starts in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Seasons {
    pub(crate) single: bool,
    pub(crate) rnd: bool,
    pub(crate) years: Vec<u16>,
}

impl Default for Seasons {
    fn default() -> Self {
        Self::of(None, Vec::new())
    }
}

impl Seasons {
    pub(crate) fn of(version: Option<&semver::Version>, mut years: Vec<u16>) -> Self {
        years.retain(|y| (1950..=2100).contains(y));
        years.sort_unstable();
        years.dedup();
        if years.is_empty() {
            years = SEASONS.collect();
        }
        let current = version.is_some_and(|v| *v >= SINGLE_SEASON_FROM);
        Self {
            single: current,
            rnd: current,
            years,
        }
    }
}

/// What the New career popup read as it opened.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Offered {
    pub(crate) owns: Owns,
    pub(crate) seasons: Seasons,
    /// The candidate for each addon a career can use, by its id: each kind's own addons, the Co-op Career
    /// Editor, the season addons and the extras. One the player can't get is missing.
    pub(crate) needed: BTreeMap<String, SetCandidate>,
    /// The other addons that work in Co-op, which a career can take on top of its own, by name.
    pub(crate) extras: Vec<SetCandidate>,
    /// The manifests of the `needed` addons installed here as the career takes them, for the conflicts they declare.
    /// The Addon Browser's listing doesn't have an addon's conflicts.
    pub(crate) manifests: Vec<AddonManifest>,
    /// The option values of those `manifests` in the profile the player has on, by addon id.
    pub(crate) values: Values,
}

/// Option values by addon id, then by option id.
type Values = BTreeMap<String, BTreeMap<String, Value>>;

const SEASON_NAME: &str = "SWOFTY";
const COMPANION_NAME: &str = "Real Liveries";

/// The name of a season's SWOFTY addon, for one the Addon Browser doesn't list.
pub(crate) fn season_label(year: u16) -> String {
    format!("{SEASON_NAME} {year}")
}

/// The name of a season's Real Liveries companion.
pub(crate) fn companion_label(year: u16) -> String {
    format!("{SEASON_NAME} {year} {COMPANION_NAME}")
}

/// Why `kind` can't be picked, or `None`.
pub(crate) fn kind_blocked(kind: CareerKind, offered: &Offered) -> Option<String> {
    if kind.needs().is_some() {
        match offered.owns {
            Owns::Yes => {}
            Owns::No => return Some(tr("You don't own the F1 2026 content.").to_owned()),
            Owns::Unknown => {
                return Some(
                    tr("Start F1 25 once so the launcher can check that you own the F1 2026 content.")
                        .to_owned(),
                );
            }
        }
    }
    kind.addons()
        .iter()
        .chain([&COOP_EDITOR_ADDON])
        .any(|id| !offered.needed.contains_key(*id))
        .then(|| tr("An addon it needs isn't available to your account yet.").to_owned())
}

/// A set the room server gave its verdict on.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Checked {
    pub(crate) kind: CareerKind,
    pub(crate) candidates: Vec<SetCandidate>,
    pub(crate) verdict: SetVerdict,
}

/// The New career popup: the kind picked, Progressive's season and R&D mode, and the room server's verdict on
/// the set.
#[derive(Debug, Default)]
pub(crate) struct NewCareer {
    pub(crate) kind: CareerKind,
    pub(crate) single: bool,
    pub(crate) year: Option<u16>,
    pub(crate) rnd: Rnd,
    /// What the popup read as it opened; `None` while it reads.
    pub(crate) offered: Option<Result<Offered, String>>,
    pub(crate) checking: bool,
    /// The verdict the popup shows in place of the kinds.
    pub(crate) checked: Option<Result<Checked, String>>,
    /// The extras picked for the career, by id ([`Offered::extras`]).
    pub(crate) extras: BTreeSet<String>,
}

impl NewCareer {
    pub(crate) fn offer(&self) -> Option<&Offered> {
        self.offered.as_ref().and_then(|o| o.as_ref().ok())
    }

    /// The season a Progressive career starts in: the one picked, else the first the addon offers.
    pub(crate) fn year(&self) -> Option<u16> {
        let years = &self.offer()?.seasons.years;
        self.year
            .filter(|y| years.contains(y))
            .or_else(|| years.first().copied())
    }

    /// Whether a Progressive career plays a single season: picked, and offered by the addon.
    pub(crate) fn single(&self) -> bool {
        self.single && self.offer().is_some_and(|o| o.seasons.single)
    }

    /// The R&D mode of a Progressive career that plays every season, when the addon offers one. A single
    /// season plays the game's own R&D.
    pub(crate) fn rnd(&self) -> Option<Rnd> {
        let offered = self.offer().is_some_and(|o| o.seasons.rnd);
        (offered && !self.single()).then_some(self.rnd)
    }

    /// The setup the career is created with. My Team careers can't be played in rooms, so a Progressive
    /// career's team moves are always the driver's choice and aren't asked.
    pub(crate) fn setup(&self) -> Option<Value> {
        match self.kind {
            CareerKind::Progressive => {
                let mut setup = json!({
                    "start_year": self.year(),
                    "single_season": self.single(),
                });
                if let Some(rnd) = self.rnd() {
                    setup["rnd_mode"] = rnd.as_str().into();
                }
                Some(setup)
            }
            CareerKind::Standard | CareerKind::F12026 => None,
        }
    }

    /// The addons the career uses, by id: [`CareerKind::set_addons`] for the picked kind and setup, then the
    /// extras picked, in the order the popup lists them.
    pub(crate) fn set_ids(&self) -> Vec<String> {
        let mut ids = self.kind.set_addons(self.setup().as_ref());
        if let Some(offered) = self.offer() {
            ids.extend(
                offered
                    .extras
                    .iter()
                    .filter(|c| self.extras.contains(&c.id))
                    .map(|c| c.id.clone()),
            );
        }
        ids
    }

    /// Why the picked seasons can't be played: a season addon the Addon Browser doesn't offer, as "Progressive
    /// 2008 needs SWOFTY 2008".
    pub(crate) fn season_blocked(&self) -> Option<String> {
        let offered = self.offer()?;
        if self.kind != CareerKind::Progressive {
            return None;
        }
        let year = self.year()?;
        let missing = self
            .kind
            .seasons(self.setup().as_ref())
            .into_iter()
            .find(|y| !offered.needed.contains_key(&season_addon(*y)))?;
        Some(trf!(
            "Progressive {year} needs {addon}, which isn't in the Addon Browser.",
            year = year,
            addon = season_label(missing)
        ))
    }

    /// Why the picked addons can't be in one career: two of them conflict, as the game's build would find it
    /// ([`resolver::declared_conflict`]). A conflict only an addon that isn't installed yet declares isn't known here.
    pub(crate) fn conflict(&self) -> Option<String> {
        let offered = self.offer()?;
        let ids = self.set_ids();
        let set = ids
            .iter()
            .filter_map(|id| offered.needed.get(id))
            .map(|c| (c.id.as_str(), c.name.as_str()));
        let found = offered
            .manifests
            .iter()
            .filter(|m| ids.contains(&m.id))
            .find_map(|m| resolver::declared_conflict(m, set.clone()))?;
        let swofty_core::Error::AddonConflict { addon, other } = found else {
            return None;
        };
        Some(trf!(
            "{addon} conflicts with {other}. A career can't use both.",
            addon = addon,
            other = other
        ))
    }

    /// The candidates the career's set is made from ([`Self::set_ids`]), as the Addon Browser offers them. `None`
    /// while the popup reads, when the kind or its seasons can't be picked, or when two of the addons conflict.
    pub(crate) fn candidates(&self) -> Option<Vec<SetCandidate>> {
        let offered = self.offer()?;
        if kind_blocked(self.kind, offered).is_some()
            || self.season_blocked().is_some()
            || self.conflict().is_some()
        {
            return None;
        }
        let mut set =
            matching::career_candidates(&self.set_ids(), |id| offered.needed.get(id).cloned()).ok()?;
        for c in &mut set {
            c.options = self.options(&c.id).and_then(|(_, o)| o.values);
        }
        Some(set)
    }

    /// What the career takes of the player's own option values for the addon `id`, with its manifest. `None` when
    /// the player doesn't have the copy the career takes.
    fn options(&self, id: &str) -> Option<(&AddonManifest, CareerOptions)> {
        let offered = self.offer()?;
        let m = offered.manifests.iter().find(|m| m.id == id)?;
        let given = offered.values.get(id)?;
        let options = matching::career_options(m, given, self.kind, self.setup().as_ref());
        Some((m, options))
    }

    /// The player's own settings that go into the career with the set in `checked`, a line for each.
    pub(crate) fn settings(&self, checked: &Checked) -> Vec<String> {
        checked
            .candidates
            .iter()
            .filter(|c| c.options.is_some() && checked.verdict.uses.iter().any(|e| e.id == c.id))
            .filter_map(|c| self.options(&c.id))
            .flat_map(|(m, options)| {
                let name = m.name.clone();
                options.changed.into_iter().map(move |(o, v)| {
                    let label = o.label.as_deref().unwrap_or(&o.id);
                    format!("{name} \u{00b7} {label}: {}", o.text(&v))
                })
            })
            .collect()
    }

    /// Tells the log through `note` which of the player's own option values the career takes, and why one stays at
    /// its default.
    pub(crate) fn settings_log(&self, mut note: impl FnMut(String)) {
        for (m, options) in self.set_ids().iter().filter_map(|id| self.options(id)) {
            let ids: Vec<&str> = options.changed.iter().map(|(o, _)| o.id.as_str()).collect();
            if !ids.is_empty() {
                let ids = ids.join(", ");
                note(format!(
                    "launcher: the new career takes {ids} of {} from this profile",
                    m.id
                ));
            }
            for why in &options.refused {
                note(format!(
                    "launcher: a new career's setting stays at its default: {why}"
                ));
            }
        }
    }

    /// Why Create can't go ahead with the verdict shown: the room server left out an addon the career uses.
    pub(crate) fn create_blocked(&self) -> Option<String> {
        let Some(Ok(checked)) = &self.checked else {
            return Some(String::new());
        };
        let entry = checked.verdict.left_out.first()?;
        Some(trf!(
            "{name} can't go in a Co-op career ({why}).",
            name = entry.label(),
            why = left_out_reason(entry, &checked.verdict)
        ))
    }
}

/// Why the room server left `entry` out of a set, in a few words.
pub(crate) fn left_out_reason(entry: &SetEntry, verdict: &SetVerdict) -> String {
    match entry.why.as_deref().unwrap_or_default() {
        "not_marked" => tr("Not marked for Co-op").to_owned(),
        "not_listed" => tr("Not on the Addon Browser").to_owned(),
        "other_copy" => tr("Not the Addon Browser's copy").to_owned(),
        "not_builtin" => tr("Not the launcher's own copy").to_owned(),
        "needs" if !entry.needs_names.is_empty() => {
            trf!("Needs {names}", names = entry.needs_names.join(", "))
        }
        "needs" => {
            let names: Vec<&str> = entry
                .needs
                .iter()
                .map(|id| {
                    verdict
                        .uses
                        .iter()
                        .chain(&verdict.left_out)
                        .find(|e| e.id == *id)
                        .map_or(id.as_str(), SetEntry::label)
                })
                .collect();
            trf!("Needs {names}", names = names.join(", "))
        }
        "" => tr("Left out").to_owned(),
        other => capitalised(&other.replace('_', " ")),
    }
}

/// An addon of a set as a line: its name and version.
pub(crate) fn entry_line(entry: &SetEntry) -> String {
    format!("{} {}", entry.label(), entry.version).trim().to_owned()
}

/// A saved career's kind as its row says it, with a Progressive career's season, from a server that names it.
pub(crate) fn career_kind_line(career: &Career) -> Option<String> {
    let named = career.kind.as_deref().filter(|k| !k.trim().is_empty())?;
    let Some(kind) = CareerKind::of(Some(named)) else {
        return Some(capitalised(&named.replace('_', " ")));
    };
    let setup = career.setup.as_ref();
    let year = setup.and_then(|s| s.get("start_year")?.as_u64());
    let single = setup.and_then(|s| s.get("single_season")?.as_bool()) == Some(true);
    let hybrid = setup.and_then(|s| s.get("rnd_mode")?.as_str()) == Some(Rnd::Hybrid.as_str());
    Some(match (kind, year, single) {
        (CareerKind::Progressive, Some(year), true) => trf!("Progressive, {year} season", year = year),
        (CareerKind::Progressive, Some(year), false) if hybrid => {
            trf!("Progressive from {year}, hybrid R&D", year = year)
        }
        (CareerKind::Progressive, Some(year), false) => trf!("Progressive from {year}", year = year),
        _ => kind_name(kind).to_owned(),
    })
}

/// A saved career's addon set as its row says it.
pub(crate) fn career_set_line(career: &Career) -> Option<String> {
    let set = career.addons.as_ref()?;
    Some(trn(set.count as usize, "{count} addon", "{count} addons"))
}

/// What a saved career can be updated to.
#[derive(Debug, Clone)]
pub(crate) struct SetOffer {
    pub(crate) candidates: Vec<SetCandidate>,
    /// The room server's answer to the dry run over `candidates`.
    pub(crate) update: SetUpdate,
    /// The tracks the career doesn't have that it could take, by name. Empty unless the room server gives a track
    /// that joins later the same id on both PCs.
    pub(crate) more: Vec<SetCandidate>,
    pub(crate) lost: Lost,
}

/// The addons, by name, whose settings the career can't take along in an update.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Lost {
    /// Installed here in another version than the career moves to: their settings go back to their defaults.
    pub(crate) reset: Vec<String>,
    /// Not installed here: any settings they have go back to their defaults.
    pub(crate) missing: Vec<String>,
    /// The version the career moves to doesn't take some of their settings any more.
    pub(crate) refused: Vec<String>,
}

impl SetOffer {
    /// The candidates with the tracks in `added`, in load order.
    pub(crate) fn with(&self, added: &BTreeSet<String>) -> Vec<SetCandidate> {
        let picked: Vec<SetCandidate> = self
            .more
            .iter()
            .filter(|c| added.contains(&c.id))
            .cloned()
            .collect();
        match picked.is_empty() {
            true => self.candidates.clone(),
            false => grown(self.candidates.clone(), picked),
        }
    }
}

/// Asks for the update with the tracks in `added` and makes it only when the room server takes every one of them and
/// drops nothing the player hasn't been shown. Answers the update, with why a track didn't join after all when the
/// server judged it differently the second time.
pub(crate) fn update_with_tracks(
    token: &str,
    career_id: &str,
    offer: &SetOffer,
    added: &BTreeSet<String>,
) -> Result<(SetUpdate, Option<String>), String> {
    let candidates = offer.with(added);
    let check = diag::update_set(token, career_id, &candidates, true)?;
    let stop = refused_track(added, &check)
        .or_else(|| conflicting_track(added, &check))
        .or_else(|| unfixed_track(added, &check))
        .or_else(|| lost_addons(offer, &check));
    if let Some(why) = stop {
        return Err(why);
    }
    let update = diag::update_set(token, career_id, &candidates, false).map_err(|e| {
        let said = capitalised(&e);
        let stop = if said.ends_with(['.', '!', '?']) { "" } else { "." };
        format!(
            "{said}{stop} {}",
            tr("Open this again to see what the career has now.")
        )
    })?;
    let refused = refused_track(added, &update);
    Ok((update, refused))
}

/// Why the room server's `answer` doesn't have every track in `added` in the career's set.
pub(super) fn refused_track(added: &BTreeSet<String>, answer: &SetUpdate) -> Option<String> {
    let verdict = &answer.verdict;
    let id = added
        .iter()
        .find(|id| verdict.uses.iter().all(|e| e.id != **id))?;
    if let Some(entry) = verdict.left_out.iter().find(|e| e.id == *id) {
        return Some(trf!(
            "{name} can't join this career ({why}).",
            name = entry.label(),
            why = left_out_reason(entry, verdict)
        ));
    }
    let name = verdict
        .cosmetic
        .iter()
        .find(|e| e.id == *id)
        .map_or(id.as_str(), SetEntry::label);
    Some(trf!(
        "{name} can't join this career: each player keeps it for themselves.",
        name = name
    ))
}

/// Which addon of the career a picked track can't be in one build with.
pub(super) fn conflicting_track(added: &BTreeSet<String>, answer: &SetUpdate) -> Option<String> {
    let c = answer.conflicts.first().filter(|_| !added.is_empty())?;
    Some(trf!(
        "{addon} conflicts with {other}. A career can't use both.",
        addon = c.addon,
        other = c.other
    ))
}

/// Why no track can join when the room server couldn't keep one's id the same on both PCs.
pub(super) fn unfixed_track(added: &BTreeSet<String>, answer: &SetUpdate) -> Option<String> {
    (!added.is_empty() && answer.later_ids != Some(true)).then(|| {
        tr("This career can't take new tracks: both PCs could give them different numbers.").to_owned()
    })
}

/// Which addons the update would take out of the career beyond the ones `offer` showed.
pub(super) fn lost_addons(offer: &SetOffer, check: &SetUpdate) -> Option<String> {
    let lost: Vec<String> = check
        .dropped
        .iter()
        .filter(|id| !offer.update.dropped.contains(id))
        .cloned()
        .collect();
    (!lost.is_empty()).then(|| {
        trf!(
            "This would take {names} out of the career. Open this again to see what the career has now.",
            names = dropped_names(&lost, check).join(", ")
        )
    })
}

/// The Update addons popup for a saved career: the room server's answer to the dry run, then the update.
#[derive(Debug, Default)]
pub(crate) struct SetChange {
    pub(crate) career_id: String,
    /// The dry run's answer with the candidates it was asked about; `None` while it is out.
    pub(crate) asked: Option<Result<SetOffer, String>>,
    /// The ids of the tracks picked to join the career.
    pub(crate) added: BTreeSet<String>,
    pub(crate) saving: bool,
    /// The room server's sentence for refusing the update.
    pub(crate) error: Option<String>,
}

impl SetChange {
    pub(crate) fn new(career_id: String) -> Self {
        Self {
            career_id,
            ..Self::default()
        }
    }

    pub(crate) fn answer(&self) -> Option<&SetOffer> {
        self.asked.as_ref().and_then(|a| a.as_ref().ok())
    }
}

/// The names of the addons an update drops, by id, from what the career used before as far as the answer
/// says; an id it doesn't name stands as is.
pub(crate) fn dropped_names(ids: &[String], update: &SetUpdate) -> Vec<String> {
    ids.iter()
        .map(|id| {
            update
                .verdict
                .left_out
                .iter()
                .find(|e| e.id == *id)
                .map_or_else(|| id.clone(), |e| e.label().to_owned())
        })
        .collect()
}

/// The Addon Browser's listing with the addons only career rooms list for this account, and the ids the room
/// server marks for career rooms. A list that doesn't read leaves the Addon Browser's.
pub(crate) fn listed_for_rooms(store: &Store, token: &str) -> (Vec<Addon>, BTreeSet<String>) {
    let catalog = catalog::fetch(&store.root)
        .ok()
        .or_else(|| catalog::cached(&store.root))
        .unwrap_or_default();
    let room = diag::room_listing(token)
        .inspect_err(|e| diag::line(format!("launcher: couldn't read the career rooms' addons: {e}")))
        .unwrap_or_default();
    (matching::with_room_addons(catalog, room.addons), room.marked)
}

/// Whether a career can take `addon` as an extra: it works in Co-op, and it isn't one a career brings by itself
/// (a kind's own addons, the Co-op Career Editor, the season addons) or the launcher's own.
fn extra(addon: &Addon, marked: &BTreeSet<String>, launcher: &semver::Version) -> bool {
    let own = CareerKind::brought(&addon.id)
        || addon.id == COOP_EDITOR_ADDON
        || season_of(&addon.id).is_some()
        || swofty_core::updates::managed::is_managed(&addon.id);
    !own && (addon.coop(launcher) || marked.contains(&addon.id))
}

/// Reads what the New career popup offers, off the UI thread: whether the game owns the F1 2026 content, what
/// Progressive offers, and every addon a career can use, as the Addon Browser and the career rooms' list offer
/// them. Of the player's `profile` it takes only the option values of the addons installed as the career takes them.
pub(crate) fn read_offer(store: &Store, profile: &str, dir: &Path, token: &str) -> Result<Offered, String> {
    let game = Game::locate(&store.root, dir.to_path_buf()).map_err(|e| e.to_string())?;
    let own = Own::read(store, Some(&game)).map_err(|e| e.to_string())?;
    let (listed, marked) = listed_for_rooms(store, token);
    let launcher = swofty_core::updates::release::current_version();
    let offer = |id: &str| matching::needed_candidate(id, &own, &listed, &launcher);
    let mut needed: BTreeMap<String, SetCandidate> = CareerKind::ALL
        .iter()
        .flat_map(|k| k.addons())
        .chain([&COOP_EDITOR_ADDON])
        .filter_map(|id| offer(id).map(|c| (id.to_string(), c)))
        .collect();
    let mut all = store.addons().unwrap_or_default();
    let installed = all.get(PROGRESSIVE_ADDON).cloned();
    let years = installed
        .iter()
        .flat_map(|m| &m.options)
        .filter(|o| o.id == START_SEASON)
        .flat_map(|o| &o.values)
        .filter_map(|c| c.value.trim().parse().ok())
        .collect();
    let version = installed.map(|m| m.version).or_else(|| {
        needed
            .get(PROGRESSIVE_ADDON)
            .and_then(|c| semver::Version::parse(&c.version).ok())
    });
    let seasons = Seasons::of(version.as_ref(), years);
    for year in seasons
        .years
        .iter()
        .flat_map(|y| [*y, y + 1])
        .filter(|y| *y < PACKLESS_FROM)
    {
        for id in [season_addon(year), companion_addon(year)] {
            if let Some(c) = offer(&id) {
                needed.insert(id, c);
            }
        }
    }
    let mut extras: Vec<SetCandidate> = listed
        .iter()
        .filter(|a| extra(a, &marked, &launcher))
        .filter_map(|a| offer(&a.id))
        .collect();
    extras.sort_by_key(|c| c.name.to_lowercase());
    for c in &extras {
        needed.insert(c.id.clone(), c.clone());
    }
    let manifests: Vec<AddonManifest> = needed
        .values()
        .filter(|c| is_copy(&own, c))
        .filter_map(|c| all.remove(&c.id))
        .collect();
    let values = store
        .profile(profile)
        .inspect_err(|e| {
            diag::line(format!(
                "launcher: a new career starts without this profile's settings: {e}"
            ))
        })
        .map(|p| {
            values_for(p.options, &needed, &manifests, |id| {
                since_install(&store.addon_dir(id))
            })
        })
        .unwrap_or_default();
    Ok(Offered {
        owns: Owns::read(&store.root, dir),
        seasons,
        needed,
        extras,
        manifests,
        values,
    })
}

/// Whether the installed copy of `c`'s addon is the Addon Browser download `c` names.
fn is_copy(own: &Own, c: &SetCandidate) -> bool {
    let from = own.have.get(&c.id).and_then(|h| h.from.as_deref());
    from.zip(c.registry.as_deref())
        .is_some_and(|(from, listed)| from.trim().eq_ignore_ascii_case(listed))
}

/// The part of a profile's option values a career can take: those of the `needed` addons installed as the career
/// takes them (`manifests`) whose files nobody `changed` since. Any other addon starts at its defaults.
pub(super) fn values_for(
    options: Values,
    needed: &BTreeMap<String, SetCandidate>,
    manifests: &[AddonManifest],
    changed: impl Fn(&str) -> SinceInstall,
) -> Values {
    options
        .into_iter()
        .filter(|(id, values)| !values.is_empty() && needed.contains_key(id))
        .filter(|(id, _)| {
            let why = if manifests.iter().all(|m| m.id != *id) {
                "the career takes another copy than the installed one"
            } else if changed(id) == SinceInstall::Changed {
                "its files were changed after the install"
            } else {
                return true;
            };
            diag::line(format!(
                "launcher: {id} would start a new career at its defaults: {why}"
            ));
            false
        })
        .collect()
}

/// Puts the option values the career `had` into `set`, its candidates for an update, so an update never changes a
/// setting the career was started with. A new version's values are checked with the installed copy (`installed`,
/// `own`). Answers the addons whose settings can't come along.
pub(super) fn keep_options(
    set: &mut [SetCandidate],
    had: &[SetCandidate],
    (kind, setup): (CareerKind, Option<&Value>),
    installed: &BTreeMap<String, AddonManifest>,
    own: &Own,
) -> Lost {
    let mut lost = Lost::default();
    for c in set {
        let Some(before) = had.iter().find(|h| h.id == c.id) else {
            continue;
        };
        let Some(given) = before.options.as_ref().filter(|o| !o.is_empty()) else {
            continue;
        };
        if before.version == c.version && before.registry == c.registry {
            c.options = Some(given.clone());
            continue;
        }
        let Some(m) = installed.get(&c.id) else {
            diag::line(format!(
                "launcher: {} takes its defaults in the career's new set",
                c.id
            ));
            lost.missing.push(c.name.clone());
            continue;
        };
        let kept = matching::career_options(m, given, kind, setup);
        for why in &kept.refused {
            diag::line(format!(
                "launcher: a career's setting goes back to its default: {why}"
            ));
        }
        if is_copy(own, c) {
            c.options = kept.values;
            if !kept.refused.is_empty() {
                lost.refused.push(c.name.clone());
            }
        } else if !kept.changed.is_empty() || !kept.refused.is_empty() {
            lost.reset.push(c.name.clone());
        }
    }
    lost
}

/// The addons whose option values in `own`, a profile's, aren't the ones the career recorded in `had`. The career
/// keeps its own: this is only for the log.
pub(super) fn other_settings(
    had: &[SetCandidate],
    own: &Values,
    (kind, setup): (CareerKind, Option<&Value>),
    installed: &BTreeMap<String, AddonManifest>,
) -> Vec<String> {
    let none = BTreeMap::new();
    had.iter()
        .filter(|c| {
            let recorded = c.options.as_ref().filter(|o| !o.is_empty());
            recorded.zip(installed.get(&c.id)).is_some_and(|(recorded, m)| {
                let counted = |given| matching::career_options(m, given, kind, setup).values;
                counted(recorded) != counted(own.get(&c.id).unwrap_or(&none))
            })
        })
        .map(|c| c.id.clone())
        .collect()
}

/// The set the saved career `career_id` of `kind` with `setup` gets from Update addons, off the UI thread: the
/// Addon Browser's newest copy of each addon it needs for the season it plays now, of each extra it has, and of
/// each season addon it has had (a career never loses one), with the room server's dry-run verdict on it.
pub(crate) fn update_from_career(
    store: &Store,
    profile: &str,
    token: &str,
    career_id: &str,
    kind: CareerKind,
    setup: Option<&Value>,
) -> Result<SetOffer, String> {
    let (listed, marked) = listed_for_rooms(store, token);
    let launcher = swofty_core::updates::release::current_version();
    let newest = Own::default();
    let offer = |id: &str| matching::needed_candidate(id, &newest, &listed, &launcher);
    let now = (kind == CareerKind::Progressive)
        .then(|| career_season(token, career_id))
        .flatten();
    let mut ids = kind.set_addons_at(setup, now);
    let set = diag::career_set(token, career_id)?.unwrap_or_default();
    let installed = store.addons().map_err(|e| e.to_string())?;
    let own = Own::read(store, None).map_err(|e| e.to_string())?;
    let other = store
        .profile(profile)
        .map(|p| other_settings(&set, &p.options, (kind, setup), &installed))
        .unwrap_or_default();
    if !other.is_empty() {
        diag::line(format!(
            "launcher: the career keeps its own settings, which aren't this profile's: {}",
            other.join(", ")
        ));
    }
    let make = |ids: &[String]| {
        let mut made = matching::career_candidates(ids, offer).map_err(|missing| needs_text(&missing))?;
        let lost = keep_options(&mut made, &set, (kind, setup), &installed, &own);
        Ok::<_, String>((made, lost))
    };
    let offered = |(candidates, lost): (Vec<SetCandidate>, Lost), update: SetUpdate| {
        let mut more: Vec<SetCandidate> = listed
            .iter()
            .filter(|_| update.later_ids == Some(true))
            .filter(|a| a.category() == Some(Category::Tracks) && extra(a, &marked, &launcher))
            .filter(|a| candidates.iter().all(|c| c.id != a.id))
            .filter_map(|a| offer(&a.id))
            .collect();
        more.sort_by_key(|c| c.name.to_lowercase());
        SetOffer {
            candidates,
            update,
            more,
            lost,
        }
    };
    let made = make(&ids)?;
    let first = diag::update_set(token, career_id, &made.0, true)?;
    let kept: Vec<String> = first
        .dropped
        .iter()
        .filter(|id| offer(id).is_some())
        .cloned()
        .collect();
    if kept.is_empty() {
        return Ok(offered(made, first));
    }
    ids.extend(in_set_order(kept, &set));
    ids.sort_by_key(|id| load_rank(id));
    let made = make(&ids)?;
    let update = diag::update_set(token, career_id, &made.0, true)?;
    Ok(offered(made, update))
}

/// `kept`, the ids a career keeps from its `set`, in the order the set has them, so an update never changes which of
/// two of its addons loads first.
pub(super) fn in_set_order(mut kept: Vec<String>, set: &[SetCandidate]) -> Vec<String> {
    kept.sort_by_key(|id| set.iter().position(|c| c.id == *id).unwrap_or(set.len()));
    kept
}

/// "This career needs SWOFTY 2009, which isn't in the Addon Browser."
fn needs_text(missing: &[String]) -> String {
    let names: Vec<String> = missing
        .iter()
        .map(|id| season_of(id).map_or_else(|| id.clone(), |(year, _)| season_label(year)))
        .collect();
    trf!(
        "This career needs {names}, which isn't in the Addon Browser.",
        names = names.join(", ")
    )
}

/// The season the saved Progressive career `career_id` plays, from its newest shared state on the room server.
/// `None` before Progressive has written any, so the career is still in its starting season.
fn career_season(token: &str, career_id: &str) -> Option<u16> {
    use base64::Engine;
    let answer = diag::career_shared(token, career_id)
        .inspect_err(|e| {
            diag::line(format!(
                "launcher: couldn't read career {career_id}'s season: {e}"
            ))
        })
        .ok()??;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(answer.get("data")?.as_str()?)
        .ok()?;
    progressive_season(&serde_json::from_slice(&bytes).ok()?)
}

/// Whether the saved career is one whose set grows with its seasons before a room plays it: a Progressive
/// career with a set, which only the player who started it can record.
pub(crate) fn grows(career: &Career) -> bool {
    career.owned
        && career.addons.is_some()
        && CareerKind::of(career.kind.as_deref()) == Some(CareerKind::Progressive)
}

/// Before a room plays the saved Progressive `career`, off the UI thread: puts the season addons it needs for
/// the season it plays now and the next one into its set, at the Addon Browser's newest copies, so both players
/// get them by matching the set. Nothing else in the set changes, and no season addon leaves it. `None` when
/// the set has them already, or when adding them would drop another addon the room server no longer takes.
pub(crate) fn grow_seasons(store: &Store, token: &str, career: &Career) -> Result<Option<SetUpdate>, String> {
    let id = career.career_id.as_str();
    let Some(set) = diag::career_set(token, id)? else {
        return Ok(None);
    };
    let now = career_season(token, id);
    let had: BTreeSet<&str> = set.iter().map(|c| c.id.as_str()).collect();
    let wanted: Vec<String> = season_addons(&CareerKind::Progressive.seasons_at(career.setup.as_ref(), now))
        .into_iter()
        .filter(|id| !had.contains(id.as_str()))
        .collect();
    if wanted.is_empty() {
        return Ok(None);
    }
    let (listed, _) = listed_for_rooms(store, token);
    let launcher = swofty_core::updates::release::current_version();
    let newest = Own::default();
    let added = matching::career_candidates(&wanted, |id| {
        matching::needed_candidate(id, &newest, &listed, &launcher)
    })
    .map_err(|missing| needs_text(&missing))?;
    if added.is_empty() {
        return Ok(None);
    }
    let names: Vec<String> = added.iter().map(|c| c.name.clone()).collect();
    let candidates = grown(set, added);
    let check = diag::update_set(token, id, &candidates, true)?;
    if !check.dropped.is_empty() {
        diag::line(format!(
            "launcher: career {id} keeps its set: adding {} would drop {}",
            names.join(", "),
            check.dropped.join(", ")
        ));
        return Ok(None);
    }
    let update = diag::update_set(token, id, &candidates, false)?;
    diag::line(format!(
        "launcher: career {id} plays {}; its set {} adds {}",
        now.map_or_else(|| "its first season".to_owned(), |y| y.to_string()),
        update.rev,
        names.join(", ")
    ));
    Ok(Some(update))
}

/// The career's `set` with `added`, in load order: the season addons first, by season, then the rest as they stand.
fn grown(set: Vec<SetCandidate>, added: Vec<SetCandidate>) -> Vec<SetCandidate> {
    let mut all: Vec<SetCandidate> = set.into_iter().chain(added).collect();
    all.sort_by_key(|c| load_rank(&c.id));
    for (i, c) in all.iter_mut().enumerate() {
        c.order = Some(i);
    }
    all
}
