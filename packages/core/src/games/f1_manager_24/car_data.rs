//! The `car.data` registry's build half: a season's car data assets made from the player's own game. A season's
//! cars are the game's 2024 cars with another rig, body and livery, which its car data assets (`DA_CarDataAsset`,
//! the five `DA_CarTeamMaterial*`, `DA_CarTeamMaterialCockpit` and each team's hidden part assets) name. Those are the
//! game's own files, so an addon never ships them: it ships this table, the stock folder and season folder of each
//! team, and the build copies the player's stock packages under the season's names into `zzzz_swofty_looks<year>_P`.
//! Only names change (the name map, the package's own name and the public export hashes that follow from it); no
//! export byte is edited, and each copy keeps its stock package's store entry.

#[cfg(test)]
pub(crate) mod tests;

use std::collections::BTreeMap;

use serde::Deserialize;
use swofty_formats::unreal::iostore::StoreEntry;
use swofty_formats::unreal::zen::Package as Zen;

use super::build::apply::{Applier, Ctx, Out};
use super::build::container::Package;
use super::build::records::Record;
use super::build::stock::Stock;

pub const REGISTRY: &str = "car.data";

/// What every generated season container's name starts with; its name is `zzzz_swofty_looks<year>_P`.
pub const SET_PREFIX: &str = "zzzz_swofty_looks";

const STOCK_TEAMS: &str = "/Game/Cars/TeamCars/TeamCars2024/";
/// The stock folder of the Create a Team car (TeamID 32, `EF1Team::CustomTeam`): its rig, body and parts are named
/// like any team's, but its livery material is the shared `MI_CustomTeam_Base`, not one in its own folder.
pub const CUSTOM_TEAM: &str = "MyTeam";

const CUSTOM_LIVERY: &str = "/Game/SharedAssets/Props/DressingProps/Pitgarage/PitGarage_LowRes/Materials/CustomTeam/MI_CustomTeam_Base";

const STOCK_ROOT: &str = "F1Manager24/Content/";

/// The wheel material of the game's Create a Team: its master takes textures only, no team colour, and these are the
/// generic ones, a plain dark rim.
const PLAIN_WHEEL: &str = "/Game/Cars/TeamCars/TeamCars2024/MyTeam/Materials/MI_Car_Wheel_Myteam";

/// The first season whose cars keep the rims of the 2024 team they sit on.
const OWN_RIMS_FROM: u32 = 2025;

/// The game's data assets every season copies, below `Content/Cars/`: the car data asset and the two team materials
/// whose name maps hold every team (renamed team by team), then the four wheel materials (every season team's rim
/// becomes the plain one) and the cockpit materials (renamed only).
const GLOBALS: [(&str, Names); 7] = [
    ("DA_CarDataAsset", Names::Teams),
    ("TeamCars/DA_CarTeamMaterial", Names::Teams),
    ("TeamCars/DA_CarTeamMaterial_FrontLeft", Names::Rims),
    ("TeamCars/DA_CarTeamMaterial_FrontRight", Names::Rims),
    ("TeamCars/DA_CarTeamMaterial_RearLeft", Names::Rims),
    ("TeamCars/DA_CarTeamMaterial_RearRight", Names::Rims),
    ("BaseCars/BaseCar2022/DA_CarTeamMaterialCockpit", Names::Kept),
];

/// What a global asset's copy changes in its name map besides the package's own name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Names {
    Teams,
    Rims,
    Kept,
}

/// One team of a season: the stock folder in the game's `TeamCars2024` and the season's folder name.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Team {
    pub stock: String,
    pub team: String,
}

/// A season's table: the data of one `car.data` record.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Table {
    pub year: u32,
    /// The season's teams share one rig and body (`Cars/Shared/SK_Shared<year>`), each with a livery of its own.
    #[serde(default)]
    pub shared: bool,
    /// The part data assets each team gets a copy of, named as in the stock `DA_<stock>2024_<part>`.
    pub hidden: Vec<String>,
    pub teams: Vec<Team>,
}

fn leaf(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn starts_with_ci(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|t| t.eq_ignore_ascii_case(prefix))
}

impl Table {
    pub fn base(&self) -> String {
        format!("/Game/Swofty/Seasons/{}/Cars", self.year)
    }

    pub fn empty(&self) -> String {
        format!("{}/Empty/SK_Empty{}_Body", self.base(), self.year)
    }

    fn tag(&self, team: &Team) -> String {
        format!("{}{}", team.team, self.year)
    }

    pub fn rig(&self, team: &Team) -> String {
        match self.shared {
            true => format!("{}/Shared/SK_Shared{}", self.base(), self.year),
            false => format!("{}/{}/SK_{}", self.base(), team.team, self.tag(team)),
        }
    }

    pub fn body(&self, team: &Team) -> String {
        format!("{}_Body", self.rig(team))
    }

    pub fn livery(&self, team: &Team) -> String {
        format!("{}/{}/MI_{}_Livery", self.base(), team.team, self.tag(team))
    }

    pub fn part(&self, team: &Team, part: &str) -> String {
        format!("{}/{}/Parts/DA_{}_{part}", self.base(), team.team, self.tag(team))
    }

    /// The packages a season's set holds: the global assets and each team's hidden parts.
    pub fn package_count(&self) -> usize {
        GLOBALS.len() + self.teams.len() * self.hidden.len()
    }

    /// The set's file name, without its extension.
    pub fn set_name(&self) -> String {
        format!("{SET_PREFIX}{}_P", self.year)
    }

    /// Where `name` goes for `team`: the stock full path under the team's stock folder becomes the season's, any
    /// other name stays.
    pub fn convert(&self, team: &Team, name: &str) -> String {
        if team.stock == CUSTOM_TEAM && name == CUSTOM_LIVERY {
            return self.livery(team);
        }
        let Some(rest) = name.strip_prefix(&format!("{STOCK_TEAMS}{}/", team.stock)) else {
            return name.to_owned();
        };
        let kind = rest.split('/').next().unwrap_or_default();
        let file = leaf(name);
        if kind.starts_with("Skeleton") {
            self.rig(team)
        } else if rest.starts_with("Models/Body/") {
            self.body(team)
        } else if kind == "DataAssets" {
            let part = starts_with_ci(file, &format!("DA_{}2024_", team.stock))
                .then(|| &file[format!("DA_{}2024_", team.stock).len()..])
                .filter(|p| self.hidden.iter().any(|h| h == p));
            match part {
                Some(part) => self.part(team, part),
                None => name.to_owned(),
            }
        } else if kind == "Models" {
            self.empty()
        } else if kind == "Materials" && starts_with_ci(file, &format!("MI_{}2024_Livery", team.stock)) {
            self.livery(team)
        } else {
            name.to_owned()
        }
    }

    /// A name map with `team`'s stock names changed to the season's: the full paths by [`Table::convert`], and the
    /// short names that go with them (`SK_Ferrari2024_c_Body_A` beside its full path) the same way. Same length, same
    /// order.
    pub fn map_names(&self, team: &Team, names: &[String]) -> Vec<String> {
        renamed(names, |n| self.convert(team, n))
    }

    /// The name map of a wheel material asset with the rim of every 2024 team a season team sits on changed to
    /// [`PLAIN_WHEEL`]. A season from [`OWN_RIMS_FROM`] on keeps them.
    pub fn map_rims(&self, names: &[String]) -> Vec<String> {
        if self.year >= OWN_RIMS_FROM {
            return names.to_vec();
        }
        renamed(names, |n| {
            let rim = self
                .teams
                .iter()
                .any(|t| n.starts_with(&format!("{STOCK_TEAMS}{0}/Materials/MI_{0}2024_Wheel", t.stock)));
            let new = if rim { PLAIN_WHEEL } else { n };
            new.to_owned()
        })
    }

    /// The name map of a global asset with every team's stock names changed to the season's.
    pub fn map_all(&self, names: &[String]) -> Vec<String> {
        self.teams
            .iter()
            .fold(names.to_vec(), |names, team| self.map_names(team, &names))
    }

    fn distinct(&self, problems: &mut Vec<String>) {
        for (i, t) in self.teams.iter().enumerate() {
            let before = &self.teams[..i];
            if before.iter().any(|o| o.stock == t.stock) {
                problems.push(format!("the stock team {} is on two teams of the table", t.stock));
            }
            if before.iter().any(|o| o.team == t.team) {
                problems.push(format!("the team {} is on two teams of the table", t.team));
            }
        }
    }

    fn stock_part(&self, team: &Team, part: &str) -> String {
        format!(
            "Cars/TeamCars/TeamCars2024/{0}/DataAssets/DA_{0}2024_{part}",
            team.stock
        )
    }

    fn new_path(&self, name: &str) -> String {
        format!("{STOCK_ROOT}{}.uasset", name.trim_start_matches("/Game/"))
    }
}

/// `names` with every full path changed by `to`, and the short name beside each changed path changed with it.
fn renamed(names: &[String], to: impl Fn(&str) -> String) -> Vec<String> {
    let mut short: BTreeMap<&str, String> = BTreeMap::new();
    for n in names.iter().filter(|n| n.starts_with('/')) {
        let new = to(n);
        if new != *n {
            short.insert(leaf(n), leaf(&new).to_owned());
        }
    }
    names
        .iter()
        .map(|n| match n.starts_with('/') {
            true => to(n),
            false => short.get(n.as_str()).cloned().unwrap_or_else(|| n.clone()),
        })
        .collect()
}

/// `name` holds a stock path of the team whose stock folder is `stock` that the build changes: its rig, models or
/// livery material.
fn survives(name: &str, stock: &str) -> bool {
    if stock == CUSTOM_TEAM && name == CUSTOM_LIVERY {
        return true;
    }
    let at = format!("TeamCars2024/{stock}/");
    name.match_indices(&at).any(|(i, _)| {
        let rest = &name[i + at.len()..];
        rest.starts_with("Skeleton")
            || rest.starts_with("Models")
            || rest.starts_with(&format!("Materials/MI_{stock}2024_Livery"))
    })
}

fn names_of(bytes: &[u8]) -> Result<Vec<String>, String> {
    Zen::parse(bytes).map(|z| z.names).map_err(|e| e.to_string())
}

fn missing_from(table: &[String], wanted: &[String], what: &str, problems: &mut Vec<String>) {
    for w in wanted {
        if !table.contains(w) {
            problems.push(format!("{what} lacks {w}"));
        }
    }
}

/// What the stock name map of the car data asset and the team materials must hold for the season's table to
/// apply to it: each team's rig, body models and livery material. A game update that moves them leaves none.
fn expected_stock(table: &Table, cars: &[String], materials: &[String], problems: &mut Vec<String>) {
    for t in &table.teams {
        let under = |names: &[String], rest: &str| {
            names
                .iter()
                .any(|n| n.starts_with(&format!("{STOCK_TEAMS}{}/{rest}", t.stock)))
        };
        if !under(cars, "Skeleton") {
            problems.push(format!(
                "DA_CarDataAsset has no {} rig: the game has changed",
                t.stock
            ));
        }
        if !under(cars, "Models/Body/") {
            problems.push(format!(
                "DA_CarDataAsset has no {} body: the game has changed",
                t.stock
            ));
        }
        let livery = match t.stock == CUSTOM_TEAM {
            true => materials.iter().any(|n| n == CUSTOM_LIVERY),
            false => under(materials, &format!("Materials/MI_{}2024_Livery", t.stock)),
        };
        if !livery {
            problems.push(format!(
                "DA_CarTeamMaterial has no {} livery material: the game has changed",
                t.stock
            ));
        }
    }
}

/// What the season's copies must hold and mustn't, as `looks2021-check.py` checks them: the season's names are
/// in, and no stock rig, model or livery path of a team survives in the two assets that hold every team.
fn checked(table: &Table, cars: &[String], materials: &[String], problems: &mut Vec<String>) {
    for (what, names) in [("DA_CarDataAsset", cars), ("DA_CarTeamMaterial", materials)] {
        for t in &table.teams {
            if let Some(n) = names.iter().find(|n| survives(n, &t.stock)) {
                problems.push(format!("{what} still has {n}"));
            }
        }
    }
    let mut wanted = Vec::new();
    for t in &table.teams {
        wanted.extend(table.hidden.iter().map(|p| table.part(t, p)));
        wanted.push(table.rig(t));
        wanted.push(table.body(t));
    }
    missing_from(cars, &wanted, "DA_CarDataAsset", problems);
    let liveries: Vec<String> = table.teams.iter().map(|t| table.livery(t)).collect();
    missing_from(materials, &liveries, "DA_CarTeamMaterial", problems);
}

/// The package `bytes` of the stock file at `rel` when it is the package `want`.
pub(crate) fn checked_package<'a>(
    rel: &str,
    bytes: &'a [u8],
    want: &str,
    problems: &mut Vec<String>,
) -> Option<Zen<'a>> {
    let zen = match Zen::parse(bytes) {
        Ok(z) => z,
        Err(e) => {
            problems.push(format!(
                "the game's {rel} isn't a package this launcher reads: {e}"
            ));
            return None;
        }
    };
    if zen.name != want {
        problems.push(format!(
            "the game's {rel} is the package {}, not {want}: the game has changed",
            zen.name
        ));
        return None;
    }
    Some(zen)
}

/// The packages of the season `table` from the player's own game, or why it can't be made: a stock asset missing,
/// its name map not what the table expects, a copy that still holds a stock name or lacks a season name, or a
/// package count that isn't the table's.
pub fn make(table: &Table, stock: &dyn Stock) -> Result<Vec<Package>, Vec<String>> {
    let mut problems = Vec::new();
    table.distinct(&mut problems);
    let mut read = |rel: &str| -> Option<(Vec<u8>, StoreEntry)> {
        match (stock.package(rel), stock.store_entry(rel)) {
            (Ok(bytes), Ok(entry)) => Some((bytes, entry)),
            (Err(e), _) | (_, Err(e)) => {
                problems.push(format!("the game's {rel} can't be read: {e}"));
                None
            }
        }
    };
    let globals: Vec<_> = GLOBALS
        .iter()
        .map(|(rel, kind)| {
            let path = format!("{STOCK_ROOT}Cars/{rel}.uasset");
            (rel, *kind, read(&path), path)
        })
        .collect();
    let mut parts = Vec::new();
    for t in &table.teams {
        for p in &table.hidden {
            let path = format!("{STOCK_ROOT}{}.uasset", table.stock_part(t, p));
            parts.push((t, p, read(&path), path));
        }
    }
    if !problems.is_empty() {
        return Err(problems);
    }

    let mut out = Vec::new();
    let mut tables: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (rel, kind, read, path) in &globals {
        let (bytes, entry) = read.as_ref().expect("a missing package returned above");
        let want = format!("/Game/Cars/{rel}");
        let Some(zen) = checked_package(path, bytes, &want, &mut problems) else {
            continue;
        };
        let name = format!("{}/{}", table.base(), leaf(rel));
        let renamed = match zen.rename(&name).and_then(|b| {
            let z = Zen::parse(&b)?;
            match kind {
                Names::Teams => z.with_names(&table.map_all(&z.names)),
                Names::Rims => z.with_names(&table.map_rims(&z.names)),
                Names::Kept => Ok(b.clone()),
            }
        }) {
            Ok(b) => b,
            Err(e) => {
                problems.push(format!("{path} can't be renamed: {e}"));
                continue;
            }
        };
        if *kind == Names::Teams {
            let stock_names = zen.names.clone();
            tables.insert(leaf(rel), stock_names);
        }
        out.push((table.new_path(&name), renamed, entry.clone()));
    }
    if let (Some(cars), Some(materials)) = (tables.get("DA_CarDataAsset"), tables.get("DA_CarTeamMaterial")) {
        expected_stock(table, cars, materials, &mut problems);
    }

    for (t, p, read, path) in &parts {
        let (bytes, entry) = read.as_ref().expect("a missing package returned above");
        let want = format!("{STOCK_TEAMS}{}/DataAssets/DA_{}2024_{p}", t.stock, t.stock);
        let Some(zen) = checked_package(path, bytes, &want, &mut problems) else {
            continue;
        };
        let name = table.part(t, p);
        let made = zen.rename(&name).and_then(|b| {
            let z = Zen::parse(&b)?;
            z.with_names(&table.map_names(t, &z.names))
        });
        match made {
            Ok(b) => {
                if let Ok(names) = names_of(&b) {
                    missing_from(&names, &[table.empty()], &name, &mut problems);
                    if let Some(n) = names
                        .iter()
                        .find(|n| n.contains(&format!("TeamCars2024/{}/Models", t.stock)))
                    {
                        problems.push(format!("{name} still has {n}"));
                    }
                }
                out.push((table.new_path(&name), b, entry.clone()));
            }
            Err(e) => problems.push(format!("{path} can't be renamed: {e}")),
        }
    }

    let by_path: BTreeMap<&str, &Vec<u8>> = out.iter().map(|(p, b, _)| (p.as_str(), b)).collect();
    let made_names = |rel: &str| {
        by_path
            .get(table.new_path(&format!("{}/{}", table.base(), rel)).as_str())
            .and_then(|b| names_of(b).ok())
    };
    if let (Some(cars), Some(materials)) = (made_names("DA_CarDataAsset"), made_names("DA_CarTeamMaterial")) {
        checked(table, &cars, &materials, &mut problems);
    }
    if out.len() != table.package_count() {
        problems.push(format!(
            "{} packages made, the table wants {}",
            out.len(),
            table.package_count()
        ));
    }
    if !problems.is_empty() {
        return Err(problems);
    }
    Ok(out
        .into_iter()
        .map(|(path, data, store)| Package {
            path,
            data,
            store: Some(store),
        })
        .collect())
}

pub struct CarData;

impl Applier for CarData {
    fn registry(&self) -> &'static str {
        REGISTRY
    }

    fn apply(&self, records: &[Record], cx: &Ctx, out: &mut Out) {
        for r in records {
            let table: Table = match serde_json::from_value(r.data.clone()) {
                Ok(t) => t,
                Err(e) => {
                    out.left_out(
                        &r.addon,
                        format!("{}: {}: car.data {} is left out: {e}", r.addon, r.file, r.key),
                    );
                    continue;
                }
            };
            match make(&table, cx.stock) {
                Ok(packages) => {
                    out.lines.push(format!(
                        "car data {}: {} packages from the game's own assets in {}",
                        table.year,
                        packages.len(),
                        table.set_name()
                    ));
                    out.sets.push(super::build::container::Set {
                        name: table.set_name(),
                        packages,
                        files: Vec::new(),
                    });
                }
                Err(problems) => out.left_out(
                    &r.addon,
                    format!(
                        "{}: {}: the {} season's car data can't be made from the game's own files, so its cars would be stock: {}",
                        r.addon,
                        r.file,
                        table.year,
                        summary(&problems)
                    ),
                ),
            }
        }
    }
}

/// How many problems a refusal names.
const NAMED: usize = 4;

pub(crate) fn summary(problems: &[String]) -> String {
    let more = match problems.len().saturating_sub(NAMED) {
        0 => String::new(),
        n => format!("; and {n} more"),
    };
    format!(
        "{}{more}",
        problems
            .iter()
            .take(NAMED)
            .cloned()
            .collect::<Vec<_>>()
            .join("; ")
    )
}
