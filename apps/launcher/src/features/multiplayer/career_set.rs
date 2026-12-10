//! A career's kind and addon set: what the New career popup offers and sends, the room server's verdict on a
//! set, what the Update addons popup shows, and the addons only career rooms list. The reads at the bottom run
//! off the UI thread.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use swofty_core::catalog::{self, Addon};
use swofty_core::install::Game;
use swofty_core::online::multiplayer::client::{self as diag, Local};
use swofty_core::online::multiplayer::matching::setup_candidates;
use swofty_core::online::multiplayer::matching::{self, Own};
use swofty_core::online::multiplayer::types::{
    Career, CareerKind, PROGRESSIVE_ADDON, SetCandidate, SetEntry, SetUpdate, SetVerdict,
};
use swofty_core::store::Store;
use swofty_i18n::{tr, trf, trn};

use crate::ui::format::capitalised;

/// The first Progressive version that plays a single season.
const SINGLE_SEASON_FROM: semver::Version = semver::Version::new(0, 12, 0);
/// The seasons a Progressive career starts in when its addon doesn't list them.
const SEASONS: RangeInclusive<u16> = 2008..=2025;
/// The Progressive option that lists the seasons it starts in.
const START_SEASON: &str = "start_season";
/// How long the addons only career rooms list stand before the Co-op page reads them again.
pub(crate) const ROOM_ADDONS_EVERY: Duration = Duration::from_secs(600);

/// Whether this player's game owns the F1 2026 content, as F1 25 last told the launcher.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Owns {
    Yes,
    No,
    #[default]
    Unknown,
}

impl Owns {
    /// From `<game>/swofty/entitlements.json`, which the game writes as it starts.
    pub(crate) fn read(dir: &Path) -> Self {
        let said = std::fs::read_to_string(dir.join("swofty").join("entitlements.json"))
            .ok()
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
    /// The candidates the active profile gives: what the player plays now.
    pub(crate) base: Vec<SetCandidate>,
    /// The candidate for each addon a kind needs, by its id; one the player can't get is missing.
    pub(crate) needed: BTreeMap<String, SetCandidate>,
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

    /// The candidates for the picked kind: the active profile's, and the addons the kind needs whether or not
    /// they are on, with the options the setup gives the kind's own addon. `None` while the popup reads, or
    /// when the kind can't be picked.
    pub(crate) fn candidates(&self) -> Option<Vec<SetCandidate>> {
        let offered = self.offer()?;
        if kind_blocked(self.kind, offered).is_some() {
            return None;
        }
        let mut out = with_needed(self.kind, &offered.base, &offered.needed);
        setup_candidates(&mut out, self.kind, self.setup().as_ref());
        Some(out)
    }

    /// Why Create can't go ahead with the verdict shown: an addon the kind needs isn't in the set.
    pub(crate) fn create_blocked(&self) -> Option<String> {
        let Some(Ok(checked)) = &self.checked else {
            return Some(String::new());
        };
        let used = |id: &str| checked.verdict.uses.iter().any(|e| e.id == id);
        let addon = *checked.kind.addons().iter().find(|id| !used(id))?;
        let name = checked
            .candidates
            .iter()
            .find(|c| c.id == addon)
            .map_or(addon, |c| c.name.as_str());
        Some(trf!(
            "This kind of career needs {name}, and the room server left it out.",
            name = name
        ))
    }
}

/// `base` with each addon `kind` needs from `needed` when it isn't there already.
pub(crate) fn with_needed(
    kind: CareerKind,
    base: &[SetCandidate],
    needed: &BTreeMap<String, SetCandidate>,
) -> Vec<SetCandidate> {
    let mut out = base.to_vec();
    for c in kind.addons().iter().filter_map(|id| needed.get(*id)) {
        match out.iter_mut().find(|o| o.id == c.id) {
            Some(on) if on.registry.is_none() => on.clone_from(c),
            Some(_) => {}
            None => out.push(c.clone()),
        }
    }
    out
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

/// What the verdict says of the player's cosmetic addons, which stay each player's own.
pub(crate) fn cosmetic_line(verdict: &SetVerdict) -> Option<String> {
    (!verdict.cosmetic.is_empty()).then(|| {
        trn(
            verdict.cosmetic.len(),
            "Your cosmetic addon stays yours, and your partner keeps theirs.",
            "Your {count} cosmetic addons stay yours, and your partner keeps theirs.",
        )
    })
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

/// The Update addons popup for a saved career: the room server's answer to the dry run, then the update.
#[derive(Debug, Default)]
pub(crate) struct SetChange {
    pub(crate) career_id: String,
    /// The dry run's answer with the candidates it was asked about; `None` while it is out.
    pub(crate) asked: Option<Result<(Vec<SetCandidate>, SetUpdate), String>>,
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

    pub(crate) fn answer(&self) -> Option<&(Vec<SetCandidate>, SetUpdate)> {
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

/// The addons only career rooms list, as the Co-op page last read them for this account.
#[derive(Debug, Default)]
pub(crate) struct RoomAddons {
    pub(crate) list: Vec<Addon>,
    pub(crate) at: Option<Instant>,
    pub(crate) reading: bool,
    /// The addon being installed.
    pub(crate) installing: Option<String>,
    /// The last install that failed, and why.
    pub(crate) failed: Option<(String, String)>,
    /// The sign-in the list was read for.
    pub(crate) account: Option<String>,
}

impl RoomAddons {
    pub(crate) fn due(&self, now: Instant) -> bool {
        !self.reading && super::state::due(self.at, ROOM_ADDONS_EVERY, now)
    }

    /// Keeps the list for the sign-in `token` only.
    pub(crate) fn belongs_to(&mut self, token: Option<&str>) {
        if self.account.as_deref() != token {
            *self = Self {
                account: token.map(str::to_owned),
                ..Self::default()
            };
        }
    }

    /// Takes a read: a failed one leaves the list as it was, and the page shows nothing it can't install.
    pub(crate) fn took(&mut self, result: Result<Vec<Addon>, String>, now: Instant) {
        self.reading = false;
        self.at = Some(now);
        match result {
            Ok(list) => self.list = list,
            Err(e) => eprintln!("swofty-launcher: couldn't read the career rooms' addons: {e}"),
        }
    }
}

/// What a listed addon's button does for the installed `have`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum AddonAction {
    Install(catalog::Version),
    Update(catalog::Version),
    Installed,
    /// No version this launcher can install.
    Unavailable,
}

pub(crate) fn addon_action(addon: &Addon, have: Option<&semver::Version>) -> AddonAction {
    let launcher = swofty_core::updates::release::current_version();
    let Some(v) = addon.offered(&launcher) else {
        return match have {
            Some(_) => AddonAction::Installed,
            None => AddonAction::Unavailable,
        };
    };
    match have {
        None => AddonAction::Install(v.clone()),
        Some(h) if *h < v.version => AddonAction::Update(v.clone()),
        Some(_) => AddonAction::Installed,
    }
}

/// The Addon Browser's listing with the addons only career rooms list for this account. A list that doesn't
/// read leaves the Addon Browser's.
pub(crate) fn listed_for_rooms(store: &Store, token: &str) -> Vec<Addon> {
    let catalog = catalog::fetch(&store.root)
        .ok()
        .or_else(|| catalog::cached(&store.root))
        .unwrap_or_default();
    let room = diag::room_addons(token)
        .inspect_err(|e| diag::line(format!("launcher: couldn't read the career rooms' addons: {e}")))
        .unwrap_or_default();
    matching::with_room_addons(catalog, room)
}

/// The candidates `profile` gives: its fingerprint's addons and its cosmetic addons.
fn profile_candidates(
    store: &Store,
    profile: &str,
    game: &Game,
    own: &Own,
) -> Result<Vec<SetCandidate>, String> {
    let p = store.profile(profile).map_err(|e| e.to_string())?;
    let local = Local::read(store, &p, game).map_err(|e| e.to_string())?;
    let installed = store.addons().map_err(|e| e.to_string())?;
    let cosmetic = matching::cosmetic_candidates(&p, &installed, &local.fingerprint, own);
    Ok(matching::set_candidates(&local.fingerprint, cosmetic))
}

/// Reads what the New career popup offers, off the UI thread: whether the game owns the F1 2026 content, what
/// Progressive offers, the candidates from `profile`, and each kind's own addon.
pub(crate) fn read_offer(store: &Store, profile: &str, dir: &Path, token: &str) -> Result<Offered, String> {
    let game = Game::locate(&store.root, dir.to_path_buf()).map_err(|e| e.to_string())?;
    let own = Own::read(store, Some(&game)).map_err(|e| e.to_string())?;
    let base = profile_candidates(store, profile, &game, &own)?;
    let listed = listed_for_rooms(store, token);
    let launcher = swofty_core::updates::release::current_version();
    let needed: BTreeMap<String, SetCandidate> = CareerKind::ALL
        .iter()
        .flat_map(|k| k.addons())
        .filter_map(|id| {
            matching::needed_candidate(id, &own, &listed, &launcher).map(|c| (id.to_string(), c))
        })
        .collect();
    let installed = store
        .addons()
        .ok()
        .and_then(|all| all.get(PROGRESSIVE_ADDON).cloned());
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
    Ok(Offered {
        owns: Owns::read(dir),
        seasons: Seasons::of(version.as_ref(), years),
        base,
        needed,
    })
}

/// The candidates a saved career of `kind` is updated with, off the UI thread: the active profile's, and the
/// addons the kind needs, with the options the career's `setup` gives the kind's own addon.
pub(crate) fn update_candidates(
    store: &Store,
    profile: &str,
    dir: &Path,
    token: &str,
    kind: CareerKind,
    setup: Option<&Value>,
) -> Result<Vec<SetCandidate>, String> {
    let game = Game::locate(&store.root, dir.to_path_buf()).map_err(|e| e.to_string())?;
    let own = Own::read(store, Some(&game)).map_err(|e| e.to_string())?;
    let base = profile_candidates(store, profile, &game, &own)?;
    let mut out = if kind.addons().is_empty() {
        base
    } else {
        let listed = listed_for_rooms(store, token);
        let launcher = swofty_core::updates::release::current_version();
        let needed: BTreeMap<String, SetCandidate> = kind
            .addons()
            .iter()
            .filter_map(|id| {
                matching::needed_candidate(id, &own, &listed, &launcher).map(|c| (id.to_string(), c))
            })
            .collect();
        with_needed(kind, &base, &needed)
    };
    setup_candidates(&mut out, kind, setup);
    Ok(out)
}
