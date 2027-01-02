use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use swofty_formats::unreal::iostore::{Container, StoreEntry};
use swofty_formats::unreal::pak::PakReader;

use super::addons::{Folder, Kind, Source};
use super::core_dir::{self, CoreDir};
use super::records::{Record, Schemas};
use super::stock::Stock;
use super::*;
use crate::games::f1_manager_24::saves::tests::career_file;
use crate::games::f1_manager_24::seasons::advance::{built_packs, prepare_game_season};
use crate::games::f1_manager_24::volta;
use crate::games::{Conflict, Won};

struct Tree(PathBuf);

impl Tree {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("swofty-f1m-build-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, rel: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn data(&self) -> PathBuf {
        self.0.join("data")
    }

    fn addon(&self, id: &str, kind: serde_json::Value, extra: serde_json::Value) -> PathBuf {
        let mut m = serde_json::json!({
            "id": id,
            "name": format!("Addon {id}"),
            "version": "1.0.0",
            "author": "Swofty",
            "compat": { "game": "f1_manager_24" },
            "kind": kind,
        });
        if let serde_json::Value::Object(extra) = extra {
            m.as_object_mut().unwrap().extend(extra);
        }
        let rel = format!("data/games/f1_manager_24/addons/{id}");
        self.file(&format!("{rel}/swofty.json"), m.to_string().as_bytes());
        self.0.join(rel)
    }

    fn enable(&self, ids: &[&str]) {
        self.file(
            "data/games/f1_manager_24/enabled.json",
            serde_json::json!({ "enabled": ids }).to_string().as_bytes(),
        );
    }

    fn core(&self) -> CoreDir {
        self.file("core/core.js", b"define(['swofty/lib/slots'], function () {});");
        self.file("core/lib/slots.js", b"define([], function () { return {}; });");
        self.file("core/core.json", br#"{"core":"0.1.0"}"#);
        self.file("core/README.md", b"# The core");
        self.file(
            "core/hook/RequireConfig.js",
            b"var require = { baseUrl: 'js/', paths: { swofty: '../swofty' }, deps: ['swofty/core'] };",
        );
        CoreDir(self.0.join("core"))
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

#[derive(Default)]
struct FakeStock {
    sizes: BTreeMap<String, u64>,
    files: BTreeMap<String, Vec<u8>>,
    packages: BTreeMap<String, Vec<u8>>,
    stores: BTreeMap<String, StoreEntry>,
}

impl FakeStock {
    fn pages() -> Self {
        let mut s = Self::default();
        s.sizes
            .insert(format!("{}/{}", ui::UI_ROOT, hook::TARGET), hook::STOCK_SIZE);
        s
    }
}

impl Stock for FakeStock {
    fn size(&self, rel: &str) -> crate::Result<u64> {
        self.sizes
            .get(rel)
            .copied()
            .ok_or_else(|| crate::Error::Other(format!("{rel}: not in the fake paks")))
    }

    fn file(&self, rel: &str) -> crate::Result<Vec<u8>> {
        self.files
            .get(rel)
            .cloned()
            .ok_or_else(|| crate::Error::Other(format!("{rel}: not in the fake paks")))
    }

    fn package(&self, rel: &str) -> crate::Result<Vec<u8>> {
        self.packages
            .get(rel)
            .cloned()
            .ok_or_else(|| crate::Error::Other(format!("{rel}: not in the fake containers")))
    }

    fn store_entry(&self, rel: &str) -> crate::Result<StoreEntry> {
        self.stores
            .get(rel)
            .cloned()
            .ok_or_else(|| crate::Error::Other(format!("{rel}: no store entry in the fake containers")))
    }
}

/// Every file of a pak the build wrote, by its path below the mount root.
fn read_pak(path: &Path) -> BTreeMap<String, Vec<u8>> {
    let reader = PakReader::new(std::io::Cursor::new(std::fs::read(path).unwrap()), None).unwrap();
    reader
        .entries()
        .iter()
        .map(|e| (e.path.clone(), reader.read_entry(e).unwrap()))
        .collect()
}

fn ui_path(rel: &str) -> String {
    format!("{}/{rel}", ui::UI_ROOT)
}

/// The loader pak a build placed.
fn loader_of(built: &Built) -> PathBuf {
    built
        .files
        .iter()
        .find(|f| f.name == format!("{}.pak", hook::LOADER))
        .map(|f| f.src.clone())
        .expect("the build placed the loader pak")
}

fn game(stamp: &str) -> Game {
    Game {
        stamp: stamp.into(),
        build: Some("17356935".into()),
        culture: None,
        ..Game::default()
    }
}

fn std_of(core: Option<&CoreDir>) -> Std {
    Std {
        core: core.cloned(),
        schemas: Schemas::built_in(),
        ..Std::default()
    }
}

fn run_std(t: &Tree, stock: &FakeStock, std_lib: &Std) -> Built {
    build(
        &build_dir(&t.data()),
        &Folder::new(&t.data()),
        stock,
        &game("stock 1"),
        std_lib,
    )
    .unwrap()
}

fn run(t: &Tree, stock: &FakeStock, core: Option<&CoreDir>) -> Built {
    run_std(t, stock, &std_of(core))
}

#[test]
fn a_background_build_gives_way_to_a_waiting_addon_change() {
    use crate::games::f1_manager_24::{manifest::Manifest, play};
    use crate::games::store::Shelved;

    let t = Tree::new("gives-way");
    let core = t.core();
    t.addon("swofty.hello", "ui".into(), json!({}));
    t.enable(&["swofty.hello"]);
    let built = || {
        build(
            &build_dir(&t.data()),
            &Folder::new(&t.data()),
            &FakeStock::pages(),
            &game("stock 1"),
            &std_of(Some(&core)),
        )
    };
    let held = play::applying();
    let change = std::thread::spawn(|| drop(Manifest::changing_addons()));
    while !play::change_waits() {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let yielding = play::yielding();
    assert_eq!(built().unwrap_err().to_string(), play::GAVE_WAY);
    drop(yielding);
    drop(held);
    change.join().unwrap();
    assert!(!built().unwrap().reused);
}

#[test]
fn a_build_stopped_between_career_databases_is_built_again_whole() {
    use crate::games::f1_manager_24::play;

    let t = Tree::new("gives-way-late");
    let (stock, std_lib) = season_fixture(&t, true);
    let built = || {
        build(
            &build_dir(&t.data()),
            &Folder::new(&t.data()),
            &stock,
            &game("stock 1"),
            &std_lib,
        )
    };
    play::CHANGE_AFTER.set(Some(4));
    let yielding = play::yielding();
    assert_eq!(built().unwrap_err().to_string(), play::GAVE_WAY);
    drop(yielding);
    assert!(build_dir(&t.data()).join(careers::DIR).is_dir());
    assert!(saved(&build_dir(&t.data())).is_none());
    let whole = built().unwrap();
    assert!(!whole.reused);
    assert_eq!(whole.careers.len(), 2);
}

#[test]
fn the_registry_names_the_options_bridge_and_a_new_bridge_url_rebuilds() {
    let t = Tree::new("bridge");
    let core = t.core();
    t.addon("swofty.hello", "ui".into(), json!({}));
    t.enable(&["swofty.hello"]);
    let bridged = |url: Option<&str>| {
        build(
            &build_dir(&t.data()),
            &super::addons::Bridged::new(&Folder::new(&t.data()), url.map(str::to_owned), None, false),
            &FakeStock::pages(),
            &game("stock 1"),
            &std_of(Some(&core)),
        )
        .unwrap()
    };
    let registry_of = |built: &Built| -> registry::Registry {
        serde_json::from_slice(&read_pak(&built.files[0].src)[&ui_path(registry::PATH)]).unwrap()
    };
    let none = bridged(None);
    assert!(registry_of(&none).bridge.is_none());
    let text = String::from_utf8(read_pak(&none.files[0].src)[&ui_path(registry::PATH)].clone()).unwrap();
    assert!(!text.contains("bridge"), "{text}");

    let url = "http://127.0.0.1:47990/swofty/f1m/0123abcd/options";
    let first = bridged(Some(url));
    assert!(!first.reused);
    let named = registry_of(&first).bridge.unwrap();
    assert_eq!(named.options, url);
    assert_eq!(
        named.home.as_deref(),
        Some("http://127.0.0.1:47990/swofty/f1m/0123abcd/home")
    );
    assert_eq!(
        named.open.as_deref(),
        Some("http://127.0.0.1:47990/swofty/f1m/0123abcd/open")
    );
    assert_eq!(
        named.career.as_deref(),
        Some("http://127.0.0.1:47990/swofty/f1m/0123abcd/career")
    );
    assert!(bridged(Some(url)).reused);
    let moved = bridged(Some("http://127.0.0.1:47991/swofty/f1m/0123abcd/options"));
    assert!(!moved.reused);
    assert_eq!(
        registry_of(&moved).bridge.unwrap().options,
        "http://127.0.0.1:47991/swofty/f1m/0123abcd/options"
    );
}

#[test]
fn the_room_addons_native_list_counts_only_with_a_live_grant_and_other_addons_keep_theirs() {
    let t = Tree::new("live-native");
    let core = t.core();
    let mp = crate::games::f1_manager_24::multiplayer::ADDON_ID;
    t.addon(mp, "ui".into(), json!({ "native": ["career.live", "race.read"] }));
    t.addon("swofty.reader", "ui".into(), json!({ "native": ["race.read"] }));
    t.enable(&[mp, "swofty.reader"]);
    let folder = Folder::new(&t.data());
    let built = |live: bool| {
        let source = super::addons::Bridged::new(&folder, None, None, live);
        let b = build(
            &build_dir(&t.data()),
            &source,
            &FakeStock::pages(),
            &game("stock 1"),
            &std_of(Some(&core)),
        )
        .unwrap();
        (b, source.held())
    };
    let reader = ("swofty.reader".to_owned(), vec!["race.read".to_owned()]);
    let (plain, held) = built(false);
    assert_eq!(
        plain.native,
        std::slice::from_ref(&reader),
        "no grant: the room addon arms nothing"
    );
    assert_eq!(held, ["career.live", "race.read"]);
    let (live, held) = built(true);
    assert!(!live.reused, "a live start never reuses a plain build");
    assert!(held.is_empty());
    assert_eq!(
        live.native,
        [
            (mp.to_owned(), vec!["career.live".to_owned(), "race.read".into()]),
            reader.clone()
        ]
    );
    let (again, _) = built(false);
    assert!(!again.reused, "nor a plain start a live build");
    assert_eq!(again.native, [reader]);

    t.addon(mp, "ui".into(), json!({}));
    let (none, held) = built(false);
    assert!(held.is_empty(), "a room addon with no native list holds nothing");
    assert_eq!(none.native.len(), 1);
}

#[test]
fn a_build_arms_the_room_addon_only_with_a_fresh_grant_for_its_game_folder() {
    use crate::games::f1_manager_24::native;
    let t = Tree::new("room-armed");
    let game = t.0.join("game");
    std::fs::create_dir_all(&game).unwrap();
    let now = 1_800_000_000;
    assert!(room_armed(&game, now).is_none(), "no grant");

    let g = native::write_grant(&game, &["career.live"], Some("F1-ABC123"), now, 3600).unwrap();
    assert!(g.is_for(&game));
    assert_eq!(
        g.game.as_deref(),
        Some(
            std::fs::canonicalize(&game)
                .unwrap()
                .display()
                .to_string()
                .as_str()
        ),
        "the folder is kept canonical"
    );
    assert_eq!(g.owner, native::Owner::current());
    assert_eq!(
        room_armed(&game, now + 5).unwrap().nonce,
        g.nonce,
        "a fresh grant"
    );
    assert!(
        room_armed(&game, now + native::GRANT_PICKUP + 1).is_none(),
        "a grant no start picked up in time is stale"
    );
    assert!(room_armed(&game, now + 3600).is_none(), "an expired one");

    let other = t.0.join("other");
    std::fs::create_dir_all(native::native_dir(&other)).unwrap();
    std::fs::copy(native::grant_path(&game), native::grant_path(&other)).unwrap();
    assert!(
        room_armed(&other, now + 5).is_none(),
        "a grant written for another game folder"
    );
    let plain = native::grant(&["career.live"], None, now, 3600).unwrap();
    crate::write_json(&native::grant_path(&other), &plain).unwrap();
    assert!(
        room_armed(&other, now + 5).is_none(),
        "nor one that names no folder"
    );

    native::write_grant(&game, &[], None, now, 3600).unwrap();
    assert!(room_armed(&game, now + 5).is_none(), "an empty grant");
    std::fs::write(native::grant_path(&game), b"{ not json").unwrap();
    assert!(room_armed(&game, now + 5).is_none(), "an unreadable one");

    native::write_grant(&game, &["race.puppet"], None, now, 3600).unwrap();
    assert!(room_armed(&game, now + 5).is_some());
    assert!(native::revoke_grant(&game).unwrap());
    assert!(room_armed(&game, now + 5).is_none(), "revoked");

    native::write_grant(&game, &["race.puppet"], None, now, 3600).unwrap();
    let slashed = PathBuf::from(format!("{}/", game.display()));
    assert!(
        room_armed(&slashed, now + 5).is_some(),
        "a trailing slash names the same folder"
    );
    #[cfg(unix)]
    {
        let link = t.0.join("library-link");
        std::os::unix::fs::symlink(&game, &link).unwrap();
        assert!(
            room_armed(&link, now + 5).is_some(),
            "nor does a library reached through a symlink deny a real session"
        );
    }
    let gone = native::Grant {
        game: Some(t.0.join("gone").display().to_string()),
        ..native::read_grant(&game).unwrap()
    };
    crate::write_json(&native::grant_path(&game), &gone).unwrap();
    assert!(
        room_armed(&game, now + 5).is_none(),
        "a grant naming a folder that isn't there falls back to the text, and denies"
    );
}

#[test]
fn the_registry_carries_the_home_data_and_the_pak_its_pictures() {
    let t = Tree::new("home");
    let core = t.core();
    let pics = t.data().join("pics");
    std::fs::create_dir_all(&pics).unwrap();
    std::fs::write(pics.join("a.png"), b"\x89PNG avatar").unwrap();
    std::fs::write(pics.join("t.jpg"), [0xff, 0xd8, 7]).unwrap();
    let home = crate::games::f1_manager_24::home::Home::read(crate::home::State {
        schema: 1,
        launcher_version: "1.11.7".into(),
        discord: crate::home::Discord {
            signed_in: true,
            name: "swofty".into(),
            avatar: Some(pics.join("a.png").to_string_lossy().into_owned()),
        },
        video: Some(crate::home::VideoCard {
            title: "Latest".into(),
            url: "https://youtu.be/abc".into(),
            thumbnail: pics.join("t.jpg").to_string_lossy().into_owned(),
        }),
        online: None,
    });
    let built = build(
        &build_dir(&t.data()),
        &super::addons::Bridged::new(&Folder::new(&t.data()), None, Some(home), false),
        &FakeStock::pages(),
        &game("stock 1"),
        &std_of(Some(&core)),
    )
    .unwrap();
    let pak = read_pak(&built.files[0].src);
    let registry: registry::Registry = serde_json::from_slice(&pak[&ui_path(registry::PATH)]).unwrap();
    let home = registry.home.unwrap();
    assert_eq!(home["discord"]["name"], "swofty");
    assert_eq!(home["discord"]["avatar"], "swofty/home/avatar.png");
    assert_eq!(home["video"]["thumbnail"], "swofty/home/thumbnail.jpg");
    assert!(home.get("online").is_none());
    assert_eq!(pak[&ui_path("swofty/home/avatar.png")], b"\x89PNG avatar");
    assert_eq!(pak[&ui_path("swofty/home/thumbnail.jpg")], [0xff, 0xd8, 7]);
}

#[test]
fn a_std_lib_whose_schemas_folder_is_missing_or_unreadable_makes_every_build_refuse_naming_the_folder() {
    let t = Tree::new("schemas-missing");
    let core = t.core();
    let folder = core.0.join(core_dir::SCHEMAS);
    let missing = schemas_problems(&core, None, &[]);
    assert_eq!(missing.len(), 1, "{missing:?}");
    assert!(
        missing[0].contains(&folder.display().to_string()) && missing[0].contains("is missing"),
        "{missing:?}"
    );
    let elsewhere = t.0.join("nowhere");
    assert!(schemas_problems(&core, Some(&elsewhere), &[])[0].contains(&elsewhere.display().to_string()));

    t.file("core/schemas/thing.json", b"{ not json");
    t.file("core/schemas/fine.json", br#"{"type":"object"}"#);
    let (_, warnings) = Schemas::built_in().with_dir(&folder);
    let unreadable = schemas_problems(&core, Some(&folder), &warnings);
    assert_eq!(unreadable.len(), 1, "{unreadable:?}");
    assert!(
        unreadable[0].contains(&folder.display().to_string())
            && unreadable[0].contains("the thing registry's schema can't be read"),
        "{unreadable:?}"
    );
    std::fs::remove_file(folder.join("thing.json")).unwrap();
    let (_, warnings) = Schemas::built_in().with_dir(&folder);
    assert!(schemas_problems(&core, Some(&folder), &warnings).is_empty());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o000)).unwrap();
        let locked = std::fs::read_dir(&folder).is_err();
        let problems = schemas_problems(&core, Some(&folder), &[]);
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        if locked {
            assert!(problems[0].contains("can't be read"), "{problems:?}");
        }
    }

    t.addon("a.on", "ui".into(), json!({}));
    t.enable(&["a.on"]);
    let std_lib = Std {
        problems: missing.clone(),
        ..std_of(Some(&core))
    };
    let built = run_std(&t, &FakeStock::pages(), &std_lib);
    let texts = |b: &Built| b.problems.iter().map(|p| p.text.clone()).collect::<Vec<_>>();
    assert_eq!(texts(&built), missing);
    assert!(built.problems[0].turn_off.is_empty());
    let summary = build_dir(&t.data()).join(SAVED_FILE);
    let reused = run_std(&t, &FakeStock::pages(), &std_lib);
    assert!(reused.reused);
    assert_eq!(texts(&reused), missing);
    let text = refusal(&built.problems, &summary);
    assert!(
        text.contains("isn't whole") && text.contains(&folder.display().to_string()),
        "{text}"
    );
    assert!(!text.contains("Turn off"), "{text}");
    assert_eq!(lines(&built.problems), missing);
    assert!(run(&t, &FakeStock::pages(), Some(&core)).problems.is_empty());
}

#[test]
fn a_build_names_every_record_it_left_out_unless_its_addon_is_off_and_play_sees_the_same_before_building() {
    let t = Tree::new("problems");
    let core = t.core();
    let records = |id: &str| {
        t.file(
            &format!("data/games/f1_manager_24/addons/{id}/registry/r.json"),
            json!({ "records": [
                { "registry": "thing", "key": "good", "data": { "n": 1 } },
                { "registry": "thing", "key": "bad", "data": { "n": "one" } },
                { "registry": "nope", "key": "x", "data": {} },
                { "registry": "thing", "layer": "b.off/good", "data": { "n": 2 } }
            ] })
            .to_string()
            .as_bytes(),
        );
    };
    t.addon("a.on", "ui".into(), json!({}));
    t.addon("b.off", "ui".into(), json!({}));
    records("a.on");
    records("b.off");
    t.enable(&["a.on", "c.gone"]);
    let mut std_lib = std_of(Some(&core));
    std_lib.schemas.insert(
        "thing",
        json!({ "type": "object", "properties": { "n": { "type": "number" } } }),
    );

    let built = run_std(&t, &FakeStock::pages(), &std_lib);
    let texts: Vec<&str> = built.problems.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(texts.len(), 3, "{texts:?}");
    assert!(texts[0].starts_with("c.gone is left out"), "{texts:?}");
    assert!(
        texts[1].starts_with("a.on: registry/r.json: thing bad is left out"),
        "{texts:?}"
    );
    assert_eq!(
        texts[2],
        "a.on: registry/r.json: nope x is left out: this launcher doesn't know the nope registry"
    );
    let culprits: Vec<(&str, &str)> = built
        .problems
        .iter()
        .flat_map(|p| p.turn_off.iter().map(|c| (c.id.as_str(), c.name.as_str())))
        .collect();
    assert_eq!(
        culprits,
        [
            ("c.gone", "c.gone"),
            ("a.on", "Addon a.on"),
            ("a.on", "Addon a.on")
        ]
    );
    assert!(built.problems.iter().all(|p| !p.late));
    assert_eq!(
        way_out(&built.problems).as_deref(),
        Some("Turn off c.gone and Addon a.on in the Library to play without them.")
    );
    assert!(
        built
            .warnings
            .iter()
            .any(|w| w.contains("the thing layer on b.off/good is left out: no addon on has that record")),
        "{:?}",
        built.warnings
    );
    assert!(built.problems.iter().all(|p| !p.text.contains("b.off")));
    let dir = build_dir(&t.data());
    assert_eq!(
        problems_with(&Folder::new(&t.data()), &std_lib, &dir),
        built.problems
    );
    let reused = run_std(&t, &FakeStock::pages(), &std_lib);
    assert!(reused.reused);
    assert_eq!(reused.problems, built.problems);

    let many: Vec<Problem> = (1..=7)
        .map(|i| Problem {
            text: format!("record {i} is left out"),
            turn_off: vec![Culprit {
                id: "a.on".into(),
                name: "Addon a.on".into(),
            }],
            late: false,
            either: false,
        })
        .collect();
    let culprit = |name: &str| Culprit {
        id: name.into(),
        name: name.into(),
    };
    let clash = Problem {
        text: String::new(),
        turn_off: vec![culprit("One"), culprit("Two")],
        late: false,
        either: true,
    };
    assert_eq!(
        way_out(std::slice::from_ref(&clash)).as_deref(),
        Some("Turn off one of One and Two in the Library to play.")
    );
    assert_eq!(
        way_out(&[many[0].clone(), clash]).as_deref(),
        Some("Turn off Addon a.on and one of One and Two in the Library to play without them.")
    );
    let summary = dir.join(SAVED_FILE);
    let text = refusal(&many, &summary);
    assert!(
        text.contains("record 5 is left out") && !text.contains("record 6"),
        "{text}"
    );
    assert!(
        text.ends_with(&format!(
            "and 2 more, all listed in {}. Turn off Addon a.on in the Library to play without it.",
            summary.display()
        )),
        "{text}"
    );
    assert_eq!(
        lines(&many[..1]),
        [
            "record 1 is left out",
            "Turn off Addon a.on in the Library to play without it."
        ]
    );

    std::fs::remove_file(t.data().join("games/f1_manager_24/addons/a.on/registry/r.json")).unwrap();
    t.enable(&["a.on"]);
    assert!(problems_with(&Folder::new(&t.data()), &std_lib, &dir).is_empty());
    assert!(run_std(&t, &FakeStock::pages(), &std_lib).problems.is_empty());
}

#[test]
fn a_track_or_database_change_left_out_while_building_names_its_addon_and_a_movie_stays_a_warning() {
    let t = Tree::new("late");
    let core = t.core();
    t.addon("a.track", "track".into(), json!({}));
    record_file(
        &t,
        "a.track",
        "track.json",
        json!([{ "registry": "track", "key": "rev", "data": {
            "slot": "sochi", "base": "bahrain", "layout": "reverse", "name": "Bahrain Reverse" } }]),
    );
    t.addon("d.db", "ui".into(), json!({}));
    record_file(
        &t,
        "d.db",
        "db.json",
        json!([
            { "registry": "db", "key": "gone", "data": { "sql": "missing.sql" } },
            { "registry": "db", "key": "laps", "data": { "sql": ["UPDATE Races_Tracks SET Laps = 3"] } }
        ]),
    );
    t.addon("m.mov", "ui".into(), json!({}));
    record_file(
        &t,
        "m.mov",
        "movies.json",
        json!([
            { "registry": "movie", "key": "credits", "data": { "file": "movies/intro.mp4" } },
            { "registry": "movie", "key": "startup", "data": { "file": "../outside.mp4" } }
        ]),
    );
    t.enable(&["a.track", "d.db", "m.mov"]);
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/f1_manager_24/std/schemas");
    let mut std_lib = Std {
        appliers: apply::appliers(),
        ..std_of(Some(&core))
    };
    std_lib
        .schemas
        .insert("track", crate::read_json(&repo.join("track.json")).unwrap());

    let built = run_std(&t, &FakeStock::pages(), &std_lib);
    let late: Vec<(&str, Vec<&str>)> = built
        .problems
        .iter()
        .map(|p| {
            assert!(p.late, "{p:?}");
            (
                p.text.as_str(),
                p.turn_off.iter().map(|c| c.name.as_str()).collect(),
            )
        })
        .collect();
    assert_eq!(late.len(), 3, "{late:#?}");
    assert!(
        late[0]
            .0
            .starts_with("a.track: registry/track.json: track rev is left out: ")
            && late[0].1 == ["Addon a.track"],
        "{late:#?}"
    );
    assert!(
        late[1]
            .0
            .starts_with("d.db/gone: its database change is left out: registry/db.json: sql missing.sql")
            && late[1].1 == ["Addon d.db"],
        "{late:#?}"
    );
    assert!(
        late[2]
            .0
            .starts_with("the database changes of d.db are left out: ")
            && late[2].1 == ["Addon d.db"],
        "{late:#?}"
    );
    for movie in ["movie credits is left out", "movie startup is left out"] {
        assert!(
            built.warnings.iter().any(|w| w.contains(movie)),
            "no {movie:?} in {:#?}",
            built.warnings
        );
        assert!(built.problems.iter().all(|p| !p.text.contains(movie)));
    }
    let text = refusal(&built.problems, &build_dir(&t.data()).join(SAVED_FILE));
    assert!(
        text.ends_with("Turn off Addon a.track and Addon d.db in the Library to play without them."),
        "{text}"
    );

    let dir = build_dir(&t.data());
    let card = problems_with(&Folder::new(&t.data()), &std_lib, &dir);
    assert_eq!(card, built.problems);
    t.enable(&["a.track", "m.mov"]);
    let card = problems_with(&Folder::new(&t.data()), &std_lib, &dir);
    assert_eq!(card, built.problems[..1]);
    assert_eq!(
        lines(&card)[1],
        "Turn off Addon a.track in the Library to play without it."
    );
    t.enable(&["m.mov"]);
    assert!(problems_with(&Folder::new(&t.data()), &std_lib, &dir).is_empty());
    assert!(run_std(&t, &FakeStock::pages(), &std_lib).problems.is_empty());
}

#[test]
fn the_generated_pak_holds_the_core_its_loader_the_addons_and_the_registry() {
    let t = Tree::new("whole");
    let core = t.core();
    t.addon(
        "swofty.hello",
        "ui".into(),
        serde_json::json!({ "options": [{ "id": "corner", "default": "top-left" }] }),
    );
    t.file(
        "data/games/f1_manager_24/addons/swofty.hello/ui/swofty/addons/swofty.hello/main.js",
        b"define([], 1);",
    );
    t.file(
        "data/games/f1_manager_24/addon-data/swofty.hello/options.json",
        br#"{"corner":"bottom-right"}"#,
    );
    t.enable(&["swofty.hello"]);
    let built = run(&t, &FakeStock::pages(), Some(&core));

    assert_eq!(
        built.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["zzzz_swofty_P.pak", "zzzz_swofty_loader_9999_P.pak"]
    );
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);
    let pak = read_pak(&built.files[0].src);
    assert_eq!(
        pak[&ui_path("swofty/core.js")],
        b"define(['swofty/lib/slots'], function () {});"
    );
    assert!(pak.contains_key(&ui_path("swofty/lib/slots.js")));
    assert!(!pak.contains_key(&ui_path("swofty/README.md")));
    assert_eq!(
        pak[&ui_path("swofty/addons/swofty.hello/main.js")],
        b"define([], 1);"
    );

    let registry: registry::Registry = serde_json::from_slice(&pak[&ui_path(registry::PATH)]).unwrap();
    assert_eq!(registry.core.as_deref(), Some("0.1.0"));
    assert_eq!(registry.game_build.as_deref(), Some("17356935"));
    assert_eq!(registry.addons.len(), 1);
    let entry = &registry.addons[0];
    assert_eq!(entry.entry.as_deref(), Some("swofty/addons/swofty.hello/main.js"));
    assert_eq!(entry.options["corner"], "bottom-right");
    assert_eq!(entry.kind, ["ui"]);

    assert!(!pak.contains_key(&ui_path(hook::TARGET)));
    assert!(!pak.keys().any(|k| k.contains("swofty/hook")));
    let loader = read_pak(&built.files[1].src);
    assert_eq!(loader.len(), 1);
    assert_eq!(
        loader[&ui_path(hook::TARGET)],
        std::fs::read(core.0.join("hook/RequireConfig.js")).unwrap()
    );
}

#[test]
fn two_addons_replacing_one_stock_file_conflict_and_the_pick_or_the_later_one_wins() {
    let t = Tree::new("clash");
    for id in ["a.first", "b.second"] {
        t.addon(id, "ui".into(), serde_json::Value::Null);
        t.file(
            &format!("data/games/f1_manager_24/addons/{id}/ui/js/project/RaceView.js"),
            id.as_bytes(),
        );
    }
    t.file(
        "data/games/f1_manager_24/addons/a.first/ui/swofty/addons/b.second/x.js",
        b"no",
    );
    t.file("data/games/f1_manager_24/addons/a.first/ui/swofty/core.js", b"no");
    t.enable(&["a.first", "b.second"]);
    let built = run(&t, &FakeStock::pages(), None);

    assert_eq!(
        built.conflicts,
        [Conflict {
            registry: ui::UI_FILE.into(),
            target: "js/project/RaceView.js".into(),
            addons: vec!["a.first".into(), "b.second".into()],
            winner: "b.second".into(),
            by: Won::LoadOrder,
        }]
    );
    let pak = read_pak(&built.files[0].src);
    assert_eq!(pak[&ui_path("js/project/RaceView.js")], b"b.second");
    assert!(!pak.contains_key(&ui_path("swofty/addons/b.second/x.js")));
    assert!(!pak.contains_key(&ui_path("swofty/core.js")));
    assert!(
        built
            .warnings
            .iter()
            .any(|w| w.contains("b.second has it as it loads later")),
        "{:?}",
        built.warnings
    );
    assert!(
        built
            .warnings
            .iter()
            .any(|w| w.contains("ui/swofty/core.js is left out"))
    );
    assert!(
        built
            .warnings
            .iter()
            .any(|w| w.contains("not installed with this launcher"))
    );

    t.file(
        "data/games/f1_manager_24/picks.json",
        br#"{"picks":{"ui.file/js/project/RaceView.js":"a.first"}}"#,
    );
    let picked = run(&t, &FakeStock::pages(), None);
    assert!(!picked.reused);
    assert_eq!(picked.conflicts[0].winner, "a.first");
    assert_eq!(picked.conflicts[0].by, Won::Pick);
    assert_eq!(
        read_pak(&picked.files[0].src)[&ui_path("js/project/RaceView.js")],
        b"a.first"
    );
}

#[test]
fn the_cores_loader_wins_over_an_addons_and_a_changed_stock_config_is_a_warning() {
    let t = Tree::new("hook");
    let core = t.core();
    t.addon("x.config", "ui".into(), serde_json::Value::Null);
    t.file(
        "data/games/f1_manager_24/addons/x.config/ui/js/config/RequireConfig.js",
        b"var require = {};",
    );
    t.file(
        "data/games/f1_manager_24/addons/x.config/ui/js/config/FontConfig.js",
        b"fonts",
    );
    t.enable(&["x.config"]);
    let mut stock = FakeStock::pages();
    stock
        .sizes
        .insert(format!("{}/{}", ui::UI_ROOT, hook::TARGET), 120);
    let built = run(&t, &stock, Some(&core));

    let pak = read_pak(&built.files[0].src);
    assert!(!pak.contains_key(&ui_path(hook::TARGET)));
    assert!(read_pak(&loader_of(&built))[&ui_path(hook::TARGET)].starts_with(b"var require = { baseUrl"));
    assert_eq!(pak[&ui_path("js/config/FontConfig.js")], b"fonts");
    assert!(
        built
            .warnings
            .iter()
            .any(|w| w.starts_with("x.config: ui/js/config/RequireConfig.js is left out")),
        "{:?}",
        built.warnings
    );
    assert!(
        built.warnings.iter().any(|w| w.contains("is 120 bytes")),
        "{:?}",
        built.warnings
    );

    let without = run(&t, &FakeStock::default(), None);
    let pak = read_pak(&without.files[0].src);
    assert_eq!(pak[&ui_path(hook::TARGET)], b"var require = {};");
}

#[test]
fn a_core_without_its_loader_is_a_warning() {
    let t = Tree::new("nohook");
    let core = t.core();
    std::fs::remove_file(core.0.join("hook/RequireConfig.js")).unwrap();
    t.enable(&[]);
    let built = run(&t, &FakeStock::pages(), Some(&core));
    assert_eq!(
        built.warnings,
        ["the core has no hook/RequireConfig.js, so the game won't load it"]
    );
}

/// A pak at `rel` below `t` with `files` (paths below `/Game/UIGameface/`), the way a player's UI mod is made.
fn ui_mod(t: &Tree, rel: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let mut w = swofty_formats::unreal::pak::PakWriter::new(MOUNT);
    for (path, bytes) in files {
        w.add(ui_path(path), bytes.to_vec());
    }
    t.file(rel, &w.to_bytes().unwrap())
}

#[test]
fn the_mount_order_is_the_exes_folder_base_plus_100_per_chunk_version() {
    use mount::{Folder, order};
    assert_eq!(order(Folder::Content, "pakchunk0-Windows.pak"), 3);
    assert_eq!(order(Folder::Content, "pakchunk10-ModernUI_P.pak"), 103);
    assert_eq!(order(Folder::Content, "paks/CarData2020_P.pak"), 103);
    assert_eq!(
        order(Folder::Content, "~mods/UI_Driver Attributes (Mentality)_P.pak"),
        103
    );
    assert_eq!(order(Folder::Content, "F1Manager24-Patch_P.pak"), 104);
    assert_eq!(order(Folder::Saved, "zzzz_swofty_P.pak"), 101);
    assert_eq!(order(Folder::Saved, "plain.pak"), 1);
    assert_eq!(order(Folder::Content, "mod_2_P.pak"), 303);
    assert_eq!(order(Folder::Content, "mod_0_P.pak"), 103);
    assert_eq!(order(Folder::Content, "mod_-3_P.pak"), 103);
    assert_eq!(order(Folder::Content, "mod_1.5_P.pak"), 203);
    assert_eq!(order(Folder::Content, "mod__P.pak"), 103);
    assert_eq!(order(Folder::Saved, "zzzz_swofty_a.b_2_P.pak"), 301);
    assert_eq!(order(Folder::Saved, &format!("{}.pak", hook::LOADER)), 1_000_001);
    assert_eq!(
        order(Folder::Content, &format!("~mods/{}.pak", hook::LOADER)),
        1_000_003
    );
    assert!(order(Folder::Saved, &format!("{}.pak", hook::LOADER)) > order(Folder::Content, "x_9998_P.pak"));
}

#[test]
fn a_players_ui_mod_with_its_own_loader_config_goes_in_front_of_the_cores_in_the_loader_pak() {
    let t = Tree::new("rival");
    let core = t.core();
    t.enable(&[]);
    let theirs: &[u8] = b"var require = {\r\n    baseUrl: 'js/',\r\n    paths: { swap: '../swap' },\r\n    deps: ['swap/main']\r\n};\r\n";
    ui_mod(
        &t,
        "game/Content/Paks/SwapDrivers_UI_P.pak",
        &[(hook::TARGET, theirs), ("swap/main.js", b"define([], 1);")],
    );
    ui_mod(
        &t,
        "game/Content/Paks/a_mod_P.pak",
        &[(hook::TARGET, b"var require = { paths: {} };")],
    );
    ui_mod(
        &t,
        "game/Content/Paks/paks/Pages_P.pak",
        &[("Frontend.html", b"<html></html>")],
    );
    ui_mod(
        &t,
        "game/Content/Paks/Logos_P.pak",
        &[("img/logo.svg", b"<svg/>")],
    );
    ui_mod(
        &t,
        "game/Content/Paks/pakchunk0-Windows.pak",
        &[(hook::TARGET, b"stock")],
    );
    t.file("game/Content/Paks/Broken_P.pak", b"not a pak");
    t.file("game/Content/Paks/._a_mod_P.pak", b"\0\x05\x16\x07");
    ui_mod(
        &t,
        "saved/Paks/zzzz_swofty_P.pak",
        &[(hook::TARGET, b"ours from before")],
    );

    let (rivals, unread) = hook::rivals_in(&t.0.join("game/Content/Paks"), Some(&t.0.join("saved/Paks")));
    assert_eq!(
        rivals
            .iter()
            .map(|r| (r.pak.as_str(), r.order))
            .collect::<Vec<_>>(),
        [
            ("SwapDrivers_UI_P.pak", 103),
            ("paks/Pages_P.pak", 103),
            ("a_mod_P.pak", 103)
        ]
    );
    assert_eq!(rivals[1].files, ["Frontend.html"]);
    assert_eq!(rivals[0].config.as_deref(), Some(theirs));
    assert_eq!(
        unread,
        ["Broken_P.pak can't be read to check it for the files Swofty Std needs"]
    );

    let with = |rivals: Vec<hook::Rival>| {
        let game = Game {
            rivals,
            ..game("stock 1")
        };
        build(
            &build_dir(&t.data()),
            &Folder::new(&t.data()),
            &FakeStock::pages(),
            &game,
            &std_of(Some(&core)),
        )
        .unwrap()
    };
    let built = with(rivals.clone());
    let ours = std::fs::read(core.0.join("hook/RequireConfig.js")).unwrap();
    let loader = read_pak(&loader_of(&built));
    let mut want = theirs.to_vec();
    want.extend_from_slice(b"\n;\n");
    want.extend_from_slice(&ours);
    assert_eq!(loader[&ui_path(hook::TARGET)], want);
    assert!(
        built.lines.iter().any(|l| l
            == "loader: behind the js/config/RequireConfig.js of SwapDrivers_UI_P.pak (mount order 103), which the game would use without it; the core keeps its settings"),
        "{:?}",
        built.lines
    );
    assert!(
        built.lines.iter().any(|l| l
            == "loader: zzzz_swofty_loader_9999_P.pak (mount order 1000003) holds the core's js/config/RequireConfig.js"),
        "{:?}",
        built.lines
    );
    assert_eq!(
        built.warnings,
        [
            "paks/Pages_P.pak (mount order 103) replaces the game's Frontend.html, which load Swofty Core in every view; if SWOFTY doesn't show in game, take it out of the Paks folder"
        ]
    );

    let gone = with(Vec::new());
    assert!(!gone.reused);
    assert_eq!(read_pak(&loader_of(&gone))[&ui_path(hook::TARGET)], ours);
    assert!(with(Vec::new()).reused);
}

#[test]
fn the_highest_mount_order_picks_the_players_config_and_one_over_the_loader_is_a_warning() {
    let t = Tree::new("rival-order");
    let core = t.core();
    t.enable(&[]);
    ui_mod(
        &t,
        "game/Content/Paks/zz_low_P.pak",
        &[(hook::TARGET, b"var require = { low: 1 };")],
    );
    ui_mod(
        &t,
        "game/Content/Paks/mod_4_P.pak",
        &[(hook::TARGET, b"var require = { high: 1 };")],
    );
    ui_mod(
        &t,
        "game/Content/Paks/top_99999_P.pak",
        &[(hook::TARGET, b"var require = { top: 1 };")],
    );
    let (rivals, _) = hook::rivals_in(&t.0.join("game/Content/Paks"), None);
    assert_eq!(
        rivals
            .iter()
            .map(|r| (r.pak.as_str(), r.order))
            .collect::<Vec<_>>(),
        [
            ("top_99999_P.pak", 10_000_003),
            ("mod_4_P.pak", 503),
            ("zz_low_P.pak", 103)
        ]
    );
    let lower = Game {
        rivals: rivals[1..].to_vec(),
        ..game("stock 1")
    };
    let built = build(
        &build_dir(&t.data()),
        &Folder::new(&t.data()),
        &FakeStock::pages(),
        &lower,
        &std_of(Some(&core)),
    )
    .unwrap();
    assert!(
        read_pak(&loader_of(&built))[&ui_path(hook::TARGET)].starts_with(b"var require = { high: 1 };\n;\n")
    );
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);

    let all = Game {
        rivals,
        ..game("stock 1")
    };
    let built = build(
        &build_dir(&t.data()),
        &Folder::new(&t.data()),
        &FakeStock::pages(),
        &all,
        &std_of(Some(&core)),
    )
    .unwrap();
    assert!(read_pak(&loader_of(&built))[&ui_path(hook::TARGET)].starts_with(b"var require = { top: 1 };"));
    assert_eq!(
        built.warnings,
        [
            "top_99999_P.pak (mount order 10000003) outranks Swofty Std's loader zzzz_swofty_loader_9999_P.pak (mount order 1000003) with its own js/config/RequireConfig.js: SWOFTY won't start in game while it is in the Paks folder"
        ]
    );
}

#[test]
fn the_loader_merges_once_and_a_pak_addons_config_counts_by_its_placed_name() {
    let ours = b"var require = (function () { return { deps: ['swofty/core'] }; })();";
    assert_eq!(hook::merged(ours, None), ours);
    assert_eq!(hook::merged(ours, Some(ours)), ours);
    assert_eq!(
        hook::merged(b"\xEF\xBB\xBFours", Some(b"\xEF\xBB\xBFtheirs")),
        b"\xEF\xBB\xBFtheirs\n;\nours"
    );
    let rivals = [hook::Rival {
        pak: "a_P.pak".into(),
        order: 103,
        config: Some(b"a".to_vec()),
        ..hook::Rival::default()
    }];
    let own = [(201, "zzzz_swofty_x_1_P.pak".to_owned(), b"x".to_vec())];
    let (pak, order, config) = hook::winning(&rivals, &own).unwrap();
    assert_eq!(
        (pak.as_str(), order, config),
        ("zzzz_swofty_x_1_P.pak", 201, &b"x"[..])
    );
    let (pak, _, _) = hook::winning(&rivals, &[]).unwrap();
    assert_eq!(pak, "a_P.pak");
    assert!(hook::winning(&[], &[]).is_none());
}

#[test]
fn the_same_inputs_reuse_the_build_and_any_change_builds_again_byte_for_byte() {
    let t = Tree::new("cache");
    let core = t.core();
    t.addon("a.one", "ui".into(), serde_json::Value::Null);
    t.file(
        "data/games/f1_manager_24/addons/a.one/ui/swofty/addons/a.one/main.js",
        b"1",
    );
    t.enable(&["a.one"]);
    let stock = FakeStock::pages();
    let first = run(&t, &stock, Some(&core));
    assert!(!first.reused);
    let bytes = std::fs::read(&first.files[0].src).unwrap();

    let again = run(&t, &stock, Some(&core));
    assert!(again.reused);
    assert_eq!(again.files, first.files);

    t.file(
        "data/games/f1_manager_24/addon-data/a.one/options.json",
        br#"{"x":1}"#,
    );
    let changed = run(&t, &stock, Some(&core));
    assert!(!changed.reused);
    assert_ne!(changed.hash, first.hash);

    std::fs::remove_file(t.data().join("games/f1_manager_24/addon-data/a.one/options.json")).unwrap();
    std::fs::remove_file(t.data().join("games/f1_manager_24/build/built.json")).unwrap();
    let rebuilt = run(&t, &stock, Some(&core));
    assert!(!rebuilt.reused);
    assert_eq!(std::fs::read(&rebuilt.files[0].src).unwrap(), bytes);

    let other = build(
        &build_dir(&t.data()),
        &Folder::new(&t.data()),
        &stock,
        &game("stock 2"),
        &std_of(Some(&core)),
    )
    .unwrap();
    assert!(!other.reused);
}

#[test]
fn the_registry_lists_each_addons_native_permissions_for_std_native() {
    let t = Tree::new("registry-native");
    let core = t.core();
    t.addon(
        "swofty.mp",
        "ui".into(),
        serde_json::json!({ "native": ["career.flow", "race.control"] }),
    );
    t.addon("swofty.plain", "ui".into(), serde_json::json!({}));
    t.enable(&["swofty.mp", "swofty.plain"]);
    let built = run(&t, &FakeStock::pages(), Some(&core));
    let pak = read_pak(&built.files[0].src);
    let text = String::from_utf8(pak[&ui_path(registry::PATH)].clone()).unwrap();
    let registry: registry::Registry = serde_json::from_str(&text).unwrap();
    assert_eq!(registry.addons[0].native, ["career.flow", "race.control"]);
    assert!(registry.addons[1].native.is_empty());
    let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(
        doc["addons"][1].get("native").is_none(),
        "an addon without native permissions has no native field"
    );
}

#[test]
fn a_build_where_no_addon_lists_native_asks_for_nothing_and_the_registry_lists_none() {
    let t = Tree::new("registry-no-native");
    let core = t.core();
    t.addon("swofty.plain", "ui".into(), serde_json::json!({}));
    t.addon("swofty.empty", "ui".into(), serde_json::json!({ "native": [] }));
    t.enable(&["swofty.plain", "swofty.empty"]);
    let built = run(&t, &FakeStock::pages(), Some(&core));
    assert!(built.native.is_empty(), "{:?}", built.native);
    assert!(
        !built
            .files
            .iter()
            .any(|f| f.name.contains("swofty/native/") || f.name.ends_with("version.dll")),
        "{:?}",
        built.files.iter().map(|f| &f.name).collect::<Vec<_>>()
    );
    let text = String::from_utf8(read_pak(&built.files[0].src)[&ui_path(registry::PATH)].clone()).unwrap();
    let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(
        doc["addons"]
            .as_array()
            .unwrap()
            .iter()
            .all(|a| a.get("native").is_none()),
        "{text}"
    );
}

#[test]
fn the_db_editors_career_texts_reach_the_registry_as_string_records() {
    let t = Tree::new("career-strings");
    let core = t.core();
    t.enable(&[]);
    let texts = |en: &str| {
        json!({
            "career": "6d4b21aa-90",
            "texts": {
                "SWOFTY_NEWS_6D4B21AA_7_0_0": { "en": en, "de": "Hallo" },
                "SWOFTY_NEWS_6D4B21AA_7_0_1": { "de": "no English" },
            }
        })
    };
    let file = "data/games/f1_manager_24/career-strings/6D4B21AA90.json";
    t.file(file, texts("<p>Big [news]</p>").to_string().as_bytes());
    let stock = FakeStock::pages();
    let first = run(&t, &stock, Some(&core));
    let pak = read_pak(&first.files[0].src);
    let registry: registry::Registry = serde_json::from_slice(&pak[&ui_path(registry::PATH)]).unwrap();
    let strings = &registry.records["string"];
    assert_eq!(strings.len(), 1);
    assert_eq!(strings[0].id, "swofty.db-editor/SWOFTY_NEWS_6D4B21AA_7_0_0");
    assert_eq!(strings[0].addon, "swofty.db-editor");
    assert_eq!(strings[0].key, "SWOFTY_NEWS_6D4B21AA_7_0_0");
    assert_eq!(
        strings[0].data,
        json!({ "en": "<p>Big [news]</p>", "de": "Hallo" })
    );

    t.file(file, texts("<p>Changed</p>").to_string().as_bytes());
    let changed = run(&t, &stock, Some(&core));
    assert!(!changed.reused);
    std::fs::remove_file(t.0.join(file)).unwrap();
    let gone = run(&t, &stock, Some(&core));
    assert!(!gone.reused);
    let pak = read_pak(&gone.files[0].src);
    let registry: registry::Registry = serde_json::from_slice(&pak[&ui_path(registry::PATH)]).unwrap();
    assert!(!registry.records.contains_key("string"));
}

#[test]
fn the_folder_source_takes_enabled_addons_in_order_and_leaves_out_broken_ones() {
    let t = Tree::new("folder");
    t.addon(
        "b.two",
        serde_json::json!(["ui", "database", "shaders"]),
        serde_json::Value::Null,
    );
    t.addon(
        "a.one",
        "pak".into(),
        serde_json::json!({ "entry": "/swofty/addons/a.one/start" }),
    );
    t.file(
        "data/games/f1_manager_24/addons/c.other/swofty.json",
        br#"{"id":"c.other","name":"C","version":"1.0.0","compat":{"game":"f1_25"}}"#,
    );
    t.enable(&["b.two", "a.one", "c.other", "d.missing", "a.one"]);
    let (on, left) = Folder::new(&t.data()).on();
    let ids: Vec<_> = on.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["b.two", "a.one"]);
    assert_eq!(on[0].kinds, [Kind::Ui, Kind::Database]);
    assert_eq!(on[0].entry, None);
    assert_eq!(on[1].entry.as_deref(), Some("swofty/addons/a.one/start.js"));
    assert_eq!(left.len(), 2);
    assert!(left[0].text.starts_with("c.other is left out") && left[0].addons == ["c.other"]);
    assert!(left[1].text.starts_with("d.missing is left out") && left[1].addons == ["d.missing"]);
}

#[test]
fn a_season_with_bundled_cars_replaces_only_its_enabled_companion() {
    let t = Tree::new("bundled-cars");
    let season = "swofty.f1m-seasons-2022";
    let companion = "swofty.f1m-cars-2022";
    let other_year = "swofty.f1m-cars-2023";
    t.addon(season, "database".into(), Value::Null);
    t.addon(companion, "pak".into(), Value::Null);
    t.addon(other_year, "pak".into(), Value::Null);
    let folder = Folder::new(&t.data());
    let ids = || folder.on().0.into_iter().map(|a| a.id).collect::<Vec<_>>();

    t.enable(&[companion, season, other_year]);
    assert_eq!(ids(), [companion, season, other_year]);

    let path = t.addon(
        season,
        json!(["database", "pak"]),
        json!({ "native": [records::CAREER_LOOKS] }),
    );
    std::fs::create_dir_all(path.join("paks")).unwrap();
    std::fs::create_dir_all(path.join("registry")).unwrap();
    std::fs::write(path.join("registry/cars.json"), br#"{"records":[]}"#).unwrap();
    assert_eq!(ids(), [season, other_year]);
    assert_eq!(folder.installed().len(), 3);

    t.enable(&[companion, other_year]);
    assert_eq!(ids(), [companion, other_year]);
}

#[test]
fn pak_addons_keep_their_sets_under_load_order_names() {
    let t = Tree::new("paks");
    t.addon("a.ui", "ui".into(), serde_json::Value::Null);
    let one = t.addon("x_track.one", "track".into(), serde_json::Value::Null);
    for ext in ["pak", "utoc", "ucas", "txt"] {
        t.file(
            &format!("data/games/f1_manager_24/addons/x_track.one/paks/Track_P.{ext}"),
            b"x",
        );
    }
    t.addon("y.two", "pak".into(), serde_json::Value::Null);
    t.file("data/games/f1_manager_24/addons/y.two/paks/A.pak", b"a");
    t.file("data/games/f1_manager_24/addons/y.two/paks/B.pak", b"b");
    t.enable(&["a.ui", "x_track.one", "y.two"]);
    let built = run(&t, &FakeStock::pages(), None);
    let names: Vec<_> = built.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "zzzz_swofty_P.pak",
            "zzzz_swofty_x-track.one_1_P.pak",
            "zzzz_swofty_x-track.one_1_P.ucas",
            "zzzz_swofty_x-track.one_1_P.utoc",
            "zzzz_swofty_y.two_2_P.pak",
            "zzzz_swofty_y.two_3_P.pak",
        ]
    );
    assert_eq!(built.files[1].src, one.join("paks/Track_P.pak"));
}

#[test]
fn an_addon_with_a_track_of_its_own_id_is_treated_as_off_where_the_game_has_no_track_slots() {
    let t = Tree::new("own-id-off");
    t.addon("x_track.one", "track".into(), serde_json::Value::Null);
    for ext in ["pak", "utoc", "ucas"] {
        t.file(
            &format!("data/games/f1_manager_24/addons/x_track.one/paks/Track_P.{ext}"),
            b"x",
        );
    }
    t.file(
        "data/games/f1_manager_24/addons/x_track.one/registry/track.json",
        serde_json::json!({ "records": [{ "registry": "track", "key": "hanoi",
            "data": { "slot": "new", "id": 34, "base": "bahrain", "name": "Hanoi" } }] })
        .to_string()
        .as_bytes(),
    );
    t.addon("y.two", "pak".into(), serde_json::Value::Null);
    t.file("data/games/f1_manager_24/addons/y.two/paks/A.pak", b"a");
    t.enable(&["x_track.one", "y.two"]);
    let stock = FakeStock::pages();

    let with = run_std(&t, &stock, &std_of(None));
    assert!(
        with.files.iter().any(|f| f.name.contains("x-track.one")),
        "with track.slots its pak is placed"
    );

    let mut off = std_of(None);
    off.own_ids_off = Some("track.slots isn't available on this game build".into());
    let without = run_std(&t, &stock, &off);
    let names: Vec<_> = without.files.iter().map(|f| f.name.as_str()).collect();
    assert!(
        !names.iter().any(|n| n.contains("x-track.one")),
        "no track pak is placed: {names:?}"
    );
    assert!(names.iter().any(|n| n.contains("y.two")), "{names:?}");
    assert!(
        without
            .lines
            .iter()
            .any(|l| l.starts_with("x_track.one: treated as off") && l.contains("Steam copy")),
        "{:?}",
        without.lines
    );
    assert!(
        without.problems.is_empty(),
        "never a refusal at Play: {:?}",
        without.problems
    );
}

/// What a build says about a track whose line file has `more` in it: its problems, and what Play then says.
fn refused_line(tag: &str, more: serde_json::Value) -> (Vec<String>, String) {
    use crate::games::f1_manager_24::car_data::tests::zen;

    let t = Tree::new(tag);
    let dir = t.addon("x_track.one", "track".into(), serde_json::Value::Null);
    let rel = dir.strip_prefix(&t.0).unwrap().to_string_lossy().into_owned();
    t.file(
        &format!("{rel}/registry/track.json"),
        serde_json::json!({ "records": [{ "registry": "track", "key": "korea",
            "data": { "slot": "new", "id": 37, "base": "bahrain", "layout": "lines/korea.line.json", "name": "Korea" } }] })
        .to_string()
        .as_bytes(),
    );
    let mut line = serde_json::json!({ "lap": [[0, 0, 0]], "pit": [[0, 0, 0]], "start": [0, 0, 0] });
    line.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    t.file(
        &format!("{rel}/lines/korea.line.json"),
        line.to_string().as_bytes(),
    );
    t.enable(&["x_track.one"]);
    let mut stock = FakeStock::pages();
    stock.packages.insert(
        "F1Manager24/Content/Circuits/Bahrain/Lvl_Bahrain.umap".into(),
        zen("/Game/Circuits/Bahrain/RaceTrackSpline", &[]),
    );
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/f1_manager_24/std/schemas");
    let mut std_lib = Std {
        appliers: apply::appliers(),
        ..std_of(None)
    };
    std_lib
        .schemas
        .insert("track", crate::read_json(&repo.join("track.json")).unwrap());
    let built = run_std(&t, &stock, &std_lib);
    assert!(
        built.files.iter().all(|f| !f.name.contains("x-track.one")),
        "{:?}",
        built.files.iter().map(|f| &f.name).collect::<Vec<_>>()
    );
    let texts = built.problems.iter().map(|p| p.text.clone()).collect();
    (texts, refusal(&built.problems, Path::new("summary.txt")))
}

#[test]
fn a_track_whose_line_asks_for_a_newer_launcher_is_left_out_and_stops_play() {
    let (problems, play) = refused_line("newer-line", json!({ "thinning": 99, "something_new": 1 }));
    let why = "x_track.one: registry/track.json: track korea is left out: lines/korea.line.json: This track needs a newer launcher. Update the launcher and try again.";
    assert_eq!(problems, [why]);
    assert_eq!(
        play,
        format!(
            "the addons' build for F1 Manager 2024 isn't whole, so nothing was placed in the game: {why}. Turn off Addon x_track.one in the Library to play without it."
        )
    );
}

#[test]
fn a_track_whose_line_has_a_field_this_launcher_lacks_is_left_out_and_stops_play() {
    let (problems, play) = refused_line("unknown-line", json!({ "something_new": 1 }));
    let why = "x_track.one: registry/track.json: track korea is left out: lines/korea.line.json: data did not match any variant of untagged enum Source";
    assert_eq!(problems, [why]);
    assert!(
        play.contains("nothing was placed in the game") && play.contains(why),
        "{play}"
    );
}

#[test]
fn the_switch_for_the_older_thinning_builds_anew_and_says_it_is_not_for_rooms() {
    let t = Tree::new("old-thinning");
    t.addon("y.two", "pak".into(), serde_json::Value::Null);
    t.file("data/games/f1_manager_24/addons/y.two/paks/A.pak", b"a");
    t.enable(&["y.two"]);
    let stock = FakeStock::pages();
    let warned = |b: &Built| {
        b.warnings
            .iter()
            .any(|w| w.contains(OLD_THINNING_ENV) && w.contains("Not for rooms"))
    };
    let plain = run(&t, &stock, None);
    assert!(!warned(&plain) && run(&t, &stock, None).reused);
    // SAFETY: nextest runs every test in a process of its own.
    unsafe { std::env::set_var(OLD_THINNING_ENV, "1") };
    let switched = run(&t, &stock, None);
    unsafe { std::env::remove_var(OLD_THINNING_ENV) };
    assert!(!switched.reused && warned(&switched), "{:?}", switched.warnings);
    assert!(!warned(&run(&t, &stock, None)));
}

fn fixture_db(t: &Tree) -> Vec<u8> {
    let path = t.0.join("fixture.db");
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(
        "CREATE TABLE Races_Tracks (TrackID INTEGER PRIMARY KEY, Name TEXT NOT NULL, Laps INTEGER NOT NULL);
         INSERT INTO Races_Tracks VALUES (1, 'AlbertPark', 58), (2, 'Bahrain', 57), (16, 'Sochi', 53);
         CREATE TABLE Padding (x BLOB);",
    )
    .unwrap();
    for _ in 0..40 {
        conn.execute("INSERT INTO Padding VALUES (zeroblob(1000))", [])
            .unwrap();
    }
    conn.execute("DELETE FROM Padding", []).unwrap();
    drop(conn);
    std::fs::read(&path).unwrap()
}

fn fixture_package(db: &[u8]) -> Vec<u8> {
    let mut p = b"\xc1\x83\x2a\x9ezen package summary".to_vec();
    p.extend_from_slice(&(db.len() as u32).to_le_bytes());
    p.extend_from_slice(db);
    p.extend_from_slice(b"\0\0\0\0trailer");
    p
}

fn names(db: &[u8], dir: &Path) -> Vec<(i64, String, i64)> {
    let path = dir.join("read.db");
    std::fs::write(&path, db).unwrap();
    let conn = rusqlite::Connection::open(&path).unwrap();
    let mut stmt = conn
        .prepare("SELECT TrackID, Name, Laps FROM Races_Tracks ORDER BY TrackID")
        .unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

#[test]
fn volta_finds_its_database_and_takes_back_one_no_larger() {
    let t = Tree::new("volta");
    let db = fixture_db(&t);
    let package = fixture_package(&db);
    let range = volta::sqlite_range(&package).unwrap();
    assert_eq!(&package[range.clone()], db.as_slice());

    let smaller = &db[..db.len() - 4096];
    let mut cut = smaller.to_vec();
    cut[28..32].copy_from_slice(&((smaller.len() / 4096) as u32).to_be_bytes());
    let out = volta::package(&package, &cut).unwrap();
    assert_eq!(out.len(), package.len());
    assert_eq!(&out[range.start..range.start + cut.len()], cut.as_slice());
    assert!(out[range.start + cut.len()..range.end].iter().all(|b| *b == 0));
    assert_eq!(&out[range.end..], &package[range.end..]);

    let mut bigger = db.clone();
    bigger.extend_from_slice(&[0; 4096]);
    assert!(volta::package(&package, &bigger).is_err());
    assert!(volta::sqlite_range(b"no database here").is_err());
}

#[test]
fn the_core_is_found_from_the_variable_the_bundle_or_a_checkout() {
    let t = Tree::new("coredir");
    assert_eq!(
        core_dir::find_for(Some(t.0.join("anywhere")), Some(&t.0.join("x/swofty"))),
        Some(CoreDir(t.0.join("anywhere")))
    );
    assert_eq!(
        core_dir::find_for(None, Some(&t.0.join("bundle/bin/swofty-launcher"))),
        None
    );
    t.file("bundle/cores/f1_manager_24/core.js", b"define([], 1);");
    assert_eq!(
        core_dir::find_for(None, Some(&t.0.join("bundle/bin/swofty-launcher"))),
        Some(CoreDir(t.0.join("bundle/cores/f1_manager_24")))
    );
    let exe = t.0.join("repo/target/debug/swofty-launcher");
    t.file("repo/games/f1_manager_24/core/core.js", b"define([], 1);");
    assert_eq!(
        core_dir::find_for(None, Some(&exe)),
        Some(CoreDir(t.0.join("repo/games/f1_manager_24/core")))
    );
    assert_eq!(core_dir::schemas_for(None, None, Some(&exe)), None);
    t.file("repo/games/f1_manager_24/std/schemas/db.json", b"{}");
    assert_eq!(
        core_dir::find_for(None, Some(&exe)),
        Some(CoreDir(t.0.join("repo/games/f1_manager_24/core")))
    );
    assert_eq!(
        core_dir::schemas_for(None, None, Some(&exe)),
        Some(t.0.join("repo/games/f1_manager_24/std/schemas"))
    );
    let old_core = CoreDir(t.0.join("repo/games/f1_manager_24/core"));
    let elsewhere = t.0.join("targets/debug/swofty-launcher");
    assert_eq!(
        core_dir::schemas_for(Some(&old_core), None, Some(&elsewhere)),
        Some(t.0.join("repo/games/f1_manager_24/std/schemas"))
    );
    t.file("bundle/cores/f1_manager_24/schemas/db.json", b"{}");
    assert_eq!(
        core_dir::schemas_for(Some(&CoreDir(t.0.join("bundle/cores/f1_manager_24"))), None, None),
        Some(t.0.join("bundle/cores/f1_manager_24/schemas"))
    );
    t.file("repo/games/f1_manager_24/std/core.js", b"define([], 1);");
    let std_dir = core_dir::find_for(None, Some(&exe)).unwrap();
    assert_eq!(std_dir, CoreDir(t.0.join("repo/games/f1_manager_24/std")));
    assert_eq!(
        core_dir::schemas_for(Some(&std_dir), None, None),
        Some(t.0.join("repo/games/f1_manager_24/std/schemas"))
    );
    assert_eq!(
        core_dir::schemas_for(Some(&std_dir), Some(t.0.join("dev")), None),
        Some(t.0.join("dev"))
    );
}

#[test]
fn the_game_build_comes_from_the_steam_librarys_app_manifest() {
    let t = Tree::new("acf");
    t.file(
        "lib/steamapps/appmanifest_2591280.acf",
        b"\"AppState\"\n{\n\t\"appid\"\t\t\"2591280\"\n\t\"buildid\"\t\t\"17356935\"\n}\n",
    );
    let game_dir = t.0.join("lib/steamapps/common/F1 Manager 2024");
    assert_eq!(stock::game_build(&game_dir).as_deref(), Some("17356935"));
    assert_eq!(stock::game_build(&t.0.join("elsewhere/x")), None);
}

#[test]
fn the_aes_key_reads_as_32_bytes() {
    let key = stock::aes_key();
    assert_eq!(key[0], 0x43);
    assert_eq!(key[31], 0xf9);
}

#[test]
fn the_real_game_gives_its_config_size_volta_and_store_entry_and_a_db_record_lands_in_the_container() {
    let Some(game_dir) = std::env::var_os("F1M_GAME_DIR").map(PathBuf::from) else {
        return;
    };
    let paks = stock::Paks::new(&game_dir);
    assert_eq!(
        paks.size(&format!("{}/{}", ui::UI_ROOT, hook::TARGET)).unwrap(),
        hook::STOCK_SIZE
    );
    let package = paks.package(volta::PACKAGE).unwrap();
    let store = paks.store_entry(volta::PACKAGE).unwrap();
    assert_eq!(store.export_count, 1);
    let range = volta::sqlite_range(&package).unwrap();

    let t = Tree::new("real");
    let grow = [volta::Named {
        id: "x/grow".into(),
        file: "test".into(),
        change: volta::Change::Sql(vec![
            "CREATE TABLE SwoftyPad (x BLOB); INSERT INTO SwoftyPad VALUES (zeroblob(400000));".into(),
        ]),
    }];
    let grown = volta::apply(&package[range.clone()], &grow, &t.0.join("work")).unwrap();
    assert!(
        grown.db.len() > range.len(),
        "{} <= {}",
        grown.db.len(),
        range.len()
    );
    let out = volta::package(&package, &grown.db).unwrap();
    assert_eq!(&out[volta::sqlite_range(&out).unwrap()], grown.db.as_slice());

    t.addon("swofty.f1m-db-test", "database".into(), Value::Null);
    t.file(
        "data/games/f1_manager_24/addons/swofty.f1m-db-test/database/bahrain.sql",
        b"UPDATE Races_Tracks SET Laps = 33 WHERE TrackID = 2;",
    );
    t.enable(&["swofty.f1m-db-test"]);
    let built = build(
        &build_dir(&t.data()),
        &Folder::new(&t.data()),
        &paks,
        &Game::of(&game_dir),
        &std_of(None),
    )
    .unwrap();
    let utoc = built
        .files
        .iter()
        .find(|f| f.name == "zzzz_swofty_P.utoc")
        .unwrap_or_else(|| panic!("no container: {:?}", built.warnings));
    let c = Container::open(&utoc.src, None).unwrap();
    let merged = c.read(volta::PACKAGE).unwrap();
    let db = &merged[volta::sqlite_range(&merged).unwrap()];
    let path = t.0.join("check.db");
    std::fs::write(&path, db).unwrap();
    let laps: i64 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("SELECT Laps FROM Races_Tracks WHERE TrackID = 2", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(laps, 33);
    let id = swofty_formats::unreal::iostore::package_id("/Game/Database/Volta");
    assert_eq!(c.store_entry(id).unwrap(), Some(store));
}

#[test]
fn the_repos_core_and_example_addon_build_into_a_pak_the_core_can_start() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/f1_manager_24");
    let core = CoreDir(repo.join("core"));
    assert!(CoreDir::holds_core(&core.0));
    let t = Tree::new("repo");
    for (rel, src) in ui::files_under(&repo.join("examples/hello-weekend")) {
        t.file(
            &format!("data/games/f1_manager_24/addons/swofty.hello-weekend/{rel}"),
            &std::fs::read(src).unwrap(),
        );
    }
    t.enable(&["swofty.hello-weekend"]);
    let std_lib = Std::at(Some(core.clone()));
    assert!(std_lib.warnings.is_empty(), "{:?}", std_lib.warnings);
    assert!(std_lib.problems.is_empty(), "{:?}", std_lib.problems);
    assert!(std_lib.schemas.get("menu.page").is_some());
    let built = run_std(&t, &FakeStock::pages(), &std_lib);
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);
    assert!(built.problems.is_empty(), "{:?}", built.problems);

    let pak = read_pak(&built.files[0].src);
    assert!(pak.contains_key(&ui_path("swofty/core.js")));
    assert!(!pak.contains_key(&ui_path("swofty/README.md")));
    let loader = String::from_utf8(read_pak(&loader_of(&built))[&ui_path(hook::TARGET)].clone()).unwrap();
    assert!(loader.contains("swofty/core"), "{loader}");
    let registry: registry::Registry = serde_json::from_slice(&pak[&ui_path(registry::PATH)]).unwrap();
    let entry = registry.addons[0].entry.clone().unwrap();
    assert!(pak.contains_key(&ui_path(&entry)), "{entry}");
    assert_eq!(registry.addons[0].options["corner"], "top-right");
    for (name, list) in &registry.records {
        assert!(list.iter().all(|r| r.addon == "swofty.hello-weekend"), "{name}");
    }
    assert!(
        registry.records.contains_key("menu.page"),
        "{:?}",
        registry.records.keys()
    );
}

fn record_file(t: &Tree, addon: &str, name: &str, records: Value) {
    t.file(
        &format!("data/games/f1_manager_24/addons/{addon}/registry/{name}"),
        json!({ "records": records }).to_string().as_bytes(),
    );
}

fn track_schema() -> Value {
    json!({
        "type": "object",
        "required": ["slot", "name"],
        "properties": {
            "slot": { "type": "string" },
            "name": { "type": "string" },
            "country": { "type": "string" },
            "laps": { "type": "integer", "minimum": 1 },
            "db": { "type": "object" }
        },
        "additionalProperties": false
    })
}

fn element_schema() -> Value {
    json!({
        "type": "object",
        "required": ["mode"],
        "properties": { "mode": { "enum": ["replace", "hide"] }, "component": { "type": "string" }, "when": { "type": "object" } },
        "additionalProperties": false
    })
}

fn has(warnings: &[String], text: &str) {
    assert!(
        warnings.iter().any(|w| w.contains(text)),
        "no warning with {text:?} in {warnings:#?}"
    );
}

#[test]
fn the_schema_check_names_the_field_that_breaks_it() {
    let s = json!({
        "type": "object",
        "required": ["slot"],
        "properties": {
            "slot": { "type": "string", "pattern": "^[a-z_]+$" },
            "laps": { "type": "integer", "minimum": 1, "maximum": 99 },
            "art": {
                "type": "object",
                "properties": { "thumbnail": { "$ref": "#/$defs/png" } },
                "additionalProperties": false
            },
            "tags": { "type": "array", "items": { "enum": ["night", "street"] }, "maxItems": 2 }
        },
        "additionalProperties": false,
        "$defs": { "png": { "type": "string", "pattern": "\\.png$" } }
    });
    let ok = json!({ "slot": "sochi", "laps": 50, "art": { "thumbnail": "art/t.png" }, "tags": ["night"] });
    assert_eq!(schema::check(&s, &ok), Ok(()));
    for (data, want) in [
        (json!({}), "slot is missing"),
        (
            json!({ "slot": "Sochi" }),
            "slot is \"Sochi\", which doesn't match ^[a-z_]+$",
        ),
        (
            json!({ "slot": "sochi", "laps": 50.5 }),
            "laps is a number, not integer",
        ),
        (json!({ "slot": "sochi", "laps": 0 }), "laps is 0, less than 1"),
        (
            json!({ "slot": "sochi", "art": { "thumbnail": "t.jpg" } }),
            "art.thumbnail is \"t.jpg\", which doesn't match \\.png$",
        ),
        (
            json!({ "slot": "sochi", "art": { "header": "h.png" } }),
            "art.header is not a field this registry has",
        ),
        (
            json!({ "slot": "sochi", "tags": ["day"] }),
            "tags[0] is \"day\", not one of \"night\", \"street\"",
        ),
        (
            json!({ "slot": "sochi", "colour": 1 }),
            "colour is not a field this registry has",
        ),
        (json!("sochi"), "the record's data is a string, not object"),
    ] {
        assert_eq!(schema::check(&s, &data), Err(want.to_owned()), "{data}");
    }

    let cond = json!({
        "type": "object",
        "properties": { "file": { "type": "string", "not": { "pattern": "\\.\\." } } },
        "if": { "properties": { "mode": { "const": "replace" } }, "required": ["mode"] },
        "then": { "required": ["component"] }
    });
    assert_eq!(schema::check(&cond, &json!({ "mode": "hide" })), Ok(()));
    assert_eq!(
        schema::check(&cond, &json!({ "mode": "replace" })),
        Err("component is missing".into())
    );
    assert_eq!(
        schema::check(&cond, &json!({ "file": "../x.png" })),
        Err("file is \"../x.png\", which this registry doesn't allow".into())
    );
}

#[test]
fn every_bundled_addons_records_and_options_pass_the_std_libs_schemas() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/f1_manager_24");
    let (schemas, warnings) = Schemas::built_in().with_dir(&repo.join("std/schemas"));
    assert!(warnings.is_empty(), "{warnings:?}");
    let option = schemas.get("option").unwrap();
    assert!(
        schema::check(option, &json!({ "hidden": true })).is_err(),
        "an option record without a type and a default must fail"
    );
    assert!(schema::check(option, &json!({ "type": "text", "default": 1 })).is_err());
    assert_eq!(
        schema::check(option, &json!({ "type": "text", "default": "", "hidden": true })),
        Ok(())
    );
    let mut checked = BTreeMap::<String, usize>::new();
    let mut addons = 0;
    for root in ["addons", "examples"] {
        let Ok(entries) = std::fs::read_dir(repo.join(root)) else {
            continue;
        };
        for dir in entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
            addons += 1;
            let name = dir.file_name().unwrap().to_string_lossy().into_owned();
            let mut records: Vec<(String, String, Value)> = Vec::new();
            let manifest: Value = crate::read_json(&dir.join("swofty.json")).unwrap();
            for o in manifest["options"].as_array().into_iter().flatten() {
                let mut data = o.as_object().cloned().unwrap();
                let id = data.remove("id").unwrap().as_str().unwrap().to_owned();
                records.push(("option".into(), id, Value::Object(data)));
            }
            for (rel, path) in ui::files_under(&dir.join(records::DIR)) {
                if !rel.ends_with(".json") {
                    continue;
                }
                let doc: Value = crate::read_json(&path).unwrap();
                for r in doc["records"].as_array().into_iter().flatten() {
                    let text = |k: &str| r[k].as_str().unwrap_or_default().to_owned();
                    records.push((text("registry"), text("key"), r["data"].clone()));
                }
            }
            for (registry, key, data) in records {
                let Some(schema) = schemas.get(&registry) else {
                    continue;
                };
                assert_eq!(
                    schema::check(schema, &data),
                    Ok(()),
                    "{name}: {registry}/{key}: {data}"
                );
                *checked.entry(registry).or_default() += 1;
            }
        }
    }
    assert!(addons >= 2, "{addons}");
    assert!(checked.get("option").copied().unwrap_or(0) >= 1, "{checked:?}");
    assert!(checked.get("menu.page").copied().unwrap_or(0) >= 1, "{checked:?}");
}

#[test]
fn the_std_libs_schemas_read_and_their_examples_pass() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/f1_manager_24/std/schemas");
    let (schemas, warnings) = Schemas::built_in().with_dir(&dir);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(schemas.get("db"), Schemas::built_in().get("db"));
    for (rel, path) in ui::files_under(&dir) {
        let schema: Value = crate::read_json(&path).unwrap();
        for example in schema
            .get("examples")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            assert_eq!(schema::check(&schema, example), Ok(()), "{rel}: {example}");
        }
    }
    let db = schemas.get("db").unwrap();
    assert!(
        schema::check(db, &json!({}))
            .unwrap_err()
            .contains("none of its 3 forms")
    );
    assert_eq!(
        schema::check(
            db,
            &json!({ "set": { "table": "T", "where": {}, "values": { "a": 1 } } })
        ),
        Err("set.where has 0 fields, fewer than 1".into())
    );
    assert!(schema::check(db, &json!({ "insert": { "table": "T", "rows": [{ "a": [1] }] } })).is_err());
    assert!(schema::check(db, &json!({ "sql": ["SELECT 1"], "set": { "table": "T", "where": { "a": 1 }, "values": { "b": 2 } } })).is_err());
}

#[test]
fn records_are_checked_layered_in_load_order_and_bad_ones_left_out_by_file_and_field() {
    let t = Tree::new("records");
    t.addon("a.track", "track".into(), Value::Null);
    record_file(
        &t,
        "a.track",
        "tracks.json",
        json!([
            { "registry": "track", "key": "reverse", "data": {
                "slot": "sochi", "name": "Bahrain Reverse", "country": "Bahrain", "laps": 57,
                "db": { "Laps": 57, "Length": 5.4 } } },
            { "registry": "track", "key": "broken", "data": { "slot": "paul_ricard", "laps": "many", "name": "X" } },
            { "registry": "weather.preset", "key": "storm", "data": {} },
            { "registry": "track", "key": "reverse", "data": { "slot": "x", "name": "dup" } },
            { "registry": "track", "data": {} },
            "not a record"
        ]),
    );
    t.addon("b.tweak", "ui".into(), Value::Null);
    record_file(
        &t,
        "b.tweak",
        "layers.json",
        json!([
            { "registry": "track", "layer": "a.track/reverse", "data": { "laps": 50, "country": null, "db": { "Laps": 50 } } },
            { "registry": "track", "layer": "a.track/missing", "data": { "laps": 3 } },
            { "registry": "track", "layer": "a.track/reverse", "data": { "laps": -1 } }
        ]),
    );
    t.addon("c.later", "ui".into(), Value::Null);
    record_file(
        &t,
        "c.later",
        "z.json",
        json!([{ "registry": "track", "layer": "a.track/reverse", "data": { "name": "Bahrain Backwards" } }]),
    );
    t.enable(&["a.track", "b.tweak", "c.later"]);
    let (on, _) = Folder::new(&t.data()).on();
    let mut schemas = Schemas::built_in();
    schemas.insert("track", track_schema());
    let resolved = records::resolve(&on, &schemas, &Default::default());

    let tracks = resolved.of("track");
    assert_eq!(tracks.len(), 1);
    let r = &tracks[0];
    assert_eq!(r.id, "a.track/reverse");
    assert_eq!(
        r.data,
        json!({ "slot": "sochi", "name": "Bahrain Backwards", "country": "Bahrain", "laps": 50,
                "db": { "Laps": 50, "Length": 5.4 } })
    );
    assert_eq!(r.layers, ["b.tweak", "c.later"]);
    let w = &resolved.warnings;
    has(
        w,
        "a.track: registry/tracks.json: track broken is left out: laps is a string, not integer",
    );
    has(
        w,
        "a.track: registry/tracks.json: weather.preset storm is left out: this launcher doesn't know the weather.preset registry",
    );
    has(
        w,
        "a.track: registry/tracks.json: track reverse is left out: a.track already has a track record with that key (registry/tracks.json)",
    );
    has(
        w,
        "a.track: registry/tracks.json: record 5 is left out: track: it has neither a key nor a layer",
    );
    has(
        w,
        "a.track: registry/tracks.json: record 6 is left out: it is not an object",
    );
    has(
        w,
        "b.tweak: registry/layers.json: the track layer on a.track/missing is left out: no addon on has that record",
    );
    has(
        w,
        "b.tweak: registry/layers.json: the track layer on a.track/reverse is left out: with it, laps is -1, less than 1",
    );
    assert_eq!(w.len(), 7, "{w:#?}");
    assert!(resolved.conflicts.is_empty());
}

#[test]
fn records_on_one_target_conflict_and_the_pick_then_priority_then_load_order_wins() {
    let t = Tree::new("conflicts");
    for (id, priority) in [("a.first", 5), ("b.second", 0), ("c.third", 0)] {
        t.addon(id, "ui".into(), Value::Null);
        record_file(
            &t,
            id,
            "r.json",
            json!([
                { "registry": "track", "key": "t", "priority": priority, "data": { "slot": "sochi", "name": id } },
                { "registry": "ui.element", "key": "race.timing_tower", "data": { "mode": "replace", "component": "Tower" } },
                { "registry": "ui.element", "key": "race.flag_banner", "data": { "mode": "hide" } }
            ]),
        );
    }
    t.enable(&["a.first", "b.second", "c.third"]);
    let mut std_lib = std_of(None);
    std_lib.schemas.insert("track", track_schema());
    std_lib.schemas.insert("ui.element", element_schema());
    let built = run_std(&t, &FakeStock::pages(), &std_lib);

    let three = vec!["a.first".to_owned(), "b.second".into(), "c.third".into()];
    assert_eq!(
        built.conflicts,
        [
            Conflict {
                registry: "track".into(),
                target: "sochi".into(),
                addons: three.clone(),
                winner: "a.first".into(),
                by: Won::Priority,
            },
            Conflict {
                registry: "ui.element".into(),
                target: "race.timing_tower".into(),
                addons: three.clone(),
                winner: "c.third".into(),
                by: Won::LoadOrder,
            },
        ]
    );
    has(
        &built.warnings,
        "ui.element race.timing_tower is claimed by a.first, b.second and c.third; c.third has it as it loads later",
    );
    let pak = read_pak(&built.files[0].src);
    let registry: registry::Registry = serde_json::from_slice(&pak[&ui_path(registry::PATH)]).unwrap();
    assert_eq!(registry.schema, 2);
    assert_eq!(registry.conflicts, built.conflicts);
    let ids =
        |r: &registry::Registry, name: &str| r.records[name].iter().map(|r| r.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&registry, "track"), ["a.first/t"]);
    assert_eq!(
        ids(&registry, "ui.element"),
        [
            "a.first/race.flag_banner",
            "b.second/race.flag_banner",
            "c.third/race.timing_tower",
            "c.third/race.flag_banner"
        ]
    );
    assert_eq!(
        registry.tracks,
        [registry::Track {
            addon: "a.first".into(),
            name: "a.first".into(),
            country: None,
            slot: "sochi".into(),
        }]
    );

    t.file(
        "data/games/f1_manager_24/picks.json",
        br#"{"picks":{"track/sochi":"b.second","ui.element/race.timing_tower":"not.on"}}"#,
    );
    let picked = run_std(&t, &FakeStock::pages(), &std_lib);
    assert!(!picked.reused);
    assert_eq!(picked.conflicts[0].winner, "b.second");
    assert_eq!(picked.conflicts[0].by, Won::Pick);
    assert_eq!(picked.conflicts[1].winner, "c.third");
    assert_eq!(picked.conflicts[1].by, Won::LoadOrder);
    let pak = read_pak(&picked.files[0].src);
    let registry: registry::Registry = serde_json::from_slice(&pak[&ui_path(registry::PATH)]).unwrap();
    assert_eq!(ids(&registry, "track"), ["b.second/t"]);
}

#[test]
fn manifest_options_and_option_records_give_the_values_with_the_players_on_top() {
    let t = Tree::new("options");
    t.addon(
        "a.opts",
        "ui".into(),
        json!({ "options": [{ "id": "corner", "default": "top-left", "label": "Corner" }, { "default": 1 }] }),
    );
    record_file(
        &t,
        "a.opts",
        "options.json",
        json!([{ "registry": "option", "key": "size", "data": { "default": 12 } }]),
    );
    t.addon("b.tweak", "ui".into(), Value::Null);
    record_file(
        &t,
        "b.tweak",
        "l.json",
        json!([{ "registry": "option", "layer": "a.opts/corner", "data": { "default": "bottom-left" } }]),
    );
    t.file(
        "data/games/f1_manager_24/addon-data/a.opts/options.json",
        br#"{"size":14}"#,
    );
    t.enable(&["a.opts", "b.tweak"]);
    let mut std_lib = std_of(None);
    std_lib
        .schemas
        .insert("option", json!({ "type": "object", "required": ["default"] }));
    let built = run_std(&t, &FakeStock::pages(), &std_lib);
    has(
        &built.warnings,
        "a.opts: swofty.json: option 2 is left out: it has no id",
    );

    let pak = read_pak(&built.files[0].src);
    let registry: registry::Registry = serde_json::from_slice(&pak[&ui_path(registry::PATH)]).unwrap();
    assert_eq!(
        Value::Object(registry.addons[0].options.clone()),
        json!({ "corner": "bottom-left", "size": 14 })
    );
    let options: Vec<(String, Value)> = registry.records["option"]
        .iter()
        .map(|r| (r.id.clone(), r.data.clone()))
        .collect();
    assert_eq!(
        options,
        [
            (
                "a.opts/corner".to_owned(),
                json!({ "default": "bottom-left", "label": "Corner" })
            ),
            ("a.opts/size".to_owned(), json!({ "default": 12 })),
        ]
    );
}

fn volta_stock(t: &Tree) -> FakeStock {
    let mut stock = FakeStock::pages();
    stock
        .packages
        .insert(volta::PACKAGE.into(), fixture_package(&fixture_db(t)));
    stock.stores.insert(
        volta::PACKAGE.into(),
        StoreEntry {
            export_count: 1,
            export_bundle_count: 2,
            ..StoreEntry::default()
        },
    );
    stock
}

fn container_volta(built: &Built, dir: &Path) -> (Vec<(i64, String, i64)>, StoreEntry) {
    let names_of: Vec<_> = built.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names_of[..3],
        ["zzzz_swofty_P.pak", "zzzz_swofty_P.utoc", "zzzz_swofty_P.ucas"],
        "{:?}",
        built.warnings
    );
    let c = Container::open(&built.files[1].src, None).unwrap();
    let package = c.read(volta::PACKAGE).unwrap();
    let id = swofty_formats::unreal::iostore::package_id("/Game/Database/Volta");
    (
        names(&package[volta::sqlite_range(&package).unwrap()], dir),
        c.store_entry(id).unwrap().unwrap(),
    )
}

/// SQL that adds a trigger the game's SQLite can't read.
const UNREADABLE: &str = "CREATE TRIGGER X AFTER INSERT ON Races_Tracks BEGIN \
                          DELETE FROM Races_Tracks AS r WHERE r.Laps = 0; END";

#[test]
fn an_addon_with_sql_the_game_cannot_read_stops_neither_the_build_nor_the_other_addons() {
    let t = Tree::new("unreadable");
    let stock = volta_stock(&t);
    let laps = |laps: u32| format!("UPDATE Races_Tracks SET Laps = {laps} WHERE TrackID = 16");
    for (id, requires, parts) in [
        (
            "a.old",
            json!([]),
            vec![
                ("before", laps(1)),
                ("bad", UNREADABLE.into()),
                ("after", "INSERT INTO Nowhere VALUES (1)".into()),
            ],
        ),
        ("b.good", json!([]), vec![("laps", laps(50))]),
        (
            "c.needs",
            json!([{ "id": "a.old", "version": "*" }]),
            vec![("laps", laps(2))],
        ),
    ] {
        t.addon(id, "ui".into(), json!({ "requires": requires }));
        let records: Vec<Value> = parts
            .iter()
            .map(|(key, sql)| json!({ "registry": "db", "key": key, "data": { "sql": [sql] } }))
            .collect();
        record_file(&t, id, "db.json", Value::Array(records));
    }
    t.enable(&["a.old", "b.good", "c.needs"]);
    let built = run(&t, &stock, None);
    assert!(built.problems.is_empty(), "{:?}", built.problems);
    has(&built.lines, "database: 1 change(s) from b.good");
    has(
        &built.warnings,
        "a.old/bad: the game can't read its database change",
    );
    assert_eq!(built.left_out.len(), 2, "{:?}", built.left_out);
    let line = &built.left_out[0];
    assert!(
        line.starts_with("Addon a.old ") && line.contains("part bad ") && line.contains("won't have them"),
        "{line}"
    );
    let line = &built.left_out[1];
    assert!(line.starts_with("Addon c.needs needs Addon a.old,"), "{line}");
    t.enable(&["b.good"]);
    assert!(run(&t, &stock, None).left_out.is_empty());
}

#[test]
fn a_season_with_sql_the_game_cannot_read_starts_no_new_career_but_keeps_what_its_saved_ones_need() {
    let t = Tree::new("closedseason");
    let (stock, std_lib) = season_fixture(&t, true);
    record_file(
        &t,
        "s.season",
        "bad.json",
        json!([{ "registry": "db", "key": "bad", "when": { "career": "2021" }, "data": { "sql": [UNREADABLE] } }]),
    );
    let built = run_std(&t, &stock, &std_lib);
    assert!(built.problems.is_empty(), "{:?}", built.problems);
    assert!(built.careers.is_empty(), "{:?}", built.careers);
    assert!(!build_dir(&t.data()).join("careers/s.season").exists());
    assert_eq!(built.left_out.len(), 1, "{:?}", built.left_out);
    assert!(
        built.left_out[0].contains("no new career of it can be started"),
        "{:?}",
        built.left_out
    );
    has(&built.lines, "database: 1 change(s) from t.track");

    let pak = read_pak(&built.files[0].src);
    let registry: registry::Registry = serde_json::from_slice(&pak[&ui_path(registry::PATH)]).unwrap();
    let types: Vec<_> = registry
        .careers
        .iter()
        .map(|c| (c.id.as_str(), c.closed))
        .collect();
    assert_eq!(types, [("s.season/2020", true), ("s.season/2021", true)]);
    assert!(
        registry.records["string"]
            .iter()
            .any(|r| r.data["when"] == json!({ "career": "2021" }))
    );
    assert!(pak.contains_key(&ui_path("swofty/addons/s.season/career/2020/card.png")));

    std::fs::remove_file(t.0.join("data/games/f1_manager_24/addons/s.season/registry/bad.json")).unwrap();
    let fixed = run_std(&t, &stock, &std_lib);
    assert_eq!(fixed.careers.len(), 2);
    assert!(fixed.left_out.is_empty());
}

#[test]
fn db_records_each_run_in_a_savepoint_and_legacy_database_files_still_apply() {
    let t = Tree::new("dbrecords");
    let stock = volta_stock(&t);
    t.addon("a.legacy", "database".into(), Value::Null);
    t.file(
        "data/games/f1_manager_24/addons/a.legacy/database/rename.sql",
        b"UPDATE Races_Tracks SET Name = 'Sakhir' WHERE TrackID = 2;",
    );
    t.file(
        "data/games/f1_manager_24/addons/a.legacy/database/ops.json",
        br#"[{"op":"db.set","table":"Races_Tracks","where":{"TrackID":1},"field":"Laps","value":59},
            {"op":"db.set","table":"Races_Tracks","where":{},"field":"Laps","value":1},
            {"op":"db.set","table":"Races_Tracks","where":{"TrackID":1},"field":"Laps"}]"#,
    );
    t.addon("b.records", "ui".into(), Value::Null);
    t.file(
        "data/games/f1_manager_24/addons/b.records/sql/sochi.sql",
        b"UPDATE Races_Tracks SET Laps = 50 WHERE TrackID = 16;",
    );
    record_file(
        &t,
        "b.records",
        "db.json",
        json!([
            { "registry": "db", "key": "sochi-laps", "data": { "sql": "sql/sochi.sql" } },
            { "registry": "db", "key": "reverse", "data": { "insert": {
                "table": "Races_Tracks", "rows": [{ "TrackID": 30, "Name": "Reverse", "Laps": 57 }] } } },
            { "registry": "db", "key": "half-fails", "data": { "sql": ["UPDATE Races_Tracks SET Laps = 1", "UPDATE Nope SET a = 1"] } },
            { "registry": "db", "key": "no-row", "data": { "set": {
                "table": "Races_Tracks", "where": { "Name": "Hockenheim" }, "values": { "Laps": 67 } } } },
            { "registry": "db", "key": "escape", "data": { "sql": "../../x.sql" } },
            { "registry": "db", "key": "both", "data": { "sql": ["SELECT 1"], "set": {
                "table": "T", "where": { "a": 1 }, "values": { "b": 2 } } } }
        ]),
    );
    t.addon("c.layer", "ui".into(), Value::Null);
    record_file(
        &t,
        "c.layer",
        "l.json",
        json!([{ "registry": "db", "layer": "b.records/reverse", "data": { "insert": { "or": "replace" } } }]),
    );
    t.enable(&["a.legacy", "b.records", "c.layer"]);
    let built = run(&t, &stock, None);

    assert!(
        built
            .lines
            .iter()
            .any(|l| l == "database: 4 change(s) from a.legacy, b.records"),
        "{:?}",
        built.lines
    );
    let w = &built.warnings;
    has(
        w,
        "a.legacy: database/ops.json: db database/ops.json#2 is left out: set.where has 0 fields, fewer than 1",
    );
    has(
        w,
        "a.legacy: database/ops.json: operation 3 is left out: its db.set of Laps has no value",
    );
    has(
        w,
        "b.records/half-fails: its database change is left out: registry/db.json: sql[1]: statement 1",
    );
    has(w, "no such table: Nope");
    has(
        w,
        "b.records/no-row: its database change is left out: registry/db.json: the set on Races_Tracks matches no row",
    );
    has(
        w,
        "b.records/escape: its database change is left out: registry/db.json: sql ../../x.sql is not a file inside the addon",
    );
    has(
        w,
        "b.records: registry/db.json: db both is left out: the record's data matches more than one of its forms",
    );

    let (rows, store) = container_volta(&built, &t.0);
    assert_eq!(
        rows,
        [
            (1, "AlbertPark".into(), 59),
            (2, "Sakhir".into(), 57),
            (16, "Sochi".into(), 50),
            (30, "Reverse".into(), 57)
        ]
    );
    assert_eq!(store.export_bundle_count, 2);
    let pak = read_pak(&built.files[0].src);
    let registry: registry::Registry = serde_json::from_slice(&pak[&ui_path(registry::PATH)]).unwrap();
    assert!(!registry.records.contains_key("db"));
}

#[test]
fn addon_sql_cannot_reach_other_files_or_break_out_of_its_savepoint() {
    let t = Tree::new("guard");
    let stock = volta_stock(&t);
    let outside = t.0.join("outside.db");
    t.addon("e.vil", "ui".into(), Value::Null);
    let sql = |s: &str| json!({ "sql": [s] });
    record_file(
        &t,
        "e.vil",
        "db.json",
        json!([
            { "registry": "db", "key": "attach", "data": sql(&format!("ATTACH DATABASE '{}' AS x", outside.display())) },
            { "registry": "db", "key": "vacuum-into", "data": sql(&format!("VACUUM INTO '{}'", outside.display())) },
            { "registry": "db", "key": "extension", "data": sql("SELECT load_extension('/tmp/evil.so')") },
            { "registry": "db", "key": "pragma", "data": sql("PRAGMA writable_schema = ON") },
            { "registry": "db", "key": "commit", "data": sql("UPDATE Races_Tracks SET Laps = 2; COMMIT") },
            { "registry": "db", "key": "fine", "data": sql("UPDATE Races_Tracks SET Laps = upper(abs(-61)) WHERE TrackID = 1; PRAGMA table_info(Races_Tracks)") },
            { "registry": "db", "key": "insert", "data": { "insert": { "table": "Races_Tracks", "rows": [{ "TrackID": 40, "Name": "New", "Laps": 3 }] } } }
        ]),
    );
    t.enable(&["e.vil"]);
    let built = run(&t, &stock, None);

    for key in ["attach", "vacuum-into", "extension", "pragma", "commit"] {
        has(
            &built.warnings,
            &format!("e.vil/{key}: its database change is left out: registry/db.json:"),
        );
    }
    has(&built.warnings, "not authorized");
    for key in ["attach", "vacuum-into", "extension", "pragma", "commit"] {
        let start = format!("e.vil/{key}: its database change is left out:");
        assert!(
            built.problems.iter().any(|p| p.text.starts_with(&start)
                && p.late
                && p.turn_off.iter().map(|c| c.id.as_str()).eq(["e.vil"])),
            "no {start:?} in {:#?}",
            built.problems
        );
    }
    assert_eq!(built.problems.len(), 5, "{:#?}", built.problems);
    assert!(!outside.exists(), "an addon's SQL wrote {}", outside.display());
    assert!(
        built
            .lines
            .iter()
            .any(|l| l == "database: 2 change(s) from e.vil"),
        "{:?} {:?}",
        built.lines,
        built.warnings
    );
    let (rows, _) = container_volta(&built, &t.0);
    assert_eq!(
        rows,
        [
            (1, "AlbertPark".into(), 61),
            (2, "Bahrain".into(), 57),
            (16, "Sochi".into(), 53),
            (40, "New".into(), 3)
        ]
    );
}

struct FakeTrack;

impl apply::Applier for FakeTrack {
    fn registry(&self) -> &'static str {
        "track"
    }

    fn apply(&self, records: &[Record], cx: &apply::Ctx, out: &mut apply::Out) {
        for r in records {
            let addon = cx.on.iter().find(|a| a.id == r.addon).unwrap();
            out.db.push(volta::Named {
                id: r.id.clone(),
                file: r.file.clone(),
                change: volta::Change::Set(
                    serde_json::from_value(json!({
                        "table": "Races_Tracks", "where": { "TrackID": 16 }, "values": { "Name": r.data["name"] }
                    }))
                    .unwrap(),
                ),
            });
            out.ui.push((
                format!("swofty/addons/{}/minimap.svg", r.addon),
                b"<svg/>".to_vec(),
            ));
            out.records.push(Record::new(
                addon,
                (0, 99),
                "string",
                "TRACK_NAME_16",
                json!({ "en": r.data["name"] }),
                &r.file,
            ));
            out.packages.push(container::Package {
                path: "F1Manager24/Content/Circuits/Sochi/Lvl_Sochi.umap".into(),
                data: b"level".to_vec(),
                store: Some(
                    cx.stock
                        .store_entry("F1Manager24/Content/Circuits/Bahrain/Lvl_Bahrain.umap")
                        .unwrap(),
                ),
            });
            out.lines.push(format!("track: {} in {}", r.id, r.data["slot"]));
        }
    }
}

#[test]
fn an_applier_adds_database_changes_packages_ui_files_and_runtime_records() {
    let t = Tree::new("applier");
    let mut stock = volta_stock(&t);
    let bahrain = StoreEntry {
        export_count: 9,
        export_bundle_count: 1,
        imported_packages: vec![11, 22, 33],
        shader_map_hashes: Vec::new(),
    };
    stock.stores.insert(
        "F1Manager24/Content/Circuits/Bahrain/Lvl_Bahrain.umap".into(),
        bahrain.clone(),
    );
    t.addon("swofty.reverse", "track".into(), Value::Null);
    record_file(
        &t,
        "swofty.reverse",
        "track.json",
        json!([
            { "registry": "track", "key": "reverse", "data": { "slot": "sochi", "name": "Bahrain Reverse" } },
            { "registry": "db", "key": "laps", "data": { "set": {
                "table": "Races_Tracks", "where": { "TrackID": 16 }, "values": { "Laps": 57 } } } }
        ]),
    );
    t.enable(&["swofty.reverse"]);
    let mut std_lib = std_of(None);
    std_lib.schemas.insert("track", track_schema());
    std_lib.appliers.push(Box::new(FakeTrack));
    let built = run_std(&t, &stock, &std_lib);

    assert!(
        built
            .lines
            .iter()
            .any(|l| l == "track: swofty.reverse/reverse in \"sochi\"")
    );
    let (rows, _) = container_volta(&built, &t.0);
    assert_eq!(rows[2], (16, "Bahrain Reverse".into(), 57));
    let c = Container::open(&built.files[1].src, None).unwrap();
    assert_eq!(
        c.read("F1Manager24/Content/Circuits/Sochi/Lvl_Sochi.umap")
            .unwrap(),
        b"level"
    );
    let id = swofty_formats::unreal::iostore::package_id("/Game/Circuits/Sochi/Lvl_Sochi");
    assert_eq!(c.store_entry(id).unwrap(), Some(bahrain));
    let pak = read_pak(&built.files[0].src);
    assert_eq!(
        pak[&ui_path("swofty/addons/swofty.reverse/minimap.svg")],
        b"<svg/>"
    );
    let registry: registry::Registry = serde_json::from_slice(&pak[&ui_path(registry::PATH)]).unwrap();
    assert_eq!(
        registry.records["string"][0].data,
        json!({ "en": "Bahrain Reverse" })
    );
    assert_eq!(registry.records["track"][0].id, "swofty.reverse/reverse");
}

#[test]
fn overlays_conflict_like_replacers_and_a_record_level_when_moves_into_data() {
    let t = Tree::new("overlay");
    for (id, mode) in [("a.one", "replace"), ("b.two", "overlay"), ("c.three", "hide")] {
        t.addon(id, "ui".into(), Value::Null);
        record_file(
            &t,
            id,
            "r.json",
            json!([{ "registry": "ui.element", "key": "race.lap_counter",
                     "when": { "option": "on", "is": true }, "data": { "mode": mode, "component": "X" } }]),
        );
    }
    t.enable(&["a.one", "b.two", "c.three"]);
    let (on, _) = Folder::new(&t.data()).on();
    let mut schemas = Schemas::built_in();
    schemas.insert("ui.element", json!({ "type": "object", "required": ["mode"] }));
    let resolved = records::resolve(&on, &schemas, &Default::default());
    assert_eq!(
        resolved.conflicts,
        [Conflict {
            registry: "ui.element".into(),
            target: "race.lap_counter".into(),
            addons: vec!["a.one".into(), "b.two".into()],
            winner: "b.two".into(),
            by: Won::LoadOrder,
        }]
    );
    let kept: Vec<&str> = resolved.of("ui.element").iter().map(|r| r.id.as_str()).collect();
    assert_eq!(kept, ["b.two/race.lap_counter", "c.three/race.lap_counter"]);
    assert_eq!(
        resolved.of("ui.element")[1].data["when"],
        json!({ "option": "on", "is": true })
    );
}

fn season_fixture(t: &Tree, with_season: bool) -> (FakeStock, Std) {
    let mut stock = volta_stock(t);
    stock.stores.insert(
        "F1Manager24/Content/Circuits/Bahrain/Lvl_Bahrain.umap".into(),
        StoreEntry {
            export_count: 9,
            export_bundle_count: 1,
            imported_packages: vec![11],
            shader_map_hashes: Vec::new(),
        },
    );
    t.addon("t.track", "track".into(), Value::Null);
    record_file(
        t,
        "t.track",
        "track.json",
        json!([{ "registry": "track", "key": "reverse", "data": { "slot": "sochi", "name": "Bahrain Reverse" } }]),
    );
    t.addon("s.season", "ui".into(), json!({ "version": "2.0.0" }));
    t.file(
        "data/games/f1_manager_24/addons/s.season/ui/swofty/addons/s.season/career/2021/card.png",
        b"png",
    );
    t.file(
        "data/games/f1_manager_24/addons/s.season/career/2020/card.png",
        b"beside",
    );
    record_file(
        t,
        "s.season",
        "career.json",
        json!([
            { "registry": "career", "key": "2021", "data": {
                "name": "2021 Season", "year": 2021, "custom_team": true, "tagline": "Hamilton and Verstappen",
                "art": { "card": "career/2021/card.png", "background": "career/2021/missing.png" },
                "facts": [{ "label": "Races", "value": "22" }],
                "teams": [{ "team": 3, "name": "Red Bull", "colour": "#1E41FF", "drivers": ["Max"] }] } },
            { "registry": "career", "key": "2020", "data": { "name": "2020 Season", "year": 2020, "art": { "card": "career/2020/card.png" } } },
            { "registry": "db", "key": "laps", "when": { "career": "2021" }, "data": { "set": {
                "table": "Races_Tracks", "where": { "TrackID": 2 }, "values": { "Laps": 58 } } } },
            { "registry": "db", "key": "any", "when": { "career": ["2020", "2021"] }, "data": { "set": {
                "table": "Races_Tracks", "where": { "TrackID": 1 }, "values": { "Laps": 70 } } } },
            { "registry": "db", "key": "lost", "when": { "career": "1999" }, "data": { "set": {
                "table": "Races_Tracks", "where": { "TrackID": 1 }, "values": { "Laps": 1 } } } },
            { "registry": "string", "key": "TRACK_NAME_2", "when": { "career": "2021" }, "data": { "en": "Sakhir 2021" } }
        ]),
    );
    t.enable(&match with_season {
        true => vec!["t.track", "s.season"],
        false => vec!["t.track"],
    });
    let mut std_lib = std_of(None);
    std_lib.schemas.insert("track", track_schema());
    std_lib.schemas.insert("string", json!({ "type": "object" }));
    std_lib.appliers.push(Box::new(FakeTrack));
    (stock, std_lib)
}

fn volta_bytes(built: &Built) -> Vec<u8> {
    Container::open(&built.files[1].src, None)
        .unwrap()
        .read(volta::PACKAGE)
        .unwrap()
}

fn rows_of(path: &Path, sql: &str) -> Vec<(String, String)> {
    let conn =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut stmt = conn.prepare(sql).unwrap();
    stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

#[test]
fn career_types_get_their_own_database_and_the_stock_volta_stays_byte_identical() {
    let t = Tree::new("careers");
    let (stock, std_lib) = season_fixture(&t, true);
    let with = run_std(&t, &stock, &std_lib);
    let with_bytes = volta_bytes(&with);

    let dir = build_dir(&t.data());
    assert_eq!(
        with.careers.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        ["s.season/2021", "s.season/2020"]
    );
    assert_eq!(with.careers[0].path, dir.join("careers/s.season/2021.db"));
    let db = &with.careers[0].path;
    let names = rows_of(
        db,
        "SELECT Name, CAST(Laps AS TEXT) FROM Races_Tracks ORDER BY TrackID",
    );
    assert_eq!(
        names,
        [
            ("AlbertPark".into(), "70".into()),
            ("Bahrain".into(), "58".into()),
            ("Bahrain Reverse".into(), "53".into())
        ]
    );
    assert_eq!(
        rows_of(db, "SELECT Key, Value FROM Swofty_Career ORDER BY Key"),
        [
            ("addon".into(), "s.season".into()),
            ("career".into(), "s.season/2021".into()),
            ("name".into(), "2021 Season".into()),
            ("version".into(), "2.0.0".into()),
            ("year".into(), "2021".into())
        ]
    );
    let other = rows_of(
        &with.careers[1].path,
        "SELECT Name, CAST(Laps AS TEXT) FROM Races_Tracks ORDER BY TrackID",
    );
    assert_eq!(other[1], ("Bahrain".into(), "57".into()));
    assert_eq!(other[2].0, "Bahrain Reverse");

    has(
        &with.warnings,
        "its when.career s.season/1999 is not a career type",
    );
    has(&with.warnings, "career/2021/missing.png is not a file");

    let pak = read_pak(&with.files[0].src);
    let registry: registry::Registry = serde_json::from_slice(&pak[&ui_path(registry::PATH)]).unwrap();
    assert!(!registry.records.contains_key("career"));
    assert!(!registry.records.contains_key("db"));
    assert_eq!(
        registry.records["string"][0].data["when"],
        json!({ "career": "2021" })
    );
    let c = &registry.careers[0];
    assert_eq!(
        (c.year, c.id.as_str(), c.addon_name.as_str()),
        (2020, "s.season/2020", "Addon s.season")
    );
    assert_eq!(
        c.art.as_ref().unwrap().card,
        "swofty/addons/s.season/career/2020/card.png"
    );
    assert_eq!(
        pak[&ui_path("swofty/addons/s.season/career/2020/card.png")],
        b"beside"
    );
    assert!(!registry.careers[0].custom_team);
    let c = &registry.careers[1];
    assert!(
        c.custom_team,
        "a career record with custom_team reaches the picker's registry"
    );
    assert_eq!(c.name, "2021 Season");
    assert_eq!(
        c.art.as_ref().unwrap().card,
        "swofty/addons/s.season/career/2021/card.png"
    );
    assert_eq!(c.art.as_ref().unwrap().background, None);
    assert_eq!(c.teams[0].colour.as_deref(), Some("#1E41FF"));

    let game = with.stock_career.as_deref().unwrap();
    assert_eq!(game, dir.join("careers/game-2024.db"));
    assert_eq!(
        rows_of(
            game,
            "SELECT Key, Value FROM Swofty_Career WHERE Key <> 'version' ORDER BY Key"
        ),
        [
            ("addon".into(), "swofty.f1m-seasons-2024".into()),
            ("career".into(), "swofty.f1m-seasons-2024/2024".into()),
            ("name".into(), "2024 Season".into()),
            ("year".into(), "2024".into())
        ]
    );
    assert_eq!(
        rows_of(
            game,
            "SELECT Name, CAST(Laps AS TEXT) FROM Races_Tracks ORDER BY TrackID"
        )[2]
        .0,
        "Bahrain Reverse",
        "the tracks every season database has, and no season's own changes"
    );

    let again = run_std(&t, &stock, &std_lib);
    assert!(again.reused);
    std::fs::remove_file(game).unwrap();
    assert!(!run_std(&t, &stock, &std_lib).reused);
    assert!(game.is_file());
    std::fs::remove_file(db).unwrap();
    assert!(!run_std(&t, &stock, &std_lib).reused);
    assert!(db.is_file());

    t.enable(&["t.track"]);
    let without = run_std(&t, &stock, &std_lib);
    assert!(without.careers.is_empty());
    assert!(!dir.join("careers").exists());
    assert_eq!(volta_bytes(&without), with_bytes);
}

#[test]
fn a_career_scoped_record_of_an_addon_that_is_off_is_left_out_and_an_unscoped_db_record_warns() {
    let t = Tree::new("careers-off");
    let (stock, std_lib) = season_fixture(&t, true);
    t.addon("o.other", "ui".into(), Value::Null);
    record_file(
        &t,
        "o.other",
        "r.json",
        json!([
            { "registry": "string", "key": "A", "when": { "career": "off.addon/2022" }, "data": { "en": "A" } },
            { "registry": "string", "key": "B", "when": { "career": ["off.addon/2022", "s.season/2021"] }, "data": { "en": "B" } },
            { "registry": "string", "key": "C", "when": { "career": "s.season/2021", "save_has": "Custom_Juniors" }, "data": { "en": "C" } }
        ]),
    );
    record_file(
        &t,
        "s.season",
        "z.json",
        json!([{ "registry": "db", "key": "stock", "data": { "set": {
            "table": "Races_Tracks", "where": { "TrackID": 1 }, "values": { "Laps": 5 } } } }]),
    );
    t.enable(&["t.track", "s.season", "o.other"]);
    let built = run_std(&t, &stock, &std_lib);
    has(
        &built.warnings,
        "it has career types and a db record without when.career",
    );
    assert!(!built.warnings.iter().any(|w| w.contains("off.addon")));
    let pak = read_pak(&built.files[0].src);
    let registry: registry::Registry = serde_json::from_slice(&pak[&ui_path(registry::PATH)]).unwrap();
    let keys: Vec<&str> = registry.records["string"]
        .iter()
        .map(|r| r.key.as_str())
        .collect();
    assert!(keys.contains(&"B") && !keys.contains(&"A"), "{keys:?}");
    let c = registry.records["string"].iter().find(|r| r.key == "C");
    assert!(c.is_some(), "{keys:?}");
    let names = rows_of(
        &built.careers[0].path,
        "SELECT Name, CAST(Laps AS TEXT) FROM Races_Tracks WHERE TrackID = 1",
    );
    assert_eq!(names[0].1, "70");
}

#[test]
fn the_career_schema_and_when_career_check_their_fields() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/f1_manager_24/std/schemas");
    let (schemas, warnings) = Schemas::built_in().with_dir(&dir);
    assert!(warnings.is_empty(), "{warnings:?}");
    let career = schemas.get("career").unwrap();
    let ok = json!({ "name": "2021 Season", "year": 2021, "art": { "card": "c.png" } });
    assert_eq!(schema::check(career, &ok), Ok(()));
    for (field, value) in [
        ("year", json!("2021")),
        ("art", json!({})),
        ("facts", json!([{ "label": "a" }])),
        ("teams", json!([{ "team": 11, "name": "x" }])),
        ("colour", json!(1)),
    ] {
        let mut bad = ok.clone();
        bad[field] = value;
        assert!(schema::check(career, &bad).is_err(), "{field}");
    }
    let mut missing = ok.clone();
    missing.as_object_mut().unwrap().remove("name");
    assert_eq!(schema::check(career, &missing), Err("name is missing".into()));
    let when = |w: Value| json!({ "en": "x", "when": w });
    let string = schemas.get("string").unwrap();
    assert_eq!(schema::check(string, &when(json!({ "career": "2021" }))), Ok(()));
    assert_eq!(
        schema::check(string, &when(json!({ "career": ["2021", "a/b"] }))),
        Ok(())
    );
    assert_eq!(
        schema::check(string, &when(json!({ "option": "x", "is": 1, "career": "2021" }))),
        Ok(())
    );
    assert!(schema::check(string, &when(json!({}))).is_err());
    assert!(schema::check(string, &when(json!({ "career": "2021", "is": 1 }))).is_err());
    assert!(schema::check(string, &when(json!({ "career": 5 }))).is_err());
    let db = schemas.get("db").unwrap();
    let set = json!({ "table": "T", "where": { "a": 1 }, "values": { "b": 2 } });
    assert_eq!(
        schema::check(db, &json!({ "set": set, "when": { "career": "2021" } })),
        Ok(())
    );
    assert!(schema::check(db, &json!({ "set": set, "when": { "option": "x", "is": 1 } })).is_err());
}

#[test]
fn car_look_records_are_checked_gated_by_career_and_warn_without_the_native_capability() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/f1_manager_24/std/schemas");
    let (schemas, warnings) = Schemas::built_in().with_dir(&dir);
    assert!(warnings.is_empty(), "{warnings:?}");
    let look = schemas.get("car.look").unwrap();
    let write = json!({ "class": "CarActor", "property": "CarDataAssetObject",
        "asset": "/Game/Swofty/Seasons/2021/Cars/DA.DA" });
    assert_eq!(
        schema::check(look, &json!({ "writes": [write], "when": { "career": "2021" } })),
        Ok(())
    );
    let mut exact = write.clone();
    exact["exact"] = json!(true);
    exact["class_asset"] = json!("/Game/Cars/CarActor.CarActor");
    assert_eq!(schema::check(look, &json!({ "writes": [exact] })), Ok(()));
    let crew = json!({ "object": "/Game/Characters/ModularCharacters/ModularCharactersData/Pitcrew.Pitcrew",
        "soft_paths": { "/Game/Characters/Staff/PitCrew/MI_Torso.MI_Torso": "/Game/Swofty/Seasons/2022/Crew/MI_Torso.MI_Torso" } });
    let both = json!({ "writes": [write, crew] });
    assert_eq!(schema::check(look, &both), Ok(()));
    for bad in [
        json!({ "writes": [] }),
        json!({ "writes": [{ "class": "Car Actor", "property": "P", "asset": "/Game/Swofty/Seasons/x" }] }),
        json!({ "writes": [{ "class": "C", "property": "P-1", "asset": "/Game/Swofty/Seasons/x" }] }),
        json!({ "writes": [{ "class": "C", "property": "P", "asset": "/Game/Other/x" }] }),
        json!({ "writes": [{ "class": "C", "property": "P", "asset": "/Game/Swofty/Seasons/x", "exact": "yes" }] }),
        json!({ "writes": [{ "object": "/Game/X.X", "soft_paths": {} }] }),
        json!({ "writes": [{ "object": "/Game/X.X", "soft_paths": { "/Game/A.A": "/Game/Other/B.B" } }] }),
        json!({ "writes": [{ "object": "/Script/X.X", "soft_paths": { "/Game/A.A": "/Game/Swofty/Seasons/B.B" } }] }),
        json!({ "writes": [{ "object": "/Game/X.X", "class": "C", "soft_paths": { "/Game/A.A": "/Game/Swofty/Seasons/B.B" } }] }),
    ] {
        assert!(schema::check(look, &bad).is_err(), "{bad}");
    }

    let t = Tree::new("carlook");
    for (id, native) in [("a.looks", json!(["career.looks"])), ("b.nolooks", json!([]))] {
        t.addon(id, "ui".into(), json!({ "native": native }));
        record_file(
            &t,
            id,
            "r.json",
            json!([
                { "registry": "career", "key": "2021", "data": { "name": "2021", "year": 2021, "art": { "card": "c.png" } } },
                { "registry": "car.look", "key": "2021", "when": { "career": "2021" }, "data": { "writes": [write] } }
            ]),
        );
    }
    t.enable(&["a.looks", "b.nolooks"]);
    let (mut on, _) = Folder::new(&t.data()).on();
    on[0].native = vec![records::CAREER_LOOKS.to_owned()];
    on[1].native.clear();
    let resolved = records::resolve(&on, &schemas, &Default::default());
    assert_eq!(resolved.of("car.look").len(), 2);
    assert_eq!(
        resolved.of("car.look")[0].data["when"],
        json!({ "career": "2021" })
    );
    assert!(
        resolved
            .warnings
            .iter()
            .any(|w| w.starts_with("b.nolooks: it has car.look records")),
        "{:?}",
        resolved.warnings
    );
    assert!(
        !resolved
            .warnings
            .iter()
            .any(|w| w.starts_with("a.looks: it has car.look"))
    );
    let registry = registry::Registry::new(Default::default(), &on, &resolved, &[]);
    assert_eq!(registry.records["car.look"].len(), 2);
}

#[test]
fn a_db_record_with_when_track_is_used_only_while_an_addon_registers_that_track() {
    let t = Tree::new("whentrack");
    let (stock, std_lib) = season_fixture(&t, true);
    record_file(
        &t,
        "s.season",
        "t.json",
        json!([
            { "registry": "db", "key": "ring", "when": { "career": "2021", "track": "reverse" }, "data": { "set": {
                "table": "Races_Tracks", "where": { "TrackID": 1 }, "values": { "Laps": 41 } } } },
            { "registry": "db", "key": "other", "when": { "career": "2021", "track": ["nope", "t.track/reverse"] }, "data": { "set": {
                "table": "Races_Tracks", "where": { "TrackID": 1 }, "values": { "Laps": 42 } } } },
            { "registry": "db", "key": "missing", "when": { "career": "2021", "track": "nurburgring" }, "data": { "set": {
                "table": "Races_Tracks", "where": { "TrackID": 1 }, "values": { "Laps": 99 } } } },
            { "registry": "db", "key": "stockring", "when": { "track": "reverse" }, "data": { "set": {
                "table": "Races_Tracks", "where": { "TrackID": 2 }, "values": { "Laps": 11 } } } },
            { "registry": "db", "key": "stockmissing", "when": { "track": "nurburgring" }, "data": { "set": {
                "table": "Races_Tracks", "where": { "TrackID": 2 }, "values": { "Laps": 12 } } } }
        ]),
    );
    let built = run_std(&t, &stock, &std_lib);
    assert!(
        !built.warnings.iter().any(|w| w.contains("nurburgring")),
        "{:?}",
        built.warnings
    );
    let career = rows_of(
        &built.careers[0].path,
        "SELECT Name, CAST(Laps AS TEXT) FROM Races_Tracks ORDER BY TrackID",
    );
    assert_eq!(career[0].1, "42");
    assert_eq!(career[1].1, "58");
    let (stock_rows, _) = container_volta(&built, &t.0);
    assert_eq!(stock_rows[1].2, 11);
    assert_eq!(stock_rows[0].2, 58);
    let dbs = |s: &Schemas, v: Value| schema::check(s.get("db").unwrap(), &v);
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/f1_manager_24/std/schemas");
    let (schemas, _) = Schemas::built_in().with_dir(&dir);
    let set = json!({ "table": "T", "where": { "a": 1 }, "values": { "b": 2 } });
    assert_eq!(
        dbs(&schemas, json!({ "set": set, "when": { "track": ["a", "b"] } })),
        Ok(())
    );
    assert!(dbs(&schemas, json!({ "set": set, "when": {} })).is_err());
}

#[test]
fn a_legacy_database_file_a_db_record_names_is_not_also_applied_to_the_stock_database() {
    let t = Tree::new("legacy-named");
    let stock = volta_stock(&t);
    t.addon("a.named", "database".into(), Value::Null);
    t.file(
        "data/games/f1_manager_24/addons/a.named/database/laps.sql",
        b"UPDATE Races_Tracks SET Laps = 9 WHERE TrackID = 1;",
    );
    t.file(
        "data/games/f1_manager_24/addons/a.named/database/free.sql",
        b"UPDATE Races_Tracks SET Laps = 8 WHERE TrackID = 2;",
    );
    record_file(
        &t,
        "a.named",
        "career.json",
        json!([
            { "registry": "career", "key": "2021", "data": { "name": "2021", "year": 2021, "art": { "card": "c.png" } } },
            { "registry": "db", "key": "laps", "when": { "career": "2021" }, "data": { "sql": "database/laps.sql" } }
        ]),
    );
    t.enable(&["a.named"]);
    let built = run(&t, &stock, None);
    let (rows, _) = container_volta(&built, &t.0);
    assert_eq!(rows[0].2, 58);
    assert_eq!(rows[1].2, 8);
    let career = rows_of(
        &built.careers[0].path,
        "SELECT Name, CAST(Laps AS TEXT) FROM Races_Tracks ORDER BY TrackID",
    );
    assert_eq!(career[0].1, "9");
    assert_eq!(career[1].1, "57");
}

#[test]
fn records_for_disjoint_career_types_do_not_conflict_but_overlapping_or_unscoped_ones_do() {
    let tower = |id: &str, careers: Option<Value>| {
        let mut r = json!({ "registry": "ui.element", "key": "race.timing_tower", "data": { "mode": "replace", "component": id } });
        if let Some(c) = careers {
            r["when"] = json!({ "career": c });
        }
        r
    };
    let go = |name: &str, claims: &[(&str, Option<Value>)]| {
        let t = Tree::new(name);
        let mut ids = Vec::new();
        for (id, careers) in claims {
            t.addon(id, "ui".into(), Value::Null);
            let year = id.trim_start_matches("s.").to_owned();
            record_file(
                &t,
                id,
                "r.json",
                json!([
                    { "registry": "career", "key": year, "data": { "name": year, "year": year.parse::<i64>().unwrap(), "art": { "card": "c.png" } } },
                    tower(id, careers.clone())
                ]),
            );
            ids.push(*id);
        }
        t.enable(&ids);
        let mut std_lib = std_of(None);
        std_lib.schemas.insert("ui.element", element_schema());
        let built = run_std(&t, &FakeStock::pages(), &std_lib);
        let pak = read_pak(&built.files[0].src);
        let registry: registry::Registry = serde_json::from_slice(&pak[&ui_path(registry::PATH)]).unwrap();
        let n = registry.records.get("ui.element").map_or(0, Vec::len);
        assert!(
            n > 0,
            "{:?} {:?}",
            built.warnings,
            registry.records.keys().collect::<Vec<_>>()
        );
        (built, n)
    };
    let (built, kept) = go(
        "career-disjoint",
        &[("s.2021", Some(json!("2021"))), ("s.2022", Some(json!("2022")))],
    );
    assert!(built.conflicts.is_empty(), "{:?}", built.conflicts);
    assert_eq!(kept, 2);

    let (built, _) = go(
        "career-overlap",
        &[
            ("s.2021", Some(json!("2021"))),
            ("s.2022", Some(json!(["2022", "s.2022/2022"]))),
        ],
    );
    assert!(built.conflicts.is_empty());
    let (built, _) = go(
        "career-unscoped",
        &[("s.2021", Some(json!("2021"))), ("s.2022", None)],
    );
    assert_eq!(built.conflicts.len(), 1);
    assert_eq!(built.conflicts[0].winner, "s.2022");
}

#[test]
fn the_core_runs_std_1_2_and_the_season_addons_resolve_and_build_against_it() {
    let core_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/f1_manager_24/core");
    let core = CoreDir(core_dir);
    let std_version = core.versions().std.expect("core.json names the std");
    assert_eq!(std_version, "1.2.0");
    let have = semver::Version::parse(&std_version).unwrap();
    for ask in ["^1.2", "^1.1", "^1"] {
        assert!(semver::VersionReq::parse(ask).unwrap().matches(&have), "{ask}");
    }
    assert!(!semver::VersionReq::parse("^1.3").unwrap().matches(&have));

    let t = Tree::new("std12");
    let mut ids = Vec::new();
    for (id, ask) in [
        ("swofty.f1m-seasons-2020", "^1.2"),
        ("swofty.f1m-seasons-2021", "^1.2"),
        ("swofty.f1m-seasons-2022", "^1.2"),
        ("swofty.f1m-seasons-2023", "^1.2"),
        ("old.std11", "^1.1"),
    ] {
        t.addon(
            id,
            "ui".into(),
            json!({ "category": "seasons", "compat": { "game": "f1_manager_24", "std": ask } }),
        );
        t.file(
            &format!("data/games/f1_manager_24/addons/{id}/ui/swofty/addons/{id}/x.txt"),
            b"x",
        );
        ids.push(id);
    }
    t.enable(&ids);
    let built = run_std(&t, &volta_stock(&t), &std_of(Some(&core)));
    assert!(
        built.lines.iter().any(|l| l.starts_with("std 1.2.0 ")),
        "{:?}",
        built.lines
    );
    assert!(
        built.lines.iter().any(|l| l.starts_with("5 addons on")),
        "{:?}",
        built.lines
    );
    assert!(built.problems.is_empty(), "{:?}", built.problems);
    assert!(
        built.warnings.iter().all(|w| !w.to_lowercase().contains("std")),
        "{:?}",
        built.warnings
    );
}

fn set_options(t: &Tree, addon: &str, values: Value) {
    t.file(
        &format!("data/games/f1_manager_24/addon-data/{addon}/options.json"),
        values.to_string().as_bytes(),
    );
}

fn more_action_paks(t: &Tree, paks: Value) {
    t.addon(
        "a.more-action",
        "pak".into(),
        json!({
            "options": [
                { "id": "intensity", "type": "choice", "values": ["realistic", "spicy"], "default": "realistic" },
                { "id": "edition", "type": "choice", "values": ["standard", "strategy"], "default": "standard" }
            ],
            "paks": paks
        }),
    );
    for set in ["RS", "RT", "SS", "ST"] {
        for ext in ["pak", "utoc", "ucas"] {
            t.file(
                &format!("data/games/f1_manager_24/addons/a.more-action/paks/{set}.{ext}"),
                set.as_bytes(),
            );
        }
    }
    t.enable(&["a.more-action"]);
}

fn four_sets() -> Value {
    json!([
        { "set": "RS", "when": { "intensity": "realistic", "edition": "standard" } },
        { "set": "RT", "when": { "intensity": "realistic", "edition": "strategy" } },
        { "set": "SS", "when": { "intensity": "spicy", "edition": "standard" } },
        { "set": "ST", "when": { "intensity": "spicy", "edition": "strategy" } }
    ])
}

fn mounted(built: &Built) -> Vec<String> {
    built
        .files
        .iter()
        .filter(|f| f.name.ends_with(".utoc") && f.name != "zzzz_swofty_P.utoc")
        .map(|f| std::fs::read_to_string(&f.src).unwrap())
        .collect()
}

#[test]
fn a_pak_addon_mounts_only_the_set_its_options_name() {
    let t = Tree::new("pak-options");
    more_action_paks(&t, four_sets());
    let stock = FakeStock::pages();
    let by_default = run(&t, &stock, None);
    assert_eq!(mounted(&by_default), ["RS"]);
    let names: Vec<_> = by_default.files.iter().map(|f| f.name.as_str()).collect();
    assert!(names.contains(&"zzzz_swofty_a.more-action_1_P.utoc"), "{names:?}");
    assert!(!by_default.files.iter().any(|f| f.name.contains("_2_")));

    set_options(&t, "a.more-action", json!({ "intensity": "spicy" }));
    let spicy = run(&t, &stock, None);
    assert!(!spicy.reused, "an option change rebuilds");
    assert_eq!(mounted(&spicy), ["SS"]);

    set_options(
        &t,
        "a.more-action",
        json!({ "intensity": "spicy", "edition": "strategy" }),
    );
    assert_eq!(mounted(&run(&t, &stock, None)), ["ST"]);

    set_options(
        &t,
        "a.more-action",
        json!({ "intensity": "realistic", "edition": "strategy" }),
    );
    let back = run(&t, &stock, None);
    assert_eq!(mounted(&back), ["RT"]);
    assert!(
        back.lines
            .iter()
            .any(|l| l == "a.more-action: paks/RT as zzzz_swofty_a.more-action_1_P"),
        "{:?}",
        back.lines
    );
}

#[test]
fn a_value_no_set_is_listed_for_mounts_nothing_and_a_missing_set_is_said() {
    let t = Tree::new("pak-options-none");
    more_action_paks(
        &t,
        json!([{ "set": "RS", "when": { "intensity": "realistic" } }, { "set": "Gone" }]),
    );
    set_options(&t, "a.more-action", json!({ "intensity": "spicy" }));
    let built = run(&t, &FakeStock::pages(), None);
    assert!(mounted(&built).is_empty());
    assert!(
        built
            .lines
            .iter()
            .any(|l| l == "a.more-action: paks/Gone is not in the addon's folder"),
        "{:?}",
        built.lines
    );
}

#[test]
fn a_pak_addon_with_no_list_still_mounts_every_set() {
    let t = Tree::new("pak-options-all");
    more_action_paks(&t, json!([]));
    let built = run(&t, &FakeStock::pages(), None);
    assert_eq!(mounted(&built).len(), 4);
}

struct Looking<'a>(Folder, &'a str);

impl Source for Looking<'_> {
    fn on(&self) -> (Vec<OnAddon>, Vec<Dropped>) {
        self.0.on()
    }

    fn career_look(&self) -> Option<String> {
        Some(self.1.trim_end_matches("+cat"))
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
    }

    fn career_custom_team(&self) -> bool {
        self.1.ends_with("+cat")
    }
}

fn run_looking(t: &Tree, look: &str) -> Built {
    build(
        &build_dir(&t.data()),
        &Looking(Folder::new(&t.data()), look),
        &FakeStock::pages(),
        &game("stock 1"),
        &std_of(None),
    )
    .unwrap()
}

fn career_sets() -> Value {
    json!([
        { "set": "RS" },
        { "set": "RT", "when": { "career": "season-2025" } },
        { "set": "SS", "when": { "career": "season-2026" } }
    ])
}

#[test]
fn a_pak_set_scoped_to_a_career_is_mounted_only_for_the_newest_careers_look() {
    let t = Tree::new("pak-career-look");
    more_action_paks(&t, career_sets());
    let stock = run_looking(&t, "");
    assert_eq!(mounted(&stock), ["RS"]);
    assert_eq!(stock.look.as_deref(), Some("stock"));
    let a = run_looking(&t, "a.more-action/season-2025");
    assert!(!a.reused, "a new look rebuilds");
    assert_eq!(mounted(&a), ["RS", "RT"]);
    assert_eq!(a.look.as_deref(), Some("a.more-action/season-2025"));
    let b = run_looking(&t, "a.more-action/season-2026");
    assert_eq!(mounted(&b), ["RS", "SS"]);
    let registry: registry::Registry =
        serde_json::from_slice(&read_pak(&b.files[0].src)[&ui_path(registry::PATH)]).unwrap();
    assert_eq!(
        registry.look.as_deref(),
        Some("a.more-action/season-2026"),
        "the registry names the look for the in-game core to compare with a loaded career"
    );
    let mut scoped: Vec<_> = registry
        .look_sets
        .iter()
        .map(|l| (l.set.as_str(), l.career.as_str()))
        .collect();
    scoped.sort();
    assert_eq!(
        scoped,
        [("RT", "season-2025"), ("SS", "season-2026")],
        "and lists the sets that only one career type mounts"
    );
    assert_eq!(mounted(&run_looking(&t, "other.addon/season-2025")), ["RS"]);
    assert_eq!(mounted(&run_looking(&t, "stock")), ["RS"]);
}

#[test]
fn a_pak_set_scoped_to_custom_team_mounts_only_for_a_create_a_team_career_and_a_rebuild_follows_the_switch() {
    let t = Tree::new("pak-custom-team");
    more_action_paks(
        &t,
        json!([
            { "set": "RS" },
            { "set": "RT", "when": { "career": "2026", "custom_team": "off" } },
            { "set": "SS", "when": { "custom_team": "on" } }
        ]),
    );
    let id = "a.more-action/2026";
    let team = run_looking(&t, &format!("{id}+cat"));
    assert_eq!(mounted(&team), ["RS", "SS"]);
    assert_eq!(team.look_custom_team, Some(true));
    let normal = run_looking(&t, id);
    assert!(!normal.reused, "the same career type made another way rebuilds");
    assert_eq!(mounted(&normal), ["RS", "RT"]);
    assert_eq!(normal.look_custom_team, Some(false));
    assert_eq!(mounted(&run_looking(&t, "stock")), ["RS"]);
}

fn year_sets() -> Value {
    json!([
        { "set": "RS" },
        { "set": "RT", "when": { "career": "2025" } },
        { "set": "SS", "when": { "career": "2026" } }
    ])
}

#[test]
fn each_years_car_sets_mount_only_for_that_years_career_and_the_log_says_which() {
    let t = Tree::new("pak-career-years");
    more_action_paks(&t, year_sets());
    let id = |y: &str| format!("a.more-action/{y}");
    assert_eq!(mounted(&run_looking(&t, &id("2025"))), ["RS", "RT"]);
    let b26 = run_looking(&t, &id("2026"));
    assert_eq!(mounted(&b26), ["RS", "SS"]);
    assert_eq!(b26.look_custom_team, None, "no set asks how the career was made");
    let line = b26.lines.iter().find(|l| l.starts_with("career look ")).unwrap();
    assert!(
        line.contains("a.more-action/2026")
            && line.contains("mounts [SS]")
            && line.contains("leaves out [RT]"),
        "{line}"
    );
    assert_eq!(mounted(&run_looking(&t, "swofty.f1m-seasons-2021/2021")), ["RS"]);
    assert_eq!(mounted(&run_looking(&t, "stock")), ["RS"]);
    assert_eq!(mounted(&run_looking(&t, "")), ["RS"]);
    let again = run_looking(&t, &id("2025"));
    assert_eq!(
        mounted(&again),
        ["RS", "RT"],
        "a second Play after another year's rebuilds for this one"
    );
    let reused = run_looking(&t, &id("2025"));
    assert!(reused.reused);
    assert_eq!(
        reused
            .lines
            .iter()
            .filter(|l| l.starts_with("career look "))
            .count(),
        1
    );
}

#[test]
fn an_addon_with_no_career_scoped_set_builds_the_same_whatever_the_look() {
    let t = Tree::new("pak-career-look-none");
    more_action_paks(&t, four_sets());
    let stock = run_looking(&t, "");
    let season = run_looking(&t, "a.more-action/season-2026");
    assert!(season.reused);
    assert_eq!(season.hash, stock.hash);
    assert_eq!(season.look, None);
    assert_eq!(mounted(&season), ["RS"]);
}

const OTHER: &str = "F1Manager24/Content/Other/Thing.uasset";

fn mod_container(t: &Tree, addon: &str, set: &str, packages: &[(&str, Vec<u8>, StoreEntry)]) {
    let mut writer = swofty_formats::unreal::iostore::ContainerWriter::new(set);
    for (path, data, store) in packages {
        writer.add_package(path, data.clone(), store.clone()).unwrap();
    }
    let out = t.0.join(format!("mod-{set}"));
    std::fs::create_dir_all(&out).unwrap();
    let [utoc, ucas, pak] = writer.write_set(&out, &PakWriter::new(MOUNT)).unwrap();
    for (src, ext) in [(pak, "pak"), (utoc, "utoc"), (ucas, "ucas")] {
        t.file(
            &format!("data/games/f1_manager_24/addons/{addon}/paks/{set}.{ext}"),
            &std::fs::read(src).unwrap(),
        );
    }
}

#[test]
fn what_the_build_writes_starts_from_the_package_a_pak_addon_mounts() {
    let t = Tree::new("pak-layered");
    let stock = volta_stock(&t);

    let modded_db = {
        let path = t.0.join("modded.db");
        std::fs::copy(t.0.join("fixture.db"), &path).unwrap();
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute("UPDATE Races_Tracks SET Laps = 99 WHERE TrackID = 1", [])
            .unwrap();
        drop(conn);
        std::fs::read(&path).unwrap()
    };
    let mods_store = StoreEntry {
        export_count: 7,
        export_bundle_count: 9,
        ..StoreEntry::default()
    };
    t.addon("a.more-action", "pak".into(), json!({}));
    mod_container(
        &t,
        "a.more-action",
        "RaceMod",
        &[
            (volta::PACKAGE, fixture_package(&modded_db), mods_store.clone()),
            (OTHER, fixture_package(&modded_db), mods_store.clone()),
        ],
    );
    t.addon("b.records", "ui".into(), Value::Null);
    record_file(
        &t,
        "b.records",
        "db.json",
        json!([{ "registry": "db", "key": "reverse", "data": { "insert": {
            "table": "Races_Tracks", "rows": [{ "TrackID": 30, "Name": "Reverse", "Laps": 57 }] } } }]),
    );
    t.enable(&["a.more-action", "b.records"]);
    let built = run(&t, &stock, None);

    let generated = built
        .files
        .iter()
        .find(|f| f.name == "zzzz_swofty_P.utoc")
        .unwrap();
    let c = Container::open(&generated.src, None).unwrap();
    let package = c.read(volta::PACKAGE).unwrap();
    let rows = names(&package[volta::sqlite_range(&package).unwrap()], &t.0);
    assert!(
        rows.contains(&(1, "AlbertPark".to_owned(), 99)),
        "the mod's change is kept: {rows:?}"
    );
    assert!(
        rows.contains(&(30, "Reverse".to_owned(), 57)),
        "the build's own row is added: {rows:?}"
    );
    assert!(rows.contains(&(2, "Bahrain".to_owned(), 57)), "{rows:?}");
    let id = swofty_formats::unreal::iostore::package_id("/Game/Database/Volta");
    assert_eq!(c.store_entry(id).unwrap().unwrap(), mods_store);
    assert!(
        built
            .lines
            .iter()
            .any(|l| l.starts_with("built over the pak addons' own: ") && l.contains("Volta.uasset")),
        "{:?}",
        built.lines
    );

    let placed = built
        .files
        .iter()
        .find(|f| f.name == "zzzz_swofty_a.more-action_1_P.utoc")
        .unwrap();
    let kept = Container::open(&placed.src, None).unwrap();
    assert!(
        kept.file(volta::PACKAGE).is_none(),
        "the set is placed without the package the build writes"
    );
    assert!(kept.file(OTHER).is_some(), "and keeps its other packages");
    assert_eq!(
        kept.store_entry(swofty_formats::unreal::iostore::package_id("/Game/Other/Thing"))
            .unwrap()
            .unwrap(),
        mods_store
    );
    assert!(
        built
            .files
            .iter()
            .any(|f| f.name == "zzzz_swofty_a.more-action_1_P.pak"),
        "{:?}",
        built.files
    );

    let alone = {
        let t = Tree::new("pak-layered-base");
        let stock = volta_stock(&t);
        t.addon("b.records", "ui".into(), Value::Null);
        record_file(
            &t,
            "b.records",
            "db.json",
            json!([{ "registry": "db", "key": "reverse", "data": { "insert": {
                "table": "Races_Tracks", "rows": [{ "TrackID": 30, "Name": "Reverse", "Laps": 57 }] } } }]),
        );
        t.enable(&["b.records"]);
        let built = run(&t, &stock, None);
        let c = Container::open(&built.files[1].src, None).unwrap();
        let package = c.read(volta::PACKAGE).unwrap();
        names(&package[volta::sqlite_range(&package).unwrap()], &t.0)
    };
    assert!(
        alone.contains(&(1, "AlbertPark".to_owned(), 58)),
        "without the mod the stock value stands"
    );
}

#[test]
fn runtime_record_files_beside_the_manifest_are_packed_like_ui_files() {
    let t = Tree::new("record-files");
    t.addon("a.logos", "ui".into(), Value::Null);
    t.file(
        "data/games/f1_manager_24/addons/a.logos/career/2020/teams/ferrari-small.png",
        b"beside",
    );
    t.file(
        "data/games/f1_manager_24/addons/a.logos/fonts/Mono.woff2",
        b"font",
    );
    t.file(
        "data/games/f1_manager_24/addons/a.logos/ui/swofty/addons/a.logos/img/own.png",
        b"own",
    );
    record_file(
        &t,
        "a.logos",
        "r.json",
        json!([
            { "registry": "image", "key": "team.1.logo-small", "data": { "file": "career/2020/teams/ferrari-small.png" } },
            { "registry": "image", "key": "team.2.logo-small", "data": { "file": "img/own.png" } },
            { "registry": "image", "key": "team.3.logo-small", "data": { "file": "career/2020/teams/nope.png" } },
            { "registry": "image", "key": "team.4.logo-small", "data": { "file": "https://example.com/x.png" } },
            { "registry": "font", "key": "Mono", "data": { "files": [ { "file": "fonts/Mono.woff2" } ] } }
        ]),
    );
    t.enable(&["a.logos"]);
    let mut std_lib = std_of(None);
    for (name, schema) in [
        (
            "image",
            json!({ "type": "object", "required": ["file"], "properties": { "file": { "type": "string" } } }),
        ),
        ("font", json!({ "type": "object" })),
    ] {
        std_lib.schemas.insert(name, schema);
    }
    let built = run_std(&t, &FakeStock::pages(), &std_lib);
    let pak = read_pak(&built.files[0].src);
    assert_eq!(
        pak[&ui_path("swofty/addons/a.logos/career/2020/teams/ferrari-small.png")],
        b"beside"
    );
    assert_eq!(pak[&ui_path("swofty/addons/a.logos/img/own.png")], b"own");
    assert_eq!(pak[&ui_path("swofty/addons/a.logos/fonts/Mono.woff2")], b"font");
    assert!(!pak.keys().any(|k| k.contains("example.com")));
    has(
        &built.warnings,
        "image team.3.logo-small: career/2020/teams/nope.png is not a file in the addon's folder",
    );
    assert_eq!(
        built
            .warnings
            .iter()
            .filter(|w| w.contains("is not a file"))
            .count(),
        1,
        "{:?}",
        built.warnings
    );
}

#[test]
fn the_colour_schema_takes_hex_colours_and_a_career_condition_only() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/f1_manager_24");
    let (schemas, warnings) = Schemas::built_in().with_dir(&repo.join("std/schemas"));
    assert!(warnings.is_empty(), "{warnings:?}");
    let s = schemas.get("colour").expect("the std lib has a colour schema");
    let ok = json!({ "primary": "#F596C8", "fanfare1": "#F596C8", "fanfare2": "#FFFFFF", "when": { "career": "2020" } });
    assert_eq!(schema::check(s, &ok), Ok(()));
    assert_eq!(schema::check(s, &json!({ "primary": "#F596C8" })), Ok(()));
    for bad in [
        json!({}),
        json!({ "primary": "F596C8" }),
        json!({ "primary": "#F596C" }),
        json!({ "primary": "#F596C8", "fanfare2": "red" }),
        json!({ "primary": "#F596C8", "extra": 1 }),
    ] {
        assert!(schema::check(s, &bad).is_err(), "{bad}");
    }
    let target = |career: &str| Record {
        registry: "colour".into(),
        key: "team.5".into(),
        id: format!("a/{career}"),
        addon: "a".into(),
        data: json!({ "primary": "#F596C8", "when": { "career": career } }),
        priority: 0,
        file: "r.json".into(),
        layers: Vec::new(),
        order: (0, 0),
    };
    assert_eq!(
        records::target(Some(s), &target("2020")),
        Some("team.5".to_owned())
    );
}

#[test]
fn a_game_image_record_copies_nothing_and_an_invalid_game_path_is_refused() {
    let t = Tree::new("game-image");
    t.addon("a.logos", "ui".into(), Value::Null);
    record_file(
        &t,
        "a.logos",
        "r.json",
        json!([
            { "registry": "image", "key": "team.3.logo", "data": { "game": "TeamLogos/Standard/Ferrari", "when": { "career": "2020" } } },
            { "registry": "image", "key": "team.4.logo", "data": { "game": "../TeamLogos/Standard/Ferrari" } },
            { "registry": "image", "key": "team.5.logo", "data": { "game": "https://example.com/x" } },
            { "registry": "image", "key": "team.6.logo", "data": { "game": "/TeamLogos/Standard/Ferrari" } },
            { "registry": "image", "key": "team.7.logo", "data": { "game": "Ferrari" } },
            { "registry": "image", "key": "team.8.logo", "data": { "game": "TeamLogos/Standard/Ferrari", "file": "x.png" } },
            { "registry": "image", "key": "team.9.logo", "data": {} }
        ]),
    );
    t.enable(&["a.logos"]);
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/f1_manager_24/std/schemas");
    let mut std_lib = std_of(None);
    std_lib
        .schemas
        .insert("image", crate::read_json(&repo.join("image.json")).unwrap());
    let built = run_std(&t, &FakeStock::pages(), &std_lib);
    let pak = read_pak(&built.files[0].src);
    assert!(!pak.keys().any(|k| k.contains("TeamLogos")));
    assert!(
        !built.warnings.iter().any(|w| w.contains("is not a file")),
        "{:?}",
        built.warnings
    );
    let refused: Vec<&str> = built.problems.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(refused.len(), 6, "{refused:#?}");
    assert!(!refused.iter().any(|p| p.contains("team.3.logo")), "{refused:#?}");
}

fn amd_signature(source: &str) -> (Vec<String>, Vec<String>) {
    let open = source.find("define([").expect("an AMD define");
    let after = &source[open + "define([".len()..];
    let close = after.find(']').expect("the dependency list ends");
    let deps = after[..close]
        .split(',')
        .map(|d| d.trim().trim_matches('"').to_owned())
        .filter(|d| !d.is_empty())
        .collect();
    let rest = &after[close..];
    let params_open = rest.find("function (").expect("the factory") + "function (".len();
    let params_len = rest[params_open..].find(')').expect("the factory parameters end");
    let params = rest[params_open..params_open + params_len]
        .split(',')
        .map(|p| p.trim().to_owned())
        .filter(|p| !p.is_empty())
        .collect();
    (deps, params)
}

fn amd_problems(name: &str, source: &str, aliases: Option<&[(&str, &str)]>) -> Vec<String> {
    let (deps, params) = amd_signature(source);
    if deps.len() != params.len() {
        return vec![format!(
            "{name}: {} dependencies but {} factory parameters",
            deps.len(),
            params.len()
        )];
    }
    let Some(aliases) = aliases else {
        return Vec::new();
    };
    let mut problems = Vec::new();
    for (dep, param) in deps.iter().zip(&params) {
        let segment = dep.rsplit('/').next().unwrap_or(dep);
        let expected = aliases
            .iter()
            .find(|(from, _)| *from == segment)
            .map_or(segment, |(_, to)| *to);
        if expected != param {
            problems.push(format!(
                "{name}: dependency {dep} is bound to {param}, expected {expected}"
            ));
        }
    }
    problems
}

const CORE_ALIASES: &[(&str, &str)] = &[("options", "optionRows"), ("continue", "continueLog")];

fn core_modules() -> Vec<(String, String)> {
    let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/f1_manager_24/core");
    let mut found = Vec::new();
    for dir in ["", "std", "lib"] {
        for entry in std::fs::read_dir(core.join(dir)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "js") && path.file_name().is_some_and(|n| n != "std.js")
            {
                let name = format!("{dir}/{}", path.file_name().unwrap().to_string_lossy());
                found.push((name, std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
    found
}

#[test]
fn every_core_amd_module_takes_as_many_parameters_as_it_has_dependencies() {
    let modules = core_modules();
    assert!(modules.len() > 20);
    let mut problems = Vec::new();
    for (name, source) in &modules {
        if !source.contains("define([") {
            continue;
        }
        let aliases = (name == "/core.js").then_some(CORE_ALIASES);
        problems.extend(amd_problems(name, source, aliases));
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn a_core_define_list_with_a_parameter_missing_is_caught() {
    let core = core_modules()
        .into_iter()
        .find(|(name, _)| name == "/core.js")
        .unwrap()
        .1;
    assert!(core.contains("images, colours, fonts, elements"));
    let broken = core.replacen("images, colours, fonts, elements", "images, fonts, elements", 1);
    let problems = amd_problems("/core.js", &broken, Some(CORE_ALIASES));
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("factory parameters"));
}

fn paks_dir_with(tag: &str, files: &[(&str, Vec<u8>)]) -> PathBuf {
    let game = std::env::temp_dir().join(format!("swofty-f1m-paks-{tag}-{}", std::process::id()));
    std::fs::remove_dir_all(&game).ok();
    let dir = stock::paks_dir(&game);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, bytes) in files {
        std::fs::write(dir.join(name), bytes).unwrap();
    }
    game
}

fn stock_set(name: &str) -> Vec<(String, Vec<u8>)> {
    let mut w = swofty_formats::unreal::iostore::ContainerWriter::new(name);
    w.add_file("F1Manager24/Content/Mods/Own.ubulk", b"stock bytes".to_vec())
        .unwrap();
    let (utoc, ucas) = w.to_bytes().unwrap();
    vec![(format!("{name}.utoc"), utoc), (format!("{name}.ucas"), ucas)]
}

#[test]
fn another_mods_broken_container_in_the_paks_folder_is_left_alone_and_the_stock_reads_stay_the_same() {
    let mut files: Vec<(String, Vec<u8>)> = stock_set("pakchunk0-Windows");
    files.push(("RRacingV3_1_P.utoc".into(), vec![7; 499]));
    files.push(("RRacingV3_1_P.ucas".into(), vec![9; 64]));
    files.push(("RRacingV3_1_P.pak".into(), vec![3; 10]));
    let refs: Vec<(&str, Vec<u8>)> = files.iter().map(|(n, b)| (n.as_str(), b.clone())).collect();
    let game = paks_dir_with("foreign", &refs);
    let paks = Paks::new(&game);
    assert_eq!(
        paks.package("F1Manager24/Content/Mods/Own.ubulk").unwrap(),
        b"stock bytes"
    );
    let notes = paks.notes();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].contains("RRacingV3_1_P.utoc") && notes[0].contains("left alone"),
        "{notes:?}"
    );
    assert!(!paks.stamp().contains("RRacingV3_1_P"));
    std::fs::remove_dir_all(&game).ok();
}

#[test]
fn a_foreign_container_holding_a_stock_package_is_named_in_a_note_and_never_read() {
    let mut files: Vec<(String, Vec<u8>)> = stock_set("pakchunk0-Windows");
    let mut w = swofty_formats::unreal::iostore::ContainerWriter::new("Other_P");
    w.add_file("F1Manager24/Content/Mods/Own.ubulk", b"other bytes".to_vec())
        .unwrap();
    let (utoc, ucas) = w.to_bytes().unwrap();
    files.push(("Other_P.utoc".into(), utoc));
    files.push(("Other_P.ucas".into(), ucas));
    let refs: Vec<(&str, Vec<u8>)> = files.iter().map(|(n, b)| (n.as_str(), b.clone())).collect();
    let game = paks_dir_with("override", &refs);
    let paks = Paks::new(&game);
    assert_eq!(
        paks.package("F1Manager24/Content/Mods/Own.ubulk").unwrap(),
        b"stock bytes"
    );
    let notes = paks.notes();
    assert!(
        notes
            .iter()
            .any(|n| n.contains("Other_P.utoc replaces 1 of the game's packages")),
        "{notes:?}"
    );
    std::fs::remove_dir_all(&game).ok();
}

#[test]
fn a_tampered_stock_container_is_still_refused() {
    let mut files: Vec<(String, Vec<u8>)> = vec![
        ("pakchunk0-Windows.utoc".into(), vec![7; 499]),
        ("pakchunk0-Windows.ucas".into(), vec![9; 64]),
    ];
    files.extend(stock_set("pakchunk1-Windows"));
    let refs: Vec<(&str, Vec<u8>)> = files.iter().map(|(n, b)| (n.as_str(), b.clone())).collect();
    let game = paks_dir_with("tampered", &refs);
    let result = Paks::new(&game).package("F1Manager24/Content/Mods/Own.ubulk");
    let err = result.expect_err("a tampered stock container must be refused");
    assert!(matches!(err, crate::Error::Formats(_)), "{err:?}");
    let text = err.to_string();
    assert!(
        text.contains("pakchunk0-Windows.utoc") && text.contains("bad magic at 0x0: expected an IoStore TOC"),
        "{err:?}"
    );
    std::fs::remove_dir_all(&game).ok();
}

#[test]
fn twelve_sets_of_one_addon_keep_their_order_in_their_names_and_a_lone_pak_is_a_set() {
    let t = Tree::new("twelve-sets");
    t.addon("y.many", "pak".into(), serde_json::Value::Null);
    for i in 0..12 {
        t.file(
            &format!("data/games/f1_manager_24/addons/y.many/paks/S{i:02}.pak"),
            b"p",
        );
    }
    t.enable(&["y.many"]);
    let built = run(&t, &FakeStock::pages(), None);
    let names: Vec<String> = built
        .files
        .iter()
        .map(|f| f.name.clone())
        .filter(|n| n.starts_with("zzzz_swofty_y.many_"))
        .collect();
    assert_eq!(names.len(), 12, "each lone .pak is placed: {names:?}");
    assert_eq!(names[0], "zzzz_swofty_y.many_1_P.pak");
    assert_eq!(names[11], "zzzz_swofty_y.many_12_P.pak");
    let orders: Vec<u64> = names
        .iter()
        .map(|n| mount::order(mount::Folder::Saved, n))
        .collect();
    assert!(
        orders.windows(2).all(|w| w[0] < w[1]),
        "the mount order is the order of the sets: {orders:?}"
    );
}

#[test]
fn single_and_multi_set_pak_addons_mount_in_load_order_under_the_generated_set_and_the_loader() {
    let t = Tree::new("mount-order");
    for (id, sets) in [
        ("a.one", 1),
        ("b.many", 12),
        ("c.two", 1),
        ("d.few", 3),
        ("e.last", 1),
    ] {
        t.addon(id, "pak".into(), serde_json::Value::Null);
        for i in 0..sets {
            t.file(
                &format!("data/games/f1_manager_24/addons/{id}/paks/S{i:02}.pak"),
                b"p",
            );
        }
    }
    t.enable(&["a.one", "b.many", "c.two", "d.few", "e.last"]);
    let built = run(&t, &FakeStock::pages(), None);
    let ours: Vec<&str> = built
        .files
        .iter()
        .map(|f| f.name.as_str())
        .filter(|n| n.ends_with(".pak"))
        .collect();
    let order = |n: &str| mount::order(mount::Folder::Saved, n);
    let generated = order("zzzz_swofty_P.pak");
    let loader = order(&format!("{}.pak", hook::LOADER));
    let addons: Vec<&str> = ours
        .iter()
        .copied()
        .filter(|n| *n != "zzzz_swofty_P.pak" && !n.contains("loader"))
        .collect();
    assert_eq!(addons.len(), 18);
    let orders: Vec<u64> = addons.iter().map(|n| order(n)).collect();
    assert!(
        orders.windows(2).all(|w| w[0] < w[1]),
        "mount order follows the load order: {addons:?} {orders:?}"
    );
    assert!(generated < orders[0] && *orders.last().unwrap() < loader);
    let id_at = |n: &str| {
        n.trim_start_matches("zzzz_swofty_")
            .rsplitn(3, '_')
            .nth(2)
            .unwrap()
            .to_owned()
    };
    let ids: Vec<String> = addons.iter().map(|n| id_at(n)).collect();
    let mut by_load = ids.clone();
    by_load.sort_by_key(|i| {
        ["a.one", "b.many", "c.two", "d.few", "e.last"]
            .iter()
            .position(|x| x == i)
    });
    assert_eq!(
        ids, by_load,
        "addons come in load order, each addon's sets together"
    );
}

fn bulk_set(t: &Tree, addon: &str, set: &str, paths: &[&str]) {
    let mut writer = swofty_formats::unreal::iostore::ContainerWriter::new(set);
    for (i, path) in paths.iter().enumerate() {
        writer.add_file(path, vec![i as u8 + 1; 64]).unwrap();
    }
    let out = t.0.join(format!("bulk-{addon}-{set}"));
    std::fs::create_dir_all(&out).unwrap();
    let [utoc, ucas, pak] = writer.write_set(&out, &PakWriter::new(MOUNT)).unwrap();
    for (src, ext) in [(pak, "pak"), (utoc, "utoc"), (ucas, "ucas")] {
        t.file(
            &format!("data/games/f1_manager_24/addons/{addon}/paks/{set}.{ext}"),
            &std::fs::read(src).unwrap(),
        );
    }
}

#[test]
fn two_pak_addons_with_the_same_game_file_conflict_and_the_later_one_wins() {
    let t = Tree::new("pak-overlap");
    let livery = "F1Manager24/Content/Cars/Team/Textures/T_livery.ubulk";
    let wheel = "F1Manager24/Content/Cars/Team/Textures/T_wheel.ubulk";
    let other = "F1Manager24/Content/Cars/Team/Textures/T_other.ubulk";
    for (addon, set, paths) in [
        ("local.one", "One_P", vec![livery, wheel]),
        ("local.two", "Two_P", vec![livery, wheel, other]),
        ("local.three", "Three_P", vec![other]),
    ] {
        t.addon(addon, "pak".into(), serde_json::Value::Null);
        bulk_set(&t, addon, set, &paths);
    }
    t.enable(&["local.one", "local.two", "local.three"]);
    let built = run(&t, &FakeStock::pages(), None);
    let paks: Vec<&Conflict> = built.conflicts.iter().filter(|c| c.registry == "pak").collect();
    assert_eq!(paks.len(), 2, "{paks:?}");
    assert_eq!(paks[0].addons, ["local.one", "local.two"]);
    assert_eq!(paks[0].winner, "local.two");
    assert_eq!(paks[0].by, Won::LoadOrder);
    assert!(paks[0].target.starts_with("2 game file(s)"), "{}", paks[0].target);
    assert_eq!(paks[1].addons, ["local.two", "local.three"]);
    assert!(paks[0].lost_by("local.one") && !paks[0].lost_by("local.two"));
    assert!(
        built
            .warnings
            .iter()
            .any(|w| w.starts_with("local.one and local.two both have 2 game file(s)")),
        "{:?}",
        built.warnings
    );
    t.enable(&["local.one", "local.three"]);
    let again = run(&t, &FakeStock::pages(), None);
    assert!(again.conflicts.iter().all(|c| c.registry != "pak"));
}

#[test]
fn two_pak_addons_with_one_container_id_each_get_their_own() {
    let t = Tree::new("pak-same-container");
    for (addon, path) in [
        ("local.one", "F1Manager24/Content/A/T_a.ubulk"),
        ("local.two", "F1Manager24/Content/B/T_b.ubulk"),
    ] {
        t.addon(addon, "pak".into(), serde_json::Value::Null);
        bulk_set(&t, addon, "Same_P", &[path]);
    }
    t.enable(&["local.one", "local.two"]);
    let built = run(&t, &FakeStock::pages(), None);
    let id_of = |name: &str| {
        let f = built.files.iter().find(|f| f.name == name).unwrap();
        Container::open(&f.src, None).unwrap().container_id
    };
    let one = id_of("zzzz_swofty_local.one_1_P.utoc");
    let two = id_of("zzzz_swofty_local.two_2_P.utoc");
    assert_ne!(one, two);
    assert!(
        built
            .lines
            .iter()
            .any(|l| l == "local.two: paks/Same_P given its own container id"),
        "{:?}",
        built.lines
    );
}

struct Standing(Folder);

impl Source for Standing {
    fn on(&self) -> (Vec<OnAddon>, Vec<Dropped>) {
        self.0.on()
    }

    fn standins(&self, _: &Schemas) -> Vec<super::apply::StandIn> {
        vec![super::apply::StandIn {
            id: 36,
            name: "Jerez".to_owned(),
            base: 5,
            addon: Some(("pajko.f1m-jerez".to_owned(), "Jerez".to_owned())),
        }]
    }
}

#[test]
fn a_live_room_session_gives_no_stand_ins_for_the_players_other_saves() {
    let t = Tree::new("room-standins");
    let inner = Standing(Folder::new(&t.data()));
    let schemas = std_of(None).schemas;
    let solo = super::addons::Bridged::new(&inner, None, None, false);
    assert_eq!(solo.standins(&schemas).len(), 1);
    let room = super::addons::Bridged::new(&inner, None, None, true);
    assert!(room.standins(&schemas).is_empty());
}

#[test]
fn the_race_track_tables_go_to_a_set_that_outranks_a_players_paks() {
    use mount::{Folder, order};
    let package = |path: &str| container::Package {
        path: path.to_owned(),
        data: vec![1],
        store: None,
    };
    let (tables, rest) = split_race_data(vec![
        package("F1Manager24/Content/Database/Volta.uasset"),
        package(crate::games::f1_manager_24::tracks::assets::TRACK_DATA),
        package(crate::games::f1_manager_24::tracks::assets::AUTOGENERATED),
        package("F1Manager24/Content/Circuits/Swofty39/Lvl_Swofty39.umap"),
    ]);
    assert_eq!(
        tables.iter().map(|p| p.path.as_str()).collect::<Vec<_>>(),
        [
            crate::games::f1_manager_24::tracks::assets::TRACK_DATA,
            crate::games::f1_manager_24::tracks::assets::AUTOGENERATED,
        ]
    );
    assert_eq!(rest.len(), 2);
    let set = format!("{RACE_DATA_SET}.pak");
    assert_eq!(order(Folder::Saved, &set), 10_001);
    assert!(order(Folder::Saved, &set) > order(Folder::Content, "RRacingV5_P.pak"));
    assert!(order(Folder::Saved, &set) > order(Folder::Content, "F1Manager24-Patch_P.pak"));
    assert!(order(Folder::Saved, &set) < order(Folder::Saved, &format!("{}.pak", hook::LOADER)));
}

fn table_set(dir: &Path, stem: &str, paths: &[&str]) -> PathBuf {
    use swofty_formats::unreal::iostore::{ChunkId, ChunkKind, ContainerWriter, package_id, package_name};
    let mut writer = ContainerWriter::new(stem);
    for (i, path) in paths.iter().enumerate() {
        let name = package_name(path).unwrap();
        let id = ChunkId::new(package_id(&name), 0, ChunkKind::ExportBundleData);
        writer.add_chunk(id, Some(path), vec![i as u8 + 1; 200]);
    }
    std::fs::create_dir_all(dir).unwrap();
    let [utoc, _, _] = writer.write_set(dir, &PakWriter::new(MOUNT)).unwrap();
    utoc
}

fn track_tables() -> [&'static str; 2] {
    [
        crate::games::f1_manager_24::tracks::assets::TRACK_DATA,
        crate::games::f1_manager_24::tracks::assets::AUTOGENERATED,
    ]
}

#[test]
fn a_players_track_hub_pak_is_found_with_its_mount_order() {
    let t = Tree::new("track-rivals");
    let paks = t.0.join("game/Content/Paks");
    table_set(&paks.join("~Istanbul31"), "TrackHub31_99999_P", &track_tables());
    table_set(&paks, "Other_P", &["F1Manager24/Content/Cars/Other.uasset"]);
    table_set(&paks, "zzzz_swofty_racedata_99_P", &track_tables());
    let (rivals, unread) = hook::track_rivals_in(&paks, None);
    assert!(unread.is_empty(), "{unread:?}");
    assert_eq!(rivals.len(), 1);
    assert_eq!(rivals[0].pak, "~Istanbul31/TrackHub31_99999_P.pak");
    assert_eq!(rivals[0].order, 10_000_003);
    assert_eq!(rivals[0].files, track_tables());
    assert!(hook::track_fingerprint(&rivals).contains("TrackHub31_99999_P.pak"));
    assert_eq!(hook::track_fingerprint(&[]), "");
}

#[test]
fn the_race_track_tables_outrank_a_players_track_hub_pak() {
    use mount::{Folder, order};
    let rival = |pak: &str| {
        let order = order(Folder::Content, pak);
        hook::TrackRival {
            pak: pak.to_owned(),
            order,
            files: track_tables().map(str::to_owned).to_vec(),
            ..hook::TrackRival::default()
        }
    };
    let none = hook::race_data_chunk(Folder::Saved, &[]).unwrap();
    assert_eq!(hook::race_data_name(none), RACE_DATA_SET);
    let low = [rival("RRacingV5_P.pak")];
    assert_eq!(hook::race_data_chunk(Folder::Saved, &low), Some(none));
    for folder in [Folder::Saved, Folder::Content] {
        for pak in [
            "~Istanbul31/TrackHub31_99999_P.pak",
            "TrackHub_9999_P.pak",
            "TrackHub_100_P.pak",
        ] {
            let rivals = [rival(pak), rival("RRacingV5_P.pak")];
            let chunk = hook::race_data_chunk(folder, &rivals).unwrap();
            let ours = order(folder, &format!("{}.pak", hook::race_data_name(chunk)));
            assert!(ours > rivals[0].order, "{pak} {folder:?}: {ours}");
            assert!(ours <= i32::MAX as u64);
        }
    }
}

#[test]
fn a_rival_above_the_game_s_limit_gets_a_warning() {
    use mount::Folder;
    let order = mount::order(Folder::Content, "TrackHub_99999999999_P.pak");
    let rival = hook::TrackRival {
        pak: "TrackHub_99999999999_P.pak".to_owned(),
        order,
        ..hook::TrackRival::default()
    };
    assert_eq!(
        hook::race_data_chunk(Folder::Saved, std::slice::from_ref(&rival)),
        None
    );
    let mut built = Built::default();
    let name = race_data_set(std::slice::from_ref(&rival), None, &mut built);
    assert_eq!(name, RACE_DATA_SET);
    assert_eq!(
        built.warnings,
        [format!(
            "TrackHub_99999999999_P.pak (mount order {order}) replaces the game's track tables above the launcher's, so new tracks won't load; take it out of the Paks folder or drop it on the Library to import it as a track"
        )]
    );
}

#[test]
fn the_race_data_set_is_built_on_top_of_the_rival_and_says_so() {
    let t = Tree::new("track-base");
    let paks = t.0.join("game/Content/Paks");
    let utoc = table_set(&paks.join("~Istanbul31"), "TrackHub31_99999_P", &track_tables());
    let (rivals, _) = hook::track_rivals_in(&paks, None);
    let mut built = Built::default();
    let name = race_data_set(&rivals, None, &mut built);
    assert_ne!(name, RACE_DATA_SET);
    assert!(
        name.starts_with(hook::RACE_DATA_PREFIX) && name.ends_with("_P"),
        "{name}"
    );
    assert!(built.warnings.is_empty(), "{:?}", built.warnings);
    let base = hook::track_base(&rivals).unwrap();
    assert!(base.1.is_err(), "stub bytes are not a track map");
    let mut built = Built::default();
    race_data_set(&rivals, Some(&base), &mut built);
    assert!(
        built.warnings[0].contains("TrackHub31_99999_P.pak"),
        "{:?}",
        built.warnings
    );
    assert!(
        built.warnings[0].contains("can't be read"),
        "{:?}",
        built.warnings
    );
    let ok = (&rivals[0], Ok(()));
    let mut built = Built::default();
    race_data_set(&rivals, Some(&ok), &mut built);
    assert!(built.warnings.is_empty());
    assert_eq!(built.lines.len(), 1);
    assert!(
        built.lines[0].starts_with("race data: built on top of ~Istanbul31/TrackHub31_99999_P.pak"),
        "{:?}",
        built.lines
    );

    let stock = FakeStock {
        packages: track_tables()
            .iter()
            .map(|p| ((*p).to_owned(), b"the game's".to_vec()))
            .collect(),
        ..FakeStock::default()
    };
    let plain = stock::Layered::new(&stock, &[]);
    assert_eq!(plain.package(track_tables()[0]).unwrap(), b"the game's");
    let over = stock::Layered::new(&stock, &[]).over_race_tables(&utoc);
    assert_eq!(over.package(track_tables()[0]).unwrap(), vec![1; 200]);
    assert_eq!(over.package(track_tables()[1]).unwrap(), vec![2; 200]);
    assert!(over.used().is_empty());
}

#[test]
fn the_last_races_files_are_cleared_whatever_the_race_data_chunk_was() {
    let t = Tree::new("race-data-clear");
    let dir = t.0.join("build");
    std::fs::create_dir_all(&dir).unwrap();
    for stem in [RACE_DATA_SET.to_owned(), hook::race_data_name(100_000)] {
        for ext in paks::EXTENSIONS {
            std::fs::write(dir.join(format!("{stem}.{ext}")), b"old").unwrap();
        }
    }
    for ext in paks::EXTENSIONS {
        std::fs::write(
            dir.join(format!("{}.{ext}", paks::set_name("a.track", 1))),
            b"part",
        )
        .unwrap();
    }
    clear(&dir).unwrap();
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
}

#[test]
fn a_full_disk_is_told_apart_from_other_failures() {
    use std::io::{Error, ErrorKind};
    let full = || Error::from(ErrorKind::StorageFull);
    let at = |source| swofty_formats::Error::IoAt {
        path: "set.ucas".into(),
        source,
    };
    assert!(out_of_space(&crate::Error::Formats(at(full()))));
    assert!(out_of_space(&crate::io_err("set.pak")(full())));
    assert!(!out_of_space(&crate::Error::Formats(at(Error::from(
        ErrorKind::PermissionDenied
    )))));
}

#[test]
fn two_conflicting_addons_stop_play_and_the_problem_names_both() {
    crate::games::f1_manager_24::native::switch_api_on_for_test();
    let t = Tree::new("conflicting");
    let core = t.core();
    t.addon("a.one", "ui".into(), json!({ "conflicts": [{ "id": "b.*" }] }));
    t.addon("b.two", "ui".into(), json!({ "conflicts": [{ "id": "a.one" }] }));
    t.enable(&["a.one", "b.two"]);
    let built = run(&t, &FakeStock::pages(), Some(&core));
    assert_eq!(built.problems.len(), 1, "{:?}", built.problems);
    let off: Vec<&str> = built.problems[0].turn_off.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(off, ["a.one", "b.two"]);
    t.enable(&["a.one"]);
    let alone = run(&t, &FakeStock::pages(), Some(&core));
    assert!(alone.problems.is_empty(), "{:?}", alone.problems);
}

#[test]
fn load_after_moves_an_addon_down_and_a_cycle_keeps_the_players_order() {
    crate::games::f1_manager_24::native::switch_api_on_for_test();
    let t = Tree::new("load-after");
    t.addon("a.first", "ui".into(), json!({ "load_after": ["z.*"] }));
    t.addon("m.mid", "ui".into(), json!({}));
    t.addon("z.base", "ui".into(), json!({}));
    t.enable(&["a.first", "m.mid", "z.base"]);
    let ordered = || {
        let mut on = Folder::new(&t.data()).on().0;
        let warning = super::addons::load_order(&mut on);
        (on.into_iter().map(|a| a.id).collect::<Vec<_>>(), warning)
    };
    let (ids, warning) = ordered();
    assert_eq!(ids, ["m.mid", "z.base", "a.first"]);
    assert_eq!(warning, None);

    t.addon("z.base", "ui".into(), json!({ "load_after": ["a.first"] }));
    let (ids, warning) = ordered();
    assert_eq!(ids, ["a.first", "m.mid", "z.base"]);
    assert!(warning.is_some_and(|w| w.contains("circle")));
    let core = t.core();
    let built = run(&t, &FakeStock::pages(), Some(&core));
    let circles = built.warnings.iter().filter(|w| w.contains("circle")).count();
    assert_eq!(circles, 1, "{:?}", built.warnings);
}

#[test]
fn a_build_lists_each_plugin_in_load_order_with_the_players_options() {
    crate::games::f1_manager_24::native::switch_api_on_for_test();
    let t = Tree::new("plugins");
    let core = t.core();
    t.addon(
        "you.late",
        "ui".into(),
        json!({ "load_after": ["you.mod"], "operations": { "native": [{ "dll": "late.dll" }] } }),
    );
    t.addon(
        "you.mod",
        "ui".into(),
        json!({
            "operations": { "native": [{ "dll": "native/x.dll" }, { "dll": "native/y.dll" }] },
            "options": [
                { "id": "speed", "type": "slider", "default": 2, "min": 1, "max": 5 },
                { "id": "name", "type": "text", "default": "a" }
            ],
        }),
    );
    let addons = "data/games/f1_manager_24/addons";
    for dll in [
        "you.late/late.dll",
        "you.mod/native/x.dll",
        "you.mod/native/y.dll",
    ] {
        t.file(&format!("{addons}/{dll}"), b"MZ");
    }
    t.file(
        &format!("{addons}/you.mod/registry/options.json"),
        br#"{"records":[{"registry":"option","key":"hud","data":{"type":"toggle","default":true}}]}"#,
    );
    let saved = "data/games/f1_manager_24/addon-data/you.mod/options.json";
    t.file(saved, br#"{"speed":4}"#);
    t.enable(&["you.late", "you.mod"]);
    let built = run(&t, &FakeStock::pages(), Some(&core));
    let files: Vec<&str> = built.plugins.iter().map(|p| p.plugin.file.as_str()).collect();
    assert_eq!(
        files,
        ["000-you.mod-0.dll", "000-you.mod-1.dll", "001-you.late-0.dll"]
    );
    let options = &built.plugins[0].plugin.options;
    assert_eq!(options["speed"], 4);
    assert_eq!(options["name"], "a");
    assert_eq!(options["hud"], true);
    assert!(built.plugins[0].plugin.data.ends_with("you.mod"));

    t.file(saved, br#"{"speed":5}"#);
    let changed = run(&t, &FakeStock::pages(), Some(&core));
    assert!(!changed.reused);
    assert_eq!(changed.plugins[0].plugin.options["speed"], 5);
}

#[test]
fn with_the_api_off_a_build_takes_nothing_from_what_only_the_api_reads() {
    let t = Tree::new("api-off-build");
    let core = t.core();
    t.addon(
        "a.first",
        "ui".into(),
        json!({ "load_after": ["z.*"], "operations": { "native": [{ "dll": "x.dll" }] } }),
    );
    t.addon(
        "z.base",
        "ui".into(),
        json!({ "conflicts": [{ "id": "a.first" }] }),
    );
    t.file("data/games/f1_manager_24/addons/a.first/x.dll", b"MZ");
    t.enable(&["a.first", "z.base"]);
    let built = run(&t, &FakeStock::pages(), Some(&core));
    assert!(built.problems.is_empty(), "{:?}", built.problems);
    assert!(built.plugins.is_empty() && built.added_tracks.is_empty() && !built.scripts);
    let said: Vec<&String> = built.left_out.iter().filter(|l| l.contains("DLL")).collect();
    assert_eq!(said.len(), 1, "{:?}", built.left_out);
    let text = String::from_utf8(read_pak(&built.files[0].src)[&ui_path(registry::PATH)].clone()).unwrap();
    assert!(!text.contains("\"api\""), "{text}");
    let registry: registry::Registry = serde_json::from_str(&text).unwrap();
    let ids: Vec<&str> = registry.addons.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["a.first", "z.base"]);
}

#[test]
fn with_the_api_off_an_installed_addon_is_not_refused_over_its_dlls_or_conflicts() {
    let t = Tree::new("api-off-load");
    t.addon(
        "a.one",
        "ui".into(),
        json!({
            "operations": { "native": [{ "dll": "missing.dll", "early": true }] },
            "conflicts": [{ "id": "*", "touches": "db:x" }],
        }),
    );
    t.enable(&["a.one"]);
    let (on, left) = Folder::new(&t.data()).on();
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(on.len(), 1);
}

fn save_moving_into_2024(t: &Tree) -> PathBuf {
    let db = t.0.join("career.db");
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute_batch(
        "CREATE TABLE Swofty_Career (Key TEXT PRIMARY KEY NOT NULL, Value TEXT);\
         INSERT INTO Swofty_Career VALUES ('year', '2023'), ('progressive', '{\"start\":2023,\"applied\":2023}');\
         CREATE TABLE Player_State (CurrentSeason INTEGER);\
         INSERT INTO Player_State VALUES (2024);\
         CREATE TABLE Races (SeasonID INTEGER, State INTEGER);",
    )
    .unwrap();
    drop(conn);
    let bytes = std::fs::read(&db).unwrap();
    let folder = t.0.join("SaveGames");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("save0.sav"), career_file([&bytes, &bytes, &bytes])).unwrap();
    folder
}

#[test]
fn the_games_own_season_is_ready_before_the_first_repair_with_or_without_a_season_pack() {
    for with_season in [true, false] {
        let t = Tree::new(if with_season { "prepared" } else { "prepared-bare" });
        let (stock, std_lib) = season_fixture(&t, with_season);
        let folders = [save_moving_into_2024(&t)];
        assert_eq!(built_packs(&t.data())(2024), None);
        let log = prepare_game_season(&t.data(), &folders, &stock, &|| {
            run_std(&t, &stock, &std_lib);
            Ok(())
        });
        assert!(log.is_empty(), "{log:?}");
        let own = built_packs(&t.data())(2024).unwrap();
        assert_eq!(
            own.starts_with(build_dir(&t.data())),
            with_season,
            "{}",
            own.display()
        );
        assert_eq!(
            rows_of(&own, "SELECT Key, Value FROM Swofty_Career WHERE Key = 'year'"),
            [("year".into(), "2024".into())]
        );
    }
}

#[test]
fn nothing_is_built_ahead_for_careers_that_do_not_touch_2024() {
    let t = Tree::new("prepared-none");
    let stock = volta_stock(&t);
    let folder = t.0.join("SaveGames");
    std::fs::create_dir_all(&folder).unwrap();
    let log = prepare_game_season(&t.data(), &[folder], &stock, &|| panic!("built"));
    assert!(log.is_empty());
    assert_eq!(built_packs(&t.data())(2024), None);
}
