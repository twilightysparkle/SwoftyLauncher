use super::*;
use crate::activation::season_ai::STOCK_TEAMS;
use crate::activation::season_ai::tests::{ai_data, archive, times_scaled, vp_block};

const SEASON: &str = "sw_2013_vehicle_package";
const BRAKE: u8 = 7;

fn laps(mass: f32, pace: f32) -> Vec<u8> {
    let speeds: Vec<f32> = (0..40).map(|i| (30.0 + (i % 8) as f32 * 8.0) * pace).collect();
    vp_block(mass, &speeds)
}

fn more_laps(mass: f32) -> Vec<u8> {
    [laps(mass, 1.0), laps(mass, 1.0)].concat()
}

/// One team's AI folder of the added track.
struct Folder {
    package: &'static str,
    team: &'static str,
    corner: f32,
    laps: Vec<u8>,
}

fn folder(package: &'static str, team: &'static str, corner: f32, laps: Vec<u8>) -> Folder {
    Folder {
        package,
        team,
        corner,
        laps,
    }
}

/// The game's teams' later data, each with corner speeds of its own.
fn later_folders(laps: impl Fn(&str) -> Vec<u8>) -> impl Iterator<Item = Folder> {
    let teams = STOCK_TEAMS.iter().enumerate();
    teams.map(move |(i, team)| folder(LATER_AI, team, 50.0 + i as f32, laps(team)))
}

/// A season's data of a track with its originals, one of which has the season's brake lines.
fn reference(dir: &Path, track: &str, variation: &str, stock_laps: &[u8]) -> Reference {
    let made = |name: &str, mass, corner, laps: &[u8], brake| {
        let file = format!("{name}-{track}-{variation}.erp");
        Original::new(archive(
            dir, &file, track, "ferrari", variation, mass, corner, laps, brake,
        ))
    };
    let season = made("season", 636.0, 36.0, &laps(636.0, 0.9), BRAKE);
    let stock = vec![
        ("williams".into(), made("other", 800.0, 90.0, stock_laps, 99)),
        ("ferrari".into(), made("stock", 800.0, 40.0, stock_laps, BRAKE)),
    ];
    Reference::new(track.into(), season, stock)
}

fn season(team: &str, refs: Vec<Reference>, later: Vec<Reference>) -> SeasonAi {
    SeasonAi {
        package: SEASON.into(),
        team: team.into(),
        refs,
        later,
    }
}

#[derive(Debug, PartialEq)]
struct Placed {
    bytes: Vec<u8>,
    from: BTreeMap<String, String>,
    scaled: BTreeMap<String, String>,
    notes: Vec<String>,
}

#[derive(Debug, PartialEq)]
struct Work {
    later_stand_ins: usize,
    scaled: usize,
}

fn run(
    name: &str,
    folders: &[Folder],
    teams: &[AiTeam],
    seasons: &dyn Fn(&Path) -> Vec<SeasonAi>,
    threads: usize,
    try_all: bool,
) -> (Placed, Work) {
    let dir = std::env::temp_dir().join(format!(
        "swofty-place-pace-{name}-{threads}-{try_all}-{}",
        std::process::id()
    ));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let pkg = TrackPackage::parse(crate::content::track_package::tests::OKAYAMA_LIKE.as_bytes()).unwrap();
    world_archive(&dir, &pkg, &[]);
    let path = dir.join(&pkg.erp);
    let base = ErpFile::open(&path).unwrap();
    let ai = folders.iter().flat_map(|f| {
        let at = format!("{}{}", ai_dir("testring", f.package, f.team), f.team);
        ai_data(&at, "medium", 800.0, f.corner, &f.laps, BRAKE)
    });
    let entries = base.erp.resources.iter().map(Entry::Copy);
    let with_ai = dir.join("with-ai.erp");
    base.write(entries.chain(ai.map(Entry::Owned)).collect(), &with_ai)
        .unwrap();
    std::fs::rename(&with_ai, &path).unwrap();
    let seasons = seasons(&dir);
    let input = PlaceInput {
        pkg: &pkg,
        dir: &dir,
        game: &dir,
        slot: None,
        cars: 0,
        worlds: &[],
        ai_teams: teams,
        season_ai: &seasons,
        split_ai: false,
        shared_ai: &BTreeSet::new(),
        cancel: &|| Ok(()),
    };
    STAND_IN_THREADS.with(|n| n.set(Some(threads)));
    TRY_ALL.with(|all| all.set(try_all));
    let placement = place(&input, &dir.join("cache"), &Packer::default());
    TRY_ALL.with(|all| all.set(false));
    STAND_IN_THREADS.with(|n| n.set(None));
    let placement = placement.unwrap();
    let placed = Placed {
        bytes: std::fs::read(placement.dir.join(&placement.archive)).unwrap(),
        from: placement.ai_aliases,
        scaled: placement.ai_scaled,
        notes: placement.notes,
    };
    let work = Work {
        later_stand_ins: TRIES.with(std::cell::Cell::get),
        scaled: seasons
            .iter()
            .map(|s| times_scaled(&s.refs) + times_scaled(&s.later))
            .sum(),
    };
    std::fs::remove_dir_all(&dir).ok();
    (placed, work)
}

/// Places the track with every donor tried and with the ones known to fail left out: the same files must come
/// out. Returns them with the work of each.
fn compared(
    name: &str,
    folders: &[Folder],
    teams: &[AiTeam],
    seasons: &dyn Fn(&Path) -> Vec<SeasonAi>,
) -> (Placed, Work, Work) {
    let (want, all) = run(name, folders, teams, seasons, 1, true);
    let (got, needed) = run(name, folders, teams, seasons, 1, false);
    assert!(got == want, "{name}: {:?} instead of {:?}", got.from, want.from);
    let (threaded, work) = run(name, folders, teams, seasons, 4, false);
    assert!(threaded == want, "{name}: another result on several threads");
    assert_eq!(work, needed, "{name}: other work on several threads");
    (got, all, needed)
}

fn key(team: &str) -> String {
    format!("{SEASON}/{team}")
}

fn scaled(teams: &[&str]) -> BTreeMap<String, String> {
    teams.iter().map(|t| (key(t), "melbourne".to_owned())).collect()
}

const TEAMS: [&str; 3] = ["alpha", "bravo", "charlie"];

fn three_teams() -> [AiTeam; 3] {
    TEAMS.map(|team| own_team(team, "mclaren"))
}

fn stock_folders(laps: &[u8]) -> impl Iterator<Item = Folder> {
    let teams = [("mclaren", 41.0), ("lotus", 42.0)];
    let laps = laps.to_vec();
    teams
        .into_iter()
        .map(move |(team, corner)| folder(STOCK_AI, team, corner, laps.clone()))
}

fn seasons_of_three(dir: &Path) -> Vec<SeasonAi> {
    let of = |team: &&str| {
        let dir = dir.join(team);
        let reference = |at: &str| {
            let dir = dir.join(at);
            std::fs::create_dir_all(&dir).unwrap();
            reference(&dir, "melbourne", "medium", &laps(800.0, 1.0))
        };
        season(team, vec![reference("refs")], vec![reference("later")])
    };
    TEAMS.iter().map(of).collect()
}

#[test]
fn a_track_the_season_fits_is_placed_with_the_same_tries() {
    let folders: Vec<Folder> = stock_folders(&laps(800.0, 1.0))
        .chain(later_folders(|_| laps(800.0, 1.0)))
        .collect();
    let (placed, all, needed) = compared("fits", &folders, &three_teams(), &seasons_of_three);
    assert_eq!(placed.scaled, scaled(&TEAMS));
    let once_each = Work {
        later_stand_ins: 0,
        scaled: 3,
    };
    assert_eq!(all, once_each);
    assert_eq!(needed, once_each);
}

#[test]
fn a_track_with_other_laps_than_the_season_is_not_tried_with_any_donor() {
    let folders: Vec<Folder> = stock_folders(&more_laps(800.0))
        .chain(later_folders(|_| more_laps(800.0)))
        .collect();
    let (placed, all, needed) = compared("other-laps", &folders, &three_teams(), &seasons_of_three);
    assert!(placed.scaled.is_empty());
    let stock = TEAMS.map(|t| (key(t), format!("{STOCK_AI}/mclaren")));
    assert_eq!(placed.from, BTreeMap::from(stock));
    let donors = 2 + STOCK_TEAMS.len();
    assert_eq!(
        all,
        Work {
            later_stand_ins: 3 * donors,
            scaled: 3 * (1 + donors),
        }
    );
    assert_eq!(
        needed,
        Work {
            later_stand_ins: 0,
            scaled: 0,
        }
    );
}

#[test]
fn a_season_whose_original_differs_is_tried_with_one_donor_a_team() {
    let folders: Vec<Folder> = stock_folders(&laps(800.0, 1.0))
        .chain(later_folders(|_| laps(800.0, 1.0)))
        .collect();
    let seasons = |dir: &Path| -> Vec<SeasonAi> {
        let of = |team: &&str| {
            let dir = dir.join(team);
            std::fs::create_dir_all(&dir).unwrap();
            let later = reference(&dir, "melbourne", "medium", &more_laps(800.0));
            season(team, Vec::new(), vec![later])
        };
        TEAMS.iter().map(of).collect()
    };
    let (placed, all, needed) = compared("other-original", &folders, &three_teams(), &seasons);
    assert!(placed.scaled.is_empty());
    let donors = 2 + STOCK_TEAMS.len();
    assert_eq!(
        all,
        Work {
            later_stand_ins: 3 * donors,
            scaled: 3 * donors,
        }
    );
    assert_eq!(
        needed,
        Work {
            later_stand_ins: 3,
            scaled: 3,
        }
    );
}

/// `level` takes the later data of a team that is called like that data's downforce level: renamed to its own
/// name, the data is of the level its season has.
#[test]
fn a_track_only_some_teams_and_donors_fit_gives_each_team_the_same_data() {
    let folders: Vec<Folder> = stock_folders(&laps(800.0, 1.0))
        .chain(later_folders(|team| match team {
            "haas" | "gm_cadillac" => laps(800.0, 1.0),
            _ => more_laps(800.0),
        }))
        .chain([STOCK_AI, LATER_AI].map(|package| folder(package, "medium", 60.0, laps(800.0, 1.0))))
        .collect();
    let teams = [
        own_team("stock", "mclaren"),
        own_team("later", "mclaren"),
        own_team("none", "mclaren"),
        own_team("low", "medium"),
        own_team("other", "mclaren"),
    ];
    let seasons = |dir: &Path| {
        let of = |team: &str, variation: &str| {
            let dir = dir.join(team);
            std::fs::create_dir_all(&dir).unwrap();
            reference(&dir, "melbourne", variation, &laps(800.0, 1.0))
        };
        vec![
            season("stock", vec![of("stock", "medium")], Vec::new()),
            season("later", Vec::new(), vec![of("later", "medium")]),
            season("none", vec![of("none", "high")], vec![of("none", "high")]),
            season("low", Vec::new(), vec![of("low", "low")]),
        ]
    };
    let (placed, all, needed) = compared("mixed", &folders, &teams, &seasons);
    let from = [
        ("stock", format!("{STOCK_AI}/mclaren")),
        ("later", format!("{LATER_AI}/haas")),
        ("none", format!("{STOCK_AI}/mclaren")),
        ("low", format!("{LATER_AI}/medium")),
        ("other", format!("{STOCK_AI}/mclaren")),
    ];
    let from = from.map(|(team, from)| (key(team), from));
    assert_eq!(placed.from, BTreeMap::from(from));
    assert_eq!(placed.scaled, scaled(&["stock", "later", "low"]));
    let haas = STOCK_TEAMS.iter().position(|t| *t == "haas").unwrap();
    assert_eq!(all.later_stand_ins, (2 + haas + 1) + (2 + STOCK_TEAMS.len()) + 1);
    assert_eq!(
        needed,
        Work {
            later_stand_ins: 2,
            scaled: 3,
        }
    );
}
