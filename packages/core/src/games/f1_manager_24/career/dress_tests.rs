use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::art::{PACK_LOGO_BYTES, PACK_LOGO_SIDE, Picture, png, team_picture};
use super::dress::{Dress, Logo, team_names};
use super::tests::fixture_db;
use super::*;
use crate::games::f1_manager_24::saves::career_type;
use crate::games::f1_manager_24::saves::tests::{career_file, temp};

const ADDON: &str = "s.season";
const MCLAREN: &str = "Vodafone McLaren Mercedes";

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn records(root: &Path, file: &str, list: Value) {
    write(
        &root.join(format!("games/f1_manager_24/addons/{ADDON}/registry/{file}")),
        json!({ "records": list }).to_string().as_bytes(),
    );
}

fn enable(root: &Path, ids: &[&str]) {
    write(
        &root.join("games/f1_manager_24/enabled.json"),
        json!({ "enabled": ids }).to_string().as_bytes(),
    );
}

fn name(key: &str, career: &str, en: &str, has: Option<&str>) -> Value {
    let mut when = json!({ "career": career });
    if let Some(table) = has {
        when["save_has"] = json!(table);
    }
    json!({ "registry": "string", "key": key, "when": when, "data": { "en": en } })
}

fn pack(name_of: &str) -> PathBuf {
    let root = temp(name_of);
    let dir = root.join(format!("games/f1_manager_24/addons/{ADDON}"));
    write(
        &dir.join("swofty.json"),
        json!({ "id": ADDON, "name": "Season", "version": "1.0.0", "author": "Swofty",
                "compat": { "game": "f1_manager_24" }, "kind": "database" })
        .to_string()
        .as_bytes(),
    );
    records(
        &root,
        "career.json",
        json!([
            { "registry": "career", "key": "2012", "data": { "name": "2012", "year": 2012, "art": { "card": "c.png" } } },
            { "registry": "career", "key": "2020", "data": { "name": "2020", "year": 2020, "art": { "card": "c.png" } } }
        ]),
    );
    records(
        &root,
        "strings.json",
        json!([
            name("TeamName_F1_McLaren", "2012", MCLAREN, None),
            name(
                "TeamName_F2_Prema",
                "2012",
                "Prema Powerteam",
                Some("Custom_SW_Juniors")
            ),
            name("TeamName_F1_Ferrari", "2020", "Scuderia Ferrari 2020", None),
            name("TeamName_F1_CustomTeam", "2012", "Not Yours", None),
        ]),
    );
    let logo = |key: &str, data: Value| json!({ "registry": "image", "key": key, "when": { "career": "2012" }, "data": data });
    records(
        &root,
        "images.json",
        json!([
            logo(
                "team.1.logo-large",
                json!({ "game": "TeamLogos/Standard/Ferrari" })
            ),
            logo("team.2.logo-small", json!({ "file": "teams/small.png" })),
            logo("team.2.logo", json!({ "file": "teams/mclaren.png" })),
            logo("team.3.logo", json!({ "file": "teams/missing.png" })),
        ]),
    );
    write(&dir.join("teams/mclaren.png"), b"mclaren");
    write(&dir.join("teams/small.png"), b"small");
    enable(&root, &[ADDON]);
    root
}

fn save(root: &Path, career: Option<&str>) -> PathBuf {
    let db = fixture_db();
    let path = root.join("career.sav");
    write(&path, &career_file([&db, b"older", b"oldest"]));
    if let Some(key) = career {
        let rows = [
            ("career", format!("{ADDON}/{key}")),
            ("addon", ADDON.to_owned()),
            ("version", "1.0.0".to_owned()),
            ("year", key.to_owned()),
            ("name", key.to_owned()),
        ];
        career_type::stamp(root, &path, &rows).unwrap();
    }
    path
}

fn shown(career: &Career) -> Vec<String> {
    career.teams().unwrap().into_iter().map(|t| t.name).collect()
}

#[test]
fn a_season_career_shows_its_packs_team_names_and_writes_none_of_them() {
    let root = pack("dress-names");
    let path = save(&root, Some("2012"));
    let before = std::fs::read(&path).unwrap();
    let career = Career::open_dressed(&path, &root).unwrap();
    assert_eq!(shown(&career), ["Ferrari", MCLAREN, "Prema"]);
    assert_eq!(career.season_team().as_deref(), Some(MCLAREN));
    assert!(!career.search("vodafone", 50).unwrap().is_empty());
    assert!(!career.dirty());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(
        shown(&Career::open(&path).unwrap()),
        ["Ferrari", "McLaren", "Prema"]
    );
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn a_record_that_needs_a_table_waits_for_it() {
    let root = pack("dress-juniors");
    let career = format!("{ADDON}/2012");
    let without = Dress::of(&root, &career, &[]);
    assert!(!without.names.contains_key("[TeamName_F2_Prema]"));
    let with = Dress::of(&root, &career, &["Custom_SW_Juniors".to_owned()]);
    assert_eq!(with.names["[TeamName_F2_Prema]"], "Prema Powerteam");
    assert!(!with.names.contains_key("[TeamName_F1_CustomTeam]"));
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn logos_are_the_ones_of_the_saves_own_career_type() {
    let root = pack("dress-logos");
    let logos = Dress::of(&root, &format!("{ADDON}/2012"), &[]).logos;
    assert_eq!(logos.keys().copied().collect::<Vec<_>>(), [1, 2]);
    assert_eq!(logos[&1], Logo::Game("ferrari".to_owned()));
    let Logo::File(file) = &logos[&2] else {
        panic!("team 2 has a file");
    };
    assert_eq!(std::fs::read(file).unwrap(), b"mclaren");
    let other = Dress::of(&root, &format!("{ADDON}/2020"), &[]);
    assert!(other.logos.is_empty());
    assert_eq!(other.names.len(), 1);
    std::fs::remove_dir_all(root).ok();
}

fn square(width: u32) -> Vec<u8> {
    png(&Picture {
        width,
        height: 1,
        rgba: vec![255; width as usize * 4],
    })
    .unwrap()
}

fn drawn(file: &Path) -> Option<Vec<u8>> {
    let logo = Logo::File(file.to_owned());
    team_picture(Some(&logo), 2, |key| Some(key.into_bytes()))
}

#[test]
fn a_pack_logo_that_cannot_be_shown_leaves_the_games_own() {
    let root = temp("dress-bad-logos");
    let file = root.join("logo.png");
    let game = Some(b"mclaren".to_vec());
    assert_eq!(drawn(&file), game);
    write(&file, &square(8));
    assert_eq!(drawn(&file), Some(square(8)));
    let whole = square(8);
    write(&file, &whole[..whole.len() / 2]);
    assert_eq!(drawn(&file), game);
    write(&file, b"not a picture");
    assert_eq!(drawn(&file), game);
    write(&file, &square(PACK_LOGO_SIDE + 1));
    assert_eq!(drawn(&file), game);
    write(&file, &square(8));
    let long = std::fs::OpenOptions::new().write(true).open(&file).unwrap();
    long.set_len(PACK_LOGO_BYTES + 1).unwrap();
    assert_eq!(drawn(&file), game);
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn a_pack_picture_is_only_read_from_inside_its_folder() {
    let root = pack("dress-paths");
    let dir = root.join(format!("games/f1_manager_24/addons/{ADDON}"));
    let outside = root.join("outside.png");
    write(&outside, &square(8));
    let logo = |team: i64, file: &str| {
        json!({ "registry": "image", "key": format!("team.{team}.logo"), "when": { "career": "2012" },
                "data": { "file": file } })
    };
    records(
        &root,
        "images.json",
        json!([
            logo(1, "C:/x.png"),
            logo(2, "\\\\server\\x.png"),
            logo(3, "../../../../outside.png"),
            logo(4, outside.to_str().unwrap()),
            logo(5, "teams/mclaren.png"),
        ]),
    );
    let logos = Dress::of(&root, &format!("{ADDON}/2012"), &[]).logos;
    assert!(logos.keys().all(|team| *team == 5));
    assert_eq!(logos[&5], Logo::File(dir.join("teams").join("mclaren.png")));
    for bad in [
        "C:/x.png",
        "\\\\server\\x",
        "..",
        "a/../b.png",
        "/x.png",
        "a:b.png",
    ] {
        assert_eq!(crate::games::store::pack_path(bad), None, "{bad}");
    }
    assert_eq!(
        crate::games::store::pack_path("a\\b.png").as_deref(),
        Some("a/b.png")
    );
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn a_stock_career_and_a_pack_that_is_off_keep_the_games_names() {
    let root = pack("dress-off");
    assert_eq!(Dress::of(&root, career_type::STOCK, &[]), Dress::default());
    let stock = save(&root, None);
    let career = Career::open_dressed(&stock, &root).unwrap();
    assert_eq!(shown(&career), ["Ferrari", "McLaren", "Prema"]);
    assert_eq!(career.season_team(), None);
    enable(&root, &[]);
    assert_eq!(Dress::of(&root, &format!("{ADDON}/2012"), &[]), Dress::default());
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn the_list_of_saves_names_a_season_team_by_its_pack() {
    let root = pack("dress-list");
    let path = save(&root, Some("2012"));
    let listed = crate::games::f1_manager_24::saves::list(&root);
    let listed = career_type::typed(&root, listed);
    assert_eq!(team_names(&root, &listed)[&path], MCLAREN);
    std::fs::remove_dir_all(root).ok();
}
