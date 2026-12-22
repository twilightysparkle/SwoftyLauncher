use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{Value, json};
use swofty_formats::unreal::cityhash::{city_hash64, name_id};
use swofty_formats::unreal::iostore::{Container, StoreEntry};
use swofty_formats::unreal::zen::Package as Zen;

use super::*;
use crate::games::f1_manager_24::build::addons::Folder;
use crate::games::f1_manager_24::build::records::Schemas;
use crate::games::f1_manager_24::build::{self, Built, Game, Std};

pub(crate) const ROOT: &str = "/Game/Cars/TeamCars/TeamCars2024";

fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// A one-export data asset package as UE 5.1 cooks them: the package name, the export's short name and `others`
/// in the name map, and the export's public export hash made from its short name.
pub(crate) fn zen(name: &str, others: &[String]) -> Vec<u8> {
    zen_hashed(name, others, &[])
}

/// [`zen`] that also holds the imported public export hashes `hashes`.
pub(crate) fn zen_hashed(name: &str, others: &[String], hashes: &[u64]) -> Vec<u8> {
    let short = name.rsplit('/').next().unwrap();
    let mut names = vec![name.to_owned(), short.to_owned()];
    names.extend(others.iter().cloned());
    let mut map = Vec::new();
    put_u32(&mut map, names.len() as u32);
    put_u32(&mut map, names.iter().map(String::len).sum::<usize>() as u32);
    put_u64(&mut map, 0xc164_0000);
    for n in &names {
        put_u64(&mut map, city_hash64(n.to_lowercase().as_bytes()));
    }
    for n in &names {
        map.extend_from_slice(&(n.len() as u16).to_be_bytes());
    }
    for n in &names {
        map.extend_from_slice(n.as_bytes());
    }
    let export = b"the export's bytes";
    let hashes_at = 44 + map.len();
    let imports_at = hashes_at + 8 * hashes.len();
    let exports_at = imports_at + 8;
    let entries_at = exports_at + 72;
    let graph_at = entries_at + 16;
    let header_size = graph_at + 32 + 4;
    let mut out = Vec::new();
    for v in [0, header_size as u32, 0, 0, 0x8000_2200, 0x300] {
        put_u32(&mut out, v);
    }
    for v in [hashes_at, imports_at, exports_at, entries_at, graph_at] {
        put_u32(&mut out, v as u32);
    }
    out.extend_from_slice(&map);
    for &h in hashes {
        put_u64(&mut out, h);
    }
    put_u64(&mut out, 0x4000_0000_0000_0001);
    put_u64(&mut out, 0x300);
    put_u64(&mut out, export.len() as u64);
    put_u32(&mut out, 1);
    put_u32(&mut out, 0);
    put_u64(&mut out, u64::MAX);
    put_u64(&mut out, 0x4000_0000_0000_0001);
    put_u64(&mut out, u64::MAX);
    put_u64(&mut out, 0x4000_0000_0000_0002);
    put_u64(&mut out, name_id(short));
    put_u32(&mut out, 0xb);
    put_u32(&mut out, 0);
    for (e, c) in [(0u32, 0u32), (0, 1)] {
        put_u32(&mut out, e);
        put_u32(&mut out, c);
    }
    for (serial, first) in [(0u64, 0u32), (0, 1)] {
        put_u64(&mut out, serial);
        put_u32(&mut out, first);
        put_u32(&mut out, 1);
    }
    put_u32(&mut out, 0);
    assert_eq!(out.len(), header_size);
    out.extend_from_slice(export);
    out
}

pub(crate) fn entry(tag: u64) -> StoreEntry {
    StoreEntry {
        export_count: 1,
        export_bundle_count: 2,
        imported_packages: vec![tag, 0x77],
        shader_map_hashes: Vec::new(),
    }
}

pub(crate) fn table() -> Table {
    serde_json::from_value(json!({
        "year": 2022,
        "hidden": ["NoseCone_A", "WingRear_A"],
        "teams": [
            { "stock": "Ferrari", "team": "Ferrari" },
            { "stock": "AlphaTauri", "team": "RacingBulls" },
            { "stock": "Alpine", "team": "Alpine" },
        ],
    }))
    .unwrap()
}

fn shared() -> Table {
    Table {
        year: 2021,
        shared: true,
        ..table()
    }
}

/// The stock names one team adds to the car data asset.
pub(crate) fn car_names(t: &Team) -> Vec<String> {
    let f = &t.stock;
    vec![
        format!("{ROOT}/{f}/Skeletons/SK_{f}2024"),
        format!("SK_{f}2024"),
        format!("{ROOT}/{f}/Models/Body/SK_{f}2024_c_Body_A"),
        format!("SK_{f}2024_c_Body_A"),
        format!("{ROOT}/{f}/Models/Wing/SK_{f}2024_c_WingFront_A"),
        format!("SK_{f}2024_c_WingFront_A"),
        format!("{ROOT}/{f}/DataAssets/DA_{f}2024_NoseCone_A"),
        format!("DA_{f}2024_NoseCone_A"),
        format!("{ROOT}/{f}/DataAssets/DA_{f}2024_WingRear_A"),
        format!("DA_{f}2024_WingRear_A"),
        format!("{ROOT}/{f}/DataAssets/DA_{f}2024_WingFront_A"),
        format!("DA_{f}2024_WingFront_A"),
        format!("EF1Team::{f}"),
    ]
}

fn material_names(t: &Team) -> Vec<String> {
    let f = &t.stock;
    if f == CUSTOM_TEAM {
        return vec![CUSTOM_LIVERY.to_owned(), "MI_CustomTeam_Base".to_owned()];
    }
    vec![
        format!("{ROOT}/{f}/Materials/MI_{f}2024_Livery_Twill"),
        format!("MI_{f}2024_Livery_Twill"),
        format!("{ROOT}/{f}/Materials/MI_{f}2024_Wheel"),
        format!("MI_{f}2024_Wheel"),
    ]
}

/// The wheel materials a stock wheel asset names, path then short name: Alpine has one per axle and Williams' is
/// numbered.
fn rim_names() -> Vec<String> {
    [
        ("Ferrari", "MI_Ferrari2024_Wheel"),
        ("Alpine", "MI_Alpine2024_Wheel_Front"),
        ("Alpine", "MI_Alpine2024_Wheel_Rear"),
        ("Williams", "MI_Williams2024_Wheel1"),
        ("MyTeam", "MI_Car_Wheel_Myteam"),
    ]
    .iter()
    .flat_map(|(f, mi)| [format!("{ROOT}/{f}/Materials/{mi}"), (*mi).to_owned()])
    .collect()
}

#[derive(Default, Clone)]
pub(crate) struct Game24 {
    pub(crate) packages: BTreeMap<String, Vec<u8>>,
    pub(crate) stores: BTreeMap<String, StoreEntry>,
}

impl Game24 {
    pub(crate) fn put(&mut self, rel: &str, bytes: Vec<u8>) {
        let tag = self.packages.len() as u64 + 1;
        self.packages.insert(rel.to_owned(), bytes);
        self.stores.insert(rel.to_owned(), entry(tag));
    }

    pub(crate) fn with(table: &Table) -> Self {
        let mut g = Self::default();
        let all = |f: fn(&Team) -> Vec<String>| table.teams.iter().flat_map(f).collect::<Vec<_>>();
        for (rel, _) in GLOBALS {
            let others = match rel {
                "DA_CarDataAsset" => all(car_names),
                "TeamCars/DA_CarTeamMaterial" => all(material_names),
                _ if rel.contains("DA_CarTeamMaterial_") => {
                    let mut names = rim_names();
                    names.push(format!("{ROOT}/Ferrari/Skeletons/SK_Ferrari2024_unrelated"));
                    names
                }
                _ => vec![format!("{ROOT}/Ferrari/Skeletons/SK_Ferrari2024_unrelated")],
            };
            g.put(
                &format!("{STOCK_ROOT}Cars/{rel}.uasset"),
                zen(&format!("/Game/Cars/{rel}"), &others),
            );
        }
        for t in &table.teams {
            for p in &table.hidden {
                let f = &t.stock;
                let name = format!("{ROOT}/{f}/DataAssets/DA_{f}2024_{p}");
                let others = vec![
                    format!("{ROOT}/{f}/Models/Nose/SK_{f}2024_c_Nose_A"),
                    format!("SK_{f}2024_c_Nose_A"),
                    format!("{ROOT}/{f}/Models/Wing/SK_{f}2024_c_Wing_A"),
                    format!("SK_{f}2024_c_Wing_A"),
                    "BP_Part_C".to_owned(),
                ];
                g.put(
                    &format!("{STOCK_ROOT}{}.uasset", table.stock_part(t, p)),
                    zen(&name, &others),
                );
            }
        }
        g
    }
}

impl Stock for Game24 {
    fn size(&self, rel: &str) -> crate::Result<u64> {
        Err(crate::Error::Other(format!("{rel}: no file here")))
    }

    fn file(&self, rel: &str) -> crate::Result<Vec<u8>> {
        Err(crate::Error::Other(format!("{rel}: no file here")))
    }

    fn package(&self, rel: &str) -> crate::Result<Vec<u8>> {
        self.packages
            .get(rel)
            .cloned()
            .ok_or_else(|| crate::Error::Other(format!("{rel} is in none of the game's containers")))
    }

    fn store_entry(&self, rel: &str) -> crate::Result<StoreEntry> {
        self.stores
            .get(rel)
            .cloned()
            .ok_or_else(|| crate::Error::Other(format!("{rel}: no store entry")))
    }
}

fn names_of_package(p: &Package) -> Vec<String> {
    Zen::parse(&p.data).unwrap().names
}

fn find<'a>(set: &'a [Package], name: &str) -> &'a Package {
    let path = format!("{STOCK_ROOT}{}.uasset", name.trim_start_matches("/Game/"));
    set.iter()
        .find(|p| p.path == path)
        .unwrap_or_else(|| panic!("{path} is not in the set"))
}

#[test]
fn a_teams_stock_names_become_the_seasons_and_nothing_else_changes() {
    let t = table();
    let ferrari = &t.teams[0];
    assert_eq!(
        t.convert(ferrari, &format!("{ROOT}/Ferrari/Skeletons/SK_Ferrari2024")),
        "/Game/Swofty/Seasons/2022/Cars/Ferrari/SK_Ferrari2022"
    );
    assert_eq!(
        t.convert(ferrari, &format!("{ROOT}/Ferrari/Skeleton_Old/Anything")),
        "/Game/Swofty/Seasons/2022/Cars/Ferrari/SK_Ferrari2022"
    );
    assert_eq!(
        t.convert(
            ferrari,
            &format!("{ROOT}/Ferrari/Models/Body/SK_Ferrari2024_c_Body_A")
        ),
        "/Game/Swofty/Seasons/2022/Cars/Ferrari/SK_Ferrari2022_Body"
    );
    assert_eq!(
        t.convert(
            ferrari,
            &format!("{ROOT}/Ferrari/Models/Wing/SK_Ferrari2024_c_WingFront_A")
        ),
        "/Game/Swofty/Seasons/2022/Cars/Empty/SK_Empty2022_Body"
    );
    assert_eq!(
        t.convert(
            ferrari,
            &format!("{ROOT}/Ferrari/DataAssets/DA_Ferrari2024_NoseCone_A")
        ),
        "/Game/Swofty/Seasons/2022/Cars/Ferrari/Parts/DA_Ferrari2022_NoseCone_A"
    );
    assert_eq!(
        t.convert(
            ferrari,
            &format!("{ROOT}/Ferrari/DataAssets/da_ferrari2024_WingRear_A")
        ),
        "/Game/Swofty/Seasons/2022/Cars/Ferrari/Parts/DA_Ferrari2022_WingRear_A"
    );
    let left = [
        format!("{ROOT}/Ferrari/DataAssets/DA_Ferrari2024_WingFront_A"),
        format!("{ROOT}/Ferrari/Materials/MI_Ferrari2024_Wheel"),
        format!("{ROOT}/McLaren/Skeletons/SK_McLaren2024"),
        format!("{ROOT}/FerrariB/Skeletons/SK"),
        "EF1Team::Ferrari".to_owned(),
        "SK_Ferrari2024".to_owned(),
    ];
    for n in &left {
        assert_eq!(&t.convert(ferrari, n), n);
    }
    assert_eq!(
        t.convert(
            ferrari,
            &format!("{ROOT}/Ferrari/Materials/mi_ferrari2024_livery_twill")
        ),
        "/Game/Swofty/Seasons/2022/Cars/Ferrari/MI_Ferrari2022_Livery"
    );
    let s = shared();
    assert_eq!(
        s.convert(
            &s.teams[1],
            &format!("{ROOT}/AlphaTauri/Skeletons/SK_AlphaTauri2024")
        ),
        "/Game/Swofty/Seasons/2021/Cars/Shared/SK_Shared2021"
    );
    assert_eq!(
        s.convert(&s.teams[1], &format!("{ROOT}/AlphaTauri/Models/Body/B")),
        "/Game/Swofty/Seasons/2021/Cars/Shared/SK_Shared2021_Body"
    );
    assert_eq!(
        s.convert(
            &s.teams[1],
            &format!("{ROOT}/AlphaTauri/Materials/MI_AlphaTauri2024_Livery_Twill")
        ),
        "/Game/Swofty/Seasons/2021/Cars/RacingBulls/MI_RacingBulls2021_Livery"
    );
}

#[test]
fn short_names_follow_their_full_paths_in_the_same_slots() {
    let t = table();
    let ferrari = &t.teams[0];
    let before = [
        "/Game/Cars/DA_CarDataAsset".to_owned(),
        "DA_CarDataAsset".to_owned(),
        format!("{ROOT}/Ferrari/Models/Body/SK_Ferrari2024_c_Body_A"),
        "SK_Ferrari2024_c_Body_A".to_owned(),
        "SK_Ferrari2024_c_Other".to_owned(),
        "ObjectProperty".to_owned(),
    ];
    let after = t.map_names(ferrari, &before);
    assert_eq!(after.len(), before.len());
    assert_eq!(after[0], before[0]);
    assert_eq!(after[1], before[1]);
    assert_eq!(
        after[2],
        "/Game/Swofty/Seasons/2022/Cars/Ferrari/SK_Ferrari2022_Body"
    );
    assert_eq!(after[3], "SK_Ferrari2022_Body");
    assert_eq!(after[4], before[4]);
    assert_eq!(after[5], before[5]);
    let every = t.map_all(
        &car_names(&t.teams[0])
            .into_iter()
            .chain(car_names(&t.teams[1]))
            .collect::<Vec<_>>(),
    );
    assert!(every.iter().any(|n| n == "SK_RacingBulls2022"), "{every:?}");
    assert!(every.iter().any(|n| n == "SK_Ferrari2022"), "{every:?}");
    assert!(!every.iter().any(|n| n.contains("2024_c_Body")), "{every:?}");
}

#[test]
fn a_season_is_made_from_the_games_own_packages() {
    let t = table();
    let game = Game24::with(&t);
    let set = make(&t, &game).unwrap();
    assert_eq!(set.len(), 7 + 3 * 2);
    assert_eq!(set.len(), t.package_count());
    let cars = find(&set, "/Game/Swofty/Seasons/2022/Cars/DA_CarDataAsset");
    let names = names_of_package(cars);
    for team in &t.teams {
        for want in [
            t.rig(team),
            t.body(team),
            t.part(team, "NoseCone_A"),
            t.part(team, "WingRear_A"),
        ] {
            assert!(names.contains(&want), "{want} missing from {names:?}");
        }
    }
    assert!(names.contains(&t.empty()));
    assert!(names.iter().any(|n| n == "EF1Team::Ferrari"));
    assert!(!names.iter().any(|n| n.contains("TeamCars2024/Ferrari/Skeleton")));
    let stock = Zen::parse(&game.packages[&format!("{STOCK_ROOT}Cars/DA_CarDataAsset.uasset")]).unwrap();
    let made = Zen::parse(&cars.data).unwrap();
    assert_eq!(made.name, "/Game/Swofty/Seasons/2022/Cars/DA_CarDataAsset");
    assert_eq!(made.names.len(), stock.names.len());
    assert_eq!(made.imports, stock.imports);
    assert_eq!(made.export_data(0).unwrap(), stock.export_data(0).unwrap());
    assert_eq!(
        cars.store.as_ref().unwrap(),
        &game.stores[&format!("{STOCK_ROOT}Cars/DA_CarDataAsset.uasset")]
    );
    let wheel = find(
        &set,
        "/Game/Swofty/Seasons/2022/Cars/DA_CarTeamMaterial_FrontLeft",
    );
    let wheel_names = names_of_package(wheel);
    assert_eq!(
        wheel_names[0],
        "/Game/Swofty/Seasons/2022/Cars/DA_CarTeamMaterial_FrontLeft"
    );
    assert!(wheel_names.contains(&format!("{ROOT}/Ferrari/Skeletons/SK_Ferrari2024_unrelated")));

    let part = find(&set, &t.part(&t.teams[1], "WingRear_A"));
    let z = Zen::parse(&part.data).unwrap();
    assert_eq!(
        z.name,
        "/Game/Swofty/Seasons/2022/Cars/RacingBulls/Parts/DA_RacingBulls2022_WingRear_A"
    );
    assert_eq!(z.names[1], "DA_RacingBulls2022_WingRear_A");
    assert_eq!(
        z.exports()[0].public_export_hash,
        name_id("DA_RacingBulls2022_WingRear_A")
    );
    assert!(z.names.contains(&t.empty()));
    assert!(z.names.contains(&"SK_Empty2022_Body".to_owned()));
    assert!(
        !z.names.iter().any(|n| n.contains("AlphaTauri2024")),
        "{:?}",
        z.names
    );
    assert!(z.names.contains(&"BP_Part_C".to_owned()));
    let stock_part = &game.stores[&format!("{STOCK_ROOT}{}.uasset", t.stock_part(&t.teams[1], "WingRear_A"))];
    assert_eq!(part.store.as_ref().unwrap(), stock_part);
}

#[test]
fn the_rim_of_every_stock_team_the_season_uses_becomes_the_plain_one_on_all_four_wheels() {
    let mut t = table();
    t.teams.push(Team {
        stock: CUSTOM_TEAM.into(),
        team: "Cadillac".into(),
    });
    let set = make(&t, &Game24::with(&t)).unwrap();
    let plain = [PLAIN_WHEEL, "MI_Car_Wheel_Myteam"];
    for wheel in ["FrontLeft", "FrontRight", "RearLeft", "RearRight"] {
        let names = names_of_package(find(
            &set,
            &format!("/Game/Swofty/Seasons/2022/Cars/DA_CarTeamMaterial_{wheel}"),
        ));
        let rims = &names[2..names.len() - 1];
        assert_eq!(rims.len(), rim_names().len());
        for pair in [0, 2, 4, 8] {
            assert_eq!(rims[pair..pair + 2], plain, "{names:?}");
        }
        assert_eq!(
            rims[6..8],
            rim_names()[6..8],
            "no season team sits on Williams: {names:?}"
        );
    }
}

#[test]
fn a_season_from_2025_on_keeps_the_stock_rims() {
    for year in [2025, 2026] {
        let t = Table { year, ..table() };
        assert_eq!(t.map_rims(&rim_names()), rim_names());
    }
    let last = Table {
        year: 2024,
        ..table()
    };
    assert_ne!(last.map_rims(&rim_names()), rim_names());
}

#[test]
fn a_shared_season_points_every_team_at_one_rig_and_body() {
    let t = shared();
    let set = make(&t, &Game24::with(&t)).unwrap();
    let names = names_of_package(find(&set, "/Game/Swofty/Seasons/2021/Cars/DA_CarDataAsset"));
    let rigs = names
        .iter()
        .filter(|n| *n == "/Game/Swofty/Seasons/2021/Cars/Shared/SK_Shared2021")
        .count();
    assert_eq!(rigs, 3);
    let materials = names_of_package(find(&set, "/Game/Swofty/Seasons/2021/Cars/DA_CarTeamMaterial"));
    for team in &t.teams {
        assert!(materials.contains(&t.livery(team)), "{materials:?}");
    }
}

#[test]
fn two_builds_of_the_same_game_are_byte_equal() {
    let t = table();
    let game = Game24::with(&t);
    assert_eq!(make(&t, &game).unwrap(), make(&t, &game).unwrap());
}

#[test]
fn a_missing_stock_asset_refuses_the_season_and_names_it() {
    let t = table();
    let mut game = Game24::with(&t);
    game.packages.remove(&format!(
        "{STOCK_ROOT}Cars/TeamCars/DA_CarTeamMaterial_RearLeft.uasset"
    ));
    let why = make(&t, &game).unwrap_err().join("; ");
    assert!(why.contains("DA_CarTeamMaterial_RearLeft"), "{why}");
    let mut game = Game24::with(&t);
    game.stores.remove(&format!(
        "{STOCK_ROOT}{}.uasset",
        t.stock_part(&t.teams[2], "NoseCone_A")
    ));
    let why = make(&t, &game).unwrap_err().join("; ");
    assert!(why.contains("Alpine2024_NoseCone_A"), "{why}");
}

#[test]
fn ten_teams_that_are_not_the_2024_teams_make_a_season() {
    let stock = [
        "Ferrari",
        "McLaren",
        "RedBull",
        "Mercedes",
        "Alpine",
        "Williams",
        "Haas",
        "RacingBulls",
        "Sauber",
        "AstonMartin",
    ];
    let season = [
        "Ferrari",
        "McLaren",
        "RedBull",
        "BMWSauber",
        "Renault",
        "Williams",
        "Toyota",
        "ToroRosso",
        "Honda",
        "SuperAguri",
    ];
    let t = Table {
        year: 2008,
        shared: false,
        hidden: vec!["NoseCone_A".into(), "WingRear_A".into()],
        teams: stock
            .iter()
            .zip(season)
            .map(|(s, t)| Team {
                stock: (*s).into(),
                team: t.into(),
            })
            .collect(),
    };
    let game = Game24::with(&t);
    let set = make(&t, &game).unwrap();
    assert_eq!(set.len(), t.package_count());
    assert_eq!(set.len(), 7 + 10 * 2);
    assert!(set.iter().any(|p| {
        p.path
            .ends_with("Seasons/2008/Cars/SuperAguri/Parts/DA_SuperAguri2008_NoseCone_A.uasset")
    }));
}

#[test]
fn the_create_a_team_car_can_be_an_eleventh_season_team() {
    let mut t = table();
    t.teams.push(Team {
        stock: CUSTOM_TEAM.into(),
        team: "Cadillac".into(),
    });
    let game = Game24::with(&t);
    let set = make(&t, &game).unwrap();
    assert_eq!(set.len(), t.package_count());
    let cars = names_of_package(find(&set, "/Game/Swofty/Seasons/2022/Cars/DA_CarDataAsset"));
    assert!(cars.contains(&t.rig(&t.teams[3])));
    assert!(cars.contains(&t.body(&t.teams[3])));
    assert!(!cars.iter().any(|n| n.contains("TeamCars2024/MyTeam/Skeleton")));
    let mats = names_of_package(find(&set, "/Game/Swofty/Seasons/2022/Cars/DA_CarTeamMaterial"));
    assert!(mats.contains(&t.livery(&t.teams[3])));
    assert!(
        mats.iter()
            .all(|n| n != CUSTOM_LIVERY && n != "MI_CustomTeam_Base")
    );
    let mut game = Game24::with(&t);
    let rel = format!("{STOCK_ROOT}Cars/TeamCars/DA_CarTeamMaterial.uasset");
    let others: Vec<String> = t.teams[..3].iter().flat_map(material_names).collect();
    game.put(&rel, zen("/Game/Cars/TeamCars/DA_CarTeamMaterial", &others));
    let why = make(&t, &game).unwrap_err().join("; ");
    assert!(why.contains("no MyTeam livery"), "{why}");
}

#[test]
fn two_teams_on_one_stock_folder_or_one_season_folder_are_refused() {
    let mut t = table();
    t.teams[1].stock = "Ferrari".into();
    let why = make(&t, &Game24::with(&table())).unwrap_err().join("; ");
    assert!(why.contains("stock team Ferrari is on two"), "{why}");
    let mut t = table();
    t.teams[1].team = "Ferrari".into();
    let why = make(&t, &Game24::with(&table())).unwrap_err().join("; ");
    assert!(why.contains("team Ferrari is on two"), "{why}");
}

#[test]
fn a_changed_stock_name_table_refuses_the_season() {
    let t = table();
    let mut game = Game24::with(&t);
    let rel = format!("{STOCK_ROOT}Cars/DA_CarDataAsset.uasset");
    let mut others: Vec<String> = t.teams.iter().flat_map(car_names).collect();
    others.retain(|n| !n.contains("AlphaTauri/Models/Body"));
    game.put(&rel, zen("/Game/Cars/DA_CarDataAsset", &others));
    let why = make(&t, &game).unwrap_err().join("; ");
    assert!(why.contains("no AlphaTauri body"), "{why}");

    let mut game = Game24::with(&t);
    let rel = format!("{STOCK_ROOT}Cars/TeamCars/DA_CarTeamMaterial.uasset");
    let mut others: Vec<String> = t.teams.iter().flat_map(material_names).collect();
    others.retain(|n| !n.contains("Ferrari2024_Livery"));
    game.put(&rel, zen("/Game/Cars/TeamCars/DA_CarTeamMaterial", &others));
    let why = make(&t, &game).unwrap_err().join("; ");
    assert!(why.contains("no Ferrari livery"), "{why}");
}

#[test]
fn a_stock_name_the_table_doesnt_reach_is_refused_instead_of_shipped() {
    let t = table();
    let mut game = Game24::with(&t);
    let rel = format!("{STOCK_ROOT}Cars/DA_CarDataAsset.uasset");
    let mut others: Vec<String> = t.teams.iter().flat_map(car_names).collect();
    others.push(format!("/Game/Moved{ROOT}/Alpine/Skeletons/SK_Alpine2024"));
    game.put(&rel, zen("/Game/Cars/DA_CarDataAsset", &others));
    let why = make(&t, &game).unwrap_err().join("; ");
    assert!(why.contains("DA_CarDataAsset still has"), "{why}");
}

#[test]
fn a_part_asset_that_still_names_a_stock_model_or_lacks_the_empty_one_is_refused() {
    let t = table();
    let mut game = Game24::with(&t);
    let rel = format!("{STOCK_ROOT}{}.uasset", t.stock_part(&t.teams[0], "NoseCone_A"));
    let name = format!("{ROOT}/Ferrari/DataAssets/DA_Ferrari2024_NoseCone_A");
    game.put(
        &rel,
        zen(&name, &[format!("/Game/Other{ROOT}/Ferrari/Models/Nose/X")]),
    );
    let why = make(&t, &game).unwrap_err().join("; ");
    assert!(why.contains("still has"), "{why}");
    assert!(why.contains("lacks"), "{why}");
}

#[test]
fn an_asset_that_isnt_the_package_it_should_be_refuses_the_season() {
    let t = table();
    let mut game = Game24::with(&t);
    game.put(
        &format!("{STOCK_ROOT}Cars/DA_CarDataAsset.uasset"),
        zen("/Game/Cars/DA_CarDataAsset_Renamed", &[]),
    );
    let why = make(&t, &game).unwrap_err().join("; ");
    assert!(why.contains("not /Game/Cars/DA_CarDataAsset"), "{why}");
    game.put(
        &format!("{STOCK_ROOT}Cars/DA_CarDataAsset.uasset"),
        b"not a package".to_vec(),
    );
    let why = make(&t, &game).unwrap_err().join("; ");
    assert!(why.contains("isn't a package"), "{why}");
}

pub(crate) struct Data(pub(crate) PathBuf);

impl Data {
    pub(crate) fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("swofty-f1m-cardata-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub(crate) fn file(&self, rel: &str, bytes: &[u8]) {
        let path = self.0.join("games/f1_manager_24").join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    pub(crate) fn addon(&self, id: &str, version: &str, records: Value) {
        let manifest = json!({
            "id": id,
            "name": format!("Addon {id}"),
            "version": version,
            "author": "Swofty",
            "kind": ["database", "pak"],
            "compat": { "game": "f1_manager_24" },
        });
        self.file(
            &format!("addons/{id}/swofty.json"),
            manifest.to_string().as_bytes(),
        );
        self.file(
            &format!("addons/{id}/registry/car-data.json"),
            json!({ "records": records }).to_string().as_bytes(),
        );
        self.file("enabled.json", json!({ "enabled": [id] }).to_string().as_bytes());
    }

    pub(crate) fn build(&self, stock: &dyn Stock, stamp: &str) -> Built {
        self.build_with(stock, stamp, vec![Box::new(CarData)])
    }

    pub(crate) fn build_with(
        &self,
        stock: &dyn Stock,
        stamp: &str,
        appliers: Vec<Box<dyn build::apply::Applier>>,
    ) -> Built {
        let std_lib = Std {
            schemas: Schemas::built_in(),
            appliers,
            ..Std::default()
        };
        let game = swofty_game(stamp);
        let mut built = build::build(
            &build::build_dir(&self.0),
            &Folder::new(&self.0),
            stock,
            &game,
            &std_lib,
        )
        .unwrap();
        built
            .warnings
            .retain(|w| !w.starts_with("Swofty Std for F1 Manager 2024 is not installed"));
        built
    }
}

fn swofty_game(stamp: &str) -> Game {
    Game {
        stamp: stamp.into(),
        build: Some("1".into()),
        culture: None,
        ..Game::default()
    }
}

impl Drop for Data {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

pub(crate) fn record(t: &Table) -> Value {
    json!({
        "registry": REGISTRY,
        "key": t.year.to_string(),
        "data": {
            "year": t.year,
            "shared": t.shared,
            "hidden": t.hidden,
            "teams": t.teams.iter().map(|x| json!({ "stock": x.stock, "team": x.team })).collect::<Vec<_>>(),
        },
    })
}

#[test]
fn a_builds_record_makes_the_seasons_container_and_places_it() {
    let t = table();
    let d = Data::new("build");
    d.addon("a.season", "1.0.0", json!([record(&t)]));
    let built = d.build(&Game24::with(&t), "stock 1");
    assert!(built.problems.is_empty(), "{:?}", built.problems);
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);
    assert!(
        built
            .lines
            .iter()
            .any(|l| l.starts_with("car data 2022: 13 packages")),
        "{:?}",
        built.lines
    );
    let names: Vec<&str> = built.files.iter().map(|f| f.name.as_str()).collect();
    for ext in ["pak", "utoc", "ucas"] {
        assert!(
            names.contains(&format!("zzzz_swofty_looks2022_P.{ext}").as_str()),
            "{names:?}"
        );
    }
    let utoc = &built
        .files
        .iter()
        .find(|f| f.name == "zzzz_swofty_looks2022_P.utoc")
        .unwrap()
        .src;
    let c = Container::open(utoc, None).unwrap();
    let files: Vec<String> = c.files().iter().map(|f| f.path.clone()).collect();
    assert_eq!(files.len(), 13, "{files:?}");
    assert!(
        files.contains(&"F1Manager24/Content/Swofty/Seasons/2022/Cars/DA_CarDataAsset.uasset".to_owned())
    );
    let read = c
        .read("F1Manager24/Content/Swofty/Seasons/2022/Cars/DA_CarDataAsset.uasset")
        .unwrap();
    assert_eq!(
        Zen::parse(&read).unwrap().name,
        "/Game/Swofty/Seasons/2022/Cars/DA_CarDataAsset"
    );
    let registry = built
        .files
        .iter()
        .find(|f| f.name == "zzzz_swofty_P.pak")
        .unwrap();
    assert!(registry.src.is_file());
}

#[test]
fn a_build_without_a_season_changes_no_wheel() {
    let t = table();
    let d = Data::new("noseason");
    d.addon("a.pack", "1.0.0", json!([]));
    let built = d.build(&Game24::with(&t), "stock 1");
    assert!(built.problems.is_empty(), "{:?}", built.problems);
    assert!(!built.files.iter().any(|f| f.name.starts_with(SET_PREFIX)));
    let set = make(&t, &Game24::with(&t)).unwrap();
    assert!(
        set.iter()
            .all(|p| p.path.starts_with("F1Manager24/Content/Swofty/Seasons/2022/"))
    );
}

#[test]
fn the_same_game_and_pack_place_the_last_build_again_and_a_new_game_or_pack_builds_again() {
    let t = table();
    let d = Data::new("cache");
    d.addon("a.season", "1.0.0", json!([record(&t)]));
    let game = Game24::with(&t);
    let first = d.build(&game, "stock 1");
    assert!(!first.reused);
    let again = d.build(&Game24::default(), "stock 1");
    assert!(again.reused, "the unchanged inputs read nothing from the game");
    assert_eq!(again.files, first.files);
    let updated = d.build(&game, "stock 2");
    assert!(!updated.reused, "a game update builds again");
    d.addon("a.season", "1.0.1", json!([record(&t)]));
    let newer = d.build(&game, "stock 2");
    assert!(!newer.reused, "a new pack version builds again");
    assert!(d.build(&game, "stock 2").reused);
}

#[test]
fn a_season_that_cant_be_made_is_a_problem_that_stops_play_and_leaves_no_container() {
    let t = table();
    let d = Data::new("refuse");
    d.addon("a.season", "1.0.0", json!([record(&t)]));
    let mut game = Game24::with(&t);
    game.packages
        .remove(&format!("{STOCK_ROOT}Cars/DA_CarDataAsset.uasset"));
    let built = d.build(&game, "stock 1");
    assert!(
        built
            .problems
            .iter()
            .any(|p| p.text.contains("2022 season's car data can't be made")
                && p.text.contains("DA_CarDataAsset")
                && p.turn_off.iter().any(|c| c.id == "a.season")),
        "{:?}",
        built.problems
    );
    assert!(!built.files.iter().any(|f| f.name.starts_with(SET_PREFIX)));
    let why = build::refusal(&built.problems, &d.0.join("summary"));
    assert!(why.contains("Turn off Addon a.season"), "{why}");
}

#[test]
fn a_record_that_isnt_a_table_is_left_out_with_a_reason() {
    let t = table();
    let d = Data::new("shape");
    let mut bad = record(&t);
    bad["data"]["hidden"] = json!([]);
    d.addon("a.season", "1.0.0", json!([bad]));
    let built = d.build(&Game24::with(&t), "stock 1");
    assert!(
        built.problems.iter().any(|p| p.text.contains("hidden")),
        "{:?}",
        built.problems
    );
    assert!(!built.files.iter().any(|f| f.name.starts_with(SET_PREFIX)));
}

#[test]
fn the_registry_stays_out_of_the_runtime_records() {
    let t = table();
    let d = Data::new("registry");
    d.addon("a.season", "1.0.0", json!([record(&t)]));
    let built = d.build(&Game24::with(&t), "stock 1");
    let pak = &built
        .files
        .iter()
        .find(|f| f.name == "zzzz_swofty_P.pak")
        .unwrap()
        .src;
    let reader =
        swofty_formats::unreal::pak::PakReader::new(std::io::Cursor::new(std::fs::read(pak).unwrap()), None)
            .unwrap();
    let path = format!("{}/{}", build::ui::UI_ROOT, build::registry::PATH);
    let registry: build::registry::Registry = serde_json::from_slice(&reader.read(&path).unwrap()).unwrap();
    assert!(!registry.records.contains_key(REGISTRY));
}

/// Reads the real game and the containers a season pack ships today (made with retoc) and compares each package's
/// name map: `SWOFTY_F1M_GAME` is the game folder, `SWOFTY_F1M_RETOC_SET` the `.utoc` of the pack's `CarData<year>_P`,
/// `SWOFTY_F1M_TABLE` a JSON file with the season's `car.data` data. Run with `--ignored`.
#[test]
#[ignore = "needs the game and a season pack on this machine"]
fn the_rust_copies_match_the_retoc_ones_name_for_name() {
    let (Some(game), Some(set), Some(table)) = (
        std::env::var_os("SWOFTY_F1M_GAME"),
        std::env::var_os("SWOFTY_F1M_RETOC_SET"),
        std::env::var_os("SWOFTY_F1M_TABLE"),
    ) else {
        panic!("set SWOFTY_F1M_GAME, SWOFTY_F1M_RETOC_SET and SWOFTY_F1M_TABLE");
    };
    let table: Table = serde_json::from_slice(&std::fs::read(table).unwrap()).unwrap();
    let paks = build::stock::Paks::new(std::path::Path::new(&game));
    let ours = make(&table, &paks).unwrap_or_else(|p| panic!("{}", p.join("\n")));
    assert_eq!(ours.len(), table.package_count());
    let theirs = Container::open(std::path::Path::new(&set), None).unwrap();
    let mut seen = 0;
    let mut diffs = Vec::new();
    for p in &ours {
        let Some(file) = theirs.file(&p.path) else {
            diffs.push(format!("{} is not in the retoc set", p.path));
            continue;
        };
        let retoc = theirs.read(&file.path).unwrap();
        let (a, b) = (Zen::parse(&p.data).unwrap(), Zen::parse(&retoc).unwrap());
        seen += 1;
        if a.name != b.name {
            diffs.push(format!("{}: package name {} vs {}", p.path, a.name, b.name));
        }
        let (mut x, mut y) = (a.names.clone(), b.names.clone());
        x.sort();
        y.sort();
        if x != y {
            let only_ours: Vec<_> = x.iter().filter(|n| !y.contains(n)).collect();
            let only_theirs: Vec<_> = y.iter().filter(|n| !x.contains(n)).collect();
            diffs.push(format!(
                "{}: names differ, only ours {only_ours:?}, only retoc {only_theirs:?}",
                p.path
            ));
        }
        if a.names != b.names {
            diffs.push(format!("{}: same names, other order", p.path));
        }
        if a.exports().len() != b.exports().len() {
            diffs.push(format!(
                "{}: {} exports vs {}",
                p.path,
                a.exports().len(),
                b.exports().len()
            ));
        }
        for (e, f) in a.exports().iter().zip(b.exports()) {
            if e.name != f.name || e.public_export_hash != f.public_export_hash {
                diffs.push(format!("{}: export {} differs from {}", p.path, e.name, f.name));
            }
        }
        if a.imports != b.imports {
            diffs.push(format!(
                "{}: imports {:x?} vs {:x?}",
                p.path, a.imports, b.imports
            ));
        }
    }
    eprintln!("compared {seen} packages, {} differences", diffs.len());
    for d in &diffs {
        eprintln!("  {d}");
    }
    assert!(diffs.is_empty());
}
