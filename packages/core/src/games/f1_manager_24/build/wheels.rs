//! The `car.wheels` registry's build half: a season's wheels made from the player's own. Every car from 2008 to 2021
//! ran 13-inch wheels, the game's wheel meshes are the 18-inch ones. The addon ships no wheel: its record says how the
//! stock rim and tyre are reshaped, and the build reshapes the player's own wheel meshes in place (same vertices, same
//! UVs, so the tyre keeps its compound colours, wear and wet textures), copies the four wheel blueprints that use them
//! and points the season's car data asset at the copies. All of it goes under the season's names
//! (`/Game/Swofty/Seasons/<year>/Cars/Wheels/...`) into the season's `car.data` container, so the stock wheels, the
//! stock car data asset and every other season stay as they are.

mod mesh;
#[cfg(test)]
mod tests;

use serde::Deserialize;
use swofty_formats::unreal::cityhash::name_id;
use swofty_formats::unreal::iostore::{StoreEntry, package_id};
use swofty_formats::unreal::zen::Package as Zen;

use super::apply::{Applier, Ctx, Out};
use super::container::Package;
use super::records::{Dropped, Record};
use super::stock::Stock;
use crate::games::f1_manager_24::car_data;
use mesh::Hub;

pub const REGISTRY: &str = "car.wheels";

const STOCK_ROOT: &str = "F1Manager24/Content/";
const GENERIC: &str = "Cars/TeamCars/TeamCars2023/Generic";

/// One stock wheel mesh: its name below `SM_Generic2023_`, the name the season gives it, its folder, the vertex counts
/// of its LODs (what the game's mesh has) and whether it is a tyre (a blur cup has no tread to measure).
struct Mesh {
    stock: &'static str,
    season: &'static str,
    folder: &'static str,
    hub: Hub,
    tyre: bool,
    counts: &'static [usize],
}

const MESHES: [Mesh; 6] = [
    Mesh {
        stock: "WheelFront_A_Left",
        season: "FrontLeft",
        folder: "WheelFront",
        hub: Hub::Y,
        tyre: true,
        counts: &[5808, 4028, 2563, 1218, 429],
    },
    Mesh {
        stock: "WheelFront_A_Right",
        season: "FrontRight",
        folder: "WheelFront",
        hub: Hub::Y,
        tyre: true,
        counts: &[5806, 4028, 2563, 1218, 495],
    },
    Mesh {
        stock: "WheelRear_A_Left",
        season: "RearLeft",
        folder: "WheelRear",
        hub: Hub::Y,
        tyre: true,
        counts: &[5249, 3814, 2707, 1390, 476],
    },
    Mesh {
        stock: "WheelRear_A_Right",
        season: "RearRight",
        folder: "WheelRear",
        hub: Hub::Y,
        tyre: true,
        counts: &[5247, 3814, 2707, 1390, 594],
    },
    Mesh {
        stock: "WheelFront_A_blur",
        season: "FrontBlur",
        folder: "WheelFront",
        hub: Hub::Z,
        tyre: false,
        counts: &[526, 526, 526, 526, 204, 163, 83],
    },
    Mesh {
        stock: "WheelRear_A_blur",
        season: "RearBlur",
        folder: "WheelRear",
        hub: Hub::Z,
        tyre: false,
        counts: &[526, 526, 526, 526, 244, 235, 122],
    },
];

/// One wheel blueprint: its name below `BP_`, the season's name for it, and the indexes in [`MESHES`] of the tyre and
/// the blur cup it uses.
struct Blueprint {
    stock: &'static str,
    season: &'static str,
    tyre: usize,
    blur: usize,
}

const BLUEPRINTS: [Blueprint; 4] = [
    Blueprint {
        stock: "WheelFront_A_Left",
        season: "FrontLeft",
        tyre: 0,
        blur: 4,
    },
    Blueprint {
        stock: "WheelFront_A_Right",
        season: "FrontRight",
        tyre: 1,
        blur: 4,
    },
    Blueprint {
        stock: "WheelRear_A_Left",
        season: "RearLeft",
        tyre: 2,
        blur: 5,
    },
    Blueprint {
        stock: "WheelRear_A_Right",
        season: "RearRight",
        tyre: 3,
        blur: 5,
    },
];

/// A span of radii in the table: the stock one and the one it becomes, in centimetres.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub from: f64,
    pub to: f64,
}

/// A season's wheel table: the data of one `car.wheels` record. The defaults are the 13-inch wheel of 2008 to 2021: the
/// stock rim (24.70 cm) shrinks to 18.85 cm and the tyre (36.11 cm) to 33.60 cm, and the sidewall between them, up to
/// `band` (27.0 cm), is stretched into the high sidewall of those years.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub year: u32,
    #[serde(default = "default_rim")]
    pub rim: Span,
    #[serde(default = "default_tread")]
    pub tread: Span,
    #[serde(default = "default_band")]
    pub band: f64,
}

fn default_rim() -> Span {
    Span {
        from: 24.70,
        to: 18.85,
    }
}

fn default_tread() -> Span {
    Span {
        from: 36.11,
        to: 33.60,
    }
}

fn default_band() -> f64 {
    27.0
}

/// The radial remap of a wheel mesh: radii up to the stock rim scale to the new rim, the sidewall up to `band` stretches
/// over the new sidewall and everything beyond moves in by the tread's shrink.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Remap {
    pub rim_from: f64,
    pub rim_to: f64,
    pub band: f64,
    pub tread_from: f64,
    pub tread_to: f64,
}

impl Remap {
    fn shift(&self) -> f64 {
        self.tread_from - self.tread_to
    }

    fn stretch(&self) -> f64 {
        (self.band - self.shift() - self.rim_to) / (self.band - self.rim_from)
    }

    /// The new radius of a vertex at radius `r`.
    pub fn radius(&self, r: f64) -> f64 {
        if r <= self.rim_from {
            r * (self.rim_to / self.rim_from)
        } else if r <= self.band {
            self.rim_to + (r - self.rim_from) * self.stretch()
        } else {
            r - self.shift()
        }
    }

    /// How fast the new radius grows with the old one at `r`.
    pub fn slope(&self, r: f64) -> f64 {
        if r <= self.rim_from {
            self.rim_to / self.rim_from
        } else if r <= self.band {
            self.stretch()
        } else {
            1.0
        }
    }
}

impl Table {
    pub fn base(&self) -> String {
        format!("/Game/Swofty/Seasons/{}/Cars", self.year)
    }

    /// The remap the table describes, or why it describes none.
    pub fn remap(&self) -> Result<Remap, String> {
        let remap = Remap {
            rim_from: self.rim.from,
            rim_to: self.rim.to,
            band: self.band,
            tread_from: self.tread.from,
            tread_to: self.tread.to,
        };
        let values = [
            remap.rim_from,
            remap.rim_to,
            remap.band,
            remap.tread_from,
            remap.tread_to,
        ];
        let sane = values.iter().all(|v| v.is_finite() && *v > 0.0)
            && remap.rim_to < remap.rim_from
            && remap.rim_from < remap.band
            && remap.tread_to <= remap.tread_from
            && remap.band < remap.tread_from
            && remap.rim_to < remap.band - remap.shift();
        match sane {
            true => Ok(remap),
            false => Err(format!(
                "the table's radii don't make a wheel: rim {} to {}, band {}, tread {} to {}",
                remap.rim_from, remap.rim_to, remap.band, remap.tread_from, remap.tread_to
            )),
        }
    }

    pub fn wheels(&self) -> String {
        format!("{}/Wheels", self.base())
    }

    fn mesh(&self, m: &Mesh) -> String {
        format!("{}/SM_Wheel{}_{}", self.wheels(), self.year, m.season)
    }

    fn blueprint(&self, b: &Blueprint) -> String {
        format!("{}/BP_Wheel{}_{}", self.wheels(), self.year, b.season)
    }

    /// The name of the season's car data container, which these packages join.
    pub fn set_name(&self) -> String {
        format!("{}{}_P", car_data::SET_PREFIX, self.year)
    }

    /// Where the season's car data asset is in its container.
    pub fn data_asset(&self) -> String {
        file_of(&format!("{}/DA_CarDataAsset", self.base()), "uasset")
    }
}

/// The cooked file of the package `name` below the mount root, with the extension `ext`.
fn file_of(name: &str, ext: &str) -> String {
    format!("{STOCK_ROOT}{}.{ext}", name.trim_start_matches("/Game/"))
}

fn stock_mesh(m: &Mesh) -> String {
    format!("/Game/{GENERIC}/Models/{}/SM_Generic2023_{}", m.folder, m.stock)
}

fn stock_blueprint(b: &Blueprint) -> String {
    format!("/Game/{GENERIC}/Blueprints/BP_{}", b.stock)
}

/// The (old, new) public export hashes of the exports `stock` and `season` (the same package before and after a
/// rename) have under other paths.
fn changed_hashes(stock: &Zen, season: &Zen) -> Vec<(u64, u64)> {
    stock
        .exports()
        .iter()
        .zip(season.exports())
        .filter(|(a, b)| a.public_export_hash != 0 && a.public_export_hash != b.public_export_hash)
        .map(|(a, b)| (a.public_export_hash, b.public_export_hash))
        .collect()
}

/// `entry` with the imported package `from` replaced by `to`: its place in the list stays, which is what the
/// package's import map indexes.
fn retarget(
    entry: &StoreEntry,
    changes: &[(u64, u64)],
    what: &str,
    problems: &mut Vec<String>,
) -> StoreEntry {
    let mut out = entry.clone();
    for &(from, to) in changes {
        match out.imported_packages.iter_mut().find(|id| **id == from) {
            Some(id) => *id = to,
            None => problems.push(format!(
                "{what} doesn't import the package it was built for: the game has changed"
            )),
        }
    }
    out
}

fn read<T>(rel: &str, result: crate::Result<T>, problems: &mut Vec<String>) -> Option<T> {
    match result {
        Ok(v) => Some(v),
        Err(e) => {
            problems.push(format!("the game's {rel} can't be read: {e}"));
            None
        }
    }
}

/// What one stock mesh becomes.
struct MadeMesh {
    package: Package,
    bulk: (String, Vec<u8>),
    package_change: (u64, u64),
    hashes: Vec<(u64, u64)>,
}

fn mesh_of(
    table: &Table,
    remap: &Remap,
    stock: &dyn Stock,
    m: &Mesh,
    problems: &mut Vec<String>,
) -> Option<MadeMesh> {
    let name = stock_mesh(m);
    let rel = file_of(&name, "uasset");
    let bulk_rel = file_of(&name, "ubulk");
    let bytes = read(&rel, stock.package(&rel), problems);
    let entry = read(&rel, stock.store_entry(&rel), problems);
    let bulk = read(&bulk_rel, stock.package(&bulk_rel), problems);
    let (bytes, entry, bulk) = (bytes?, entry?, bulk?);
    let zen = car_data::checked_package(&rel, &bytes, &name, problems)?;
    let short = format!("SM_Generic2023_{}", m.stock);
    let Some(at) = zen
        .exports()
        .iter()
        .position(|e| e.outer.is_none() && e.name == short)
    else {
        problems.push(format!(
            "the game's {rel} has no {short} export: the game has changed"
        ));
        return None;
    };
    let export = match zen.export_data(at) {
        Ok(d) => d,
        Err(e) => {
            problems.push(format!("the game's {rel} can't be read: {e}"));
            return None;
        }
    };
    let tread = m.tyre.then_some(remap.tread_from);
    let shaped = match mesh::reshaped(export, remap, m.hub, m.counts, tread) {
        Ok(s) => s,
        Err(e) => {
            problems.push(format!(
                "the game's {rel} isn't the wheel mesh this build reshapes: {e}"
            ));
            return None;
        }
    };
    let new_name = table.mesh(m);
    let made = zen.replace_export(at, &shaped).and_then(|b| {
        let z = Zen::parse(&b)?;
        z.rename(&new_name)
    });
    let renamed = match made {
        Ok(b) => b,
        Err(e) => {
            problems.push(format!("{rel} can't be renamed: {e}"));
            return None;
        }
    };
    let hashes = match Zen::parse(&renamed) {
        Ok(z) => changed_hashes(&zen, &z),
        Err(e) => {
            problems.push(format!("{rel} can't be renamed: {e}"));
            return None;
        }
    };
    Some(MadeMesh {
        package: Package {
            path: file_of(&new_name, "uasset"),
            data: renamed,
            store: Some(entry),
        },
        bulk: (file_of(&new_name, "ubulk"), bulk),
        package_change: (package_id(&name), package_id(&new_name)),
        hashes,
    })
}

/// What one stock blueprint becomes: its package and what its car data asset asks the copy for.
struct MadeBlueprint {
    package: Package,
    package_change: (u64, u64),
    hashes: Vec<(u64, u64)>,
}

fn blueprint_of(
    table: &Table,
    stock: &dyn Stock,
    b: &Blueprint,
    meshes: [&MadeMesh; 2],
    problems: &mut Vec<String>,
) -> Option<MadeBlueprint> {
    let name = stock_blueprint(b);
    let rel = file_of(&name, "uasset");
    let bytes = read(&rel, stock.package(&rel), problems);
    let entry = read(&rel, stock.store_entry(&rel), problems);
    let (bytes, entry) = (bytes?, entry?);
    let zen = car_data::checked_package(&rel, &bytes, &name, problems)?;
    let new_name = table.blueprint(b);
    let season = format!("BP_Wheel{}_{}", table.year, b.season);
    let class = format!("BP_{}_C", b.stock);
    let class_to = format!("{season}_C");
    let default = format!("Default__{class}");
    let default_to = format!("Default__{class_to}");
    let also = [
        (class.as_str(), class_to.as_str()),
        (default.as_str(), default_to.as_str()),
    ];
    let renamed = match zen.renamed(&new_name, &also) {
        Ok(r) => r,
        Err(e) => {
            problems.push(format!("{rel} can't be renamed: {e}"));
            return None;
        }
    };
    let copy = match Zen::parse(&renamed) {
        Ok(z) => z,
        Err(e) => {
            problems.push(format!("{rel} can't be renamed: {e}"));
            return None;
        }
    };
    let hashes = changed_hashes(&zen, &copy);
    if !hashes.iter().any(|(old, _)| *old == name_id(&class)) {
        problems.push(format!(
            "the game's {rel} has no {class} export: the game has changed"
        ));
        return None;
    }
    let asked: Vec<(u64, u64)> = meshes.iter().flat_map(|m| m.hashes.iter().copied()).collect();
    let have = copy.imported_hashes().unwrap_or_default();
    for (old, _) in &asked {
        if !have.contains(old) {
            problems.push(format!(
                "the game's {rel} doesn't ask for its meshes the way this build expects: the game has changed"
            ));
            return None;
        }
    }
    let data = copy.with_imported_hashes(&asked);
    let changes: Vec<(u64, u64)> = meshes.iter().map(|m| m.package_change).collect();
    let store = retarget(&entry, &changes, &rel, problems);
    Some(MadeBlueprint {
        package: Package {
            path: file_of(&new_name, "uasset"),
            data,
            store: Some(store),
        },
        package_change: (package_id(&name), package_id(&new_name)),
        hashes,
    })
}

/// The packages a season's wheels are: the new packages, the loose bulk data files of the meshes and the season's car
/// data asset pointed at the new blueprints.
#[derive(Debug)]
pub struct Made {
    pub packages: Vec<Package>,
    pub files: Vec<(String, Vec<u8>)>,
    pub data_asset: Package,
}

/// The season's wheels from the player's own game, or why they can't be made: a stock file missing, a mesh or
/// blueprint that isn't the one the table was written for, or a car data asset that doesn't ask for the stock
/// blueprints. `data_asset` is the season's car data asset as the `car.data` build made it.
pub fn make(table: &Table, stock: &dyn Stock, data_asset: &Package) -> Result<Made, Vec<String>> {
    let remap = table.remap().map_err(|e| vec![e])?;
    let mut problems = Vec::new();
    let meshes: Vec<Option<MadeMesh>> = MESHES
        .iter()
        .map(|m| mesh_of(table, &remap, stock, m, &mut problems))
        .collect();
    let mut blueprints = Vec::new();
    for b in &BLUEPRINTS {
        if let (Some(tyre), Some(blur)) = (&meshes[b.tyre], &meshes[b.blur]) {
            blueprints.extend(blueprint_of(table, stock, b, [tyre, blur], &mut problems));
        }
    }
    let Some(entry) = data_asset.store.as_ref() else {
        problems.push(format!("{} has no store entry", data_asset.path));
        return Err(problems);
    };
    if !problems.is_empty() || blueprints.len() != BLUEPRINTS.len() {
        return Err(problems);
    }
    let asked: Vec<(u64, u64)> = blueprints.iter().flat_map(|b| b.hashes.iter().copied()).collect();
    let changes: Vec<(u64, u64)> = blueprints.iter().map(|b| b.package_change).collect();
    let zen = match Zen::parse(&data_asset.data) {
        Ok(z) => z,
        Err(e) => return Err(vec![format!("the season's car data asset can't be read: {e}")]),
    };
    let have = zen.imported_hashes().unwrap_or_default();
    let classes: Vec<u64> = BLUEPRINTS
        .iter()
        .map(|b| name_id(&format!("BP_{}_C", b.stock)))
        .collect();
    if let Some(missing) = classes.iter().find(|c| !have.contains(c)) {
        return Err(vec![format!(
            "the game's car data asset doesn't ask for the stock wheel blueprints ({missing:#x} is missing): the game has changed"
        )]);
    }
    let data = zen.with_imported_hashes(&asked);
    let store = retarget(entry, &changes, &data_asset.path, &mut problems);
    if !problems.is_empty() {
        return Err(problems);
    }
    let made: Vec<MadeMesh> = meshes.into_iter().flatten().collect();
    let files = made.iter().map(|m| m.bulk.clone()).collect();
    let packages = made
        .into_iter()
        .map(|m| m.package)
        .chain(blueprints.into_iter().map(|b| b.package))
        .collect();
    Ok(Made {
        packages,
        files,
        data_asset: Package {
            path: data_asset.path.clone(),
            data,
            store: Some(store),
        },
    })
}

/// The addons that gave the files `problems` are about: the files the wheels are made from that a build took from
/// an addon's container, as their ids, their names and those files' names.
fn from_addons(cx: &Ctx, problems: &[String]) -> Option<(Vec<String>, String, String)> {
    let car_data = format!("{STOCK_ROOT}Cars/DA_CarDataAsset.uasset");
    let stock_files = MESHES
        .iter()
        .flat_map(|m| ["uasset", "ubulk"].map(|ext| file_of(&stock_mesh(m), ext)))
        .chain(BLUEPRINTS.iter().map(|b| file_of(&stock_blueprint(b), "uasset")))
        .map(|rel| (rel.clone(), rel))
        .chain([(car_data, "car data asset".to_owned())]);
    let (mut ids, mut names, mut files) = (Vec::new(), Vec::new(), Vec::new());
    for (rel, named_as) in stock_files {
        if !problems.iter().any(|p| p.contains(&named_as)) {
            continue;
        }
        let Some(utoc) = cx.stock.taken_from(&rel) else {
            continue;
        };
        let Some(addon) = cx.on.iter().find(|a| utoc.starts_with(&a.dir)) else {
            continue;
        };
        if !ids.contains(&addon.id) {
            ids.push(addon.id.clone());
            names.push(addon.name.clone());
        }
        files.push(rel.rsplit('/').next().unwrap_or(&rel).to_owned());
    }
    (!ids.is_empty()).then(|| (ids, names.join(" and "), files.join(", ")))
}

pub struct Wheels;

impl Applier for Wheels {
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
                        format!("{}: {}: car.wheels {} is left out: {e}", r.addon, r.file, r.key),
                    );
                    continue;
                }
            };
            let refused = |why: String| {
                format!(
                    "{}: {}: the {} season's wheels can't be made from the game's own files, so its cars would have the stock wheels: {why}",
                    r.addon, r.file, table.year
                )
            };
            let set = out.sets.iter().position(|s| s.name == table.set_name());
            let asset = set.and_then(|s| {
                out.sets[s]
                    .packages
                    .iter()
                    .position(|p| p.path == table.data_asset())
                    .map(|a| (s, a))
            });
            let Some((s, a)) = asset else {
                out.left_out(
                    &r.addon,
                    refused(format!(
                        "it needs the season's car.data record, whose container {} holds the car data asset",
                        table.set_name()
                    )),
                );
                continue;
            };
            match make(&table, cx.stock, &out.sets[s].packages[a]) {
                Ok(made) => {
                    out.lines.push(format!(
                        "car wheels {}: {} packages from the game's own wheels in {}",
                        table.year,
                        made.packages.len() + 1,
                        table.set_name()
                    ));
                    let set = &mut out.sets[s];
                    set.packages[a] = made.data_asset;
                    set.packages.extend(made.packages);
                    set.files.extend(made.files);
                }
                Err(problems) => {
                    let why = car_data::summary(&problems);
                    let Some((addons, names, files)) = from_addons(cx, &problems) else {
                        out.left_out(&r.addon, refused(why));
                        continue;
                    };
                    let text = format!(
                        "{}: {}: the {} season's wheels can't be made, because {names} replaces {files}, which they are made from",
                        r.addon, r.file, table.year
                    );
                    out.lines.push(format!("car wheels {}: {why}", table.year));
                    out.warnings.push(text.clone());
                    out.dropped.push(Dropped { addons, text });
                }
            }
        }
    }
}
