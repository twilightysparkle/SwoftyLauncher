use std::io::Write as _;
use std::process::{Command, Stdio};

use super::super::registry::{changed_since, hook_files};
use super::super::setup::{PINNED_FEATURES, Setup, packed_dir};
use super::*;
use crate::addons::builtin::{CORE_DLL, LoaderPin};
use crate::ui::{ERPS, READS, ui_file};

const MANIFEST: &str = r#"{"schema_version":1,"id":"t.logos","name":"Logos","version":"1.0.0","author":"t",
    "compat":{"game":"f1_25"},
    "launcher":{"program":{"linux":"bin/helper","macos":"bin/helper"},"build":true}}"#;

const RECORD: &str = r#"{"team.logo":{"madeup":{"images":{"hud":"teams/logos/a.png"}}}}"#;

/// A helper whose build writes its logo record and the picture it names into the addon's own folder, as a helper
/// does on the first build after it is installed.
fn script(dir: &Path) -> String {
    let dir = dir.display();
    format!(
        r#"#!/bin/sh
while read -r l; do
    id=${{l#*\"id\":}}
    id=${{id%%[,\}}]*}}
    case "$l" in
        *'"method":"hello"'*) echo "{{\"id\":$id,\"result\":{{\"api\":1}}}}" ;;
        *'"method":"build"'*)
            mkdir -p '{dir}/teams/logos'
            printf png > '{dir}/teams/logos/a.png'
            printf '%s' '{RECORD}' > '{dir}/registry/logos.json'
            echo "{{\"id\":$id,\"result\":{{\"ops\":[]}}}}" ;;
    esac
done
"#
    )
}

fn write(path: &Path, data: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, data).unwrap();
}

#[test]
fn a_picture_a_build_hook_writes_is_placed_by_the_same_build() {
    use swofty_formats::gvdb::Record;
    let root = std::env::temp_dir().join(format!("swofty-build-hook-files-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    let dir = root.join("game");
    write(&dir.join(crate::GAME_EXE), "exe");
    for rel in ERPS.iter().chain(READS) {
        write(&dir.join(ui_file(rel)), "");
    }
    std::fs::create_dir_all(dir.join("game_package/gamedatabases")).unwrap();
    let records = vec![
        Record::new("entrants.teams._team_instancecount_", 0, "1"),
        Record::new("entrants.teams.team_0._metadata_", 4, "mclaren_26"),
        Record::new("entrants.teams.team_0.stat_id", 0, "100"),
    ];
    std::fs::write(dir.join(GVDB), Gvdb::new(records).to_bytes()).unwrap();
    let game = Game {
        identity: Identity::detect(&dir, Some(1)).unwrap(),
        dir,
        user_reg: None,
    };
    let loader = root.join("loader");
    write(&loader.join("version.dll"), "proxy");
    write(&loader.join(CORE_DLL), "core");
    let _pin = LoaderPin::to(loader);
    PINNED_FEATURES.with_borrow_mut(|f| *f = Some(Default::default()));

    let source = root.join("src");
    write(&source.join("swofty.json"), MANIFEST);
    write(&source.join("registry/logos.json"), "{}");
    write(&source.join("bin/helper"), "");
    let store = Store::new(root.join("data"));
    store.install_addon(&source).unwrap();
    store
        .update_profile("default", |p| p.set_enabled("t.logos", true))
        .unwrap();
    // Written by a child process: a write handle open here leaks into whatever another test spawns at that moment,
    // and running the script then fails with "Text file busy".
    let installed = store.addon_dir("t.logos");
    let mut cat = Command::new("sh")
        .args(["-c", r#"cat > "$0""#])
        .arg(installed.join("bin/helper"))
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    cat.stdin
        .take()
        .unwrap()
        .write_all(script(&installed).as_bytes())
        .unwrap();
    assert!(cat.wait().unwrap().success());

    let registry = store.registry().unwrap();
    let addons = registry.manifests();
    let shipped = originals::Shipped::new(&store.root, &game);
    let Start {
        settings,
        order,
        on,
        mut std16,
        built,
        ..
    } = Start::read(&store, "default", &addons, &shipped).unwrap();
    assert!(std16["t.logos"].files.files.is_empty(), "read before the hook");
    let packer = swofty_formats::erp::Packer::cached(packed_dir(&store)).deferring(true);
    let tracks = Default::default();
    let left_out_db = Default::default();
    let cancelled = CancelWatch::new(&store.root, CancelWatch::EVERY);
    let run = Run {
        store: &store,
        game: &game,
        profile: "default",
        checking: false,
        cancelled: &cancelled,
        started: std::time::SystemTime::now(),
        addons: &addons,
        order: &order,
        settings: &settings,
        on: &on,
        packer: &packer,
        tracks: &tracks,
        left_out_db: &left_out_db,
    };
    let mut hooks = Hooks::default();
    let mut built = built;
    let setup = Setup::read(run, &mut built).unwrap();
    let (_, inputs) = Inputs::read(run, &setup, &registry, &mut hooks, &mut std16, false, built).unwrap();

    let placed = inputs.std_index.as_ref().expect("an index");
    assert!(
        placed
            .files
            .keys()
            .any(|k| k.ends_with("t.logos/teams/logos/a.png")),
        "{:?}",
        placed.files.keys()
    );
    assert!(!changed_since(&inputs.hook_files, &hook_files(run, &registry)));
    write(&installed.join("teams/logos/b.png"), "png");
    write(
        &installed.join("registry/logos.json"),
        &RECORD.replace("a.png", "b.png"),
    );
    assert!(changed_since(&inputs.hook_files, &hook_files(run, &registry)));
    PINNED_FEATURES.with_borrow_mut(|f| *f = None);
    std::fs::remove_dir_all(&root).ok();
}
